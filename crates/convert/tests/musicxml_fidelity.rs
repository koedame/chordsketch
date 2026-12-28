//! What a chart keeps on its way into and out of MusicXML.

use chordsketch_chordpro::ast::{Line, Song};
use chordsketch_chordpro::warning::Warning;
use chordsketch_chordpro::{parse, song_to_chordpro};
use chordsketch_convert::musicxml::{from_musicxml, to_musicxml};

fn export(source: &str) -> String {
    to_musicxml(&parse(source).expect("parse ChordPro")).output
}

fn import(xml: &str) -> Song {
    from_musicxml(xml).expect("import MusicXML").output
}

fn round_trip(source: &str) -> Song {
    import(&export(source))
}

fn chord_names(song: &Song) -> Vec<String> {
    song.lines
        .iter()
        .filter_map(|line| match line {
            Line::Lyrics(lyrics) => Some(&lyrics.segments),
            _ => None,
        })
        .flatten()
        .filter_map(|segment| segment.chord.as_ref())
        .map(|chord| chord.name().to_string())
        .collect()
}

fn lyric_text(song: &Song) -> String {
    song.lines
        .iter()
        .filter_map(|line| match line {
            Line::Lyrics(lyrics) => Some(lyrics.text().trim_end().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn score(measure: &str) -> String {
    format!(
        r#"<score-partwise version="4.0"><part-list><score-part id="P1"><part-name/></score-part></part-list><part id="P1"><measure number="1">{measure}</measure></part></score-partwise>"#
    )
}

fn harmony(step: &str, kind: &str, rest: &str) -> String {
    format!("<harmony><root><root-step>{step}</root-step></root>{kind}{rest}</harmony>")
}

const REST: &str = "<note><rest/><duration>4</duration></note>";

#[test]
fn chord_names_come_back_from_musicxml_as_they_were_written() {
    for name in [
        "C", "Cm", "Cm11", "Cm7b9", "CmM7", "Cm(maj7)", "Cmadd9", "Caug7", "Cmaj9", "C7#9",
        "Cadd9", "Csus4", "C7sus4", "C6/9", "Cdim7", "Cm7b5", "C13", "Cmin7", "G/B", "Bbm7",
        "F#m7", "C♯m7", "B♭",
    ] {
        let song = round_trip(&format!("[{name}]la\n"));
        let expected = name.replace('♯', "#").replace('♭', "b");
        assert_eq!(chord_names(&song), vec![expected], "chord {name}");
    }
}

#[test]
fn an_exported_minor_chord_is_not_labelled_dominant() {
    for name in ["Cm11", "Cm7b9", "CmM7", "Cmadd9"] {
        let xml = export(&format!("[{name}]la\n"));
        assert!(xml.contains("minor"), "{name}: {xml}");
        assert!(!xml.contains(">dominant"), "{name}: {xml}");
    }
}

#[test]
fn two_chords_in_a_measure_without_lyrics_both_remain_in_order() {
    let kind = r#"<kind text="">major</kind>"#;
    let minor = r#"<kind text="m">minor</kind>"#;
    let xml = score(&format!(
        "{}{REST}{}{REST}",
        harmony("C", kind, ""),
        harmony("A", minor, "")
    ));
    assert_eq!(chord_names(&import(&xml)), vec!["C", "Am"]);
}

#[test]
fn a_chord_followed_directly_by_another_chord_is_kept() {
    let song = round_trip("[C][G]Hello\n");
    assert_eq!(chord_names(&song), vec!["C", "G"]);
    assert_eq!(lyric_text(&song), "Hello");
}

#[test]
fn a_degree_is_added_to_the_chord_name() {
    let degree = "<degree><degree-value>9</degree-value><degree-alter>-1</degree-alter><degree-type>add</degree-type></degree>";
    for kind in [r#"<kind text="7">dominant</kind>"#, "<kind>dominant</kind>"] {
        let xml = score(&format!("{}{REST}", harmony("D", kind, degree)));
        assert_eq!(chord_names(&import(&xml)), vec!["D7b9"], "{kind}");
    }
}

#[test]
fn a_kind_without_text_keeps_its_quality() {
    for (kind, expected) in [
        ("minor-11th", "Cm11"),
        ("minor-13th", "Cm13"),
        ("major-minor", "CmM7"),
        ("none", "N.C."),
    ] {
        let xml = score(&format!(
            "{}{REST}",
            harmony("C", &format!("<kind>{kind}</kind>"), "")
        ));
        assert_eq!(chord_names(&import(&xml)), vec![expected], "{kind}");
    }
}

#[test]
fn a_double_sharp_or_flat_root_and_bass_are_read() {
    let xml = score(&format!(
        "<harmony><root><root-step>B</root-step><root-alter>-2</root-alter></root><kind text=\"\">major</kind><bass><bass-step>F</bass-step><bass-alter>2</bass-alter></bass></harmony>{REST}"
    ));
    assert_eq!(chord_names(&import(&xml)), vec!["Bbb/F##"]);
}

#[test]
fn the_time_signature_is_exported_and_imported() {
    let source = "{time: 3/4}\n[C]one\n{time: 6/8}\n[G]two\n";
    let xml = export(source);
    assert!(
        xml.contains("<beats>3</beats><beat-type>4</beat-type>"),
        "{xml}"
    );
    assert!(
        xml.contains("<beats>6</beats><beat-type>8</beat-type>"),
        "{xml}"
    );
    let text = song_to_chordpro(&import(&xml));
    let first = text.find("{time: 3/4}").expect("opening time");
    let change = text.find("{time: 6/8}").expect("time change");
    assert!(first < text.find("[C]").expect("chord"), "{text}");
    assert!(change > text.find("[C]").expect("chord"), "{text}");
    assert!(change < text.find("[G]").expect("chord"), "{text}");
}

#[test]
fn a_key_change_is_exported_on_the_measure_where_it_happens() {
    let text = song_to_chordpro(&round_trip("{key: C}\n[C]one\n{key: G}\n[G]two\n"));
    let change = text.find("{key: G}").expect("key change");
    assert!(change > text.find("[C]").expect("chord"), "{text}");
    assert!(change < text.find("[G]").expect("chord"), "{text}");
}

#[test]
fn capo_composer_and_title_are_exported_and_imported() {
    let song = round_trip("{title: T}\n{composer: A Composer}\n{capo: 3}\n[C]la\n");
    assert_eq!(song.metadata.capo.as_deref(), Some("3"));
    assert_eq!(song.metadata.composers, vec!["A Composer"]);
    let text = song_to_chordpro(&song);
    assert!(text.contains("{title: T}"), "{text}");
    assert!(text.contains("{composer: A Composer}"), "{text}");
    assert!(text.contains("{capo: 3}"), "{text}");
}

#[test]
fn a_chord_inside_a_word_does_not_split_the_word() {
    let xml = export("He[C]llo wor[G]ld\n");
    assert!(xml.contains("<syllabic>begin</syllabic>"), "{xml}");
    assert!(xml.contains("<syllabic>end</syllabic>"), "{xml}");
    assert_eq!(lyric_text(&import(&xml)), "Hello world");
}

fn export_warnings(source: &str) -> Vec<Warning> {
    to_musicxml(&parse(source).expect("parse ChordPro")).warnings
}

#[test]
fn an_unreadable_chord_is_left_out_of_the_export_with_its_position() {
    let warnings = export_warnings("[C]one\n[H7]two\n");
    let warning = warnings
        .iter()
        .find(|w| w.message.contains("H7"))
        .expect("a warning naming the chord");
    assert_eq!(warning.position.map(|p| p.line), Some(2));
    assert_eq!(chord_names(&round_trip("[C]one\n[H7]two\n")), vec!["C"]);
}

#[test]
fn a_no_chord_mark_comes_back_as_no_chord() {
    assert_eq!(chord_names(&round_trip("[N.C.]la\n")), vec!["N.C."]);
}

#[test]
fn what_musicxml_does_not_carry_is_reported() {
    let warnings = export_warnings(
        "{subtitle: S}\n{comment: hi}\n[*Coda]one\n{new_song}\n{title: Second}\n[C]two\n",
    );
    for expected in ["subtitle", "comments", "Coda", "one song"] {
        assert!(
            warnings.iter().any(|w| w.message.contains(expected)),
            "no warning about {expected}: {warnings:?}"
        );
    }
}

#[test]
fn a_chord_the_score_cannot_name_is_reported_instead_of_becoming_major() {
    let xml = score(&format!("{}{REST}", harmony("C", "<kind>other</kind>", "")));
    let imported = from_musicxml(&xml).expect("import MusicXML");
    assert!(chord_names(&imported.output).is_empty());
    assert!(
        imported.warnings[0].message.starts_with("measure 1:"),
        "{:?}",
        imported.warnings
    );
}

#[test]
fn a_hyphen_at_the_end_of_a_line_survives_the_round_trip() {
    assert_eq!(lyric_text(&round_trip("[C]hel-\n[G]lo\n")), "hel-\nlo");
}
