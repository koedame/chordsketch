//! Properties of the ChordPro parser, formatter and input scanners.
//!
//! Each property generalises a bug that was fixed with a single example. The
//! commit that fixed it is named next to the property.

#[path = "common/chords.rs"]
mod chords;
mod common;

use chords::chord_name;
use chordsketch_chordpro::{
    FormatOptions, ast::Song, format_chordpro, parse, parse_lenient, parse_multi,
    parse_multi_lenient,
};
use common::chordpro_text;
use proptest::prelude::*;

/// A line terminator as it appears in files written on different platforms.
pub fn line_ending() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["\n", "\r\n", "\r"])
}

proptest! {
    #![proptest_config(common::config())]

    /// Lenient parsing returns for every input; it never panics or hangs on
    /// malformed text. (Many fixed bugs were panics on one odd input: the
    /// unterminated quote in `{define}` — 3bdf1c12, 3b147e7b, c3de38b7 —
    /// grid lines without `|` — 7dc437c7.)
    #[test]
    fn parsing_arbitrary_text_leniently_never_panics(input in chordpro_text()) {
        let _ = parse_lenient(&input);
        let _ = parse_multi_lenient(&input);
    }

    /// Strict and lenient parsing agree on whether the input is acceptable.
    #[test]
    fn strict_parse_fails_exactly_when_lenient_parse_reports_errors(input in chordpro_text()) {
        let strict = parse(&input);
        let lenient = parse_lenient(&input);
        prop_assert_eq!(strict.is_ok(), lenient.errors.is_empty());
    }

    /// Every reported error position is 1-based (c653f73b: the input-size
    /// error was reported at line 0).
    #[test]
    fn error_positions_are_one_based(input in chordpro_text()) {
        for e in parse_lenient(&input).errors {
            prop_assert!(e.line() >= 1, "line {} in {:?}", e.line(), e.message);
            prop_assert!(e.column() >= 1, "column {} in {:?}", e.column(), e.message);
        }
    }

    /// The oversize-input error is positioned too, whatever the limit.
    #[test]
    fn oversize_input_error_is_positioned_at_one_based_line(extra in 1usize..64, limit in 1usize..64) {
        let input = "a".repeat(limit + extra);
        let options = {
let mut built = chordsketch_chordpro::ParseOptions::default();
built.max_input_size = limit;
built
};
        let err = chordsketch_chordpro::parse_with_options(&input, &options).unwrap_err();
        prop_assert!(err.line() >= 1 && err.column() >= 1);
    }

    /// Splitting a multi-song file does not depend on the line terminator
    /// (4493b6ba: a lone CR was not treated as a line break).
    #[test]
    fn song_count_does_not_depend_on_the_line_ending(
        titles in prop::collection::vec("[A-Za-z0-9 ]{1,12}", 1..5),
        eol in line_ending(),
    ) {
        let build = |sep: &str| -> String {
            titles
                .iter()
                .map(|t| format!("{{title: {t}}}{sep}[C]la{sep}"))
                .collect::<Vec<_>>()
                .join(&format!("{{new_song}}{sep}"))
        };
        let lf = parse_multi(&build("\n")).unwrap();
        let other = parse_multi(&build(eol)).unwrap();
        prop_assert_eq!(lf.len(), titles.len());
        prop_assert_eq!(other.len(), lf.len());
    }

    /// `{new_song: value}` with an argument still starts a new song
    /// (4493b6ba).
    #[test]
    fn new_song_with_a_value_still_splits(value in "[A-Za-z0-9 ]{0,12}", eol in line_ending()) {
        let input = format!("{{title: A}}{eol}x{eol}{{new_song: {value}}}{eol}{{title: B}}{eol}y{eol}");
        let songs = parse_multi(&input).unwrap();
        prop_assert_eq!(songs.len(), 2);
    }

    /// A line whose first character is `#` is a comment: it never changes
    /// what the rest of the file parses to (e1db361d, 240392ee).
    #[test]
    fn hash_comment_lines_do_not_change_the_song(
        body in prop::collection::vec("[A-Za-z]{1,10}", 1..6),
        comment in r"#([ -~]{0,19}[ -\[\]-~])?",
        at in 0usize..7,
    ) {
        let plain = body.join("\n");
        let mut with = body.clone();
        with.insert(at.min(with.len()), comment);
        let before = parse_lenient(&plain);
        let after = parse_lenient(&with.join("\n"));
        prop_assert_eq!(before.errors.len(), after.errors.len());
        let strip = |s: &Song| s.lines.iter()
            .filter(|l| !matches!(l, chordsketch_chordpro::ast::Line::SourceComment(_)))
            .count();
        prop_assert_eq!(strip(&before.song), strip(&after.song));
    }

    /// An unknown directive never aborts the parse and its value is kept in
    /// `custom` metadata (d9f2b273).
    #[test]
    fn unknown_directive_is_kept_as_custom_metadata(name in "x[a-z]{3,8}", value in "[A-Za-z0-9]{1,10}") {
        let song = parse_lenient(&format!("{{x_{name}: {value}}}\n")).song;
        let found = song.metadata.custom.iter().any(|(k, v)| k.contains(&name) && v == &value);
        prop_assert!(found, "custom = {:?}", song.metadata.custom);
    }

    /// The formatter is idempotent: formatting its own output changes
    /// nothing.
    #[test]
    fn formatting_is_idempotent(input in chordpro_text()) {
        let once = format_chordpro(&input, &FormatOptions::default());
        let twice = format_chordpro(&once, &FormatOptions::default());
        prop_assert_eq!(once, twice);
    }

    /// A chord written with a bracket in lyrics round-trips through the
    /// parser as the same text.
    #[test]
    fn bracketed_chords_keep_their_names(name in chord_name(), lyric in "[a-z ]{0,10}") {
        let song = parse(&format!("[{name}]{lyric}\n")).unwrap();
        let first = song.lines.iter().find_map(|l| match l {
            chordsketch_chordpro::ast::Line::Lyrics(l) => l.segments.first().cloned(),
            _ => None,
        }).expect("a lyrics line");
        prop_assert_eq!(first.chord.as_ref().map(|c| c.name().to_string()), Some(name));
        prop_assert_eq!(first.text(), lyric);
    }
}
