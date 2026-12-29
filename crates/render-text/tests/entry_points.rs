use chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
use chordsketch_chordpro::{RenderError, RenderOptions, parse_multi};
use chordsketch_render_text::{render, render_songs};

const TWO_SONGS: &str = "{title: First}\n[C]one\n{new_song}\n{title: Second}\n[G]two\n";

#[test]
fn a_source_and_its_parsed_songs_give_the_same_result() {
    let options = RenderOptions::new().with_transpose(2);

    let from_source = render(TWO_SONGS, &options).expect("within the size limit");
    let from_songs = render_songs(&parse_multi(TWO_SONGS).expect("parses"), &options);

    assert_eq!(from_source.output, from_songs.output);
    assert_eq!(from_source.warnings, from_songs.warnings);
}

#[test]
fn a_source_over_the_size_limit_is_an_error() {
    let input = "a".repeat(MAX_INPUT_BYTES + 1);

    let result = render(&input, &RenderOptions::new());

    assert!(matches!(result, Err(RenderError::InputTooLarge { .. })));
}

#[test]
fn no_songs_give_an_empty_output() {
    let result = render_songs(&[], &RenderOptions::new());

    assert!(result.output.is_empty());
    assert!(result.warnings.is_empty());
}

#[test]
fn every_song_of_a_source_is_rendered() {
    let result = render(TWO_SONGS, &RenderOptions::new()).expect("within the size limit");

    assert!(result.output.contains("First"));
    assert!(result.output.contains("Second"));
}

#[test]
fn an_unreadable_line_is_reported_and_the_other_lines_are_rendered() {
    let result =
        render("before\n{unclosed\nafter\n", &RenderOptions::new()).expect("within the size limit");

    assert!(result.has_parse_errors());
    assert_eq!(result.output, "before\nafter\n");
}

#[test]
fn trailing_blank_lines_of_a_song_leave_one_newline_at_the_end() {
    let result = render("words\n\n\n", &RenderOptions::new()).expect("within the size limit");

    assert_eq!(result.output, "words\n");
}
