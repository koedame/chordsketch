use chordsketch_chordpro::ast::ChordDefinition;
use chordsketch_chordpro::chord_diagram::DiagramSize;
use chordsketch_chordpro::{
    DefinedDiagram, defined_directive_diagram, diagram_instrument, diagram_pitches,
    lookup_keyboard_voicing, parse,
};

fn keyboard_keys(source: &str, chord: &str) -> Vec<u8> {
    let song = parse(source).unwrap();
    lookup_keyboard_voicing(chord, &song.keyboard_defines())
        .unwrap()
        .keys
}

#[test]
fn keys_are_counted_in_semitones_from_the_root() {
    assert_eq!(
        keyboard_keys("{define: Am keys 0 3 7}", "Am"),
        vec![69, 72, 76]
    );
    assert_eq!(
        keyboard_keys("{define: Bb keys 0 4 7}", "Bb"),
        vec![70, 74, 77]
    );
}

#[test]
fn keys_of_a_name_without_a_root_count_from_c() {
    assert_eq!(
        keyboard_keys("{define: Xyz keys 0 4 7}", "Xyz"),
        vec![60, 64, 67]
    );
}

#[test]
fn keys_of_a_suffixed_name_count_from_its_root() {
    assert_eq!(
        keyboard_keys("{define: D\u{b2} keys 7 12 16}", "D\u{b2}"),
        vec![69, 74, 78]
    );
}

#[test]
fn an_inversion_marks_the_root_note_not_the_first_key() {
    let song = parse("{define: D keys 4 7 12}").unwrap();
    let voicing = lookup_keyboard_voicing("D", &song.keyboard_defines()).unwrap();
    assert_eq!(voicing.keys, vec![66, 69, 74]);
    assert_eq!(voicing.root_key, 74);
}

#[test]
fn a_copy_of_keys_follows_the_root_of_the_new_name() {
    assert_eq!(
        keyboard_keys("{define: Am keys 0 3 7}\n{define: Dm copy Am}", "Dm"),
        vec![62, 65, 69]
    );
    assert_eq!(
        keyboard_keys("{define: Dm copy Am}", "Dm"),
        vec![62, 65, 69]
    );
}

#[test]
fn the_diagram_where_a_keyboard_define_stands_uses_the_same_keys() {
    let song = parse("{define: Am keys 0 3 7}").unwrap();
    let Some(DefinedDiagram::Keyboard(voicing)) =
        defined_directive_diagram(&song, "Am keys 0 3 7", "piano", 5)
    else {
        panic!("expected a keyboard diagram");
    };
    assert_eq!(voicing.keys, vec![69, 72, 76]);
}

#[test]
fn display_and_format_are_written_without_an_equals_sign() {
    let def = ChordDefinition::parse_value("Foo base-fret 1 frets x 0 2 2 1 0 display Bar");
    assert_eq!(def.display.as_deref(), Some("Bar"));
    assert_eq!(def.raw.as_deref(), Some("base-fret 1 frets x 0 2 2 1 0"));
    let def = ChordDefinition::parse_value("Am display \"A minor\" keys 0 3 7");
    assert_eq!(def.display.as_deref(), Some("A minor"));
    assert_eq!(def.keys, Some(vec![0, 3, 7]));
    let def = ChordDefinition::parse_value("Am format \"\\%{root} min\"");
    assert_eq!(def.format.as_deref(), Some("%{root} min"));
}

#[test]
fn display_renames_the_chord_in_the_song_body() {
    let song = parse("{define: Am display C}\n[Am]Hello").unwrap();
    assert_eq!(
        song.define_displays().get("Am").map(String::as_str),
        Some("C")
    );
}

#[test]
fn diagram_off_draws_no_diagram_where_the_define_stands() {
    let song = parse("{define: Am frets 0 0 2 2 1 0 diagram off}").unwrap();
    assert!(
        defined_directive_diagram(&song, "Am frets 0 0 2 2 1 0 diagram off", "guitar", 5).is_none()
    );
}

#[test]
fn single_chord_diagrams_follow_the_define_bodies() {
    let draw = |instrument, body: &str| {
        let defines = vec![("Am".to_string(), body.to_string())];
        diagram_instrument::render_svg("Am", instrument, &defines, None, DiagramSize::Regular)
            .unwrap()
    };
    assert!(draw("guitar", "diagram off").is_none());
    assert!(draw("piano", "keys 0 3 7 diagram off").is_none());
    assert!(draw("guitar", "display Zed").unwrap().contains("Zed"));
    assert!(draw("piano", "display Zed").unwrap().contains("Zed"));
}

#[test]
fn keyboard_playback_sounds_the_defined_keys() {
    let defines = vec![("Am".to_string(), "keys 0 3 7 12".to_string())];
    assert_eq!(
        diagram_pitches("Am", &defines, "piano", 5),
        Some(vec![69, 72, 76, 81])
    );
    let off = vec![("Am".to_string(), "diagram off".to_string())];
    assert_eq!(diagram_pitches("Am", &off, "guitar", 5), None);
}
