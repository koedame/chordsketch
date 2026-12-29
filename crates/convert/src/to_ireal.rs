//! ChordPro → iReal Pro conversion (#2061).
//!
//! Maps a ChordPro [`Song`] to an [`IrealSong`]. iReal Pro has no
//! lyrics surface, so this direction is **lossy** — every dropped
//! piece of information surfaces as a [`Warning`] in the
//! [`ConversionOutput`] so the caller can choose to log it,
//! suppress it, or promote it to an error.
//!
//! Documented drops live in `crates/convert/known-deviations.md`;
//! the runtime warnings in this module are the load-bearing
//! contract: **never silently lose data**.

use chordsketch_chordpro::ast::{
    Chord, Directive, DirectiveKind, Line, LyricsLine, Metadata, Song,
};
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::internal::chord::find_bass_slash;
use chordsketch_chordpro::internal::parser::Parser;
use chordsketch_chordpro::internal::song_walk::{TransposeStack, parse_transpose_value};
use chordsketch_chordpro::selector::apply_selectors;
use chordsketch_chordpro::warning::{Warning, WarningKind};
use chordsketch_chordpro::{
    Accidental as ChordProAccidental, ChordQuality as ChordProQuality, KeyMode as ChordProKeyMode,
    Note, Position, parse_chord, parse_key,
};
use chordsketch_ireal::{
    Accidental, Bar, BarChord, BeatPosition, Chord as IrealChord, ChordQuality, ChordRoot,
    ChordSize, IrealSong, KeyMode, KeySignature, Section, SectionLabel, TimeSignature,
};

use crate::{ConversionError, ConversionOutput};

/// Converts a ChordPro [`Song`] to an [`IrealSong`].
///
/// Pure function behind [`crate::chordpro_to_ireal`]. Returns
/// [`ConversionOutput::warnings`] populated with one entry per
/// dropped or approximated item; the main `output` is the
/// best-effort iReal AST.
///
/// # Errors
///
/// The current mapping never returns `Err` — every well-formed
/// [`Song`] produces a (possibly warning-laden) [`IrealSong`].
/// The [`ConversionError`] return type is preserved so future
/// strictness-mode hooks can introduce
/// [`ConversionError::InvalidSource`] without a breaking change.
#[must_use = "callers must handle conversion errors"]
pub fn convert(source: &Song) -> Result<ConversionOutput<IrealSong>, ConversionError> {
    let source = &*apply_selectors(source, &Config::defaults());
    let mut warnings = Vec::new();
    let mut ireal = IrealSong::new();

    populate_metadata(&mut ireal, source, &mut warnings);
    populate_extras_from_directives(&mut ireal, source, &mut warnings);
    populate_sections(&mut ireal, source, &mut warnings);
    push_unsupported_warnings(&mut warnings, source);

    Ok(ConversionOutput {
        output: ireal,
        warnings,
    })
}

fn populate_metadata(ireal: &mut IrealSong, source: &Song, warnings: &mut Vec<Warning>) {
    if let Some(title) = source.metadata.title.as_deref()
        && !title.trim().is_empty()
    {
        ireal.title = title.to_owned();
    }
    if let Some(composer) = source.metadata.composers.first()
        && !composer.trim().is_empty()
    {
        ireal.composer = Some(composer.clone());
    }
    if source.metadata.composers.len() > 1 {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "extra composers dropped — iReal stores only a single composer field",
        ));
    }
    populate_key(ireal, source, warnings);
    for (field, value) in [
        ("title", Some(ireal.title.as_str())),
        ("composer", ireal.composer.as_deref()),
    ] {
        if value.is_some_and(|v| v.contains('=')) {
            warn_equals_sign(warnings, field);
        }
    }
    if let Some(tempo_str) = source.metadata.tempo.as_deref() {
        match tempo_str.trim().parse::<u16>() {
            Ok(n) if n > 0 => ireal.tempo = Some(n),
            _ => warnings.push(Warning::new(
                WarningKind::LossyDrop,
                format!("tempo `{tempo_str}` dropped — iReal stores a positive whole number"),
            )),
        }
    }
    // Surface dropped metadata categories iReal cannot represent.
    if !source.metadata.subtitles.is_empty() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "subtitle dropped — iReal has no subtitle field",
        ));
    }
    if !source.metadata.artists.is_empty() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "artist dropped — iReal does not separate composer / artist",
        ));
    }
    if !source.metadata.lyricists.is_empty() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "lyricist dropped — iReal has no lyricist field",
        ));
    }
    if source.metadata.album.is_some() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "album dropped — iReal has no album field",
        ));
    }
    if source.metadata.year.is_some() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "year dropped — iReal has no year field",
        ));
    }
    if source.metadata.copyright.is_some() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "copyright dropped — iReal has no copyright field",
        ));
    }
    if !source.metadata.tags.is_empty() {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "tags dropped — iReal has no tag field",
        ));
    }
}

fn populate_key(ireal: &mut IrealSong, source: &Song, warnings: &mut Vec<Warning>) {
    let Some(written) = source
        .metadata
        .keys
        .first()
        .or(source.metadata.key.as_ref())
    else {
        return;
    };
    let position = source.lines.iter().find_map(|line| match line {
        Line::Directive(d) if directive_metadata(d).key.is_some() => d.position,
        _ => None,
    });
    if source.metadata.keys.iter().any(|k| k != written) {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                "key changes dropped — iReal stores a single key per chart",
            )
            .at(position),
        );
    }
    let Some(key) = parse_key(written) else {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                format!("key `{written}` is not a recognised key and was dropped"),
            )
            .at(position),
        );
        return;
    };
    if matches!(key.mode, ChordProKeyMode::Mode(_)) || key.bass.is_some() {
        warnings.push(
            Warning::new(
                WarningKind::Approximated,
                format!("key `{written}` reduced to plain major / minor — iReal has no other keys"),
            )
            .at(position),
        );
    }
    ireal.key_signature = KeySignature {
        root: chord_root(key.root, key.accidental),
        mode: if key.is_minor() {
            KeyMode::Minor
        } else {
            KeyMode::Major
        },
    };
}

pub(crate) fn directive_metadata(directive: &Directive) -> Metadata {
    let mut metadata = Metadata::new();
    Parser::populate_metadata(&mut metadata, directive);
    metadata
}

fn warn_equals_sign(warnings: &mut Vec<Warning>, field: &str) {
    warnings.push(Warning::new(
        WarningKind::Approximated,
        format!("`=` in the {field} written as `＝` — `=` separates fields in an iReal URL"),
    ));
}

fn populate_extras_from_directives(
    ireal: &mut IrealSong,
    source: &Song,
    warnings: &mut Vec<Warning>,
) {
    // The iReal-specific style tag is round-tripped via
    // `{meta: style <name>}`, mirroring what `from_ireal` emits.
    // Other `{meta}` lines (e.g. arbitrary key-value pairs) are
    // recorded as a single `LossyDrop` warning above; here we
    // only consume the `style` flavour.
    let mut transposed = TransposeStack::default();
    for line in &source.lines {
        if let Line::Directive(d) = line {
            if d.name == "meta"
                && let Some(value) = d.value.as_deref()
                && let Some(rest) = value.strip_prefix("style ")
            {
                let trimmed = rest.trim();
                if !trimmed.is_empty() {
                    if trimmed.contains('=') {
                        warn_equals_sign(warnings, "style");
                    }
                    ireal.style = Some(trimmed.to_owned());
                }
            }
            // Some ChordPro files set `{transpose: N}`. iReal stores
            // transpose in `[-11, 11]`. The parsed number is `i32`, so values
            // outside the i8 range are still detected and warned about rather
            // than silently dropped by a parse failure.
            if d.kind == DirectiveKind::Transpose
                && let Some(value) = d.value.as_deref()
                && let Some(parsed) = parse_transpose_value(value)
            {
                transposed.push(parsed);
                let n = transposed.semitones();
                if parsed.spelling.is_some() {
                    warnings.push(Warning::new(
                        WarningKind::LossyDrop,
                        format!(
                            "the accidental spelling in {{transpose: {value}}} was dropped — \
                             iReal stores only the number of semitones"
                        ),
                    ));
                }
                let clamped = n.clamp(-11, 11) as i8;
                if n != i32::from(clamped) {
                    warnings.push(Warning::new(
                                WarningKind::LossyDrop,
                                format!(
                                    "transpose of {n} semitones clamped to {clamped} — iReal transpose range is [-11, 11]"
                                ),
                            ).at(d.position));
                }
                ireal.transpose = clamped;
            } else if d.kind == DirectiveKind::Transpose
                && matches!(d.value.as_deref(), None | Some(""))
            {
                transposed.pop();
                let outer = transposed.semitones();
                if outer != 0 {
                    ireal.transpose = outer.clamp(-11, 11) as i8;
                }
            }
        }
    }
}

fn populate_sections(ireal: &mut IrealSong, source: &Song, warnings: &mut Vec<Warning>) {
    let mut sections: Vec<Section> = Vec::new();
    let mut current: Option<Section> = None;
    let mut has_default_section = false;
    let mut had_lyric_text = false;
    let mut had_comment = false;
    let mut meter = Meter::new(source, ireal.time_signature);

    for line in &source.lines {
        match line {
            Line::Directive(d) => match d.kind {
                DirectiveKind::StartOfVerse => {
                    push_current(&mut current, &mut sections);
                    current = Some(Section::new(SectionLabel::Verse));
                }
                DirectiveKind::StartOfChorus => {
                    // The iReal Pro app does not have a Chorus
                    // rehearsal mark — `*c` is treated as a custom
                    // label by the iReal app itself. Round-trip
                    // through `Custom("Chorus")` so the ChordPro
                    // semantics survive without producing an
                    // out-of-spec `irealb://` token (#2450).
                    push_current(&mut current, &mut sections);
                    current = Some(Section::new(SectionLabel::Custom("Chorus".into())));
                }
                DirectiveKind::StartOfBridge => {
                    // Same treatment as Chorus — iReal has no
                    // Bridge mark; round-trip via `Custom("Bridge")`.
                    push_current(&mut current, &mut sections);
                    current = Some(Section::new(SectionLabel::Custom("Bridge".into())));
                }
                DirectiveKind::EndOfVerse
                | DirectiveKind::EndOfChorus
                | DirectiveKind::EndOfBridge => {
                    push_current(&mut current, &mut sections);
                }
                _ if directive_metadata(d).time.is_some() => {
                    meter.change(d, warnings);
                }
                _ => {
                    // Other directives (font, color, custom) drop
                    // silently here; the per-class warnings are
                    // surfaced once at the end via
                    // `push_unsupported_warnings`.
                }
            },
            Line::Lyrics(lyrics) => {
                let (mut bars, dropped_text) = build_bars_from_lyrics(lyrics, warnings);
                if dropped_text {
                    had_lyric_text = true;
                }
                if let Some(first) = bars.first_mut() {
                    meter.enter(first);
                    if current.is_none() {
                        current = Some(Section::new(SectionLabel::Letter('A')));
                        has_default_section = true;
                    }
                    if let Some(section) = current.as_mut() {
                        section.bars.append(&mut bars);
                    }
                }
            }
            Line::Comment(_, _) => {
                had_comment = true;
            }
            Line::SourceComment(_) | Line::Empty => {}
            _ => {}
        }
    }
    push_current(&mut current, &mut sections);

    if had_lyric_text {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "lyrics dropped — iReal Pro has no lyrics surface",
        ));
    }
    if had_comment {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "{comment} lines dropped — iReal Pro has no inline comment surface",
        ));
    }
    if has_default_section {
        warnings.push(Warning::new(
            WarningKind::Approximated,
            "chords found outside any section directive; routed into a default `Section A`",
        ));
    }
    ireal.time_signature = meter.initial;
    ireal.sections = sections;
}

struct Meter {
    initial: TimeSignature,
    current: TimeSignature,
    pending: Option<TimeSignature>,
    has_bars: bool,
}

impl Meter {
    fn new(source: &Song, fallback: TimeSignature) -> Self {
        let has_directive = source
            .lines
            .iter()
            .any(|l| matches!(l, Line::Directive(d) if directive_metadata(d).time.is_some()));
        let initial = source
            .metadata
            .time
            .as_deref()
            .filter(|_| !has_directive)
            .and_then(parse_chordpro_time)
            .unwrap_or(fallback);
        Self {
            initial,
            current: initial,
            pending: None,
            has_bars: false,
        }
    }

    fn change(&mut self, directive: &Directive, warnings: &mut Vec<Warning>) {
        let Some(written) = directive_metadata(directive).time else {
            return;
        };
        let Some(time) = parse_chordpro_time(&written) else {
            warnings.push(
                Warning::new(
                    WarningKind::LossyDrop,
                    format!(
                        "time signature `{written}` cannot be written in iReal and was dropped"
                    ),
                )
                .at(directive.position),
            );
            return;
        };
        if self.has_bars {
            self.pending = Some(time);
        } else {
            self.initial = time;
            self.current = time;
        }
    }

    fn enter(&mut self, bar: &mut Bar) {
        self.has_bars = true;
        if let Some(time) = self.pending.take()
            && time != self.current
        {
            self.current = time;
            bar.time_signature = Some(time);
        }
    }
}

fn push_current(current: &mut Option<Section>, sections: &mut Vec<Section>) {
    if let Some(section) = current.take()
        && !section.bars.is_empty()
    {
        sections.push(section);
    }
}

fn build_bars_from_lyrics(lyrics: &LyricsLine, warnings: &mut Vec<Warning>) -> (Vec<Bar>, bool) {
    let mut bars = Vec::new();
    let mut bar = Bar::new();
    let mut dropped_lyric_text = false;
    for segment in &lyrics.segments {
        if !segment.text().trim().is_empty() {
            dropped_lyric_text = true;
        }
        let Some(chord) = segment.chord.as_ref() else {
            continue;
        };
        if is_no_chord(chord.name()) {
            if !bar.chords.is_empty() {
                bars.push(std::mem::take(&mut bar));
            }
            bar.no_chord = true;
            bars.push(std::mem::take(&mut bar));
        } else if let Some(parsed) = convert_chord(chord, segment.position, warnings) {
            bar.chords.push(BarChord::played(
                parsed,
                BeatPosition::on_beat(1).unwrap(),
                ChordSize::Default,
            ));
        }
    }
    if !bar.chords.is_empty() {
        bars.push(bar);
    }
    (bars, dropped_lyric_text)
}

fn convert_chord(
    chord: &Chord,
    position: Option<Position>,
    warnings: &mut Vec<Warning>,
) -> Option<IrealChord> {
    if chord.is_annotation() {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                format!(
                    "annotation `{}` dropped — iReal has no annotation surface",
                    chord.display_name()
                ),
            )
            .at(position),
        );
        return None;
    }
    let converted = parse_chordpro_chord(chord.name());
    if converted.is_none() {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                format!(
                    "chord `{}` cannot be written in iReal notation and was dropped",
                    chord.name()
                ),
            )
            .at(position),
        );
    }
    converted
}

fn push_unsupported_warnings(warnings: &mut Vec<Warning>, source: &Song) {
    let mut had_font = false;
    let mut had_color = false;
    let mut had_capo = false;
    let mut had_chord_def = false;
    let mut had_other_meta = false;

    for line in &source.lines {
        if let Line::Directive(d) = line {
            match d.kind {
                DirectiveKind::TextFont
                | DirectiveKind::ChordFont
                | DirectiveKind::TabFont
                | DirectiveKind::TextSize
                | DirectiveKind::ChordSize
                | DirectiveKind::TabSize => {
                    had_font = true;
                }
                DirectiveKind::TextColour
                | DirectiveKind::ChordColour
                | DirectiveKind::TabColour => {
                    had_color = true;
                }
                DirectiveKind::Capo => {
                    had_capo = true;
                }
                DirectiveKind::Define => {
                    had_chord_def = true;
                }
                _ => {}
            }
            // `{meta}` directives that are not the iReal-style
            // pass-through (`meta: style ...`) become a single
            // aggregated warning so callers know not every meta
            // value round-trips.
            if d.name == "meta"
                && let Some(value) = d.value.as_deref()
                && !value.trim().starts_with("style ")
            {
                had_other_meta = true;
            }
        }
    }

    if had_font {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "font / size directives dropped — iReal has no typography surface",
        ));
    }
    if had_color {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "colour directives dropped — iReal has no theming surface",
        ));
    }
    if had_capo {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "{capo} dropped — iReal has no capo surface",
        ));
    }
    if had_chord_def {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "{define} chord-shape directives dropped — iReal stores only chord names",
        ));
    }
    if had_other_meta {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "non-style {meta} directives dropped — only `meta: style …` round-trips to iReal",
        ));
    }
}

// ---------------------------------------------------------------------------
// Chord / key / time parsing
// ---------------------------------------------------------------------------

pub(crate) fn is_no_chord(name: &str) -> bool {
    let letters: String = name.chars().filter(|c| !matches!(c, '.' | ' ')).collect();
    letters.eq_ignore_ascii_case("NC") || letters.eq_ignore_ascii_case("NoChord")
}

fn chord_root(note: Note, accidental: Option<ChordProAccidental>) -> ChordRoot {
    let letter = match note {
        Note::C => 'C',
        Note::D => 'D',
        Note::E => 'E',
        Note::F => 'F',
        Note::G => 'G',
        Note::A => 'A',
        Note::B => 'B',
    };
    let accidental = match accidental {
        Some(ChordProAccidental::Sharp) => Accidental::Sharp,
        Some(ChordProAccidental::Flat) => Accidental::Flat,
        None => Accidental::Natural,
    };
    ChordRoot::new(letter, accidental).expect("the letter is in A..=G")
}

fn parse_chordpro_chord(name: &str) -> Option<IrealChord> {
    let name = name
        .trim()
        .replace('\u{266F}', "#")
        .replace('\u{266D}', "b");
    let detail = parse_chord(&capitalise_bass_note(name))?;
    let extension = detail.extension.as_deref().unwrap_or("");
    let quality = parse_chordpro_quality(detail.quality, extension)?;
    let mut chord = IrealChord::triad(chord_root(detail.root, detail.root_accidental), quality);
    chord.bass = detail
        .bass_note
        .map(|(note, accidental)| chord_root(note, accidental));
    Some(chord)
}

pub(crate) fn capitalise_bass_note(mut name: String) -> String {
    if let Some(slash) = find_bass_slash(&name)
        && let Some(note) = name.get(slash + 1..slash + 2)
    {
        let note = note.to_ascii_uppercase();
        name.replace_range(slash + 1..slash + 2, &note);
    }
    name
}

fn parse_chordpro_quality(quality: ChordProQuality, extension: &str) -> Option<ChordQuality> {
    let prefix = match quality {
        ChordProQuality::Major if matches!(extension, "maj" | "Maj" | "M") => {
            return Some(ChordQuality::Major);
        }
        ChordProQuality::Major => "",
        ChordProQuality::Minor => "-",
        ChordProQuality::Diminished => "o",
        ChordProQuality::Augmented => "+",
        _ => return None,
    };
    // `Cmi7` reaches here as a minor chord with the extension `i7`.
    let extension = match quality {
        ChordProQuality::Minor => extension.strip_prefix('i').unwrap_or(extension),
        _ => extension,
    };
    let mut token = format!("{prefix}{extension}")
        .replace(['(', ')', ' ', ','], "")
        .replace("6/9", "69")
        .replace("sus4", "sus")
        .replace("Maj", "^")
        .replace("maj", "^")
        .replace(['M', '\u{0394}', '\u{25B3}'], "^")
        .replace("\u{00F8}7", "h7")
        .replace('\u{00F8}', "h7")
        .replace('\u{00B0}', "o");
    if token.ends_with('^') {
        token.push('7');
    }
    let token = match token.as_str() {
        "h" | "-7b5" => "h7",
        "+7" => "7#5",
        "+9" => "9#5",
        "+^7" => "^7#5",
        "alt" => "7alt",
        other => other,
    };
    Some(match token {
        "" => ChordQuality::Major,
        "-" => ChordQuality::Minor,
        "o" => ChordQuality::Diminished,
        "+" => ChordQuality::Augmented,
        "^7" => ChordQuality::Major7,
        "-7" => ChordQuality::Minor7,
        "7" => ChordQuality::Dominant7,
        "h7" => ChordQuality::HalfDiminished,
        "o7" => ChordQuality::Diminished7,
        "sus2" => ChordQuality::Suspended2,
        "sus" => ChordQuality::Suspended4,
        other if is_ireal_quality(other) => ChordQuality::Custom(other.to_owned()),
        _ => return None,
    })
}

fn is_ireal_quality(token: &str) -> bool {
    const PARTS: &[&str] = &[
        "sus2", "sus", "add11", "add13", "add2", "add3", "add4", "add9", "alt", "b11", "b13", "b5",
        "b6", "b9", "#11", "#13", "#5", "#9", "69", "11", "13", "2", "5", "6", "7", "9",
    ];
    let rest = token.strip_prefix('-').unwrap_or(token);
    let mut rest = rest.strip_prefix(['^', '+', 'o', 'h']).unwrap_or(rest);
    while !rest.is_empty() {
        let Some(tail) = PARTS.iter().find_map(|part| rest.strip_prefix(part)) else {
            return false;
        };
        rest = tail;
    }
    true
}

fn parse_chordpro_time(s: &str) -> Option<TimeSignature> {
    let mut parts = s.split('/');
    let num_str = parts.next()?;
    let den_str = parts.next()?;
    let num: u8 = num_str.trim().parse().ok()?;
    let den: u8 = den_str.trim().parse().ok()?;
    TimeSignature::new(num, den)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chordsketch_chordpro::ast::{Chord as ChordProChord, Directive, LyricsSegment, Metadata};

    fn song_with_metadata(
        title: &str,
        composer: Option<&str>,
        key: Option<&str>,
        tempo: Option<&str>,
        time: Option<&str>,
    ) -> Song {
        let mut song = Song::new();
        song.metadata = {
            let mut built = Metadata::new();
            built.title = Some(title.to_owned());
            built.composers = composer.into_iter().map(str::to_owned).collect();
            built.key = key.map(str::to_owned);
            built.tempo = tempo.map(str::to_owned);
            built.time = time.map(str::to_owned);
            built
        };
        song
    }

    #[test]
    fn metadata_maps_to_ireal_fields() {
        let song = song_with_metadata(
            "Sample Chart",
            Some("Sample Composer"),
            Some("Em"),
            Some("120"),
            Some("4/4"),
        );
        let result = convert(&song).unwrap();
        let ir = &result.output;
        assert_eq!(ir.title, "Sample Chart");
        assert_eq!(ir.composer.as_deref(), Some("Sample Composer"));
        assert_eq!(ir.key_signature.root.note(), 'E');
        assert_eq!(ir.key_signature.mode, KeyMode::Minor);
        assert_eq!(ir.time_signature.numerator(), 4);
        assert_eq!(ir.tempo, Some(120));
    }

    #[test]
    fn meta_style_directive_routes_to_ireal_style() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Directive(Directive::with_value(
            "meta",
            "style Bossa Nova",
        )));
        let ir = convert(&song).unwrap().output;
        assert_eq!(ir.style.as_deref(), Some("Bossa Nova"));
    }

    #[test]
    fn lyric_text_drop_emits_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        let lyrics = {
            let mut built = LyricsLine::new();
            built.segments = vec![LyricsSegment::new(
                Some(ChordProChord::new("C")),
                "Hello world",
            )];
            built
        };
        song.lines.push(Line::Lyrics(lyrics));
        let result = convert(&song).unwrap();
        assert!(
            result
                .warnings
                .iter()
                .any(|w| matches!(w.kind, WarningKind::LossyDrop) && w.message.contains("lyrics"))
        );
    }

    #[test]
    fn chord_segments_become_bars() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines
            .push(Line::Directive(Directive::name_only("start_of_verse")));
        song.lines.push(Line::Lyrics({
            let mut built = LyricsLine::new();
            built.segments = vec![
                LyricsSegment::new(Some(ChordProChord::new("Cm7")), ""),
                LyricsSegment::new(Some(ChordProChord::new("F7")), ""),
            ];
            built
        }));
        song.lines
            .push(Line::Directive(Directive::name_only("end_of_verse")));
        let ir = convert(&song).unwrap().output;
        assert_eq!(ir.sections.len(), 1);
        assert_eq!(ir.sections[0].label, SectionLabel::Verse);
        assert_eq!(ir.sections[0].bars.len(), 1);
        assert_eq!(ir.sections[0].bars[0].chords.len(), 2);
        assert_eq!(ir.sections[0].bars[0].chords[0].chord.root.note(), 'C');
        assert_eq!(
            ir.sections[0].bars[0].chords[0].chord.quality,
            ChordQuality::Minor7
        );
    }

    #[test]
    fn lyrics_without_section_directive_routes_into_default_section_a() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Lyrics({
            let mut built = LyricsLine::new();
            built.segments = vec![LyricsSegment::new(Some(ChordProChord::new("C")), "")];
            built
        }));
        let result = convert(&song).unwrap();
        assert_eq!(result.output.sections.len(), 1);
        assert_eq!(result.output.sections[0].label, SectionLabel::Letter('A'));
        // Default-section warning surfaced.
        assert!(
            result
                .warnings
                .iter()
                .any(|w| matches!(w.kind, WarningKind::Approximated))
        );
    }

    #[test]
    fn chord_parser_recognises_canonical_qualities() {
        assert_eq!(
            parse_chordpro_chord("C").unwrap().quality,
            ChordQuality::Major
        );
        assert_eq!(
            parse_chordpro_chord("Cm").unwrap().quality,
            ChordQuality::Minor
        );
        assert_eq!(
            parse_chordpro_chord("Cm7").unwrap().quality,
            ChordQuality::Minor7
        );
        assert_eq!(
            parse_chordpro_chord("Cmaj7").unwrap().quality,
            ChordQuality::Major7
        );
        assert_eq!(
            parse_chordpro_chord("C7").unwrap().quality,
            ChordQuality::Dominant7
        );
        assert_eq!(
            parse_chordpro_chord("Cdim").unwrap().quality,
            ChordQuality::Diminished
        );
        assert_eq!(
            parse_chordpro_chord("Cdim7").unwrap().quality,
            ChordQuality::Diminished7
        );
        assert!(matches!(
            parse_chordpro_chord("C13b9").unwrap().quality,
            ChordQuality::Custom(s) if s == "13b9"
        ));
    }

    #[test]
    fn slash_chord_parses_bass_note() {
        let c = parse_chordpro_chord("C/G#").unwrap();
        assert_eq!(c.root.note(), 'C');
        let bass = c.bass.unwrap();
        assert_eq!(bass.note(), 'G');
        assert_eq!(bass.accidental(), Accidental::Sharp);
    }

    #[test]
    fn six_nine_chord_keeps_the_extension_and_has_no_bass() {
        let c = parse_chordpro_chord("C6/9").unwrap();
        assert_eq!(c.root.note(), 'C');
        assert!(c.bass.is_none());
        assert_eq!(c.quality, ChordQuality::Custom("69".into()));

        let c = parse_chordpro_chord("Cm6/9").unwrap();
        assert!(c.bass.is_none());
        assert_eq!(c.quality, ChordQuality::Custom("-69".into()));
    }

    #[test]
    fn six_nine_chord_with_bass_keeps_both() {
        let c = parse_chordpro_chord("C6/9/E").unwrap();
        assert_eq!(c.quality, ChordQuality::Custom("69".into()));
        assert_eq!(c.bass.unwrap().note(), 'E');
    }

    #[test]
    fn time_parser_validates_ireal_range() {
        assert!(parse_chordpro_time("4/4").is_some());
        assert!(parse_chordpro_time("3/4").is_some());
        assert!(parse_chordpro_time("12/8").is_some());
        // 4/16 is rejected by `TimeSignature::new` (denominators
        // limited to 2 / 4 / 8).
        assert!(parse_chordpro_time("4/16").is_none());
    }

    #[test]
    fn font_directive_emits_lossy_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Directive(Directive::with_value(
            "textfont",
            "Helvetica",
        )));
        let result = convert(&song).unwrap();
        assert!(result.warnings.iter().any(|w| w.message.contains("font")));
    }

    #[test]
    fn capo_directive_emits_lossy_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines
            .push(Line::Directive(Directive::with_value("capo", "3")));
        let result = convert(&song).unwrap();
        assert!(result.warnings.iter().any(|w| w.message.contains("capo")));
    }

    #[test]
    fn colour_directive_emits_lossy_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Directive(Directive::with_value(
            "textcolour",
            "#FF0000",
        )));
        let result = convert(&song).unwrap();
        assert!(result.warnings.iter().any(|w| w.message.contains("colour")));
    }

    #[test]
    fn chord_define_directive_emits_lossy_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Directive(Directive::with_value(
            "define",
            "C base-fret 1 frets 0 3 2 0 1 0",
        )));
        let result = convert(&song).unwrap();
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("define") || w.message.contains("chord-shape"))
        );
    }

    #[test]
    fn non_style_meta_directive_emits_lossy_warning() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines.push(Line::Directive(Directive::with_value(
            "meta",
            "custom_key some_value",
        )));
        let result = convert(&song).unwrap();
        assert!(result.warnings.iter().any(|w| w.message.contains("meta")));
    }

    #[test]
    fn transpose_directive_with_a_spelling_suffix_keeps_the_semitones_and_warns() {
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines
            .push(Line::Directive(Directive::with_value("transpose", "3f")));
        let result = convert(&song).unwrap();
        assert_eq!(result.output.transpose, 3);
        assert!(
            result
                .warnings
                .iter()
                .any(|w| matches!(w.kind, WarningKind::LossyDrop)
                    && w.message.contains("accidental spelling")),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn transpose_directive_maps_and_warns_when_clamped() {
        // In-range value: no warning, stored as-is.
        let mut song = song_with_metadata("T", None, None, None, None);
        song.lines
            .push(Line::Directive(Directive::with_value("transpose", "5")));
        let result = convert(&song).unwrap();
        assert_eq!(result.output.transpose, 5);
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.message.contains("transpose")),
            "in-range transpose should not warn"
        );

        // Out-of-range value: clamped + warning emitted.
        let mut song2 = song_with_metadata("T", None, None, None, None);
        song2
            .lines
            .push(Line::Directive(Directive::with_value("transpose", "15")));
        let result2 = convert(&song2).unwrap();
        assert_eq!(result2.output.transpose, 11);
        assert!(
            result2.warnings.iter().any(
                |w| matches!(w.kind, WarningKind::LossyDrop) && w.message.contains("transpose")
            ),
            "out-of-range transpose must warn"
        );
    }

    fn stored_transpose(values: &[Option<&str>]) -> i8 {
        let mut song = song_with_metadata("T", None, None, None, None);
        for value in values {
            song.lines.push(Line::Directive(match value {
                Some(value) => Directive::with_value("transpose", *value),
                None => Directive::name_only("transpose"),
            }));
        }
        convert(&song).unwrap().output.transpose
    }

    #[test]
    fn transpose_closed_by_a_value_less_directive_is_kept() {
        assert_eq!(stored_transpose(&[Some("2"), None]), 2);
        assert_eq!(stored_transpose(&[Some("2"), Some("")]), 2);
    }

    #[test]
    fn value_less_transpose_returns_to_the_outer_transposition() {
        assert_eq!(stored_transpose(&[Some("2"), Some("3")]), 5);
        assert_eq!(stored_transpose(&[Some("2"), Some("3"), None]), 2);
    }

    #[test]
    fn multiple_composers_emits_lossy_warning() {
        let mut song = Song::new();
        song.metadata = {
            let mut built = Metadata::new();
            built.title = Some("T".to_owned());
            built.composers = vec!["Alice".to_owned(), "Bob".to_owned()];
            built
        };
        let result = convert(&song).unwrap();
        // First composer is preserved.
        assert_eq!(result.output.composer.as_deref(), Some("Alice"));
        // Extra composer warning is emitted.
        assert!(
            result
                .warnings
                .iter()
                .any(|w| matches!(w.kind, WarningKind::LossyDrop) && w.message.contains("composer")),
            "extra composers must warn"
        );
    }

    #[test]
    fn empty_chord_name_is_not_a_chord() {
        assert!(parse_chordpro_chord("").is_none());
    }

    fn chord_only_lyrics(chord_name: &str) -> chordsketch_chordpro::ast::Line {
        use chordsketch_chordpro::ast::{Chord, Line, LyricsLine, LyricsSegment};
        Line::Lyrics({
            let mut built = LyricsLine::new();
            built.segments = vec![LyricsSegment::new(
                Some(Chord::new(chord_name)),
                String::new(),
            )];
            built
        })
    }

    /// `start_of_chorus` ChordPro directive routes to
    /// `SectionLabel::Custom("Chorus")` per #2450 (the iReal Pro
    /// app does not have a Chorus rehearsal mark, so the named
    /// `SectionLabel::Chorus` variant was removed; the convert
    /// crate uses a Custom string as the in-memory carrier).
    #[test]
    fn chordpro_chorus_directive_routes_to_custom_chorus_label() {
        use chordsketch_chordpro::ast::{Directive, Line, Song};
        let mut song = Song::new();
        song.lines
            .push(Line::Directive(Directive::name_only("start_of_chorus")));
        song.lines.push(chord_only_lyrics("C"));
        song.lines
            .push(Line::Directive(Directive::name_only("end_of_chorus")));
        let result = convert(&song).unwrap();
        let labels: Vec<_> = result
            .output
            .sections
            .iter()
            .map(|s| s.label.clone())
            .collect();
        assert!(
            labels.contains(&chordsketch_ireal::SectionLabel::Custom("Chorus".into())),
            "expected Custom(\"Chorus\") in {labels:?}"
        );
    }

    #[test]
    fn chordpro_bridge_directive_routes_to_custom_bridge_label() {
        use chordsketch_chordpro::ast::{Directive, Line, Song};
        let mut song = Song::new();
        song.lines
            .push(Line::Directive(Directive::name_only("start_of_bridge")));
        song.lines.push(chord_only_lyrics("D"));
        song.lines
            .push(Line::Directive(Directive::name_only("end_of_bridge")));
        let result = convert(&song).unwrap();
        let labels: Vec<_> = result
            .output
            .sections
            .iter()
            .map(|s| s.label.clone())
            .collect();
        assert!(
            labels.contains(&chordsketch_ireal::SectionLabel::Custom("Bridge".into())),
            "expected Custom(\"Bridge\") in {labels:?}"
        );
    }
}
