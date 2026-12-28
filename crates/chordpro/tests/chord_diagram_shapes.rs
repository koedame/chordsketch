use chordsketch_chordpro::ast::Song;
use chordsketch_chordpro::chord_diagram::DiagramData;
use chordsketch_chordpro::{
    diagram_pitches, diagram_warning, lookup_diagram, lookup_keyboard_voicing, parse,
};

fn diagram(song: &Song, chord: &str) -> Option<DiagramData> {
    lookup_diagram(chord, &song.fretted_defines(), "guitar", 5)
}

fn sounded(chord: &str, source: &str) -> Option<Vec<u8>> {
    let song = parse(source).unwrap();
    diagram_pitches(chord, &song.fretted_defines(), "guitar", 5)
}

#[test]
fn a_chord_with_unread_characters_gets_no_diagram() {
    for name in ["CΔ", "Cmb6", "C2", "C4", "C(add9)", "Cadd9sus4", "C7omit3"] {
        for instrument in ["guitar", "ukulele", "charango"] {
            assert!(
                lookup_diagram(name, &[], instrument, 5).is_none(),
                "{name} ({instrument})"
            );
        }
        assert!(lookup_keyboard_voicing(name, &[]).is_none(), "{name}");
    }
}

#[test]
fn every_spelling_of_a_chord_draws_the_same_notes() {
    for (spelling, plain) in [
        ("C-7", "Cm7"),
        ("Cminor", "Cm"),
        ("C^7", "Cmaj7"),
        ("CM9", "Cmaj9"),
        ("Co7", "Cdim7"),
        ("Cø", "Cm7b5"),
        ("Ch7", "Cm7b5"),
        ("C7-5", "C7b5"),
    ] {
        for instrument in ["guitar", "ukulele", "charango"] {
            let notes = |name: &str| {
                let mut classes: Vec<u8> = diagram_pitches(name, &[], instrument, 5)
                    .unwrap_or_else(|| panic!("{name} ({instrument}) has no diagram"))
                    .iter()
                    .map(|pitch| pitch % 12)
                    .collect();
                classes.sort_unstable();
                classes.dedup();
                classes
            };
            assert_eq!(notes(spelling), notes(plain), "{spelling} ({instrument})");
        }
        assert!(
            lookup_keyboard_voicing(spelling, &[]).is_some(),
            "{spelling}"
        );
    }
}

#[test]
fn a_dash_minor_never_draws_the_major_chord() {
    let major = lookup_diagram("C", &[], "guitar", 5).unwrap();
    if let Some(dash) = lookup_diagram("C-", &[], "guitar", 5) {
        assert_ne!(dash.frets, major.frets);
    }
}

#[test]
fn the_spellings_the_parser_reads_keep_their_diagrams() {
    for name in [
        "Cmaj",
        "CM7",
        "CΔ7",
        "CΔ9",
        "C°7",
        "C+7",
        "Cmin7",
        "Cm(maj7)",
        "CmM7",
        "C6/9",
        "C7/9",
        "C7(b9,#11)",
        "C7alt",
        "C9sus4",
        "C13sus4",
        "C7add13",
        "C6add9",
        "Cmadd9",
        "Cadd2",
        "Csus",
        "C7sus",
        "Bb7(#9)",
        "D/F#",
        "C7#5b9",
    ] {
        assert!(lookup_diagram(name, &[], "guitar", 5).is_some(), "{name}");
    }
}

#[test]
fn a_seventh_suspended_chord_written_without_a_number_suspends_the_third() {
    let tones = chordsketch_chordpro::chord_tones("C7sus").unwrap();
    assert_eq!(tones.pitch_classes, vec![0, 5, 7, 10]);
}

#[test]
fn a_definition_high_on_the_neck_sounds_as_written() {
    let source = "{define: B7sus frets 7 9 7 9 7 7}";
    assert_eq!(sounded("B7sus", source), Some(vec![47, 54, 57, 64, 66, 71]));
    let shifted = diagram(&parse(source).unwrap(), "B7sus").unwrap();
    assert_eq!(shifted.base_fret, 7);
    assert_eq!(shifted.frets, vec![1, 3, 1, 3, 1, 1]);
}

#[test]
fn a_high_definition_with_open_strings_keeps_them_open() {
    let source = "{define: A7hi base-fret 1 frets x 0 7 6 8 0}";
    assert_eq!(sounded("A7hi", source), Some(vec![45, 57, 61, 67, 64]));
}

#[test]
fn a_definition_wider_than_the_grid_grows_the_grid() {
    let song = parse("{define: Wide frets 1 8 x x x x}").unwrap();
    let data = diagram(&song, "Wide").unwrap();
    assert_eq!(data.frets_shown, 8);
    assert_eq!(data.frets, vec![1, 8, -1, -1, -1, -1]);
}

#[test]
fn a_definition_that_cannot_be_drawn_gets_no_diagram() {
    for source in [
        "{define: Am frets 1 40 x x x x}",
        "{define: Am base-fret 30 frets 1 1 1 1 1 1}",
    ] {
        assert!(diagram(&parse(source).unwrap(), "Am").is_none(), "{source}");
    }
}

#[test]
fn a_dash_mutes_a_string() {
    let song = parse("{define: Am frets - 0 2 2 1 0}").unwrap();
    assert_eq!(diagram(&song, "Am").unwrap().frets, vec![-1, 0, 2, 2, 1, 0]);
}

#[test]
fn a_copied_definition_takes_the_source_shape() {
    for keyword in ["copy", "copyall"] {
        let song = parse(&format!("{{define: Am {keyword} Am7}}")).unwrap();
        assert_eq!(
            diagram(&song, "Am").unwrap().frets,
            diagram(&song, "Am7").unwrap().frets,
            "{keyword}"
        );
    }
}

#[test]
fn properties_written_beside_copy_replace_the_copied_ones() {
    let song = parse("{define: Am7 copy Am7 frets x 0 2 0 1 3}").unwrap();
    assert_eq!(
        diagram(&song, "Am7").unwrap().frets,
        vec![-1, 0, 2, 0, 1, 3]
    );
}

#[test]
fn a_copy_of_an_earlier_definition_takes_that_shape() {
    let song = parse(
        "{define: One base-fret 3 frets x 1 3 3 2 1 fingers x 1 3 4 2 1}\n\
         {define: Two copy One}\n{define: Three copyall Two}",
    )
    .unwrap();
    let three = diagram(&song, "Three").unwrap();
    assert_eq!(three.base_fret, 3);
    assert_eq!(three.frets, vec![-1, 1, 3, 3, 2, 1]);
    assert_eq!(three.fingers, vec![0, 1, 3, 4, 2, 1]);
}

#[test]
fn copyall_takes_the_display_name_and_copy_does_not() {
    let source = "{define: One frets 0 0 0 0 0 0 display=\"Uno\"}\n\
                  {define: Two copy One}\n{define: Three copyall One}";
    let displays = parse(source).unwrap().define_displays();
    assert_eq!(displays.get("Two"), None);
    assert_eq!(displays.get("Three").map(String::as_str), Some("Uno"));
}

#[test]
fn copies_that_name_each_other_or_nothing_end() {
    let song = parse(
        "{define: Am copy Am}\n{define: One copy Two}\n{define: Two copy One}\n\
         {define: G copy Nothing}",
    )
    .unwrap();
    let plain = lookup_diagram("Am", &[], "guitar", 5).unwrap();
    assert_eq!(diagram(&song, "Am").unwrap().frets, plain.frets);
    assert!(diagram(&song, "One").is_none());
    assert!(diagram(&song, "Two").is_none());
    assert_eq!(
        diagram(&song, "G").unwrap().frets,
        lookup_diagram("G", &[], "guitar", 5).unwrap().frets
    );
    let pairs = vec![
        ("One".to_string(), "copy Two".to_string()),
        ("Two".to_string(), "copy One".to_string()),
    ];
    assert!(lookup_diagram("One", &pairs, "guitar", 5).is_none());
    assert!(lookup_diagram("Two", &pairs, "guitar", 5).is_none());
}

#[test]
fn a_copied_keyboard_definition_takes_the_source_keys() {
    let song = parse("{define: One keys 60 63 67}\n{define: Two copy One}").unwrap();
    let voicing = lookup_keyboard_voicing("Two", &song.keyboard_defines()).unwrap();
    assert_eq!(voicing.keys, vec![60, 63, 67]);
}

#[test]
fn finger_placeholders_keep_the_other_fingers_in_place() {
    for (fingers, expected) in [
        ("x 2 3 x x x", vec![0, 2, 3, 0, 0, 0]),
        ("3 - - - - 1", vec![3, 0, 0, 0, 0, 1]),
        ("N N 1 -1 X 2", vec![0, 0, 1, 0, 0, 2]),
        ("T 1 1 1 1 1", vec![b'T', 1, 1, 1, 1, 1]),
    ] {
        let song = parse(&format!(
            "{{define: Am frets 1 1 1 1 1 1 fingers {fingers}}}"
        ))
        .unwrap();
        assert_eq!(diagram(&song, "Am").unwrap().fingers, expected, "{fingers}");
    }
}

#[test]
fn a_letter_finger_is_drawn_as_the_letter() {
    let song = parse("{define: Am frets 1 1 1 1 1 1 fingers T 1 1 1 1 1}").unwrap();
    let data = diagram(&song, "Am").unwrap();
    let svg = chordsketch_chordpro::chord_diagram::render_svg(&data);
    assert!(svg.contains(">T</text>"), "{svg}");
    assert!(!svg.contains(">84</text>"), "{svg}");
}

#[test]
fn a_chord_left_without_a_diagram_is_reported() {
    let warn = |name: &str, source: &str, instrument: &str| {
        let song = parse(source).unwrap();
        diagram_warning(
            name,
            &song.fretted_defines(),
            &song.keyboard_defines(),
            instrument,
            5,
        )
        .map(|w| w.message)
    };
    for instrument in ["guitar", "ukulele", "piano"] {
        assert!(warn("Cmb6", "", instrument).is_some(), "{instrument}");
        assert_eq!(warn("Am", "", instrument), None);
        assert_eq!(warn("N.C.", "", instrument), None);
    }
    assert!(warn("Am", "{define: Am frets 1 40 x x x x}", "guitar").is_some());
    let unknown = warn("Am", "{define: Am copy Nothing}", "guitar").unwrap();
    assert!(unknown.contains("Nothing"), "{unknown}");
}
