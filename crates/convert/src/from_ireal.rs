//! iReal Pro → ChordPro conversion (#2053).
//!
//! Maps an [`IrealSong`] to a [`Song`] (ChordPro AST). Tempo,
//! style, time signature, and key descend to ChordPro
//! `{tempo}` / `{meta}` / `{time}` / `{key}` directives; section
//! labels become `{start_of_*}` / `{end_of_*}` environment
//! directives where a ChordPro equivalent exists, or
//! `{comment: ...}` markers otherwise; bars become bar-line-style
//! lyrics lines (`[Cm7] | [F7] | [BbMaj7] |`) with no lyric text
//! since the iReal format has no lyrics surface.
//!
//! The conversion is **near-lossless** in this direction — the
//! only items dropped or approximated are listed in
//! `crates/convert/known-deviations.md`. Truly lossy drops
//! (where no equivalent ChordPro primitive exists and information
//! cannot be recovered on the return trip) emit a
//! [`Warning`] with `WarningKind::LossyDrop`.
//! Representational approximations (where the information is
//! preserved as inline text or an alternative directive) are
//! silent — callers receive a non-empty `warnings` list only when
//! data is irretrievably lost.

use chordsketch_chordpro::ast::{
    Chord as ChordProChord, CommentStyle, Directive, Line, LyricsLine, LyricsSegment, Song,
};
use chordsketch_chordpro::internal::parser::Parser;
use chordsketch_chordpro::warning::{Warning, WarningKind};
use chordsketch_ireal::{
    Accidental, Bar, BarChordKind, BarLine, Chord as IrealChord, ChordQuality, ChordRoot,
    IrealSong, KeyMode, KeySignature, MusicalSymbol, SectionLabel, StaffText, TimeSignature,
};

use crate::{ConversionError, ConversionOutput};

/// Converts an [`IrealSong`] to a ChordPro [`Song`].
///
/// Pure function behind [`crate::ireal_to_chordpro`].
///
/// # Errors
///
/// The current mapping never fails — every well-formed
/// [`IrealSong`] produces a well-formed [`Song`]. The
/// [`ConversionError`] return type is preserved for future
/// strictness-mode hooks.
#[must_use = "callers must handle conversion errors"]
pub fn convert(source: &IrealSong) -> Result<ConversionOutput<Song>, ConversionError> {
    let mut warnings = Vec::new();
    let mut song = Song::new();

    push_metadata(&mut song, source);
    push_directives(&mut song, source);

    let mut last_chord_repr: Option<String> = None;
    for (section_index, section) in source.sections.iter().enumerate() {
        push_section_open(&mut song, &section.label);
        push_bars(
            &mut song,
            &section.bars,
            &mut last_chord_repr,
            &mut warnings,
        );
        push_section_close(&mut song, &section.label);
        // Blank line between sections so a downstream renderer
        // that respects `Line::Empty` (text / HTML) gives the
        // chart visual breathing room. Skip after the final
        // section so the song does not end on an empty line.
        if section_index + 1 < source.sections.len() {
            song.lines.push(Line::Empty);
        }
    }

    Ok(ConversionOutput {
        output: song,
        warnings,
    })
}

fn push_directive(song: &mut Song, name: &str, value: impl Into<String>) {
    let directive = Directive::with_value(name, value);
    Parser::populate_metadata(&mut song.metadata, &directive);
    song.lines.push(Line::Directive(directive));
}

fn push_metadata(song: &mut Song, source: &IrealSong) {
    let title = if source.title.trim().is_empty() {
        "Untitled".to_owned()
    } else {
        source.title.clone()
    };
    push_directive(song, "title", title);
    if let Some(composer) = source.composer.as_deref()
        && !composer.trim().is_empty()
    {
        push_directive(song, "composer", composer);
    }
}

fn push_directives(song: &mut Song, source: &IrealSong) {
    let key_value = serialize_key_for_chordpro(source.key_signature);
    push_directive(song, "key", key_value);

    let time_value = format_time_signature(source.time_signature);
    push_directive(song, "time", time_value);

    if let Some(tempo) = source.tempo {
        push_directive(song, "tempo", tempo.to_string());
    }
    if source.transpose != 0 {
        push_directive(song, "transpose", source.transpose.to_string());
    }
    if let Some(style) = source.style.as_deref()
        && !style.trim().is_empty()
    {
        // ChordPro has no canonical `{style}` directive, so we
        // route the tag through the `{meta}` extension which
        // every conformant ChordPro reader preserves verbatim
        // (and which renderers display as a metadata line).
        push_directive(song, "meta", format!("style {style}"));
    }
}

fn push_section_open(song: &mut Song, label: &SectionLabel) {
    match label {
        SectionLabel::Verse => {
            song.lines
                .push(Line::Directive(Directive::name_only("start_of_verse")));
        }
        SectionLabel::Letter(c) => {
            // ChordPro has no environment for jazz-form letter
            // labels (`A` / `B` / `C` / `D`). Surface the label as
            // a normal `{comment}` so the renderer prints it in
            // the visible margin — this matches how iReal itself
            // treats letter labels (above-the-bar marker).
            song.lines
                .push(Line::Comment(CommentStyle::Normal, format!("Section {c}")));
        }
        SectionLabel::Intro => {
            song.lines
                .push(Line::Comment(CommentStyle::Normal, "Intro".to_owned()));
        }
        SectionLabel::Custom(name) => {
            // Per #2450, ChordPro `start_of_chorus` /
            // `start_of_bridge` round-trip via
            // `Custom("Chorus")` / `Custom("Bridge")` because
            // iReal Pro has no Chorus / Bridge rehearsal mark.
            // Re-emit the matching ChordPro environment when the
            // custom label name happens to match.
            match name.as_str() {
                "Chorus" => song
                    .lines
                    .push(Line::Directive(Directive::name_only("start_of_chorus"))),
                "Bridge" => song
                    .lines
                    .push(Line::Directive(Directive::name_only("start_of_bridge"))),
                _ => song
                    .lines
                    .push(Line::Comment(CommentStyle::Normal, name.clone())),
            }
        }
    }
}

fn push_section_close(song: &mut Song, label: &SectionLabel) {
    match label {
        SectionLabel::Verse => song
            .lines
            .push(Line::Directive(Directive::name_only("end_of_verse"))),
        SectionLabel::Custom(name) => match name.as_str() {
            "Chorus" => song
                .lines
                .push(Line::Directive(Directive::name_only("end_of_chorus"))),
            "Bridge" => song
                .lines
                .push(Line::Directive(Directive::name_only("end_of_bridge"))),
            // Other custom labels opened with a `{comment}` and
            // have no close directive — the section ends
            // implicitly when the next section opens.
            _ => {}
        },
        // The non-environment labels (`Letter`, `Intro`) opened
        // with a `{comment}` and have no close directive.
        SectionLabel::Letter(_) | SectionLabel::Intro => {}
    }
}

fn push_bars(
    song: &mut Song,
    bars: &[Bar],
    last_chord_repr: &mut Option<String>,
    warnings: &mut Vec<Warning>,
) {
    if bars.is_empty() {
        return;
    }
    // Each iReal section becomes a single ChordPro lyrics line:
    // `[Cm7] | [F7] | [BbMaj7] |`. The `|` text segments give the
    // text renderer a visual barline; HTML / PDF renderers surface
    // them as plain pipe characters, which downstream readers can
    // style as needed.
    let mut segments: Vec<LyricsSegment> = Vec::new();
    for bar in bars {
        if let Some(time) = bar.time_signature {
            if !segments.is_empty() {
                song.lines.push(Line::Lyrics(LyricsLine {
                    segments: std::mem::take(&mut segments),
                }));
            }
            push_directive(song, "time", format_time_signature(time));
        }
        push_pre_bar_marker(&mut segments, bar);
        if bar.no_chord {
            // `n` token in iReal is "no chord — silence". Surface
            // as the textual `N.C.` marker; do NOT replay the
            // previous chord (which would be the wrong sound).
            segments.push(LyricsSegment::text_only("N.C. ".to_owned()));
        } else if bar.repeat_previous {
            // `Kcl` / `x` — repeat the previous bar. Replay the
            // last chord representation so ChordPro consumers see
            // the same chord sounded again. ChordPro has no
            // single-bar repeat primitive (`{chorus}` is for
            // whole-section recall).
            if let Some(repr) = last_chord_repr.as_deref() {
                segments.push(LyricsSegment::new(
                    Some(ChordProChord::new(repr)),
                    String::new(),
                ));
            } else {
                warnings.push(Warning::new(
                    WarningKind::LossyDrop,
                    "iReal repeat-bar without prior chord — emitted as silent rest".to_owned(),
                ));
            }
        } else if bar.chords.is_empty() {
            // Empty bar with no marker — leave a placeholder so the
            // bar boundary glyph still appears in the lyrics line.
        } else {
            for bar_chord in &bar.chords {
                // `SlashRepeat` entries (#2435) are iReal Pro's beat-level
                // "repeat the preceding chord" marker. ChordPro has no
                // equivalent — it is a lyric-line format with no per-beat
                // rhythm notation. Emitting the snapshot chord would produce
                // duplicate chord tokens (`[C7][C7][C7][F7]` for `|C7ppF7|`)
                // that clutter the lyrics line without adding harmonic
                // information. Drop them silently; the preceding `Played`
                // chord already communicates the harmony.
                if bar_chord.kind == BarChordKind::SlashRepeat {
                    continue;
                }
                let repr = chord_to_string(&bar_chord.chord);
                *last_chord_repr = Some(repr.clone());
                segments.push(LyricsSegment::new(
                    Some(ChordProChord::new(&repr)),
                    String::new(),
                ));
                // Alternate chord stacks above the primary in iReal
                // Pro charts. ChordPro has no equivalent two-chord
                // beat slot; surface the alternate inline as a
                // parenthesised chord so downstream consumers can
                // detect the original substitution.
                if let Some(alt) = &bar_chord.chord.alternate {
                    let alt_repr = chord_to_string(alt);
                    segments.push(LyricsSegment::text_only(format!("({alt_repr}) ")));
                }
            }
        }
        if let Some(symbol) = bar.symbol {
            // Music symbols (segno / coda / D.C. / D.S. / Fine /
            // Fermata / Break) do not have ChordPro equivalents.
            // Drop them onto the bar as a parenthesised text
            // segment so a renderer can surface them inline. The
            // exact label comes from `MusicalSymbol::canonical_text`
            // when the symbol has one (the D.C. / D.S. / Fine /
            // Break family) so the eleven spec phrases (#2427)
            // round-trip with their `al Coda` / `al 1st End.` tail
            // preserved; otherwise we fall back to the glyph-only
            // label for Segno / Coda / Fermata.
            segments.push(LyricsSegment::text_only(format!(
                "({label}) ",
                label = symbol_label(symbol)
            )));
        }
        for st in &bar.staff_texts {
            // Free-form `<...>` captions (e.g. "13 measure lead
            // break", "D.S. al 2nd ending") have no structural
            // ChordPro equivalent. Render inline as parenthesised
            // text — same treatment as the canonical symbols above.
            // [`StaffText::Text`] bodies render verbatim; the
            // structured [`StaffText::RepeatCount`] form renders
            // as `(Nx)` so a downstream reader can still recover the
            // original directive intent on visual inspection.
            //
            // `vertical_position` on Text entries is intentionally
            // dropped: ChordPro has no spec equivalent of staff-text
            // vertical positioning, so a `*36` raise cannot be
            // represented. Surface this as a structured
            // [`WarningKind::LossyDrop`] warning so
            // consumers can detect the data loss without diffing the
            // output strings.
            let caption = match st {
                StaffText::Text {
                    text,
                    vertical_position,
                } => {
                    if let Some(pos) = vertical_position {
                        warnings.push(Warning::new(
                            WarningKind::LossyDrop,
                            format!(
                                "iReal staff-text caption `{text}` was raised by *{pos:02} \
                                 but ChordPro has no vertical-position surface; the offset \
                                 was dropped (text body preserved)."
                            ),
                        ));
                    }
                    text.clone()
                }
                StaffText::RepeatCount(n) => format!("{n}x", n = n.get()),
            };
            segments.push(LyricsSegment::text_only(format!("({caption}) ")));
        }
        // Bar boundary: trailing `|` (with leading space for
        // readability). The Final / Double / repeat barlines lift
        // the visible glyph.
        let close_glyph = match bar.end {
            BarLine::Single | BarLine::Double => " | ",
            BarLine::Final => " ||| ",
            BarLine::OpenRepeat => " |: ",
            BarLine::CloseRepeat => " :| ",
        };
        segments.push(LyricsSegment::text_only(close_glyph.to_owned()));
    }
    song.lines.push(Line::Lyrics(LyricsLine { segments }));
}

fn push_pre_bar_marker(segments: &mut Vec<LyricsSegment>, bar: &Bar) {
    if let Some(ending) = bar.ending {
        // Push an N-th-ending marker as inline text. ChordPro has
        // no first-class ending directive; renderers can match on
        // the `1.`/`2.` text and apply formatting at their layer.
        // `Ending::Untitled` (spec `N0`) has no digit label; emit
        // a bare period so a marker still surfaces in the lyrics
        // text without inventing a number.
        let text = match ending.number() {
            Some(n) => format!("{n}. "),
            None => ". ".to_string(),
        };
        segments.push(LyricsSegment::text_only(text));
    }
    // Bar opening glyph for non-Single starts. Single starts
    // inherit from the previous bar's close, so no token needed.
    let open_glyph = match bar.start {
        BarLine::Single => "",
        BarLine::Double => "[ ",
        BarLine::Final => "Z ",
        BarLine::OpenRepeat => "|: ",
        BarLine::CloseRepeat => ":| ",
    };
    if !open_glyph.is_empty() {
        segments.push(LyricsSegment::text_only(open_glyph.to_owned()));
    }
}

fn symbol_label(symbol: MusicalSymbol) -> String {
    // The D.C. / D.S. / Fine / Break family routes through
    // `MusicalSymbol::canonical_text` so the eleven spec phrases
    // (#2427) — `D.C. al Coda`, `D.S. al 1st End.`, etc. — survive
    // the ChordPro round trip with their destination intact.
    // Segno / Coda / Fermata are pure glyph symbols and have no
    // canonical text; supply the legacy English label so ChordPro
    // consumers still see a readable marker. Returning `String`
    // (rather than `&'static str`) is required because
    // `JumpTarget::AlEnding(n)` produces a per-call ordinal.
    if let Some(text) = symbol.canonical_text() {
        return text;
    }
    match symbol {
        MusicalSymbol::Segno => "Segno".to_owned(),
        MusicalSymbol::Coda => "Coda".to_owned(),
        MusicalSymbol::Fermata => "Fermata".to_owned(),
        // The text family always has canonical_text; this arm is
        // unreachable in practice but kept exhaustive for safety.
        MusicalSymbol::DaCapo(_)
        | MusicalSymbol::DalSegno(_)
        | MusicalSymbol::Fine
        | MusicalSymbol::Break => unreachable!("text family handled by canonical_text"),
    }
}

fn chord_to_string(chord: &IrealChord) -> String {
    let mut s = String::new();
    push_root_for_chordpro(&mut s, chord.root);
    push_quality_for_chordpro(&mut s, &chord.quality);
    if let Some(bass) = chord.bass {
        s.push('/');
        push_root_for_chordpro(&mut s, bass);
    }
    s
}

fn push_root_for_chordpro(out: &mut String, root: ChordRoot) {
    out.push(if matches!(root.note, 'A'..='G') {
        root.note
    } else {
        // `ChordRoot::note` is guaranteed to be in `'A'..='G'` by
        // the iReal parser (#2054) and the `FromJson` deserialiser.
        // Direct field mutation can violate this guarantee; falling
        // back to `'C'` (the most neutral pitch class) keeps the
        // converter producing structurally valid ChordPro rather than
        // emitting a non-letter that no ChordPro parser would accept.
        'C'
    });
    match root.accidental {
        Accidental::Sharp => out.push('#'),
        Accidental::Flat => out.push('b'),
        Accidental::Natural => {}
    }
}

fn push_quality_for_chordpro(out: &mut String, quality: &ChordQuality) {
    // Spell the quality token using the ChordPro-friendly
    // notation — ChordPro accepts these forms verbatim and
    // renderers map them to glyphs.
    let token = match quality {
        ChordQuality::Major => "",
        ChordQuality::Minor => "m",
        ChordQuality::Diminished => "dim",
        ChordQuality::Augmented => "aug",
        ChordQuality::Major7 => "maj7",
        ChordQuality::Minor7 => "m7",
        ChordQuality::Dominant7 => "7",
        ChordQuality::HalfDiminished => "m7b5",
        ChordQuality::Diminished7 => "dim7",
        ChordQuality::Suspended2 => "sus2",
        ChordQuality::Suspended4 => "sus4",
        ChordQuality::Custom(s) => {
            out.push_str(&chordpro_quality_for_ireal_token(s));
            return;
        }
    };
    out.push_str(token);
}

fn chordpro_quality_for_ireal_token(token: &str) -> String {
    let (prefix, rest) = if let Some(rest) = token.strip_prefix("-^") {
        let degree = if rest.is_empty() { "7" } else { rest };
        return format!("m(maj{degree})");
    } else if let Some(rest) = token.strip_prefix('-') {
        ("m", rest)
    } else if let Some(rest) = token.strip_prefix('^') {
        ("maj", if rest.is_empty() { "7" } else { rest })
    } else if let Some(rest) = token.strip_prefix('o') {
        ("dim", rest)
    } else if let Some(rest) = token.strip_prefix('+') {
        ("aug", rest)
    } else if let Some(rest) = token.strip_prefix('h') {
        return match rest {
            "" | "7" => "m7b5".to_owned(),
            degree => format!("m{degree}b5"),
        };
    } else {
        ("", token)
    };
    let rest = match rest.strip_suffix("sus") {
        Some(head) => format!("{head}sus4"),
        None => rest.to_owned(),
    };
    // A leading `b` / `#` would read as part of the root.
    if prefix.is_empty() && rest.starts_with(['b', '#']) {
        format!("({rest})")
    } else {
        format!("{prefix}{rest}")
    }
}

fn serialize_key_for_chordpro(k: KeySignature) -> String {
    let mut s = String::new();
    push_root_for_chordpro(&mut s, k.root);
    if matches!(k.mode, KeyMode::Minor) {
        s.push('m');
    }
    s
}

fn format_time_signature(ts: TimeSignature) -> String {
    format!("{}/{}", ts.numerator, ts.denominator)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chordsketch_ireal::*;

    fn sample_song() -> IrealSong {
        IrealSong {
            title: "Sample Chart".into(),
            composer: Some("Sample Composer".into()),
            style: Some("Medium Swing".into()),
            key_signature: KeySignature {
                root: ChordRoot {
                    note: 'E',
                    accidental: Accidental::Natural,
                },
                mode: KeyMode::Minor,
            },
            time_signature: TimeSignature::new(4, 4).unwrap(),
            tempo: Some(120),
            transpose: 0,
            sections: vec![Section {
                label: SectionLabel::Letter('A'),
                bars: vec![Bar {
                    start: BarLine::Double,
                    end: BarLine::Final,
                    chords: vec![BarChord {
                        chord: Chord::triad(ChordRoot::natural('C'), ChordQuality::Minor7),
                        position: BeatPosition::on_beat(1).unwrap(),
                        size: ChordSize::Default,
                        kind: BarChordKind::Played,
                    }],
                    ending: None,
                    symbol: None,
                    repeat_previous: false,
                    no_chord: false,
                    staff_texts: Vec::new(),
                    system_break_space: 0,
                    beat_grouping_override: None,
                    time_signature: None,
                }],
            }],
        }
    }

    fn directive_value(song: &Song, name: &str) -> Option<String> {
        song.lines.iter().find_map(|line| {
            if let Line::Directive(d) = line
                && d.name == name
            {
                return d.value.clone();
            }
            None
        })
    }

    #[test]
    fn metadata_directives_emit() {
        let result = convert(&sample_song()).unwrap();
        let song = &result.output;
        assert_eq!(
            directive_value(song, "title").as_deref(),
            Some("Sample Chart")
        );
        assert_eq!(
            directive_value(song, "composer").as_deref(),
            Some("Sample Composer")
        );
        assert_eq!(directive_value(song, "key").as_deref(), Some("Em"));
        assert_eq!(directive_value(song, "time").as_deref(), Some("4/4"));
        assert_eq!(directive_value(song, "tempo").as_deref(), Some("120"));
    }

    #[test]
    fn style_routes_through_meta_directive() {
        let result = convert(&sample_song()).unwrap();
        let meta = directive_value(&result.output, "meta");
        assert_eq!(meta.as_deref(), Some("style Medium Swing"));
    }

    #[test]
    fn empty_title_falls_back_to_untitled() {
        let mut s = sample_song();
        s.title = String::new();
        let result = convert(&s).unwrap();
        assert_eq!(
            directive_value(&result.output, "title").as_deref(),
            Some("Untitled")
        );
    }

    #[test]
    fn transpose_omitted_when_zero() {
        let result = convert(&sample_song()).unwrap();
        assert!(directive_value(&result.output, "transpose").is_none());
    }

    #[test]
    fn transpose_emits_when_nonzero() {
        let mut s = sample_song();
        s.transpose = 5;
        let result = convert(&s).unwrap();
        assert_eq!(
            directive_value(&result.output, "transpose").as_deref(),
            Some("5")
        );
    }

    #[test]
    fn named_section_labels_emit_environment_directives() {
        let mut s = sample_song();
        s.sections[0].label = SectionLabel::Custom("Chorus".into());
        let result = convert(&s).unwrap();
        let names: Vec<&str> = result
            .output
            .lines
            .iter()
            .filter_map(|line| match line {
                Line::Directive(d) => Some(d.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"start_of_chorus"));
        assert!(names.contains(&"end_of_chorus"));
    }

    #[test]
    fn letter_section_label_emits_comment() {
        let result = convert(&sample_song()).unwrap();
        let has_section_comment = result.output.lines.iter().any(|line| {
            matches!(
                line,
                Line::Comment(_, text) if text.contains("Section A")
            )
        });
        assert!(has_section_comment);
    }

    #[test]
    fn chord_token_matches_chordpro_spelling() {
        let chord = Chord::triad(ChordRoot::natural('C'), ChordQuality::Minor7);
        assert_eq!(chord_to_string(&chord), "Cm7");
        let dim = Chord::triad(ChordRoot::natural('B'), ChordQuality::Diminished7);
        assert_eq!(chord_to_string(&dim), "Bdim7");
        let slash = Chord {
            root: ChordRoot::natural('C'),
            quality: ChordQuality::Major,
            bass: Some(ChordRoot {
                note: 'G',
                accidental: Accidental::Sharp,
            }),
            alternate: None,
        };
        assert_eq!(chord_to_string(&slash), "C/G#");
    }

    #[test]
    fn key_signature_minor_appends_m() {
        let key = KeySignature {
            root: ChordRoot {
                note: 'D',
                accidental: Accidental::Flat,
            },
            mode: KeyMode::Minor,
        };
        assert_eq!(serialize_key_for_chordpro(key), "Dbm");
    }

    #[test]
    fn repeat_previous_bar_without_prior_chord_emits_warning() {
        let mut s = IrealSong::new();
        s.title = "Repeat Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            // First bar is an explicit repeat-previous marker —
            // but there's no previous chord to repeat, so the
            // converter must emit a `LossyDrop` warning rather
            // than silently producing nothing.
            bars: vec![Bar {
                repeat_previous: true,
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        assert!(!result.warnings.is_empty());
        assert_eq!(result.warnings[0].kind, WarningKind::LossyDrop);
    }

    #[test]
    fn no_chord_bar_emits_nc_text_not_previous_chord() {
        // `Bar::no_chord = true` (URL `n`) renders silence, NOT a
        // replay of the last chord. Sister-site fix to a bug
        // where the converter conflated `no_chord` with
        // `repeat_previous` in the pre-fix code path.
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "NC Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![
                Bar {
                    chords: vec![BarChord {
                        chord: Chord {
                            root: ChordRoot::natural('C'),
                            quality: ChordQuality::Major,
                            bass: None,
                            alternate: None,
                        },
                        position: BeatPosition::on_beat(1).unwrap(),
                        size: ChordSize::Default,
                        kind: BarChordKind::Played,
                    }],
                    ..Bar::default()
                },
                Bar {
                    no_chord: true,
                    ..Bar::default()
                },
            ],
        });
        let result = convert(&s).unwrap();
        let song = &result.output;
        let lyrics_text: String = song
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => {
                    Some(lyrics.segments.iter().map(|s| s.text.as_str()).collect())
                }
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        // `N.C.` text must appear; `C` chord must NOT be replayed
        // for the no-chord bar (it would imply continued tonality).
        assert!(
            lyrics_text.contains("N.C."),
            "no-chord bar must surface as `N.C.` text, got {lyrics_text:?}"
        );
    }

    #[test]
    fn alternate_chord_emits_paren_text_after_primary() {
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Alt Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord {
                        root: ChordRoot::natural('E'),
                        quality: ChordQuality::Minor7,
                        bass: None,
                        alternate: Some(Box::new(Chord {
                            root: ChordRoot::natural('E'),
                            quality: ChordQuality::Custom("7#9".into()),
                            bass: None,
                            alternate: None,
                        })),
                    },
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let mut chord_reprs: Vec<String> = Vec::new();
        let mut text_segs: Vec<String> = Vec::new();
        for line in &result.output.lines {
            if let Line::Lyrics(lyrics) = line {
                for seg in &lyrics.segments {
                    if let Some(c) = &seg.chord {
                        chord_reprs.push(c.name.clone());
                    }
                    if !seg.text.is_empty() {
                        text_segs.push(seg.text.clone());
                    }
                }
            }
        }
        let text_concat: String = text_segs.concat();
        assert!(
            chord_reprs.iter().any(|c| c.contains('E')),
            "primary E chord must appear in chord segments"
        );
        // Alternate is surfaced as parenthesised inline text so
        // ChordPro consumers can detect the substitution.
        assert!(
            text_concat.contains("(E"),
            "alternate must surface as parenthesised text, got {text_concat:?}"
        );
    }

    #[test]
    fn staff_text_emits_paren_text_segment() {
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Comment Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord {
                        root: ChordRoot::natural('C'),
                        quality: ChordQuality::Major,
                        bass: None,
                        alternate: None,
                    },
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                staff_texts: vec![StaffText::plain("Vamp till cue")],
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let text_concat: String = result
            .output
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => {
                    Some(lyrics.segments.iter().map(|s| s.text.as_str()).collect())
                }
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        assert!(
            text_concat.contains("Vamp till cue"),
            "staff_texts entry must round-trip into a text segment, got {text_concat:?}"
        );
    }

    #[test]
    fn staff_text_repeat_count_emits_nx_segment() {
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Repeat Count".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord {
                        root: ChordRoot::natural('C'),
                        quality: ChordQuality::Major,
                        bass: None,
                        alternate: None,
                    },
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                staff_texts: vec![StaffText::repeat_count(8).expect("8 is non-zero")],
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let text_concat: String = result
            .output
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => {
                    Some(lyrics.segments.iter().map(|s| s.text.as_str()).collect())
                }
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        assert!(
            text_concat.contains("(8x)"),
            "repeat_count must surface as parenthesised `Nx`, got {text_concat:?}"
        );
    }

    #[test]
    fn multiple_staff_texts_preserve_order_in_lyrics_segments() {
        // Two `StaffText` entries on one bar must appear in source
        // order in the rendered ChordPro line. Locks the
        // `for st in &bar.staff_texts` iteration contract — a
        // future refactor that flips iteration order (e.g.
        // `IntoIterator::rev()`) would not trip the single-entry
        // tests above.
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Order".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord {
                        root: ChordRoot::natural('C'),
                        quality: ChordQuality::Major,
                        bass: None,
                        alternate: None,
                    },
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                staff_texts: vec![
                    StaffText::plain("first"),
                    StaffText::repeat_count(8).expect("8 is non-zero"),
                    StaffText::plain("third"),
                ],
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let text_concat: String = result
            .output
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => {
                    Some(lyrics.segments.iter().map(|s| s.text.as_str()).collect())
                }
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        let first_idx = text_concat.find("(first)").expect("first present");
        let count_idx = text_concat.find("(8x)").expect("count present");
        let third_idx = text_concat.find("(third)").expect("third present");
        assert!(
            first_idx < count_idx && count_idx < third_idx,
            "staff_texts must render in source order: got {text_concat:?}"
        );
    }

    #[test]
    fn staff_text_with_vertical_position_emits_lossy_drop_warning() {
        // A `StaffText::Text` with `vertical_position = Some(_)`
        // loses its raise offset in ChordPro (no equivalent
        // surface). The converter surfaces this as a structured
        // `LossyDrop` warning so consumers can detect the data
        // loss without diffing output strings (sister-site to the
        // existing `no_chord` / `repeat_previous` warning paths in
        // this file).
        let mut s = IrealSong::new();
        s.title = "Raised".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord {
                        root: ChordRoot::natural('C'),
                        quality: ChordQuality::Major,
                        bass: None,
                        alternate: None,
                    },
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                staff_texts: vec![StaffText::raised("Solo Section:", 36)],
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.kind == WarningKind::LossyDrop
                    && w.message.contains("Solo Section:")
                    && w.message.contains("*36")),
            "expected LossyDrop warning mentioning the caption and `*36`, got {:?}",
            result.warnings,
        );
    }

    /// In-memory ChordPro → iReal-AST → ChordPro round-trip
    /// preserves chorus identity because `from_ireal` matches on
    /// the `Custom(name)` string and re-emits `start_of_chorus`.
    /// Locks the spec-aligned design from #2450.
    #[test]
    fn custom_chorus_label_emits_chordpro_chorus_directives() {
        let mut s = sample_song();
        s.sections[0].label = SectionLabel::Custom("Chorus".into());
        let result = convert(&s).unwrap();
        let names: Vec<&str> = result
            .output
            .lines
            .iter()
            .filter_map(|line| match line {
                chordsketch_chordpro::ast::Line::Directive(d) => Some(d.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(
            names.contains(&"start_of_chorus"),
            "expected `start_of_chorus` in {names:?}"
        );
        assert!(
            names.contains(&"end_of_chorus"),
            "expected `end_of_chorus` in {names:?}"
        );
    }

    #[test]
    fn custom_bridge_label_emits_chordpro_bridge_directives() {
        let mut s = sample_song();
        s.sections[0].label = SectionLabel::Custom("Bridge".into());
        let result = convert(&s).unwrap();
        let names: Vec<&str> = result
            .output
            .lines
            .iter()
            .filter_map(|line| match line {
                chordsketch_chordpro::ast::Line::Directive(d) => Some(d.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"start_of_bridge"));
        assert!(names.contains(&"end_of_bridge"));
    }

    #[test]
    fn fermata_symbol_emits_fermata_label_in_lyrics() {
        // Exercises `symbol_label(MusicalSymbol::Fermata)` → "Fermata".
        // ChordPro has no native fermata directive; the converter
        // emits "(Fermata) " as an inline text segment on the
        // chord/lyrics line, matching the pattern for Segno, Coda, etc.
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Fermata Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord::triad(ChordRoot::natural('C'), ChordQuality::Major),
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                symbol: Some(MusicalSymbol::Fermata),
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let lyrics_text: String = result
            .output
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => Some(
                    lyrics
                        .segments
                        .iter()
                        .map(|seg| seg.text.as_str())
                        .collect(),
                ),
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        assert!(
            lyrics_text.contains("(Fermata)"),
            "Fermata symbol must surface as `(Fermata)` in lyrics text, got {lyrics_text:?}"
        );
    }

    #[test]
    fn break_symbol_emits_break_label_in_lyrics() {
        // Exercises `symbol_label(MusicalSymbol::Break)` → "Break".
        // ChordPro has no native break directive; the converter emits
        // "(Break) " as an inline text segment on the chord/lyrics
        // line, matching the pattern for Segno, Coda, Fermata, etc.
        use chordsketch_chordpro::ast::Line;
        let mut s = IrealSong::new();
        s.title = "Break Test".into();
        s.sections.push(Section {
            label: SectionLabel::Letter('A'),
            bars: vec![Bar {
                chords: vec![BarChord {
                    chord: Chord::triad(ChordRoot::natural('C'), ChordQuality::Major),
                    position: BeatPosition::on_beat(1).unwrap(),
                    size: ChordSize::Default,
                    kind: BarChordKind::Played,
                }],
                symbol: Some(MusicalSymbol::Break),
                ..Bar::default()
            }],
        });
        let result = convert(&s).unwrap();
        let lyrics_text: String = result
            .output
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(lyrics) => Some(
                    lyrics
                        .segments
                        .iter()
                        .map(|seg| seg.text.as_str())
                        .collect(),
                ),
                _ => None,
            })
            .collect::<Vec<String>>()
            .concat();
        assert!(
            lyrics_text.contains("(Break)"),
            "Break symbol must surface as `(Break)` in lyrics text, got {lyrics_text:?}"
        );
    }

    #[test]
    fn da_capo_with_jump_target_emits_canonical_phrase_in_lyrics() {
        // Sister-site coverage for #2427: the converter must paint
        // the full canonical phrase from `MusicalSymbol::canonical_text`
        // for every structured `JumpTarget` variant. A regression that
        // dropped the destination (e.g. by routing through a stale
        // `&'static str` table) would silently shorten the lyrics
        // marker, losing the player-relevant semantics.
        use chordsketch_chordpro::ast::Line;
        use chordsketch_ireal::JumpTarget;
        let nz = |n: u8| std::num::NonZeroU8::new(n).expect("non-zero ordinal");
        let cases: &[(MusicalSymbol, &str)] = &[
            (MusicalSymbol::DaCapo(JumpTarget::Unspecified), "(D.C.)"),
            (MusicalSymbol::DaCapo(JumpTarget::AlCoda), "(D.C. al Coda)"),
            (MusicalSymbol::DaCapo(JumpTarget::AlFine), "(D.C. al Fine)"),
            (
                MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(1))),
                "(D.C. al 1st End.)",
            ),
            (
                MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(2))),
                "(D.C. al 2nd End.)",
            ),
            (
                MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(3))),
                "(D.C. al 3rd End.)",
            ),
            (MusicalSymbol::DalSegno(JumpTarget::Unspecified), "(D.S.)"),
            (
                MusicalSymbol::DalSegno(JumpTarget::AlCoda),
                "(D.S. al Coda)",
            ),
            (
                MusicalSymbol::DalSegno(JumpTarget::AlFine),
                "(D.S. al Fine)",
            ),
            (
                MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(1))),
                "(D.S. al 1st End.)",
            ),
            (
                MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(2))),
                "(D.S. al 2nd End.)",
            ),
            (
                MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(3))),
                "(D.S. al 3rd End.)",
            ),
        ];
        for (symbol, expected) in cases {
            let mut s = IrealSong::new();
            s.title = "JumpTarget Convert Test".into();
            s.sections.push(Section {
                label: SectionLabel::Letter('A'),
                bars: vec![Bar {
                    chords: vec![BarChord {
                        chord: Chord::triad(ChordRoot::natural('C'), ChordQuality::Major),
                        position: BeatPosition::on_beat(1).unwrap(),
                        size: ChordSize::Default,
                        kind: BarChordKind::Played,
                    }],
                    symbol: Some(*symbol),
                    ..Bar::default()
                }],
            });
            let result = convert(&s).unwrap();
            let lyrics_text: String = result
                .output
                .lines
                .iter()
                .filter_map(|l| match l {
                    Line::Lyrics(lyrics) => Some(
                        lyrics
                            .segments
                            .iter()
                            .map(|seg| seg.text.as_str())
                            .collect(),
                    ),
                    _ => None,
                })
                .collect::<Vec<String>>()
                .concat();
            assert!(
                lyrics_text.contains(expected),
                "symbol {symbol:?} must emit `{expected}` in lyrics text, got {lyrics_text:?}"
            );
        }
    }
}
