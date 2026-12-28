//! Integration tests for the ChordPro → iReal Pro direction, checked
//! through the `irealb://` URL so that what another app would read is
//! what gets asserted.

use chordsketch_chordpro::ast::{Line, Song};
use chordsketch_chordpro::warning::Warning;
use chordsketch_chordpro::{ChordQuality, parse};
use chordsketch_convert::strings::irealb_to_chordpro_text;
use chordsketch_convert::{chordpro_to_ireal, ireal_to_chordpro};
use chordsketch_ireal::{IrealSong, KeyMode, irealb_serialize};

fn through_url(source: &str) -> (IrealSong, String, Vec<Warning>) {
    let song = parse(source).expect("parse ChordPro");
    let converted = chordpro_to_ireal(&song).expect("convert to iReal");
    let url = irealb_serialize(&converted.output);
    let reread = chordsketch_ireal::parse(&url).expect("reread the URL");
    (reread, url, converted.warnings)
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

fn round_tripped_chords(source: &str) -> Vec<String> {
    let (reread, _, _) = through_url(source);
    chord_names(&ireal_to_chordpro(&reread).expect("convert back").output)
}

fn assert_quality(name: &str, quality: ChordQuality, major_seventh: bool) {
    let detail = chordsketch_chordpro::parse_chord(name).expect("readable chord");
    assert_eq!(detail.quality, quality, "quality of {name}");
    let extension = detail.extension.unwrap_or_default().to_lowercase();
    let has_major_seventh = extension.contains("maj") || name.contains("maj");
    assert_eq!(has_major_seventh, major_seventh, "major seventh of {name}");
}

#[test]
fn minor_chords_stay_minor_through_an_ireal_url() {
    for (input, expected, major_seventh) in [
        ("Cm9", "Cm9", false),
        ("Cm6", "Cm6", false),
        ("Cm11", "Cm11", false),
        ("CmM7", "Cm(maj7)", true),
        ("Cm(maj7)", "Cm(maj7)", true),
        ("C♯m7", "C#m7", false),
    ] {
        let names = round_tripped_chords(&format!("[{input}]la\n"));
        assert_eq!(names, vec![expected.to_string()], "input {input}");
        assert_quality(&names[0], ChordQuality::Minor, major_seventh);
    }
}

#[test]
fn a_major_ninth_chord_stays_a_major_seventh_chord_through_an_ireal_url() {
    assert_eq!(round_tripped_chords("[Cmaj9]la\n"), vec!["Cmaj9"]);
}

#[test]
fn unicode_accidentals_survive_an_ireal_url() {
    assert_eq!(round_tripped_chords("[B♭]la [G/b]la\n"), vec!["Bb", "G/B"]);
}

#[test]
fn an_unreadable_chord_is_dropped_with_its_position_instead_of_becoming_c() {
    let song = parse("[G]one\n[H7]two\n").expect("parse ChordPro");
    let converted = chordpro_to_ireal(&song).expect("convert to iReal");
    let url = irealb_serialize(&converted.output);
    let reread = chordsketch_ireal::parse(&url).expect("reread the URL");
    assert_eq!(
        chord_names(&ireal_to_chordpro(&reread).expect("convert back").output),
        vec!["G"]
    );
    let warning = converted
        .warnings
        .iter()
        .find(|w| w.message.contains("H7"))
        .expect("a warning naming the dropped chord");
    assert!(warning.position.is_some(), "warning has no position");
}

#[test]
fn no_chord_marks_do_not_become_c() {
    let names = round_tripped_chords("[G]one [N.C.]two\n");
    assert!(!names.iter().any(|name| name == "C"), "got {names:?}");
}

#[test]
fn a_spelled_out_minor_key_stays_minor() {
    for key in ["F# minor", "A minor", "Am"] {
        let (reread, _, _) = through_url(&format!("{{key: {key}}}\n[Am]la\n"));
        assert_eq!(reread.key_signature.mode, KeyMode::Minor, "key {key}");
    }
}

#[test]
fn a_title_with_an_equals_sign_still_gives_a_readable_url() {
    let (reread, _, warnings) = through_url("{title: A=B}\n[C]la\n");
    assert_eq!(reread.title, "A＝B");
    assert!(warnings.iter().any(|w| w.message.contains('=')));
}

#[test]
fn a_mid_song_time_change_does_not_replace_the_opening_time() {
    let (reread, _, _) = through_url(
        "{time: 4/4}\n[C]one\n{start_of_bridge}\n{time: 3/4}\n[F]two\n{end_of_bridge}\n",
    );
    assert_eq!(
        (
            reread.time_signature.numerator(),
            reread.time_signature.denominator()
        ),
        (4, 4)
    );
    let text = chordsketch_chordpro::song_to_chordpro(
        &ireal_to_chordpro(&reread).expect("convert back").output,
    );
    let changed = text.find("{time: 3/4}").expect("the change is kept");
    assert!(changed > text.find("[C]").expect("first chord"), "{text}");
    assert!(changed < text.find("[F]").expect("second chord"), "{text}");
}

#[test]
fn ireal_to_chord_chart_text_keeps_title_and_composer() {
    let (_, url, _) = through_url("{title: Scarborough Fair}\n{composer: Traditional}\n[Am]la\n");
    let text = irealb_to_chordpro_text(&url).expect("render").output;
    assert!(text.contains("Scarborough Fair"), "{text}");
    assert!(text.contains("Traditional"), "{text}");
}

#[test]
fn a_minor_key_set_by_directive_keeps_its_root() {
    let (reread, _, _) = through_url("{key: Dm}\n[Dm]la\n");
    assert_eq!(reread.key_signature.root.note(), 'D');
    assert_eq!(reread.key_signature.mode, KeyMode::Minor);
}
