//! Generators shared by the property tests.
//!
//! The strategies are deliberately biased toward the characters the fixed
//! bugs hinged on (`{`, `}`, `|`, `/`, quotes, CR, multi-byte text) instead of
//! drawing uniformly from all of Unicode, where those characters almost never
//! appear together.
#![allow(dead_code)]

use proptest::prelude::*;
use proptest::test_runner::{Config, FileFailurePersistence};

/// The configuration every property block uses.
///
/// Failing inputs are written to `proptest-regressions/` next to this crate's
/// manifest (the default location needs a `lib.rs`, which an integration-test
/// crate does not have). Commit the files that appear there: they replay the
/// failing input before any new one is drawn.
pub fn config() -> Config {
    Config {
        failure_persistence: Some(Box::new(FileFailurePersistence::WithSource(
            "proptest-regressions",
        ))),
        ..Config::default()
    }
}

/// Arbitrary text, weighted toward ChordPro metacharacters and line breaks.
pub fn chordpro_text() -> impl Strategy<Value = String> {
    let piece = prop_oneof![
        8 => "[ -~]{0,6}",
        3 => prop::sample::select(vec![
            "{", "}", "[", "]", "|", ":", "/", "\"", "'", "=", "<", ">", "&", "#",
            "\n", "\r", "\r\n", "\t", " ", "{title: ", "{define: ", "{start_of_svg}",
            "{end_of_svg}", "{new_song}", "{transpose: ", "{key: ", "[C]", "[Am7/G]",
            "<b>", "</b>", "<i>", "<span ", "日本語", "é", "😀", "\u{0301}", "\u{0}",
        ]).prop_map(str::to_owned),
        1 => any::<char>().prop_map(|c| c.to_string()),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|v| v.concat())
}

/// A line terminator as it appears in files written on different platforms.
pub fn line_ending() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec!["\n", "\r\n", "\r"])
}

/// A well-formed chord name: root, accidental, quality, extension, optional bass.
pub fn chord_name() -> impl Strategy<Value = String> {
    (
        prop::sample::select(vec!["A", "B", "C", "D", "E", "F", "G"]),
        prop::sample::select(vec!["", "#", "b"]),
        prop::sample::select(vec![
            "", "m", "dim", "aug", "sus4", "sus2", "maj7", "m7", "7", "9", "add9", "6", "m7b5",
        ]),
        prop::option::of((
            prop::sample::select(vec!["A", "B", "C", "D", "E", "F", "G"]),
            prop::sample::select(vec!["", "#", "b"]),
        )),
    )
        .prop_map(|(root, acc, quality, bass)| {
            let mut s = format!("{root}{acc}{quality}");
            if let Some((b, a)) = bass {
                s.push('/');
                s.push_str(b);
                s.push_str(a);
            }
            s
        })
}
