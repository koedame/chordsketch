use std::path::Path;

use chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
use chordsketch_chordpro::{RenderError, RenderOptions, parse_multi};
use chordsketch_render_pdf::{render, render_songs};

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

    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("First"));
    assert!(content.contains("Second"));
}

#[test]
fn an_unreadable_line_is_reported_and_the_other_lines_are_rendered() {
    let result =
        render("before\n{unclosed\nafter\n", &RenderOptions::new()).expect("within the size limit");

    assert!(result.has_parse_errors());
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("(before)"));
    assert!(content.contains("(after)"));
    assert!(!content.contains("unclosed"));
}

#[test]
fn the_first_image_directory_applies_to_every_song_of_a_source() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("entry-points-image-dir");
    std::fs::create_dir_all(&dir).expect("create the image directory");
    std::fs::write(dir.join("picture.jpg"), minimal_jpeg()).expect("write the image");
    let input = "{image: picture.jpg}\n{new_song}\n{image: picture.jpg}\n";
    let songs = parse_multi(input).expect("parses");

    let from_source = render(input, &RenderOptions::new().with_image_dirs([dir.clone()]))
        .expect("within the size limit");
    let both = render_songs(
        &songs,
        &RenderOptions::new().with_image_dirs([dir.clone(), dir.clone()]),
    );
    let first_only = render_songs(&songs, &RenderOptions::new().with_image_dirs([dir]));

    assert_eq!(from_source.output, both.output);
    assert_ne!(from_source.output, first_only.output);
}

fn minimal_jpeg() -> Vec<u8> {
    let mut data = vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xC0, 0x00, 0x08, 0x08,
    ];
    data.extend_from_slice(&1u16.to_be_bytes());
    data.extend_from_slice(&1u16.to_be_bytes());
    data.push(3);
    data
}
