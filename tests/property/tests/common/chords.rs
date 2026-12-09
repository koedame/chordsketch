//! Chord-name generator, shared by the tests that need one.

use proptest::prelude::*;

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
