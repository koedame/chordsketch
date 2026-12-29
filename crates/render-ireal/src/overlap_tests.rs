use chordsketch_ireal::{
    Bar, BarChord, BarLine, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize, Ending,
    IrealSong, JumpTarget, MusicalSymbol, Section, SectionLabel, StaffText, TimeSignature,
};

use crate::fit::Fonts;
use crate::fonts::usvg_options;
use crate::metrics::{Face, text_width};
use crate::page::{PAGE_HEIGHT, PAGE_WIDTH};
use crate::{RenderOptions, render_svg, svg_document};

#[cfg(not(feature = "png"))]
use svg2pdf::usvg;

#[cfg(feature = "png")]
use resvg::usvg;

#[derive(Debug, Clone)]
struct Drawn {
    class: String,
    source: String,
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

fn ink(group: &usvg::Group, into: &mut Option<(f32, f32, f32, f32)>) {
    for node in group.children() {
        let rect = match node {
            usvg::Node::Group(inner) => {
                ink(inner, into);
                continue;
            }
            usvg::Node::Text(text) => text
                .flattened()
                .stroke_bounding_box()
                .transform(text.abs_transform())
                .expect("finite transform"),
            usvg::Node::Path(path) => path.abs_stroke_bounding_box(),
            usvg::Node::Image(_) => continue,
        };
        let (l, t, r, b) = into.unwrap_or((rect.left(), rect.top(), rect.right(), rect.bottom()));
        *into = Some((
            l.min(rect.left()),
            t.min(rect.top()),
            r.max(rect.right()),
            b.max(rect.bottom()),
        ));
    }
}

fn drawn(svg: &str) -> Vec<Drawn> {
    let grid = svg
        .lines()
        .skip_while(|line| !line.trim_start().starts_with("<g class=\"bar-grid\""));
    let mut grid = grid.peekable();
    let open = grid.next().expect("chart has a grid");
    grid.take_while(|line| line.trim() != "</g>")
        .map(|line| {
            let alone = format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{PAGE_WIDTH}\" \
height=\"{PAGE_HEIGHT}\">{open}{line}</g></svg>"
            );
            let tree = usvg::Tree::from_str(&alone, &usvg_options()).expect("valid SVG");
            let mut rect = None;
            ink(tree.root(), &mut rect);
            let (left, top, right, bottom) =
                rect.unwrap_or_else(|| panic!("nothing drawn by {line}"));
            let class = line
                .split("class=\"")
                .nth(1)
                .and_then(|rest| rest.split('"').next())
                .unwrap_or_else(|| panic!("no class on {line}"));
            Drawn {
                class: class.to_string(),
                source: line.trim().chars().take(160).collect(),
                left,
                top,
                right,
                bottom,
            }
        })
        .collect()
}

fn one_mark(a: &Drawn, b: &Drawn) -> bool {
    let pair = |x: &str, y: &str| {
        (a.class.starts_with(x) && b.class.starts_with(y))
            || (b.class.starts_with(x) && a.class.starts_with(y))
    };
    let tick_on_barline = pair("ending-bracket", "barline") && {
        let (bracket, barline) = if a.class == "ending-bracket" {
            (a, b)
        } else {
            (b, a)
        };
        barline.top - bracket.top < 5.0 && barline.top > bracket.top
    };
    pair("barline", "barline")
        || pair("ending-bracket", "ending-bracket")
        || pair("section-marker", "section-label")
        || pair("time-sig", "time-sig")
        || tick_on_barline
}

fn overlaps(svg: &str) -> Vec<String> {
    let elements = drawn(svg);
    let mut found = Vec::new();
    for (i, a) in elements.iter().enumerate() {
        for b in &elements[i + 1..] {
            let width = a.right.min(b.right) - a.left.max(b.left);
            let height = a.bottom.min(b.bottom) - a.top.max(b.top);
            if width > 0.25 && height > 0.25 && !one_mark(a, b) {
                found.push(format!(
                    "{width:.1}x{height:.1}\n  {}\n  {}",
                    a.source, b.source
                ));
            }
        }
    }
    found
}

fn assert_no_overlap(song: &IrealSong) {
    let svg = svg_document(song, Fonts::Bundled);
    let found = overlaps(&svg);
    assert!(
        found.is_empty(),
        "{} overlaps:\n{}",
        found.len(),
        found.join("\n")
    );
    for element in drawn(&svg) {
        assert!(
            element.top > 112.0 && element.bottom <= PAGE_HEIGHT as f32,
            "outside the chart body: {element:?}"
        );
    }
}

fn root(name: &str) -> ChordRoot {
    let mut chars = name.chars();
    let note = chars.next().unwrap();
    let accidental = match chars.next() {
        Some('b') => chordsketch_ireal::Accidental::Flat,
        Some('#') => chordsketch_ireal::Accidental::Sharp,
        _ => chordsketch_ireal::Accidental::Natural,
    };
    ChordRoot::new(note, accidental).unwrap()
}

fn chord(name: &str, quality: &str, beat: u8) -> BarChord {
    let chord = Chord::triad(root(name), ChordQuality::Custom(quality.into()));
    BarChord::played(
        chord,
        BeatPosition::on_beat(beat).unwrap(),
        ChordSize::Default,
    )
}

fn over(name: &str, quality: &str, bass: &str, beat: u8) -> BarChord {
    let mut built = chord(name, quality, beat);
    built.chord.bass = Some(root(bass));
    built
}

fn bar(chords: Vec<BarChord>) -> Bar {
    let mut built = Bar::new();
    built.chords = chords;
    built
}

fn section(label: char, bars: Vec<Bar>) -> Section {
    let mut built = Section::new(SectionLabel::Letter(label));
    built.bars = bars;
    built
}

fn song(numerator: u8, denominator: u8, sections: Vec<Section>) -> IrealSong {
    let mut built = IrealSong::new();
    built.title = "Night Walk".into();
    built.time_signature = TimeSignature::new(numerator, denominator).unwrap();
    built.sections = sections;
    built
}

fn dense_chart() -> IrealSong {
    let mut first = bar(vec![chord("C", "^7", 1)]);
    first.symbol = Some(MusicalSymbol::Segno);
    let mut coda = bar(vec![chord("Bb", "o7", 1), chord("Eb", "^13b5", 3)]);
    coda.symbol = Some(MusicalSymbol::Coda);
    let last = bar(vec![over("F#", "-7b5", "C#", 1), chord("Bb", "7sus", 3)]);
    let mut ending_1 = bar(vec![chord("G", "^7", 1)]);
    ending_1.ending = Ending::new(1);
    ending_1.staff_texts = vec![StaffText::plain("fine \u{591C}\u{7A7A} \u{266D}VII")];
    let mut ending_2 = bar(vec![chord("Ab", "-^7", 1), chord("D", "+7", 3)]);
    ending_2.ending = Ending::new(2);
    ending_2.end = BarLine::Final;
    ending_2.symbol = Some(MusicalSymbol::Fermata);
    let mut b_first = bar(vec![chord("C", "69", 1)]);
    b_first.time_signature = TimeSignature::new(5, 8);
    song(
        3,
        4,
        vec![
            section(
                'A',
                vec![
                    first,
                    bar(vec![chord("C", "h7", 1), chord("F", "7b9b13", 3)]),
                    coda,
                    last,
                    ending_1,
                    ending_2,
                ],
            ),
            section('B', vec![b_first, bar(vec![chord("E", "7alt", 1)])]),
        ],
    )
}

#[test]
fn a_dense_chart_prints_nothing_over_anything_else() {
    assert_no_overlap(&dense_chart());
}

fn number_after(line: &str, key: &str) -> Option<f32> {
    let rest = line.split_once(key)?.1;
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))?;
    rest[..end].parse().ok()
}

#[test]
fn chords_and_notes_hold_a_viewer_font_to_the_width_they_were_given() {
    let chart = dense_chart();
    let shown = render_svg(&chart, &RenderOptions::default());
    let mut before: Option<(f32, f32)> = None;
    let mut held = 0;
    for line in shown
        .lines()
        .filter(|l| l.contains("class=\"chord\"") || l.contains("class=\"staff-text\""))
    {
        assert!(
            line.contains(" lengthAdjust=\"spacingAndGlyphs\""),
            "{line}"
        );
        let x = number_after(line, " x=\"").expect("x");
        let y = number_after(line, " y=\"").expect("y");
        let length = number_after(line, " textLength=\"").expect("textLength");
        let scale = number_after(line, " scale(").unwrap_or(1.0);
        if let Some((row, end)) = before {
            assert!(row != y || end <= x, "{end} runs into {line}");
        }
        before = Some((y, x + length * scale));
        held += 1;
    }
    assert!(held > 10, "{shown}");
    assert!(!svg_document(&chart, Fonts::Bundled).contains("textLength"));
}

#[test]
fn a_chord_ending_in_a_stacked_quality_is_as_wide_as_the_text_advances() {
    let svg = render_svg(
        &song(
            4,
            4,
            vec![section('A', vec![bar(vec![chord("F", "7b13b9", 1)])])],
        ),
        &RenderOptions::default(),
    );
    let line = svg
        .lines()
        .find(|l| l.contains("class=\"chord\""))
        .expect("a chord");
    let length = number_after(line, " textLength=\"").expect("textLength");
    let advance = text_width("F", Face::Chord, 32) + text_width("\u{266D}9", Face::Chord, 13);
    assert!((length - advance).abs() <= 1.0, "{length} {advance} {line}");
}

#[test]
fn a_note_stays_clear_of_the_meter_change_below_it() {
    let plain = || bar(vec![chord("C", "^7", 1)]);
    let mut noted = plain();
    noted.symbol = Some(MusicalSymbol::DaCapo(JumpTarget::AlCoda));
    noted.staff_texts = vec![StaffText::plain("D.C. al Coda")];
    let mut changed = plain();
    changed.time_signature = TimeSignature::new(4, 4);
    assert_no_overlap(&song(
        3,
        4,
        vec![section(
            'A',
            vec![
                plain(),
                plain(),
                noted,
                plain(),
                plain(),
                plain(),
                changed,
                plain(),
            ],
        )],
    ));
}

#[test]
fn crowded_bars_keep_every_mark_apart() {
    let wide = || {
        vec![
            over("F#", "-7b5", "C#", 1),
            over("Bb", "7b9b13", "Db", 2),
            over("Eb", "^13b5", "Gb", 3),
            over("Ab", "7b9b13", "Eb", 4),
        ]
    };
    let mut opened = bar(wide());
    opened.start = BarLine::OpenRepeat;
    opened.ending = Ending::new(1);
    opened.symbol = Some(MusicalSymbol::DaCapo(JumpTarget::AlCoda));
    opened.staff_texts = vec![
        StaffText::raised("a very long raised caption that cannot fit", 74),
        StaffText::raised("halfway up", 37),
        StaffText::plain("a very long caption under the bar that cannot fit either"),
        StaffText::repeat_count(8).unwrap(),
        StaffText::raised("at the bottom", 0),
    ];
    let mut closed = bar(vec![chord("G", "7b9b13", 1), chord("C", "7b9b13", 4)]);
    closed.end = BarLine::CloseRepeat;
    closed.symbol = Some(MusicalSymbol::Coda);
    let mut reopened = bar(wide());
    reopened.start = BarLine::OpenRepeat;
    reopened.time_signature = TimeSignature::new(12, 8);
    reopened.end = BarLine::CloseRepeat;
    let mut named = Section::new(SectionLabel::Custom("Chorus".into()));
    named.bars = vec![opened, closed, reopened, bar(wide())];
    let mut second = bar(wide());
    second.ending = Some(Ending::Untitled);
    second.end = BarLine::Double;
    assert_no_overlap(&song(4, 4, vec![named, section('B', vec![second])]));
}

#[test]
fn a_long_chart_with_marks_stays_on_the_page() {
    let bars = || {
        (0..8)
            .map(|i| {
                let mut built = bar(vec![chord("C", "^7", 1)]);
                if i % 4 == 0 {
                    built.symbol = Some(MusicalSymbol::Segno);
                }
                built
            })
            .collect()
    };
    let sections = ['A', 'B', 'C', 'D', 'E'].map(|label| section(label, bars()));
    assert_no_overlap(&song(4, 4, sections.to_vec()));
}

#[test]
fn a_quality_with_two_alterations_prints_no_separator() {
    let svg = render_svg(
        &song(
            4,
            4,
            vec![section('A', vec![bar(vec![chord("F", "7b9b13", 1)])])],
        ),
        &RenderOptions::default(),
    );
    assert!(!svg.contains('|'), "{svg}");
    assert!(svg.contains(">7\u{266D}9</tspan>"), "{svg}");
    assert!(svg.contains(">\u{266D}13</tspan>"), "{svg}");
}

#[test]
fn estimated_widths_cover_the_glyphs_the_fonts_draw() {
    for (text, face, family, weight, style) in [
        (
            "F\u{266F}\u{2212}7\u{266D}5/C\u{266F}",
            Face::Chord,
            "Roboto, sans-serif",
            700,
            "normal",
        ),
        (
            "\u{0394}9\u{266F}11 \u{00F8}7 \u{00B0}7 sus4 +",
            Face::Chord,
            "Roboto, sans-serif",
            700,
            "normal",
        ),
        (
            "D.C. al 2nd End. \u{591C}\u{7A7A}",
            Face::Note,
            "serif",
            400,
            "italic",
        ),
        ("12.", Face::Label, "sans-serif", 400, "normal"),
    ] {
        let svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{PAGE_WIDTH}\" \
height=\"{PAGE_HEIGHT}\"><text x=\"10\" y=\"100\" font-family=\"{family}\" \
font-weight=\"{weight}\" font-style=\"{style}\" font-size=\"100\">{text}</text></svg>"
        );
        let tree = usvg::Tree::from_str(&svg, &usvg_options()).expect("valid SVG");
        let mut rect = None;
        ink(tree.root(), &mut rect);
        let (left, _, right, _) = rect.expect("text drawn");
        let drawn_width = right - left;
        let estimate = text_width(text, face, 100);
        assert!(
            drawn_width <= estimate * 1.02 + 3.0 && estimate <= drawn_width * 1.2,
            "{text}: estimated {estimate}, drawn {drawn_width}"
        );
    }
}
