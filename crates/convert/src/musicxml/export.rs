//! ChordPro → MusicXML exporter.
//!
//! Converts a [`Song`] AST into a MusicXML 4.0 `<score-partwise>` document.
//!
//! # What is exported
//!
//! - Song metadata: title, composer, artist, lyricist, arranger, copyright,
//!   key, time signature, tempo, capo
//! - Chord symbols: emitted as `<harmony>` elements using root step/alter
//!   and the MusicXML kind that best matches the ChordPro chord
//! - Lyrics: emitted as `<note>` elements with `<lyric>` children; one note
//!   per lyric segment, with `<syllabic>` for a chord inside a word
//! - Section structure: `{start_of_verse}` / `{start_of_chorus}` /
//!   `{start_of_bridge}` are emitted as `<rehearsal>` direction elements
//!
//! # Note durations
//!
//! Since ChordPro does not carry rhythmic information, all notes are exported
//! as whole notes. Applications that require real note durations must add them
//! after import.

use chordsketch_chordpro::ast::{Directive, DirectiveKind, Line, LyricsLine, LyricsSegment, Song};
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::internal::chord::find_bass_slash;
use chordsketch_chordpro::internal::song_walk::parse_transpose_value;
use chordsketch_chordpro::selector::apply_selectors;
use chordsketch_chordpro::warning::{Warning, WarningKind};
use chordsketch_chordpro::{Accidental, Note, Position, parse_chord, parse_key};

use crate::ConversionOutput;
use crate::to_ireal::{capitalise_bass_note, directive_metadata, is_no_chord};

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Converts a [`Song`] AST into a MusicXML 4.0 string.
///
/// The output is a well-formed XML document that can be opened by any
/// MusicXML-compatible application (e.g., MuseScore, Finale, Sibelius).
/// [`ConversionOutput::warnings`] lists what the document does not carry.
///
/// Selectors are applied with the default configuration and the song's own
/// overrides. To convert for another instrument or user, filter the song with
/// [`SelectorContext::filter_song`](chordsketch_chordpro::selector::SelectorContext::filter_song)
/// first.
#[must_use]
pub fn to_musicxml(song: &Song) -> ConversionOutput<String> {
    let song = &*apply_selectors(song, &Config::defaults());
    let mut warnings = Vec::new();
    let measures = build_measures(song, &mut warnings);
    warn_metadata_without_a_place(song, &mut warnings);

    let mut out = String::new();
    out.push_str(r#"<?xml version="1.0" encoding="UTF-8"?>"#);
    out.push('\n');
    out.push_str(
        r#"<!DOCTYPE score-partwise PUBLIC "-//Recordare//DTD MusicXML 4.0 Partwise//EN"
  "http://www.musicxml.org/dtds/partwise.dtd">"#,
    );
    out.push('\n');
    out.push_str(r#"<score-partwise version="4.0">"#);
    out.push('\n');

    // Work
    if let Some(ref title) = song.metadata.title {
        out.push_str("  <work>\n");
        out.push_str("    <work-title>");
        xml_text(title, &mut out);
        out.push_str("</work-title>\n");
        out.push_str("  </work>\n");
    }

    write_identification(song, &mut out);

    // Part list
    out.push_str("  <part-list>\n");
    out.push_str(r#"    <score-part id="P1"><part-name>Voice</part-name></score-part>"#);
    out.push('\n');
    out.push_str("  </part-list>\n");

    // Part
    out.push_str(r#"  <part id="P1">"#);
    out.push('\n');
    for (i, measure) in measures.iter().enumerate() {
        write_measure(measure, i + 1, &mut out);
    }
    out.push_str("  </part>\n");
    out.push_str("</score-partwise>\n");
    ConversionOutput::with_warnings(out, warnings)
}

fn write_identification(song: &Song, out: &mut String) {
    let metadata = &song.metadata;
    let creators = [
        ("composer", &metadata.composers),
        ("artist", &metadata.artists),
        ("lyricist", &metadata.lyricists),
        ("arranger", &metadata.arrangers),
    ];
    if creators.iter().all(|(_, names)| names.is_empty()) && metadata.copyright.is_none() {
        return;
    }
    out.push_str("  <identification>\n");
    for (kind, names) in creators {
        for name in names {
            out.push_str(&format!("    <creator type=\"{kind}\">"));
            xml_text(name, out);
            out.push_str("</creator>\n");
        }
    }
    if let Some(ref copyright) = metadata.copyright {
        out.push_str("    <rights>");
        xml_text(copyright, out);
        out.push_str("</rights>\n");
    }
    out.push_str("  </identification>\n");
}

fn warn_metadata_without_a_place(song: &Song, warnings: &mut Vec<Warning>) {
    let metadata = &song.metadata;
    for (present, field) in [
        (!metadata.subtitles.is_empty(), "subtitle"),
        (metadata.album.is_some(), "album"),
        (metadata.year.is_some(), "year"),
        (metadata.duration.is_some(), "duration"),
        (!metadata.tags.is_empty(), "tag"),
        (!metadata.custom.is_empty(), "custom metadata"),
    ] {
        if present {
            warnings.push(Warning::new(
                WarningKind::LossyDrop,
                format!("{field} is not written to MusicXML"),
            ));
        }
    }
}

// ---------------------------------------------------------------------------
// Measure building
// ---------------------------------------------------------------------------

#[derive(Default)]
struct Attributes {
    /// Key signature as (fifths, mode).
    key: Option<(i32, &'static str)>,
    time: Option<(u8, u8)>,
    capo: Option<u8>,
    tempo: Option<String>,
}

/// A simplified measure for export purposes.
#[derive(Default)]
struct Measure {
    attributes: Attributes,
    /// Section label (becomes a rehearsal mark).
    section_label: Option<String>,
    ends_section: bool,
    notes: Vec<ExportNote>,
}

struct ExportNote {
    harmony: Option<ChordXml>,
    text: String,
    syllabic: &'static str,
}

/// Which directives the song has, so that the song-level metadata is used
/// only for a value no directive sets.
#[derive(Default)]
struct Declared {
    key: bool,
    time: bool,
    tempo: bool,
    capo: bool,
}

fn build_measures(song: &Song, warnings: &mut Vec<Warning>) -> Vec<Measure> {
    let mut measures: Vec<Measure> = Vec::new();
    let mut pending = Attributes::default();
    let mut declared = Declared::default();
    let mut section_name: Option<String> = None;
    let mut section_has_measure = false;
    let mut verbatim = false;
    let mut had_comment = false;
    let mut had_verbatim = false;

    for line in &song.lines {
        match line {
            Line::Lyrics(_) if verbatim => had_verbatim = true,
            Line::Lyrics(lyrics) => {
                let mut measure = Measure {
                    attributes: std::mem::take(&mut pending),
                    section_label: section_name.take(),
                    ..Measure::default()
                };
                measure.notes = build_notes(lyrics, warnings);
                measures.push(measure);
                section_has_measure = true;
            }
            Line::Directive(directive) => match directive.kind {
                DirectiveKind::StartOfChorus
                | DirectiveKind::StartOfVerse
                | DirectiveKind::StartOfBridge => {
                    let fallback = match directive.kind {
                        DirectiveKind::StartOfChorus => "Chorus",
                        DirectiveKind::StartOfBridge => "Bridge",
                        _ => "Verse",
                    };
                    section_name = Some(
                        directive
                            .label_value()
                            .unwrap_or_else(|| fallback.to_string()),
                    );
                    section_has_measure = false;
                }
                DirectiveKind::EndOfChorus
                | DirectiveKind::EndOfVerse
                | DirectiveKind::EndOfBridge => {
                    if section_has_measure && let Some(last) = measures.last_mut() {
                        last.ends_section = true;
                    }
                    section_has_measure = false;
                }
                DirectiveKind::StartOfTab
                | DirectiveKind::StartOfGrid
                | DirectiveKind::StartOfAbc
                | DirectiveKind::StartOfLy
                | DirectiveKind::StartOfSvg
                | DirectiveKind::StartOfTextblock => verbatim = true,
                DirectiveKind::EndOfTab
                | DirectiveKind::EndOfGrid
                | DirectiveKind::EndOfAbc
                | DirectiveKind::EndOfLy
                | DirectiveKind::EndOfSvg
                | DirectiveKind::EndOfTextblock => verbatim = false,
                DirectiveKind::Comment
                | DirectiveKind::CommentItalic
                | DirectiveKind::CommentBox => had_comment = true,
                DirectiveKind::Chorus => warn_dropped(warnings, directive, "chorus recall"),
                DirectiveKind::Define | DirectiveKind::ChordDirective => {
                    warn_dropped(warnings, directive, "chord definition");
                }
                DirectiveKind::Image(_) => warn_dropped(warnings, directive, "image"),
                DirectiveKind::NewSong => warnings.push(
                    Warning::new(
                        WarningKind::LossyDrop,
                        "MusicXML holds one song; the songs after `{new_song}` were appended to \
                         the first and their titles and other details dropped",
                    )
                    .at(directive.position),
                ),
                DirectiveKind::Transpose => {
                    let shifts = directive
                        .value
                        .as_deref()
                        .and_then(parse_transpose_value)
                        .is_some_and(|t| t.semitones != 0);
                    if shifts {
                        warnings.push(
                            Warning::new(
                                WarningKind::LossyDrop,
                                "`{transpose}` is not applied to the exported chords",
                            )
                            .at(directive.position),
                        );
                    }
                }
                _ if directive.selector.is_none() => {
                    read_attributes(directive, &mut pending, &mut declared, warnings);
                }
                _ => {}
            },
            Line::Comment(_, _) => had_comment = true,
            Line::Empty | Line::SourceComment(_) => {}
            _ => {}
        }
    }

    if had_comment {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "comments are not written to MusicXML",
        ));
    }
    if had_verbatim {
        warnings.push(Warning::new(
            WarningKind::LossyDrop,
            "tab, grid and other verbatim sections are not written to MusicXML",
        ));
    }

    if measures.is_empty() {
        measures.push(Measure {
            attributes: std::mem::take(&mut pending),
            section_label: section_name,
            ..Measure::default()
        });
    }

    let first = &mut measures[0].attributes;
    let metadata = &song.metadata;
    if !declared.key
        && let Some(ref key) = metadata.key
    {
        first.key = read_key(key, None, warnings);
    }
    if !declared.time
        && let Some(ref time) = metadata.time
    {
        first.time = read_time(time, None, warnings);
    }
    if !declared.tempo
        && let Some(ref tempo) = metadata.tempo
    {
        first.tempo = read_tempo(tempo, None, warnings);
    }
    if !declared.capo
        && let Some(ref capo) = metadata.capo
    {
        first.capo = read_capo(capo, None, warnings);
    }

    measures
}

fn warn_dropped(warnings: &mut Vec<Warning>, directive: &Directive, what: &str) {
    warnings.push(
        Warning::new(
            WarningKind::LossyDrop,
            format!("{what} is not written to MusicXML"),
        )
        .at(directive.position),
    );
}

fn read_attributes(
    directive: &Directive,
    pending: &mut Attributes,
    declared: &mut Declared,
    warnings: &mut Vec<Warning>,
) {
    let metadata = directive_metadata(directive);
    let position = directive.position;
    if let Some(ref key) = metadata.key {
        declared.key = true;
        pending.key = read_key(key, position, warnings).or(pending.key);
    }
    if let Some(ref time) = metadata.time {
        declared.time = true;
        pending.time = read_time(time, position, warnings).or(pending.time);
    }
    if let Some(ref tempo) = metadata.tempo {
        declared.tempo = true;
        pending.tempo = read_tempo(tempo, position, warnings).or(pending.tempo.take());
    }
    if let Some(ref capo) = metadata.capo {
        declared.capo = true;
        pending.capo = read_capo(capo, position, warnings).or(pending.capo);
    }
}

fn read_key(
    written: &str,
    position: Option<Position>,
    warnings: &mut Vec<Warning>,
) -> Option<(i32, &'static str)> {
    let signature = key_to_fifths(written);
    let representable = parse_key(written).is_some_and(|key| {
        signature.0 != 0
            || (key.accidental.is_none()
                && key.root == if key.is_minor() { Note::A } else { Note::C })
    });
    if representable {
        return Some(signature);
    }
    warnings.push(
        Warning::new(
            WarningKind::LossyDrop,
            format!("key `{written}` has no MusicXML key signature and was dropped"),
        )
        .at(position),
    );
    None
}

fn read_time(
    written: &str,
    position: Option<Position>,
    warnings: &mut Vec<Warning>,
) -> Option<(u8, u8)> {
    let time = written.split_once('/').and_then(|(beats, unit)| {
        let beats: u8 = beats.trim().parse().ok()?;
        let unit: u8 = unit.trim().parse().ok()?;
        (beats > 0 && unit.is_power_of_two()).then_some((beats, unit))
    });
    if time.is_none() {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                format!("time signature `{written}` cannot be read and was dropped"),
            )
            .at(position),
        );
    }
    time
}

fn read_tempo(
    written: &str,
    position: Option<Position>,
    warnings: &mut Vec<Warning>,
) -> Option<String> {
    let tempo = written.trim();
    if tempo
        .parse::<f64>()
        .is_ok_and(|bpm| bpm > 0.0 && bpm.is_finite())
    {
        return Some(tempo.to_string());
    }
    warnings.push(
        Warning::new(
            WarningKind::LossyDrop,
            format!("tempo `{written}` is not a number of beats per minute and was dropped"),
        )
        .at(position),
    );
    None
}

fn read_capo(written: &str, position: Option<Position>, warnings: &mut Vec<Warning>) -> Option<u8> {
    match written.trim().parse::<u8>() {
        Ok(0) => None,
        Ok(fret @ 1..=24) => Some(fret),
        _ => {
            warnings.push(
                Warning::new(
                    WarningKind::LossyDrop,
                    format!("capo `{written}` is not a fret from 1 to 24 and was dropped"),
                )
                .at(position),
            );
            None
        }
    }
}

fn build_notes(lyrics: &LyricsLine, warnings: &mut Vec<Warning>) -> Vec<ExportNote> {
    let segments = &lyrics.segments;
    let mut notes = Vec::with_capacity(segments.len());
    let mut continues_word = false;
    for (i, segment) in segments.iter().enumerate() {
        let harmony = segment.chord.as_ref().and_then(|chord| {
            if chord.is_annotation() {
                warnings.push(
                    Warning::new(
                        WarningKind::LossyDrop,
                        format!("annotation `{}` dropped", chord.display_name()),
                    )
                    .at(segment.position),
                );
                return None;
            }
            chord_to_musicxml(chord.display_name(), segment.position, warnings)
        });

        let mut text = segment.text().trim().to_string();
        let mut syllabic = "single";
        if !text.is_empty() {
            let next = segments[i + 1..]
                .iter()
                .map(LyricsSegment::text)
                .find(|t| !t.is_empty());
            let mut joins_next = !segment.text().ends_with(char::is_whitespace)
                && next.is_some_and(|t| !t.starts_with(char::is_whitespace));
            if next.is_none()
                && let Some(stem) = text.strip_suffix('-')
                && !stem.is_empty()
            {
                text = stem.to_string();
                joins_next = true;
            }
            syllabic = match (continues_word, joins_next) {
                (false, false) => "single",
                (false, true) => "begin",
                (true, true) => "middle",
                (true, false) => "end",
            };
            continues_word = joins_next;
        }
        notes.push(ExportNote {
            harmony,
            text,
            syllabic,
        });
    }
    notes
}

/// Write a single measure to the output string.
fn write_measure(measure: &Measure, number: usize, out: &mut String) {
    out.push_str(&format!("    <measure number=\"{number}\">\n"));
    write_attributes(&measure.attributes, number == 1, out);

    // Tempo direction
    if let Some(ref tempo) = measure.attributes.tempo {
        out.push_str("      <direction placement=\"above\">\n");
        out.push_str("        <direction-type>\n");
        out.push_str(&format!(
            "          <metronome><beat-unit>quarter</beat-unit><per-minute>{}</per-minute></metronome>\n",
            xml_escape(tempo)
        ));
        out.push_str("        </direction-type>\n");
        out.push_str(&format!(
            "        <sound tempo=\"{}\"/>\n",
            xml_escape(tempo)
        ));
        out.push_str("      </direction>\n");
    }

    // Rehearsal mark (section label)
    if let Some(ref label) = measure.section_label {
        out.push_str("      <direction placement=\"above\">\n");
        out.push_str("        <direction-type>\n");
        out.push_str("          <rehearsal>");
        xml_text(label, out);
        out.push_str("</rehearsal>\n");
        out.push_str("        </direction-type>\n");
        out.push_str("      </direction>\n");
    }

    // Notes
    for note in &measure.notes {
        if let Some(ref harmony) = note.harmony {
            write_harmony(harmony, out);
        }

        // Note element (whole note)
        out.push_str("      <note>\n");
        out.push_str("        <pitch><step>C</step><octave>4</octave></pitch>\n");
        out.push_str("        <duration>4</duration>\n");
        out.push_str("        <type>whole</type>\n");
        if !note.text.is_empty() {
            out.push_str("        <lyric number=\"1\">\n");
            out.push_str(&format!(
                "          <syllabic>{}</syllabic>\n",
                note.syllabic
            ));
            out.push_str("          <text>");
            xml_text(&note.text, out);
            out.push_str("</text>\n");
            out.push_str("        </lyric>\n");
        }
        out.push_str("      </note>\n");
    }

    if measure.ends_section {
        out.push_str(
            "      <barline location=\"right\"><bar-style>light-light</bar-style></barline>\n",
        );
    }
    out.push_str("    </measure>\n");
}

fn write_attributes(attributes: &Attributes, first: bool, out: &mut String) {
    if !first && attributes.key.is_none() && attributes.time.is_none() && attributes.capo.is_none()
    {
        return;
    }
    out.push_str("      <attributes>\n");
    if first {
        out.push_str("        <divisions>1</divisions>\n");
    }
    if let Some((fifths, mode)) = attributes.key {
        out.push_str("        <key>\n");
        out.push_str(&format!("          <fifths>{fifths}</fifths>\n"));
        out.push_str(&format!("          <mode>{mode}</mode>\n"));
        out.push_str("        </key>\n");
    }
    if let Some((beats, unit)) = attributes.time.or(first.then_some((4, 4))) {
        out.push_str(&format!(
            "        <time><beats>{beats}</beats><beat-type>{unit}</beat-type></time>\n"
        ));
    }
    if first {
        out.push_str("        <clef><sign>G</sign><line>2</line></clef>\n");
    }
    if let Some(capo) = attributes.capo {
        out.push_str(&format!(
            "        <staff-details><capo>{capo}</capo></staff-details>\n"
        ));
    }
    out.push_str("      </attributes>\n");
}

fn write_harmony(chord: &ChordXml, out: &mut String) {
    out.push_str("      <harmony>\n");
    out.push_str("        <root>\n");
    out.push_str(&format!(
        "          <root-step>{}</root-step>\n",
        chord.root_step
    ));
    if chord.root_alter != 0 {
        out.push_str(&format!(
            "          <root-alter>{}</root-alter>\n",
            chord.root_alter
        ));
    }
    out.push_str("        </root>\n");
    out.push_str(&format!(
        "        <kind text=\"{}\">{}</kind>\n",
        xml_escape(&chord.kind_text),
        chord.kind_content
    ));
    if let Some((bass_step, bass_alter)) = chord.bass {
        out.push_str("        <bass>\n");
        out.push_str(&format!("          <bass-step>{bass_step}</bass-step>\n"));
        if bass_alter != 0 {
            out.push_str(&format!(
                "          <bass-alter>{bass_alter}</bass-alter>\n"
            ));
        }
        out.push_str("        </bass>\n");
    }
    for degree in &chord.degrees {
        out.push_str(&format!(
            "        <degree><degree-value>{}</degree-value><degree-alter>{}</degree-alter><degree-type>{}</degree-type></degree>\n",
            degree.value, degree.alter, degree.kind
        ));
    }
    out.push_str("      </harmony>\n");
}

// ---------------------------------------------------------------------------
// Chord encoding
// ---------------------------------------------------------------------------

/// Parsed components of a chord for MusicXML output.
struct ChordXml {
    root_step: &'static str,
    root_alter: i32,
    kind_content: &'static str,
    /// The `text` attribute for `<kind>` — the chord suffix as written.
    kind_text: String,
    bass: Option<(&'static str, i32)>,
    degrees: Vec<Degree>,
}

struct Degree {
    value: u8,
    alter: i32,
    kind: &'static str,
}

/// Chord suffixes that have a MusicXML kind, longest match first where one
/// is a prefix of another. The third field is a degree the kind lacks.
const KINDS: &[(&str, &str, Option<u8>)] = &[
    ("mmaj9", "major-minor", Some(9)),
    ("mmaj7", "major-minor", None),
    ("augmaj7", "augmented-major-seventh", None),
    ("maj13", "major-13th", None),
    ("maj11", "major-11th", None),
    ("maj9", "major-ninth", None),
    ("maj7", "major-seventh", None),
    ("maj", "major", None),
    ("aug7", "augmented-seventh", None),
    ("aug", "augmented", None),
    ("dim7", "diminished-seventh", None),
    ("dim", "diminished", None),
    ("m7b5", "half-diminished", None),
    ("m13", "minor-13th", None),
    ("m11", "minor-11th", None),
    ("m9", "minor-ninth", None),
    ("m7", "minor-seventh", None),
    ("m69", "minor-sixth", Some(9)),
    ("m6", "minor-sixth", None),
    ("m", "minor", None),
    ("sus2", "suspended-second", None),
    ("sus4", "suspended-fourth", None),
    ("sus", "suspended-fourth", None),
    ("7sus4", "suspended-fourth", Some(7)),
    ("7sus", "suspended-fourth", Some(7)),
    ("13", "dominant-13th", None),
    ("11", "dominant-11th", None),
    ("9", "dominant-ninth", None),
    ("7", "dominant", None),
    ("69", "major-sixth", Some(9)),
    ("6", "major-sixth", None),
    ("5", "power", None),
    ("", "major", None),
];

/// Convert a ChordPro chord name into [`ChordXml`] components.
///
/// A name that is not a chord is dropped with a warning.
fn chord_to_musicxml(
    chord_name: &str,
    position: Option<Position>,
    warnings: &mut Vec<Warning>,
) -> Option<ChordXml> {
    if is_no_chord(chord_name) {
        return Some(ChordXml {
            root_step: "C",
            root_alter: 0,
            kind_content: "none",
            kind_text: "N.C.".to_string(),
            bass: None,
            degrees: Vec::new(),
        });
    }
    let name = capitalise_bass_note(chord_name.trim().to_string());
    let Some(detail) = parse_chord(&name) else {
        warnings.push(
            Warning::new(
                WarningKind::LossyDrop,
                format!("chord `{chord_name}` cannot be read and was dropped"),
            )
            .at(position),
        );
        return None;
    };

    let mut suffix = &name[1..];
    let mut root_alter = accidental_to_alter(detail.root_accidental);
    if root_alter != 0 {
        suffix = strip_accidental(suffix);
        let second = strip_accidental(suffix);
        let doubles = second.len() < suffix.len()
            && suffix.chars().next() == name[1..].chars().next()
            && !second.starts_with(|c: char| c.is_ascii_digit());
        if doubles {
            root_alter *= 2;
            suffix = second;
        }
    }
    let mut bass = detail
        .bass_note
        .map(|(note, accidental)| (note_to_step(note), accidental_to_alter(accidental)));
    if let Some(slash) = find_bass_slash(suffix) {
        let written = &suffix[slash + 1..];
        if let Some((_, alter)) = bass.as_mut()
            && (written.ends_with("bb") || written.ends_with("##"))
        {
            *alter *= 2;
        }
        suffix = &suffix[..slash];
    }

    let (kind_content, degrees, complete) = suffix_to_kind(suffix);
    if !complete {
        warnings.push(
            Warning::new(
                WarningKind::Approximated,
                format!(
                    "chord `{chord_name}` has no full MusicXML equivalent; the whole name is \
                     kept only as display text"
                ),
            )
            .at(position),
        );
    }

    Some(ChordXml {
        root_step: note_to_step(detail.root),
        root_alter,
        kind_content,
        kind_text: suffix.to_string(),
        bass,
        degrees,
    })
}

fn strip_accidental(s: &str) -> &str {
    s.strip_prefix(['#', 'b', '\u{266F}', '\u{266D}'])
        .unwrap_or(s)
}

/// Rewrites the many spellings of a chord suffix into the one [`KINDS`] uses.
fn normalise_suffix(suffix: &str) -> String {
    if matches!(suffix, "\u{394}" | "\u{25B3}" | "^") {
        return "maj7".to_string();
    }
    let mut s = suffix
        .replace(['(', ')', ' ', ','], "")
        .replace('\u{266F}', "#")
        .replace('\u{266D}', "b")
        .replace("Maj", "maj")
        .replace('M', "maj")
        .replace(['\u{394}', '\u{25B3}', '^'], "maj")
        .replace("6/9", "69")
        .replace('\u{B0}', "dim")
        .replace("\u{F8}7", "m7b5")
        .replace('\u{F8}', "m7b5")
        .replace("min", "m");
    if let Some(rest) = s.strip_prefix("mi") {
        s = format!("m{rest}");
    } else if let Some(rest) = s.strip_prefix('-') {
        s = format!("m{rest}");
    } else if let Some(rest) = s.strip_prefix('+') {
        s = format!("aug{rest}");
    }
    s
}

/// Returns the kind, the degrees added to it, and whether they describe the
/// whole suffix.
fn suffix_to_kind(suffix: &str) -> (&'static str, Vec<Degree>, bool) {
    let normalised = normalise_suffix(suffix);
    let (prefix, mut kind, added) = KINDS
        .iter()
        .find(|(prefix, ..)| normalised.starts_with(prefix))
        .copied()
        .unwrap_or(("", "major", None));
    let mut degrees: Vec<Degree> = added
        .map(|value| Degree {
            value,
            alter: 0,
            kind: "add",
        })
        .into_iter()
        .collect();
    let mut rest = &normalised[prefix.len()..];
    while !rest.is_empty() {
        let Some((degree, tail)) = next_degree(rest) else {
            if kind == "major" {
                kind = "other";
            }
            return (kind, degrees, false);
        };
        degrees.push(degree);
        rest = tail;
    }
    (kind, degrees, true)
}

fn next_degree(s: &str) -> Option<(Degree, &str)> {
    let (marker, rest) = ["add", "omit", "no", "b", "#"]
        .iter()
        .find_map(|marker| Some((*marker, s.strip_prefix(marker)?)))?;
    let (value, rest) = [13u8, 11, 9, 6, 5, 4, 3, 2]
        .iter()
        .find_map(|value| Some((*value, rest.strip_prefix(value.to_string().as_str())?)))?;
    let alter = match marker {
        "b" => -1,
        "#" => 1,
        _ => 0,
    };
    let kind = match marker {
        "omit" | "no" => "subtract",
        "b" | "#" if value == 5 => "alter",
        _ => "add",
    };
    Some((Degree { value, alter, kind }, rest))
}

fn note_to_step(note: Note) -> &'static str {
    match note {
        Note::C => "C",
        Note::D => "D",
        Note::E => "E",
        Note::F => "F",
        Note::G => "G",
        Note::A => "A",
        Note::B => "B",
    }
}

fn accidental_to_alter(acc: Option<Accidental>) -> i32 {
    match acc {
        Some(Accidental::Sharp) => 1,
        Some(Accidental::Flat) => -1,
        _ => 0,
    }
}

// ---------------------------------------------------------------------------
// Key encoding
// ---------------------------------------------------------------------------

/// Convert a ChordPro key string to a (fifths, mode) pair.
///
/// Routes through [`chordsketch_chordpro::parse_key`] — the single key parser
/// — so every spelling the editor accepts maps
/// to the same `(fifths, mode)`: compact `Gm`, spelled-out `G minor` / `G major`
/// (the canonical rendered form), the lenient aliases (`Gmin` / `G-` / `CM`),
/// Unicode accidentals, and the church modes (classified by their parent
/// major / minor colour). A value `parse_key` rejects (a non-key like `G7`, or
/// `H`) falls back to C major, matching the historical `_ => 0` behaviour.
///
/// `fifths` is the MusicXML key-signature count ("the number of flats or
/// sharps in a traditional key signature"), so a minor key uses its relative
/// major's count: A minor is 0 and C minor is -3. It round-trips with
/// [`fifths_to_key`].
fn key_to_fifths(key: &str) -> (i32, &'static str) {
    let Some(parsed) = parse_key(key) else {
        return (0, "major");
    };

    let minor = parsed.is_minor();
    let fifths = if minor {
        match (parsed.root, parsed.accidental) {
            (Note::A, Some(Accidental::Flat)) => -7,
            (Note::E, Some(Accidental::Flat)) => -6,
            (Note::B, Some(Accidental::Flat)) => -5,
            (Note::F, None) => -4,
            (Note::C, None) => -3,
            (Note::G, None) => -2,
            (Note::D, None) => -1,
            (Note::A, None) => 0,
            (Note::E, None) => 1,
            (Note::B, None) => 2,
            (Note::F, Some(Accidental::Sharp)) => 3,
            (Note::C, Some(Accidental::Sharp)) => 4,
            (Note::G, Some(Accidental::Sharp)) => 5,
            (Note::D, Some(Accidental::Sharp)) => 6,
            (Note::A, Some(Accidental::Sharp)) => 7,
            _ => 0,
        }
    } else {
        match (parsed.root, parsed.accidental) {
            (Note::C, Some(Accidental::Flat)) => -7,
            (Note::G, Some(Accidental::Flat)) => -6,
            (Note::D, Some(Accidental::Flat)) => -5,
            (Note::A, Some(Accidental::Flat)) => -4,
            (Note::E, Some(Accidental::Flat)) => -3,
            (Note::B, Some(Accidental::Flat)) => -2,
            (Note::F, None) => -1,
            (Note::C, None) => 0,
            (Note::G, None) => 1,
            (Note::D, None) => 2,
            (Note::A, None) => 3,
            (Note::E, None) => 4,
            (Note::B, None) => 5,
            (Note::F, Some(Accidental::Sharp)) => 6,
            (Note::C, Some(Accidental::Sharp)) => 7,
            _ => 0,
        }
    };

    (fifths, if minor { "minor" } else { "major" })
}

// ---------------------------------------------------------------------------
// XML escaping
// ---------------------------------------------------------------------------

/// Return `true` if `c` is forbidden by the XML 1.0 Char production and
/// therefore must be stripped before emission.
///
/// The XML 1.0 Char production (https://www.w3.org/TR/xml/#charsets) permits
/// `U+0009` (tab), `U+000A` (LF), and `U+000D` (CR), plus every character
/// in `U+0020..=U+D7FF`, `U+E000..=U+FFFD`, `U+10000..=U+10FFFF`. Every
/// other code point must be stripped before emission, otherwise a
/// conformant parser — including this crate's own importer — will reject
/// the document and the ChordPro → MusicXML → ChordPro round-trip breaks
/// on input that `chordsketch-chordpro` accepted.
///
/// Covers:
/// - **C0 controls** except tab/LF/CR (issue #1830).
/// - **U+FFFE** and **U+FFFF** — permanently-assigned noncharacters
///   excluded from the Char production (issue #1868).
///
/// Surrogates (`U+D800..=U+DFFF`) cannot occur in a Rust `char` so no
/// explicit guard is needed; the remaining noncharacter blocks
/// (`U+FDD0..=U+FDEF`, plane-end pairs) are valid XML 1.1 noncharacters
/// but permitted by the XML 1.0 Char production used by MusicXML, so
/// they pass through.
#[inline]
fn is_xml_forbidden_control(c: char) -> bool {
    matches!(
        c,
        '\u{0000}'..='\u{0008}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000E}'..='\u{001F}'
            | '\u{FFFE}'
            | '\u{FFFF}'
    )
}

/// Escape a string for use as XML text content, appending to `out`.
///
/// Strips characters forbidden by the XML 1.0 Char production (C0 controls
/// and BMP noncharacters U+FFFE/U+FFFF) per [`is_xml_forbidden_control`].
/// Tab / LF / CR are preserved.
fn xml_text(s: &str, out: &mut String) {
    for c in s.chars() {
        if is_xml_forbidden_control(c) {
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
}

/// Escape a string for use in an XML attribute value (double-quoted).
///
/// Strips characters forbidden by the XML 1.0 Char production (C0 controls
/// and BMP noncharacters U+FFFE/U+FFFF) per [`is_xml_forbidden_control`].
/// Tab / LF / CR are preserved.
fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_xml_forbidden_control(c) {
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            other => out.push(other),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use chordsketch_chordpro::ast::{Chord, LyricsLine};

    fn simple_song() -> Song {
        let mut song = Song::new();
        song.metadata.title = Some("Test Song".to_string());
        song.metadata.artists = vec!["Test Artist".to_string()];
        song.metadata.key = Some("C".to_string());
        song.metadata.tempo = Some("120".to_string());
        // One lyrics line: [C]Hello [G]world
        let mut ll = LyricsLine::new();
        ll.segments = vec![
            LyricsSegment::new(Some(Chord::new("C")), "Hello "),
            LyricsSegment::new(Some(Chord::new("G")), "world "),
        ];
        song.lines.push(chordsketch_chordpro::ast::Line::Lyrics(ll));
        song
    }

    #[test]
    fn export_contains_title() {
        let xml = to_musicxml(&simple_song()).output;
        assert!(xml.contains("<work-title>Test Song</work-title>"));
    }

    #[test]
    fn export_contains_creator() {
        let xml = to_musicxml(&simple_song()).output;
        assert!(xml.contains(r#"type="artist""#));
        assert!(xml.contains("Test Artist"));
    }

    #[test]
    fn export_contains_key_and_tempo() {
        let xml = to_musicxml(&simple_song()).output;
        assert!(xml.contains("<fifths>0</fifths>"));
        assert!(xml.contains(r#"tempo="120""#));
    }

    #[test]
    fn export_contains_harmonies() {
        let xml = to_musicxml(&simple_song()).output;
        assert!(xml.contains("<root-step>C</root-step>"));
        assert!(xml.contains("<root-step>G</root-step>"));
    }

    #[test]
    fn export_writes_no_harmony_for_an_annotation() {
        let song = chordsketch_chordpro::parse("[C]one [*Coda]two").unwrap();
        let xml = to_musicxml(&song).output;
        assert_eq!(xml.matches("<harmony").count(), 1);
    }

    #[test]
    fn export_names_a_section_after_its_label_attribute() {
        let song =
            chordsketch_chordpro::parse("{start_of_verse: label=\"V 1\"}\none\n{end_of_verse}")
                .unwrap();
        let xml = to_musicxml(&song).output;
        assert!(!xml.contains("label="), "{xml}");
    }

    #[test]
    fn export_contains_lyrics() {
        let xml = to_musicxml(&simple_song()).output;
        assert!(xml.contains("<text>Hello</text>"));
        assert!(xml.contains("<text>world</text>"));
    }

    #[test]
    fn export_escapes_special_chars() {
        let mut song = Song::new();
        song.metadata.title = Some("Song & <Things>".to_string());
        let xml = to_musicxml(&song).output;
        assert!(xml.contains("Song &amp; &lt;Things&gt;"));
    }

    #[test]
    fn xml_text_strips_xml_forbidden_controls() {
        // #1830: XML 1.0 forbids C0 controls except tab/LF/CR.
        let mut out = String::new();
        xml_text("a\u{0000}b\u{0007}c\u{000B}d\u{001F}e", &mut out);
        assert_eq!(out, "abcde");
    }

    #[test]
    fn xml_text_preserves_tab_lf_cr() {
        let mut out = String::new();
        xml_text("a\tb\nc\rd", &mut out);
        assert_eq!(out, "a\tb\nc\rd");
    }

    #[test]
    fn xml_escape_strips_xml_forbidden_controls() {
        let escaped = xml_escape("A\u{0001}B\u{001F}C");
        assert_eq!(escaped, "ABC");
    }

    #[test]
    fn xml_text_strips_ffe_and_fff_noncharacters() {
        // #1868: U+FFFE and U+FFFF are excluded from the XML 1.0 Char
        // production, so they must be stripped for the same reason C0
        // controls are.
        let mut out = String::new();
        xml_text("a\u{FFFE}b\u{FFFF}c", &mut out);
        assert_eq!(out, "abc");
    }

    #[test]
    fn xml_escape_strips_ffe_and_fff_noncharacters() {
        let escaped = xml_escape("A\u{FFFE}B\u{FFFF}C");
        assert_eq!(escaped, "ABC");
    }

    #[test]
    fn xml_text_preserves_fffd_replacement_character() {
        // U+FFFD is a valid XML 1.0 character — the Unicode replacement
        // marker. It lives at the top of the `E000..=FFFD` permitted
        // range and must NOT be stripped by the `FFFE/FFFF` guard.
        let mut out = String::new();
        xml_text("a\u{FFFD}b", &mut out);
        assert_eq!(out, "a\u{FFFD}b");
    }

    #[test]
    fn export_survives_ffe_in_title() {
        let mut song = Song::new();
        song.metadata.title = Some("Hello\u{FFFE}World".to_string());
        let xml = to_musicxml(&song).output;
        assert!(
            !xml.contains('\u{FFFE}'),
            "U+FFFE must be stripped from XML output"
        );
        assert!(
            xml.contains("HelloWorld"),
            "surrounding title text must be preserved"
        );
    }

    #[test]
    fn export_survives_ffff_in_title() {
        // Sibling of `export_survives_ffe_in_title` for U+FFFF.  Both
        // noncharacters were added together in PR #1902 and carry the same
        // risk; an explicit end-to-end test closes the coverage asymmetry.
        let mut song = Song::new();
        song.metadata.title = Some("Hello\u{FFFF}World".to_string());
        let xml = to_musicxml(&song).output;
        assert!(
            !xml.contains('\u{FFFF}'),
            "U+FFFF must be stripped from XML output"
        );
        assert!(
            xml.contains("HelloWorld"),
            "surrounding title text must be preserved"
        );
    }

    #[test]
    fn export_survives_control_char_in_title() {
        // Round-trip guard: a title containing U+0007 must produce XML
        // that does not carry the forbidden byte through. Any conformant
        // XML parser (including our importer) would otherwise reject the
        // document on reimport. We only assert the *export* here; the
        // round-trip through `xml::parse` is exercised indirectly by the
        // fact that such parsers require the XML 1.0 Char production.
        let mut song = Song::new();
        song.metadata.title = Some("Hello\u{0007}World".to_string());
        let xml = to_musicxml(&song).output;
        assert!(
            !xml.contains('\u{0007}'),
            "U+0007 must be stripped from XML output"
        );
        assert!(
            xml.contains("HelloWorld"),
            "surrounding title text must be preserved"
        );
    }

    #[test]
    fn key_to_fifths_major() {
        assert_eq!(key_to_fifths("C"), (0, "major"));
        assert_eq!(key_to_fifths("G"), (1, "major"));
        assert_eq!(key_to_fifths("F"), (-1, "major"));
        assert_eq!(key_to_fifths("Bb"), (-2, "major"));
        assert_eq!(key_to_fifths("F#"), (6, "major"));
    }

    #[test]
    fn key_to_fifths_minor() {
        assert_eq!(key_to_fifths("Am"), (0, "minor"));
        assert_eq!(key_to_fifths("Em"), (1, "minor"));
        assert_eq!(key_to_fifths("Cm"), (-3, "minor"));
        assert_eq!(key_to_fifths("F#m"), (3, "minor"));
    }

    #[test]
    fn key_to_fifths_routes_lenient_and_spelled_out_through_parse_key() {
        // The canonical rendered form is spelled out, so authors type
        // `G minor` / `G major` more often. Every spelling `parse_key` accepts
        // must export the same (fifths, mode) as its compact equivalent —
        // previously these fell through the string match to a wrong `(0, major)`.
        assert_eq!(key_to_fifths("G minor"), key_to_fifths("Gm"));
        assert_eq!(key_to_fifths("G minor"), (-2, "minor"));
        assert_eq!(key_to_fifths("G major"), key_to_fifths("G"));
        assert_eq!(key_to_fifths("G major"), (1, "major"));
        // Lenient aliases and Unicode accidentals.
        assert_eq!(key_to_fifths("Gmin"), (-2, "minor"));
        assert_eq!(key_to_fifths("CM"), (0, "major"));
        assert_eq!(key_to_fifths("B\u{266D} minor"), (-5, "minor"));
        // A church mode classifies by its parent colour (dorian = minor third).
        assert_eq!(key_to_fifths("C dorian"), (-3, "minor"));
        // A non-key falls back to C major (historical `_ => 0` behaviour).
        assert_eq!(key_to_fifths("G7"), (0, "major"));
    }

    #[test]
    fn key_to_fifths_covers_every_circle_of_fifths_root() {
        // Exercise every `(root, accidental)` arm so the root→fifths table is
        // pinned (flat-side roots, the sharp-side naturals, F#/C#) and the
        // parsed-but-unmapped `_ => 0` arm (e.g. an enharmonic G# / D# root the
        // table does not carry) is covered.
        let expected = [
            ("Cb", -7),
            ("Gb", -6),
            ("Db", -5),
            ("Ab", -4),
            ("Eb", -3),
            ("Bb", -2),
            ("F", -1),
            ("C", 0),
            ("G", 1),
            ("D", 2),
            ("A", 3),
            ("E", 4),
            ("B", 5),
            ("F#", 6),
            ("C#", 7),
        ];
        for (key, fifths) in expected {
            assert_eq!(key_to_fifths(key), (fifths, "major"), "major key {key}");
        }
        // A parsed major key whose root the table does not map (G# / D#
        // enharmonics) hits the `_ => 0` arm.
        assert_eq!(key_to_fifths("G#"), (0, "major"));
        assert_eq!(key_to_fifths("Dbm"), (0, "minor"));
    }

    #[test]
    fn key_to_fifths_covers_every_minor_key_by_relative_major_count() {
        let expected = [
            ("Abm", -7),
            ("Ebm", -6),
            ("Bbm", -5),
            ("Fm", -4),
            ("Cm", -3),
            ("Gm", -2),
            ("Dm", -1),
            ("Am", 0),
            ("Em", 1),
            ("Bm", 2),
            ("F#m", 3),
            ("C#m", 4),
            ("G#m", 5),
            ("D#m", 6),
            ("A#m", 7),
        ];
        for (key, fifths) in expected {
            assert_eq!(key_to_fifths(key), (fifths, "minor"), "minor key {key}");
        }
    }

    #[test]
    fn when_a_minor_key_is_exported_the_xml_has_the_signature_count() {
        let mut song = Song::new();
        song.metadata.key = Some("Am".to_string());
        let xml = to_musicxml(&song).output;
        assert!(xml.contains("<fifths>0</fifths>"), "{xml}");
        assert!(xml.contains("<mode>minor</mode>"), "{xml}");
    }

    /// Regression test: section label must appear on the first measure of the
    /// section it names, not on the last measure of the preceding section.
    ///
    /// Before the fix, `build_measures` consumed `section_name` during the
    /// flush of the previous measure, so the rehearsal mark was attached to
    /// the wrong measure.
    #[test]
    fn section_label_on_correct_measure() {
        use chordsketch_chordpro::ast::{Chord, Directive, Line, LyricsLine, LyricsSegment};

        let mut song = Song::new();

        // Verse section with one lyrics line
        song.lines.push(Line::Directive(Directive::with_value(
            "start_of_verse",
            "Verse 1",
        )));
        let mut verse_line = LyricsLine::new();
        verse_line.segments = vec![LyricsSegment::new(Some(Chord::new("C")), "verse ")];
        song.lines.push(Line::Lyrics(verse_line));
        song.lines
            .push(Line::Directive(Directive::name_only("end_of_verse")));

        // Chorus section with one lyrics line
        song.lines.push(Line::Directive(Directive::with_value(
            "start_of_chorus",
            "Chorus",
        )));
        let mut chorus_line = LyricsLine::new();
        chorus_line.segments = vec![LyricsSegment::new(Some(Chord::new("G")), "chorus ")];
        song.lines.push(Line::Lyrics(chorus_line));
        song.lines
            .push(Line::Directive(Directive::name_only("end_of_chorus")));

        let xml = to_musicxml(&song).output;

        // The "Chorus" rehearsal mark must appear AFTER the verse chord (C),
        // not before it. Verify the ordering of tokens in the output.
        let verse_pos = xml
            .find("<root-step>C</root-step>")
            .expect("C chord not found");
        let chorus_mark_pos = xml
            .find("<rehearsal>Chorus</rehearsal>")
            .expect("Chorus rehearsal mark not found");
        let chorus_chord_pos = xml
            .find("<root-step>G</root-step>")
            .expect("G chord not found");

        assert!(
            chorus_mark_pos > verse_pos,
            "Chorus rehearsal mark should come after the verse chord"
        );
        assert!(
            chorus_mark_pos < chorus_chord_pos,
            "Chorus rehearsal mark should come before the chorus chord"
        );
    }
}
