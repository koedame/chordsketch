use chordsketch_chordpro::ast::{Line, Song};
use chordsketch_chordpro::transpose::transpose;
use chordsketch_chordpro::{lookup_diagram, parse};

fn body_text(song: &Song) -> Vec<String> {
    song.lines
        .iter()
        .filter_map(|line| match line {
            Line::Lyrics(lyrics) => Some(lyrics.text()),
            _ => None,
        })
        .collect()
}

fn headings(source: &str) -> Vec<Option<String>> {
    parse(source)
        .unwrap()
        .lines
        .iter()
        .filter_map(|line| match line {
            Line::Directive(d) => d.section_heading().map(|heading| heading.value),
            _ => None,
        })
        .collect()
}

#[test]
fn transpose_moves_grid_chords_and_nothing_else_on_the_row() {
    let song = parse(
        "{start_of_grid}\nCoda | C . [F#] G/B~Am | Bb7(b9) | Coda\n|s dn up |\n| [*D.C. al Coda] C |\nAm no barline\n{end_of_grid}\nCoda",
    )
    .unwrap();

    assert_eq!(
        body_text(&transpose(&song, 2)),
        [
            "Coda | D . [G#] A/C#~Bm | C7(b9) | Coda",
            "|s dn up |",
            "| [*D.C. al Coda] D |",
            "Am no barline",
            "Coda",
        ]
    );
}

#[test]
fn annotation_is_shown_without_its_asterisk_and_is_not_a_chord() {
    let song = parse("[C]a [*Coda]b").unwrap();
    let Line::Lyrics(lyrics) = &song.lines[0] else {
        panic!("expected a lyrics line");
    };
    let annotation = lyrics.segments[1].chord.as_ref().unwrap();

    assert!(annotation.is_annotation());
    assert_eq!(annotation.display_name(), "Coda");
    assert_eq!(song.used_chord_names(), ["C"]);
}

#[test]
fn section_heading_takes_the_label_attribute() {
    assert_eq!(
        headings(
            "{start_of_verse: label=\"V 1\"}\n{start_of_bridge label='B'}\n{start_of_chorus: Big finish}\n{start_of_tab: x = 1}\n{end_of_tab}\n{start_of_verse flush=\"center\"}"
        ),
        [
            Some("V 1".to_string()),
            Some("B".to_string()),
            Some("Big finish".to_string()),
            Some("x = 1".to_string()),
            None,
        ]
    );
}

#[test]
fn diagram_of_a_flat_chord_keeps_the_flat_name() {
    for instrument in ["guitar", "ukulele"] {
        let diagram = lookup_diagram("Eb", &[], instrument, 5).unwrap();
        assert_eq!(diagram.title(), "Eb", "{instrument}");
    }
}
