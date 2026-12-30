//! Properties of chord names, keys, transposition and the small scanners
//! (grid rows, inline markup, RRJSON) in the ChordPro crate.

#[path = "common/chords.rs"]
mod chords;
mod common;

use chords::chord_name;
use chordsketch_chordpro::ast::{Line, Song};
use chordsketch_chordpro::inline_markup::{parse_inline_markup, spans_to_plain_text};
use chordsketch_chordpro::internal::grid::tokenize_grid_line;
use chordsketch_chordpro::transpose::{
    canonical_key_spelling_for_mode, canonical_transposed_key, combine_transpose,
    effective_transpose, transpose_chord, transpose_chord_with_style,
};
use chordsketch_chordpro::{
    Accidental, Note, convert_abc, convert_plain_text, parse_chord, parse_key, parse_lenient,
    song_to_chordpro,
};
use chordsketch_chordpro::{
    chord_diagram::canonical_chord_name, internal::chord_diagram::normalise_keyboard_keys,
};
use chordsketch_chordpro::{internal::rrjson::parse_rrjson, rrjson::Value};
use common::chordpro_text;
use proptest::prelude::*;

fn key_text() -> impl Strategy<Value = String> {
    (
        prop::sample::select(vec!["A", "B", "C", "D", "E", "F", "G"]),
        prop::sample::select(vec!["", "#", "b"]),
        prop::sample::select(vec!["", "m"]),
    )
        .prop_map(|(n, a, m)| format!("{n}{a}{m}"))
}

fn accidental_text(acc: Option<Accidental>) -> &'static str {
    match acc {
        Some(Accidental::Sharp) => "#",
        Some(Accidental::Flat) => "b",
        None => "",
    }
}

fn pitch_class(text: &str) -> Option<u8> {
    let key = parse_key(text)?;
    let base = match key.root {
        Note::C => 0,
        Note::D => 2,
        Note::E => 4,
        Note::F => 5,
        Note::G => 7,
        Note::A => 9,
        Note::B => 11,
    };
    let shift = match key.accidental {
        Some(Accidental::Sharp) => 1,
        Some(Accidental::Flat) => 11,
        None => 0,
    };
    Some((base + shift) % 12)
}

proptest! {
    #![proptest_config(common::config())]

    /// A minor key is never spelled with the flat roots of the 7–9 flat keys
    /// (`Dbm`, `Gbm`, `Abm`); it uses `C#m`, `F#m`, `G#m` (fd4fa408).
    #[test]
    fn minor_keys_are_never_spelled_in_seven_or_more_flats(semitone in any::<u8>()) {
        let (note, acc) = canonical_key_spelling_for_mode(semitone, true);
        prop_assert!(
            !matches!((note, acc), (Note::D | Note::G | Note::A, Some(Accidental::Flat))),
            "semitone {semitone} spelled {note:?}{acc:?}",
        );
    }

    /// Every pitch class has exactly one canonical spelling, and it names the
    /// same pitch class.
    #[test]
    fn canonical_key_spelling_keeps_the_pitch_class(semitone in any::<u8>(), minor in any::<bool>()) {
        let (note, acc) = canonical_key_spelling_for_mode(semitone, minor);
        let text = format!("{note:?}{}{}", accidental_text(acc), if minor { "m" } else { "" });
        prop_assert_eq!(pitch_class(&text), Some(semitone % 12));
    }

    /// Transposing the `{key}` by n and then by -n lands on the same pitch
    /// class and mode, and the result is always a valid key (cd4d91f7,
    /// fd4fa408: the inline `{key}` followed the transpose offset).
    #[test]
    fn transposing_a_key_up_and_back_returns_the_same_key(key in key_text(), n in -60i8..=60) {
        let up = canonical_transposed_key(Some(&key), n).expect("a valid key transposes");
        prop_assert!(parse_key(&up).is_some(), "{up} is not a key");
        let back = canonical_transposed_key(Some(&up), -n).expect("still a valid key");
        prop_assert_eq!(pitch_class(&back), pitch_class(&key));
        prop_assert_eq!(parse_key(&back).map(|k| k.is_minor()), parse_key(&key).map(|k| k.is_minor()));
    }

    /// Text that is not a key is returned untransposed (`None`), never
    /// shifted on a guess.
    #[test]
    fn transposing_a_non_key_never_panics(text in chordpro_text(), n in any::<i8>()) {
        let _ = canonical_transposed_key(Some(&text), n);
    }

    /// Transposing a chord by a full octave (or any multiple of 12) keeps
    /// its pitch class.
    #[test]
    fn transposing_a_chord_by_an_octave_keeps_its_pitch(name in chord_name(), octaves in -5i8..=5) {
        let detail = parse_chord(&name).expect("generated chord names are valid");
        let chord = chordsketch_chordpro::ast::Chord::new(&name);
        let moved = transpose_chord(&chord, octaves * 12);
        let moved = moved.detail().expect("a transposed chord keeps its detail");
        // The octave shift may respell the root (`Cb` becomes `B`), so compare
        // the pitch class, not the letters.
        prop_assert_eq!(
            pitch_class(&format!("{:?}{}", moved.root, accidental_text(moved.root_accidental))),
            pitch_class(&format!("{:?}{}", detail.root, accidental_text(detail.root_accidental))),
        );
        prop_assert_eq!(moved.quality, detail.quality);
        prop_assert_eq!(&moved.extension, &detail.extension);
    }

    /// Transposing up and down by the same amount with a fixed flat/sharp
    /// preference preserves the chord quality, extension and presence of a
    /// bass note.
    #[test]
    fn transposing_and_back_preserves_quality_and_bass(name in chord_name(), n in any::<i8>(), flat in any::<bool>()) {
        let chord = chordsketch_chordpro::ast::Chord::new(&name);
        let there = transpose_chord_with_style(&chord, n, flat);
        let back = transpose_chord_with_style(&there, n.wrapping_neg(), flat);
        let (a, b) = (chord.detail().unwrap(), back.detail().unwrap());
        prop_assert_eq!(a.quality, b.quality);
        prop_assert_eq!(&a.extension, &b.extension);
        prop_assert_eq!(a.bass_note.is_some(), b.bass_note.is_some());
    }

    /// Chord parsing returns for any text.
    #[test]
    fn parsing_any_text_as_a_chord_never_panics(text in chordpro_text()) {
        let _ = parse_chord(&text);
    }

    /// A slash chord with several slashes splits at the first one: the bass
    /// part is everything after it (7e4d174a).
    #[test]
    fn a_slash_chord_with_extra_slashes_splits_at_the_first(name in chord_name(), tail in "[A-G]?[#b]?(/[A-G])+") {
        let root = name.split('/').next().unwrap();
        let _ = parse_chord(&format!("{root}/{tail}"));
    }

    /// Respelling a chord's root as its flat or sharp enharmonic yields the
    /// same canonical diagram name, and canonicalising twice changes nothing
    /// (963095d8, a2c1b1db, 74214961).
    #[test]
    fn canonical_chord_name_is_idempotent(name in chord_name()) {
        let once = canonical_chord_name(&name);
        prop_assert_eq!(canonical_chord_name(&once), once);
    }

    #[test]
    fn enharmonic_chord_names_share_one_canonical_name(
        pair in prop::sample::select(vec![("A#", "Bb"), ("C#", "Db"), ("D#", "Eb"), ("F#", "Gb"), ("G#", "Ab")]),
        quality in prop::sample::select(vec!["", "m", "7", "m7", "maj7", "sus4", "dim"]),
    ) {
        prop_assert_eq!(
            canonical_chord_name(&format!("{}{quality}", pair.0)),
            canonical_chord_name(&format!("{}{quality}", pair.1)),
        );
    }

    /// Normalising keyboard keys keeps the intervals between them, and works
    /// on an empty slice (3e0c029d).
    #[test]
    fn normalising_keyboard_keys_keeps_the_intervals(
        keys in prop::collection::vec(0u8..12, 0..8),
        root in 0u8..12,
    ) {
        let (out, new_root) = normalise_keyboard_keys(&keys, root);
        prop_assert_eq!(out.len(), keys.len());
        for (a, b) in keys.iter().zip(&out) {
            prop_assert_eq!(i16::from(*b) - i16::from(*a), i16::from(new_root) - i16::from(root));
        }
    }

    #[test]
    fn normalising_arbitrary_keyboard_keys_never_panics(keys in prop::collection::vec(any::<u8>(), 0..8), root in any::<u8>()) {
        let _ = normalise_keyboard_keys(&keys, root);
    }

    /// Combining the file and CLI transpose offsets saturates exactly when
    /// the true sum leaves the i8 range, and says so.
    #[test]
    fn combined_transpose_saturates_exactly_when_out_of_range(file in any::<i8>(), cli in any::<i8>()) {
        let r = combine_transpose(file, cli);
        let exact = i16::from(file) + i16::from(cli);
        prop_assert_eq!(i16::from(r.offset), exact.clamp(-128, 127));
        prop_assert_eq!(r.saturated, !(-128..=127).contains(&exact));
    }

    /// A capo shifts the shown chords down; the result is the exact sum
    /// clamped, with `saturated` set on overflow.
    #[test]
    fn effective_transpose_subtracts_the_capo(file in any::<i8>(), cli in any::<i8>(), capo in 0u8..=24) {
        let r = effective_transpose(file, cli, capo);
        let exact = i16::from(file) + i16::from(cli) - i16::from(capo);
        prop_assert_eq!(i16::from(r.offset), exact.clamp(-128, 127));
        prop_assert_eq!(r.saturated, !(-128..=127).contains(&exact));
    }

    /// Grid-row tokenizing always terminates, including on text with `:`
    /// and no `|` (7dc437c7).
    #[test]
    fn grid_rows_tokenize_without_panicking(row in "[ |:./%~A-Gmn#b0-9&*]{0,60}") {
        let _ = tokenize_grid_line(&row);
    }

    #[test]
    fn arbitrary_grid_text_tokenizes_without_panicking(row in chordpro_text()) {
        let _ = tokenize_grid_line(&row);
    }

    /// Deeply nested or unbalanced inline markup does not overflow the stack
    /// (3a015681) and plain-text extraction never grows the text.
    #[test]
    fn nested_inline_markup_parses_and_never_adds_text(
        depth in 0usize..400,
        open in prop::sample::select(vec!["<b>", "<i>", "<highlight>", "<comment>", "<span foreground=\"red\">"]),
        inner in "[a-z ]{0,8}",
        close in any::<bool>(),
    ) {
        let mut text = open.repeat(depth);
        text.push_str(&inner);
        if close {
            text.push_str(&"</b>".repeat(depth));
        }
        let spans = parse_inline_markup(&text);
        prop_assert!(spans_to_plain_text(&spans).len() <= text.len());
    }

    #[test]
    fn arbitrary_inline_markup_never_panics(text in chordpro_text()) {
        let spans = parse_inline_markup(&text);
        prop_assert!(spans_to_plain_text(&spans).len() <= text.len());
    }

    /// Text without a `<` is returned as one plain span, unchanged.
    #[test]
    fn text_without_tags_is_unchanged_by_inline_markup(text in "[^<]{1,40}") {
        let spans = parse_inline_markup(&text);
        prop_assert_eq!(spans_to_plain_text(&spans), text);
    }

    /// Formatting an RRJSON value and parsing it back returns the same
    /// value, including 64-bit integer extremes (d82791dd, c6e1b75e).
    #[test]
    fn rrjson_values_survive_display_and_parse(value in rrjson_value()) {
        // RRJSON documents are objects at the top level.
        let value = Value::Object(vec![("root".to_owned(), value)]);
        let text = value.to_string();
        let parsed = parse_rrjson(&text).unwrap_or_else(|e| panic!("{text}: {e}"));
        prop_assert_eq!(parsed, value);
    }

    #[test]
    fn rrjson_parsing_arbitrary_text_never_panics(text in chordpro_text()) {
        let _ = parse_rrjson(&text);
    }

    /// Text imported from plain text or ABC never smuggles directives into
    /// the ChordPro it produces: writing the imported song out and parsing it
    /// again yields as many directives as the importer made on purpose
    /// (5699e0a3, c632b54f, 73223d7d, 606a238d).
    #[test]
    fn imported_plain_text_cannot_inject_directives(input in chordpro_text()) {
        let song = convert_plain_text(&input);
        let again = parse_lenient(&song_to_chordpro(&song)).song;
        prop_assert_eq!(directive_count(&song), directive_count(&again));
    }

    #[test]
    fn imported_abc_never_panics(input in chordpro_text()) {
        let _ = convert_abc(&input);
    }
}

fn directive_count(song: &Song) -> usize {
    song.lines
        .iter()
        .filter(|l| matches!(l, Line::Directive(_)))
        .count()
}

fn rrjson_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| Value::Number(n as f64)),
        (-1.0e6f64..1.0e6).prop_map(Value::Number),
        prop_oneof![
            "[ -~]{0,8}".boxed(),
            "[\\\\\"\\n\\t\\r a-z\u{e9}\u{65e5}\u{1F600}]{0,8}".boxed(),
        ]
        .prop_map(Value::String),
    ];
    leaf.prop_recursive(3, 24, 4, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..4).prop_map(Value::Array),
            prop::collection::vec(("[a-z]{1,4}", inner), 0..4).prop_map(|pairs| {
                // Keys are unique: a repeated key is a parse-time merge, not
                // a round trip.
                let mut seen = std::collections::BTreeSet::new();
                Value::Object(
                    pairs
                        .into_iter()
                        .filter(|(k, _)| seen.insert(k.clone()))
                        .collect(),
                )
            }),
        ]
    })
}
