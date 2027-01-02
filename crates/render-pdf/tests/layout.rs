use chordsketch_chordpro::{RenderOptions, RenderResult, parse};

const RIGHT_EDGE: f32 = 595.0 - 56.0;

#[derive(Debug)]
struct Run {
    x: f32,
    y: f32,
    text: String,
}

fn render_parsed(input: &str) -> RenderResult<Vec<u8>> {
    let songs = [parse(input).unwrap()];
    chordsketch_render_pdf::render_songs(&songs, &RenderOptions::new())
}

fn render(input: &str) -> Vec<u8> {
    render_parsed(input).output
}

fn runs(pdf: &[u8]) -> Vec<Run> {
    let content = String::from_utf8_lossy(pdf);
    let lines: Vec<&str> = content.lines().collect();
    lines
        .windows(2)
        .filter_map(|pair| {
            let mut position = pair[0].strip_suffix(" Td")?.split(' ');
            let x = position.next()?.parse().ok()?;
            let y = position.next()?.parse().ok()?;
            let text = pair[1].strip_prefix('(')?.strip_suffix(") Tj")?.to_string();
            Some(Run { x, y, text })
        })
        .collect()
}

fn find<'a>(runs: &'a [Run], text: &str) -> &'a Run {
    runs.iter()
        .find(|run| run.text == text)
        .unwrap_or_else(|| panic!("no run {text:?} in {runs:?}"))
}

fn width_of_a_and_spaces(text: &str) -> f32 {
    text.chars()
        .map(|c| if c == ' ' { 0.278 } else { 0.556 } * 11.0)
        .sum()
}

fn assert_inside(runs: &[Run], right_edge: f32) {
    for run in runs {
        let end = run.x + width_of_a_and_spaces(run.text.trim_end());
        assert!(end <= right_edge + 0.01, "{run:?} ends at {end}");
    }
}

fn count_words(runs: &[Run], word: &str) -> usize {
    runs.iter()
        .flat_map(|run| run.text.split_whitespace())
        .filter(|w| *w == word)
        .count()
}

#[test]
fn a_chord_wider_than_its_syllable_keeps_the_next_lyrics_under_the_next_chord() {
    let runs = runs(&render("[Cmaj7]I [F#m7b5]am [Dm7]a [G7sus4]boy [C]end"));
    for (chord, lyric) in [
        ("Cmaj7", "I "),
        ("Dm7", "a "),
        ("G7sus4", "boy "),
        ("C", "end"),
    ] {
        assert_eq!(find(&runs, chord).x, find(&runs, lyric).x, "{chord}");
    }
}

#[test]
fn a_line_wider_than_the_page_wraps_between_words() {
    let line = ["aaaa"; 60].join(" ");
    let runs = runs(&render(&line));
    assert_eq!(count_words(&runs, "aaaa"), 60, "{runs:?}");
    assert_inside(&runs, RIGHT_EDGE);
}

#[test]
fn a_wrapped_chord_line_moves_each_chord_with_its_word() {
    let line = "[C]aaaa ".repeat(40);
    let runs = runs(&render(&line));
    assert_eq!(count_words(&runs, "aaaa"), 40, "{runs:?}");
    assert_inside(&runs, RIGHT_EDGE);
    let chords: Vec<&Run> = runs.iter().filter(|r| r.text == "C").collect();
    assert_eq!(chords.len(), 40);
    for chord in chords {
        assert!(
            runs.iter()
                .any(|r| r.text.starts_with("aaaa") && r.x == chord.x && r.y < chord.y),
            "no lyrics under {chord:?}"
        );
    }
}

#[test]
fn a_word_split_by_a_chord_is_not_broken_at_the_chord() {
    let line = format!("{} aaaaaa[G]aaaaaa", ["aaaa"; 14].join(" "));
    let runs = runs(&render(&line));
    let head = find(&runs, "aaaaaa");
    let tail = runs.iter().rfind(|r| r.text == "aaaaaa").unwrap();
    assert_eq!(head.y, tail.y, "{runs:?}");
    assert_inside(&runs, RIGHT_EDGE);
}

#[test]
fn a_word_wider_than_the_page_is_split_without_losing_characters() {
    let runs = runs(&render(&"a".repeat(200)));
    let total: usize = runs.iter().map(|r| r.text.len()).sum();
    assert_eq!(total, 200, "{runs:?}");
    assert_inside(&runs, RIGHT_EDGE);
}

#[test]
fn a_long_line_in_two_columns_wraps_at_the_column_width() {
    let line = ["aaaa"; 30].join(" ");
    let runs = runs(&render(&format!("{{columns: 2}}\n{line}")));
    let column_width = (595.0 - 112.0 - 20.0) / 2.0;
    assert_eq!(count_words(&runs, "aaaa"), 30, "{runs:?}");
    assert_inside(&runs, 56.0 + column_width);
}

#[test]
fn long_comments_and_titles_wrap_inside_the_page() {
    let words = ["aaaa"; 40].join(" ");
    let runs = runs(&render(&format!(
        "{{title: {words}}}\n{{comment: {words}}}"
    )));
    assert_eq!(count_words(&runs, "aaaa"), 80, "{runs:?}");
    for run in &runs {
        assert!(run.text.len() < 130, "not wrapped: {run:?}");
    }
}

fn warnings(input: &str) -> Vec<(String, Option<usize>, String)> {
    render_parsed(input)
        .warnings
        .into_iter()
        .map(|w| {
            (
                w.kind.as_str().to_string(),
                w.position.map(|p| p.line),
                w.message,
            )
        })
        .collect()
}

#[test]
fn a_tab_character_is_expanded_to_the_next_tab_stop() {
    let pdf = render("{start_of_tab}\ne|\t3\n{end_of_tab}");
    assert!(!pdf.contains(&b'\t'));
    assert!(String::from_utf8_lossy(&pdf).contains("(e|      3) Tj"));
}

#[test]
fn a_character_no_font_can_draw_is_reported_with_its_line() {
    let warnings = warnings("{title: T}\nHello \u{1F600}");
    assert!(
        warnings
            .iter()
            .any(|(kind, line, message)| kind == "missing-glyph"
                && *line == Some(2)
                && message.contains("U+1F600")),
        "{warnings:?}"
    );
}

#[test]
fn an_image_that_cannot_be_drawn_is_reported_with_its_line() {
    for (input, expected) in [
        ("{image: src=no-such-file.jpg}", "unreadable-image"),
        ("{image: \"no-such-file.jpg\"}", "unreadable-image"),
        ("{image: src=../outside.jpg}", "rejected-image"),
        ("{image: src=notes.gif}", "unreadable-image"),
    ] {
        let warnings = warnings(input);
        assert!(
            warnings
                .iter()
                .any(|(kind, line, _)| kind == expected && *line == Some(1)),
            "{input}: {warnings:?}"
        );
    }
}

#[test]
fn an_unterminated_block_keeps_the_rest_of_the_song_and_is_reported() {
    for name in ["svg", "abc", "ly", "musicxml", "textblock"] {
        let input = format!("{{start_of_{name}}}\nfirst\n[C]after");
        let text: String = runs(&render(&input))
            .iter()
            .map(|run| run.text.as_str())
            .collect();
        assert!(text.contains("after"), "{name}: {text:?}");
        let warnings = warnings(&input);
        assert!(
            warnings
                .iter()
                .any(|(kind, line, _)| kind == "unclosed-section" && *line == Some(1)),
            "{name}: {warnings:?}"
        );
    }
}

#[test]
fn accented_lyrics_advance_by_their_helvetica_widths() {
    let runs = runs(&render(
        "[C]\u{E9}\u{E9}\u{E9}\u{E9}\u{E9}\u{E9}\u{E9}\u{E9}[G]end",
    ));
    let x: Vec<f32> = runs
        .iter()
        .filter(|run| run.text == "end" || run.text == "G")
        .map(|run| run.x)
        .collect();
    assert_eq!(x.len(), 2, "{runs:?}");
    for x in x {
        assert!((x - (56.0 + 8.0 * 0.556 * 11.0)).abs() < 0.05, "{runs:?}");
    }
}
