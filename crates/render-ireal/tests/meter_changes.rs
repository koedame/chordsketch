use chordsketch_ireal::{
    Bar, BarChord, BarLine, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize, IrealSong,
    Section, SectionLabel, TimeSignature,
};
use chordsketch_render_ireal::{RenderOptions, render_svg};

const CELL_WIDTH: i32 = 128;

fn meter(numerator: u8, denominator: u8) -> TimeSignature {
    TimeSignature::new(numerator, denominator).expect("valid meter")
}

fn chord_on(beat: u8) -> BarChord {
    BarChord::played(
        Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major),
        BeatPosition::on_beat(beat).unwrap(),
        ChordSize::Default,
    )
}

fn bar(change: Option<TimeSignature>, beats: &[u8]) -> Bar {
    let mut bar = Bar::new();
    bar.chords = beats.iter().map(|&b| chord_on(b)).collect();
    bar.time_signature = change;
    bar
}

fn render(bars: Vec<Bar>) -> String {
    let mut section = Section::new(SectionLabel::Letter('A'));
    section.bars = bars;
    let mut song = IrealSong::new();
    song.sections = vec![section];
    render_svg(&song, &RenderOptions::default())
}

fn elements<'a>(svg: &'a str, class: &str) -> Vec<&'a str> {
    let needle = format!("class=\"{class}\"");
    svg.lines().filter(|l| l.contains(&needle)).collect()
}

fn attr(element: &str, name: &str) -> i32 {
    let start = element.find(&format!(" {name}=\"")).expect("attribute") + name.len() + 3;
    let len = element[start..].find('"').expect("closing quote");
    element[start..start + len].parse().expect("integer")
}

fn content(element: &str) -> &str {
    let end = element.rfind("</text>").expect("text element");
    let start = element[..end].rfind('>').expect("opening tag") + 1;
    &element[start..end]
}

fn meters(svg: &str) -> Vec<(String, i32, i32)> {
    elements(svg, "time-sig-num")
        .iter()
        .zip(elements(svg, "time-sig-denom"))
        .map(|(n, d)| {
            (
                format!("{}/{}", content(n), content(d)),
                attr(n, "x"),
                attr(n, "y"),
            )
        })
        .collect()
}

#[test]
fn a_change_in_the_middle_of_a_row_is_drawn_inside_its_bar_before_the_chord() {
    let svg = render(vec![
        bar(None, &[1]),
        bar(Some(meter(3, 4)), &[1]),
        bar(None, &[1]),
        bar(None, &[1]),
    ]);
    let drawn = meters(&svg);
    assert_eq!(drawn.len(), 2, "{svg}");
    let chords = elements(&svg, "chord");
    let second_cell_x = 40 + CELL_WIDTH;
    assert_eq!(drawn[1].0, "3/4");
    assert!(drawn[1].1 - 9 > second_cell_x, "{drawn:?}");
    assert!(attr(chords[1], "x") >= drawn[1].1 + 9, "{svg}");
}

#[test]
fn a_change_on_the_first_bar_of_a_row_is_drawn_in_the_margin_like_the_opening_one() {
    let mut bars = vec![bar(None, &[1]); 4];
    bars.push(bar(Some(meter(6, 8)), &[1]));
    let svg = render(bars);
    let drawn = meters(&svg);
    assert_eq!(drawn.len(), 2, "{svg}");
    assert_eq!(drawn[1].0, "6/8");
    assert_eq!(drawn[1].1, drawn[0].1);
    assert!(drawn[1].2 > drawn[0].2);
}

#[test]
fn every_change_is_drawn_once_and_a_repeated_meter_is_not_drawn_again() {
    let svg = render(vec![
        bar(None, &[1]),
        bar(Some(meter(3, 4)), &[1]),
        bar(Some(meter(3, 4)), &[1]),
        bar(None, &[1]),
        bar(Some(meter(4, 4)), &[1]),
    ]);
    let drawn: Vec<String> = meters(&svg).into_iter().map(|m| m.0).collect();
    assert_eq!(drawn, ["4/4", "3/4", "4/4"]);
}

#[test]
fn a_change_on_the_first_bar_of_the_chart_replaces_the_opening_meter() {
    let svg = render(vec![bar(Some(meter(5, 4)), &[1])]);
    let drawn: Vec<String> = meters(&svg).into_iter().map(|m| m.0).collect();
    assert_eq!(drawn, ["5/4"]);
}

#[test]
fn chords_after_a_change_are_placed_on_the_beats_of_the_new_meter() {
    let svg = render(vec![
        bar(None, &[1]),
        bar(Some(meter(2, 4)), &[1]),
        bar(None, &[1, 2]),
        bar(None, &[1]),
    ]);
    let chords = elements(&svg, "chord");
    let third_cell_x = 40 + 2 * CELL_WIDTH;
    assert_eq!(attr(chords[2], "x"), third_cell_x + 8);
    assert_eq!(
        attr(chords[3], "x"),
        third_cell_x + 8 + (CELL_WIDTH - 12) / 2
    );
}

#[test]
fn a_change_on_a_crowded_bar_after_a_repeat_sign_clears_the_dots_and_keeps_chords_inside() {
    let mut crowded = bar(Some(meter(12, 8)), &[1, 4, 7, 10]);
    crowded.start = BarLine::OpenRepeat;
    let svg = render(vec![
        bar(None, &[1]),
        crowded,
        bar(None, &[1]),
        bar(None, &[1]),
    ]);
    let drawn = meters(&svg);
    let cell_x = 40 + CELL_WIDTH;
    let dot_right_edge = cell_x + 11;
    assert!(drawn[1].1 - 9 >= dot_right_edge, "{drawn:?}");
    let chords = elements(&svg, "chord");
    assert!(attr(chords[1], "x") >= drawn[1].1 + 9);
    assert!(attr(chords[4], "x") < cell_x + CELL_WIDTH);
    assert!(chords[1].contains("scale("), "{}", chords[1]);
}
