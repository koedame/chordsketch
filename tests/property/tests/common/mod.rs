//! Generators shared by the property tests.
//!
//! The strategies are deliberately biased toward the characters the fixed
//! bugs hinged on (`{`, `}`, `|`, `/`, quotes, CR, multi-byte text) instead of
//! drawing uniformly from all of Unicode, where those characters almost never
//! appear together.

use proptest::prelude::*;
use proptest::test_runner::{Config, FileFailurePersistence};

/// The configuration every property block uses.
///
/// A failing input is written to a `<test file>.proptest-regressions` file
/// next to the test file that failed. Commit it with the fix: it replays the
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
            "<b>", "</b>", "<i>", "<span ", "\u{65E5}\u{672C}\u{8A9E}", "é", "😀", "\u{0301}", "\u{0}",
        ]).prop_map(str::to_owned),
        1 => any::<char>().prop_map(|c| c.to_string()),
    ];
    prop::collection::vec(piece, 0..40).prop_map(|v| v.concat())
}
