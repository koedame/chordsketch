//! Unit tests for AST constructors and equality.
//!
//! Per #2055 AC, the scaffold ships with coverage that exercises the
//! `new()` / `default()` / `triad()` / `natural()` / `on_beat()` /
//! `Ending::new()` / `TimeSignature::new()` constructors, asserts
//! that two AST trees built from equal inputs compare `Eq`, and that
//! the JSON debug output is byte-stable for a known input.

use chordsketch_ireal::{
    Accidental, Bar, BarChord, BarLine, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize,
    Ending, IrealSong, KeyMode, KeySignature, MusicalSymbol, Section, SectionLabel, TimeSignature,
    json::{FromJson, ToJson},
};

#[test]
fn empty_song_defaults() {
    let song = IrealSong::new();
    assert_eq!(song.title, "");
    assert!(song.composer.is_none());
    assert!(song.style.is_none());
    assert_eq!(song.key_signature, KeySignature::default());
    assert_eq!(song.time_signature, TimeSignature::default());
    assert!(song.tempo.is_none());
    assert_eq!(song.transpose, 0);
    assert!(song.sections.is_empty());
}

#[test]
fn default_key_is_c_major() {
    let key = KeySignature::default();
    assert_eq!(key.root, ChordRoot::natural('C').unwrap());
    assert_eq!(key.mode, KeyMode::Major);
}

#[test]
fn default_time_is_four_four() {
    let ts = TimeSignature::default();
    assert_eq!(ts.numerator(), 4);
    assert_eq!(ts.denominator(), 4);
}

#[test]
fn time_signature_rejects_invalid_inputs() {
    assert!(TimeSignature::new(0, 4).is_none());
    assert!(TimeSignature::new(13, 4).is_none());
    assert!(TimeSignature::new(4, 1).is_none());
    assert!(TimeSignature::new(4, 16).is_none());
    assert!(TimeSignature::new(4, 0).is_none());
    assert_eq!(TimeSignature::new(3, 4).unwrap().numerator(), 3);
    assert_eq!(TimeSignature::new(6, 8).unwrap().denominator(), 8);
    assert_eq!(TimeSignature::new(2, 2).unwrap().numerator(), 2);
}

#[test]
fn ending_new_rejects_zero_in_favour_of_untitled_variant() {
    // `Ending::new(0)` continues to return `None` — the
    // empty-label bracket case (spec `N0`) is expressed via the
    // dedicated [`Ending::Untitled`] variant, not by smuggling a
    // numeric zero through the numbered constructor.
    assert!(Ending::new(0).is_none());
    assert_eq!(Ending::new(1).unwrap().number(), Some(1));
    assert_eq!(Ending::new(2).unwrap().number(), Some(2));
    assert_eq!(Ending::new(255).unwrap().number(), Some(255));
    // Untitled bracket carries no digit; callers branch on the
    // `None` return to suppress the label.
    assert_eq!(Ending::Untitled.number(), None);
}

#[test]
fn beat_position_rejects_zero() {
    assert!(BeatPosition::on_beat(0).is_none());
    let p = BeatPosition::on_beat(2).unwrap();
    assert_eq!(p.beat.get(), 2);
    assert_eq!(p.subdivision, 0);
}

#[test]
fn chord_triad_has_no_bass() {
    let chord = Chord::triad(ChordRoot::natural('G').unwrap(), ChordQuality::Major);
    assert_eq!(chord.root.note(), 'G');
    assert_eq!(chord.root.accidental(), Accidental::Natural);
    assert!(chord.bass.is_none());
    assert_eq!(chord.quality, ChordQuality::Major);
}

#[test]
fn bar_default_has_single_barlines() {
    let bar = Bar::new();
    assert_eq!(bar.start, BarLine::Single);
    assert_eq!(bar.end, BarLine::Single);
    assert!(bar.chords.is_empty());
    assert!(bar.ending.is_none());
    assert!(bar.symbol.is_none());
}

#[test]
fn equality_is_structural() {
    // Two ASTs built from the same data compare equal. This is the
    // load-bearing property for golden tests in the follow-up
    // crates (#2052 / #2054 / #2058).
    let a = make_sample();
    let b = make_sample();
    assert_eq!(a, b);
}

#[test]
fn equality_distinguishes_chord_changes() {
    // Same input except the bass note differs — must compare unequal.
    let mut a = make_sample();
    let mut b = make_sample();
    if let Some(section) = b.sections.get_mut(0)
        && let Some(bar) = section.bars.get_mut(0)
        && let Some(bc) = bar.chords.get_mut(0)
    {
        bc.chord.bass = Some(ChordRoot::natural('G').unwrap());
    }
    assert_eq!(
        a.sections[0].bars[0].chords[0].chord.bass, None,
        "fixture invariant: original sample has no bass"
    );
    assert_ne!(a, b);
    a.sections[0].bars[0].chords[0].chord.bass = Some(ChordRoot::natural('G').unwrap());
    assert_eq!(a, b);
}

#[test]
fn section_label_variants_are_distinct() {
    assert_ne!(SectionLabel::Letter('A'), SectionLabel::Verse);
    assert_ne!(SectionLabel::Verse, SectionLabel::Intro);
    assert_ne!(
        SectionLabel::Custom("Pre-chorus".into()),
        SectionLabel::Custom("Bridge 2".into())
    );
    assert_eq!(SectionLabel::Letter('B'), SectionLabel::Letter('B'));
}

#[test]
fn json_serialization_is_byte_stable() {
    // Byte-stable JSON debug output is what golden-snapshot tests
    // in the follow-up crates rely on. If this assertion changes,
    // the module-level `json.rs` doc comment needs a refresh.
    let song = make_sample();
    let json = song.to_json_string();
    let expected = "{\
        \"title\":\"Sample Chart\",\
        \"composer\":\"Sample Composer\",\
        \"style\":\"Medium Swing\",\
        \"key_signature\":{\"root\":{\"note\":\"E\",\"accidental\":\"natural\"},\"mode\":\"minor\"},\
        \"time_signature\":{\"numerator\":4,\"denominator\":4},\
        \"tempo\":120,\
        \"transpose\":0,\
        \"sections\":[\
            {\
                \"label\":{\"kind\":\"letter\",\"value\":\"A\"},\
                \"bars\":[\
                    {\
                        \"start\":\"open_repeat\",\
                        \"end\":\"close_repeat\",\
                        \"chords\":[\
                            {\"chord\":{\"root\":{\"note\":\"C\",\"accidental\":\"natural\"},\"quality\":{\"kind\":\"minor7\"},\"bass\":null},\"position\":{\"beat\":1,\"subdivision\":0}}\
                        ],\
                        \"ending\":1,\
                        \"symbol\":\"segno\"\
                    }\
                ]\
            }\
        ]\
    }";
    assert_eq!(json, expected);
}

#[test]
fn json_round_trips_through_deserializer() {
    // The serializer + deserializer are AC-required to round-trip an
    // arbitrary AST. Asserting `parsed == original` catches every
    // class of mismatch in one assertion: missing fields, wrong
    // variants, incorrect numeric handling, lost optional `None`s.
    let song = make_sample();
    let json = song.to_json_string();
    let parsed = IrealSong::from_json_str(&json).expect("round-trip parse must succeed");
    assert_eq!(song, parsed);
}

#[test]
fn json_round_trip_handles_every_enum_variant() {
    // Walk every named enum variant once — variants that only fail to
    // round-trip in isolation (e.g. a missing `from_json` arm) would
    // otherwise hide behind whichever variant `make_sample` happens
    // to use.
    let mut song = IrealSong::new();
    song.title = "Variants".into();
    song.composer = None;
    song.key_signature = KeySignature {
        root: ChordRoot::new('F', Accidental::Sharp).unwrap(),
        mode: KeyMode::Minor,
    };
    song.time_signature = TimeSignature::new(6, 8).unwrap();
    song.tempo = Some(90);
    song.transpose = -3;
    let qualities = [
        ChordQuality::Major,
        ChordQuality::Minor,
        ChordQuality::Diminished,
        ChordQuality::Augmented,
        ChordQuality::Major7,
        ChordQuality::Minor7,
        ChordQuality::Dominant7,
        ChordQuality::HalfDiminished,
        ChordQuality::Diminished7,
        ChordQuality::Suspended2,
        ChordQuality::Suspended4,
        ChordQuality::Custom("7\u{266F}9".into()),
    ];
    let labels = [
        SectionLabel::Letter('A'),
        SectionLabel::Verse,
        SectionLabel::Intro,
        SectionLabel::Custom("Pre-chorus".into()),
    ];
    let symbols = [
        MusicalSymbol::Segno,
        MusicalSymbol::Coda,
        MusicalSymbol::DaCapo(chordsketch_ireal::JumpTarget::Unspecified),
        MusicalSymbol::DalSegno(chordsketch_ireal::JumpTarget::Unspecified),
        MusicalSymbol::Fine,
        MusicalSymbol::Fermata,
    ];
    let barlines = [
        BarLine::Single,
        BarLine::Double,
        BarLine::Final,
        BarLine::OpenRepeat,
        BarLine::CloseRepeat,
    ];
    // Cover every `StaffText` shape across the iteration so the
    // round-trip exercises plain / raised / repeat-count entries
    // (test-analyzer M1; the standalone `from_json_staff_text_*`
    // tests in `json_errors.rs` add the corresponding negative
    // coverage).
    let staff_text_variants: [Vec<chordsketch_ireal::StaffText>; 4] = [
        vec![],
        vec![chordsketch_ireal::StaffText::plain("plain caption")],
        vec![chordsketch_ireal::StaffText::raised("raised", 36)],
        vec![chordsketch_ireal::StaffText::repeat_count(8).expect("8 is non-zero")],
    ];
    for (i, quality) in qualities.iter().enumerate() {
        let label = labels[i % labels.len()].clone();
        let symbol = symbols[i % symbols.len()];
        let start = barlines[i % barlines.len()];
        let end = barlines[(i + 1) % barlines.len()];
        let staff_texts = staff_text_variants[i % staff_text_variants.len()].clone();
        let bar = {
            let mut built = Bar::new();
            built.start = start;
            built.end = end;
            built.chords = vec![BarChord::played(
                {
                    let mut built = Chord::triad(ChordRoot::natural('A').unwrap(), quality.clone());
                    built.bass = Some(ChordRoot::new('D', Accidental::Flat).unwrap());
                    built
                },
                BeatPosition::on_beat(u8::try_from(i % 4 + 1).unwrap()).unwrap(),
                ChordSize::Default,
            )];
            built.ending = Ending::new(u8::try_from(i % 3 + 1).unwrap());
            built.symbol = Some(symbol);
            built.repeat_previous = false;
            built.no_chord = false;
            built.staff_texts = staff_texts;
            built.system_break_space = 0;
            built
        };
        song.sections.push({
            let mut built = Section::new(label);
            built.bars = vec![bar];
            built
        });
    }
    let json = song.to_json_string();
    let parsed = IrealSong::from_json_str(&json).expect("variant round-trip must succeed");
    assert_eq!(song, parsed);
}

#[test]
fn json_round_trip_handles_jump_target_variants() {
    // Locks the full JumpTarget variant set through the JSON
    // serializer + deserializer so that drift between
    // `ending_ordinal` (ast.rs) and the JSON suffix table (json.rs)
    // surfaces here. `json_round_trip_handles_every_enum_variant`
    // covers `DaCapo(Unspecified)` / `DalSegno(Unspecified)` only;
    // this test covers all four target variants for both families.
    use chordsketch_ireal::{JumpTarget, MusicalSymbol};
    let targets = [
        JumpTarget::Unspecified,
        JumpTarget::AlCoda,
        JumpTarget::AlFine,
        JumpTarget::AlEnding(std::num::NonZeroU8::new(1).unwrap()),
        JumpTarget::AlEnding(std::num::NonZeroU8::new(2).unwrap()),
        JumpTarget::AlEnding(std::num::NonZeroU8::new(3).unwrap()),
        // Overflow ordinal — exercises the generic `Nth` path.
        JumpTarget::AlEnding(std::num::NonZeroU8::new(11).unwrap()),
        JumpTarget::AlEnding(std::num::NonZeroU8::new(21).unwrap()),
    ];
    for target in targets {
        for symbol in [
            MusicalSymbol::DaCapo(target),
            MusicalSymbol::DalSegno(target),
        ] {
            let json = symbol.to_json_string();
            let parsed = MusicalSymbol::from_json_str(&json)
                .unwrap_or_else(|e| panic!("JSON round-trip failed for {symbol:?}: {e}"));
            assert_eq!(
                parsed, symbol,
                "JSON round-trip must be identity for {symbol:?} (JSON was {json})"
            );
        }
    }
}

#[test]
fn json_round_trip_handles_untitled_ending() {
    // Locks the spec `N0` ("no text Ending") case end to end through
    // the JSON serialiser + deserialiser. The serialiser emits the
    // sentinel `"ending": 0` and the deserialiser maps it back to
    // `Ending::Untitled`, distinct from `"ending": null` ("no ending
    // bracket at all") and from `"ending": <n>` (numbered bracket).
    let mut song = IrealSong::new();
    song.title = "N0 Round Trip".into();
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![{
            let mut built = Bar::new();
            built.ending = Some(Ending::Untitled);
            built
        }];
        built
    });
    let json = song.to_json_string();
    assert!(
        json.contains("\"ending\":0"),
        "Untitled ending must serialise as the `0` sentinel: {json}"
    );
    let parsed = IrealSong::from_json_str(&json).expect("Untitled round-trip must succeed");
    assert_eq!(parsed, song);
}

#[test]
fn json_rejects_malformed_input() {
    // The parser is intentionally strict — these are the failure
    // shapes a hand-written debug snapshot is most likely to drift
    // into. The deserializer is round-trip-only and rejecting drift
    // is the load-bearing property.
    assert!(IrealSong::from_json_str("").is_err());
    assert!(IrealSong::from_json_str("{").is_err());
    assert!(IrealSong::from_json_str("{}").is_err()); // missing fields
    assert!(IrealSong::from_json_str("null").is_err()); // wrong shape
    let bad_trailing_comma = "{\"title\":\"x\",}";
    assert!(IrealSong::from_json_str(bad_trailing_comma).is_err());
}

#[test]
fn json_escapes_special_characters() {
    let mut song = IrealSong::new();
    song.title = String::from("a\"b\\c\nd\te\x01f");
    let json = song.to_json_string();
    // Title field encodes the four standard escapes plus a ``
    // for the C0 control. The rest of the song is left at defaults.
    assert!(
        json.contains("\"title\":\"a\\\"b\\\\c\\nd\\te\\u0001f\""),
        "unexpected title encoding: {json}"
    );
    let parsed = IrealSong::from_json_str(&json).expect("escape round-trip must succeed");
    assert_eq!(parsed.title, song.title);
}

#[test]
fn musical_symbol_variants_are_distinct() {
    use chordsketch_ireal::JumpTarget;
    assert_ne!(MusicalSymbol::Segno, MusicalSymbol::Coda);
    assert_ne!(
        MusicalSymbol::DaCapo(JumpTarget::Unspecified),
        MusicalSymbol::DalSegno(JumpTarget::Unspecified)
    );
    assert_eq!(MusicalSymbol::Fine, MusicalSymbol::Fine);
    assert_ne!(MusicalSymbol::Fermata, MusicalSymbol::Fine);
    assert_ne!(MusicalSymbol::Fermata, MusicalSymbol::Segno);
    // The eleven JumpTarget combinations must all be distinct so
    // the AST never collapses spec phrases into each other (#2427).
    assert_ne!(
        MusicalSymbol::DaCapo(JumpTarget::Unspecified),
        MusicalSymbol::DaCapo(JumpTarget::AlCoda)
    );
    assert_ne!(
        MusicalSymbol::DaCapo(JumpTarget::AlCoda),
        MusicalSymbol::DaCapo(JumpTarget::AlFine)
    );
    let one = std::num::NonZeroU8::new(1).unwrap();
    let two = std::num::NonZeroU8::new(2).unwrap();
    assert_ne!(
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(one)),
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(two))
    );
}

#[test]
fn json_rejects_recursion_depth_overflow() {
    // Stack-overflow protection: deeply nested input is rejected with a
    // structured error rather than crashing the process. The cap is
    // documented as `MAX_DEPTH` (currently 128) — pick a depth above
    // that so the test fails when the cap is removed.
    let depth = chordsketch_ireal::json::MAX_DEPTH as usize + 16;
    let nested = "[".repeat(depth) + &"]".repeat(depth);
    let err = chordsketch_ireal::json::parse_json(&nested).expect_err("must reject deep nesting");
    assert!(err.message.contains("MAX_DEPTH"), "unexpected error: {err}");
}

#[test]
fn json_rejects_oversized_input() {
    // Inputs above `MAX_INPUT_BYTES` are rejected up-front, before any
    // parser allocation runs.
    let oversized = String::from("[") + &"0,".repeat(chordsketch_ireal::json::MAX_INPUT_BYTES);
    assert!(chordsketch_ireal::json::parse_json(&oversized).is_err());
}

#[test]
fn json_rejects_leading_zeros_and_negative_zero() {
    // RFC 8259 §6 forbids leading zeros. The serializer never emits
    // them, so accepting them would let hand-written snapshots round-
    // trip through paths the serializer cannot produce.
    assert!(chordsketch_ireal::json::parse_json("01").is_err());
    assert!(chordsketch_ireal::json::parse_json("-01").is_err());
    assert!(chordsketch_ireal::json::parse_json("-0").is_err());
    assert!(chordsketch_ireal::json::parse_json("0").is_ok());
    assert!(chordsketch_ireal::json::parse_json("10").is_ok());
}

#[test]
fn json_reads_surrogate_pair_escapes_and_rejects_unpaired_ones() {
    use chordsketch_ireal::json::{JsonValue, parse_json};
    assert_eq!(
        parse_json("\"a\\ud83c\\udfb8b\"").unwrap(),
        JsonValue::String("a\u{1F3B8}b".to_string())
    );
    for unpaired in [
        "\\uD800",
        "\\uDFFF",
        "\\uD83Cx",
        "\\uD83C\\u0041",
        "\\uD83C\\uD83C",
    ] {
        assert!(
            parse_json(&format!("\"{unpaired}\"")).is_err(),
            "{unpaired}"
        );
    }
}

#[test]
fn json_rejects_oversized_array() {
    let n = chordsketch_ireal::json::MAX_ARRAY_LEN + 1;
    let mut s = String::from("[");
    for i in 0..n {
        if i > 0 {
            s.push(',');
        }
        s.push('0');
    }
    s.push(']');
    // Rejected by MAX_ARRAY_LEN (the string fits within MAX_INPUT_BYTES at
    // current constants — both caps are independent rejection paths anyway).
    assert!(chordsketch_ireal::json::parse_json(&s).is_err());
}

#[test]
fn json_round_trip_rejects_out_of_range_transpose() {
    // Documented contract on `IrealSong.transpose` is `[-11, 11]`. The
    // deserializer enforces the contract so a hand-written snapshot
    // outside the range cannot land an invalid AST.
    let json = "{\
\"title\":\"\",\
\"composer\":null,\
\"style\":null,\
\"key_signature\":{\"root\":{\"note\":\"C\",\"accidental\":\"natural\"},\"mode\":\"major\"},\
\"time_signature\":{\"numerator\":4,\"denominator\":4},\
\"tempo\":null,\
\"transpose\":12,\
\"sections\":[]\
}";
    let err = IrealSong::from_json_str(json).expect_err("must reject transpose=12");
    assert!(err.message.contains("transpose"), "unexpected: {err}");
}

#[test]
fn json_round_trip_rejects_invalid_chord_root_note() {
    // `ChordRoot.note` is documented A..=G uppercase ASCII. A lowercase
    // letter or non-letter is a structural lie that must not survive a
    // round-trip.
    let json = "{\
\"title\":\"\",\
\"composer\":null,\
\"style\":null,\
\"key_signature\":{\"root\":{\"note\":\"x\",\"accidental\":\"natural\"},\"mode\":\"major\"},\
\"time_signature\":{\"numerator\":4,\"denominator\":4},\
\"tempo\":null,\
\"transpose\":0,\
\"sections\":[]\
}";
    let err = IrealSong::from_json_str(json).expect_err("must reject note='x'");
    assert!(err.message.contains("A..=G"), "unexpected: {err}");
}

#[test]
fn json_round_trip_rejects_zero_tempo() {
    // 0 BPM is meaningless; the serializer emits `null` for "no tempo
    // recorded" and never `0`.
    let json = "{\
\"title\":\"\",\
\"composer\":null,\
\"style\":null,\
\"key_signature\":{\"root\":{\"note\":\"C\",\"accidental\":\"natural\"},\"mode\":\"major\"},\
\"time_signature\":{\"numerator\":4,\"denominator\":4},\
\"tempo\":0,\
\"transpose\":0,\
\"sections\":[]\
}";
    let err = IrealSong::from_json_str(json).expect_err("must reject tempo=0");
    assert!(err.message.contains("tempo"), "unexpected: {err}");
}

#[test]
fn chord_root_is_only_constructible_for_the_letters_a_to_g() {
    for note in ['X', 'H', 'c', '<', ' '] {
        assert_eq!(ChordRoot::new(note, Accidental::Sharp), None, "{note:?}");
        assert_eq!(ChordRoot::natural(note), None, "{note:?}");
    }
    for note in 'A'..='G' {
        assert_eq!(ChordRoot::natural(note).map(|root| root.note()), Some(note));
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn make_sample() -> IrealSong {
    let chord = Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Minor7);
    let bar_chord = BarChord::played(chord, BeatPosition::on_beat(1).unwrap(), ChordSize::Default);
    let bar = {
        let mut built = Bar::new();
        built.start = BarLine::OpenRepeat;
        built.end = BarLine::CloseRepeat;
        built.chords = vec![bar_chord];
        built.ending = Ending::new(1);
        built.symbol = Some(MusicalSymbol::Segno);
        built.repeat_previous = false;
        built.no_chord = false;
        built.system_break_space = 0;
        built
    };
    let section = {
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![bar];
        built
    };
    {
        let mut built = IrealSong::new();
        built.title = String::from("Sample Chart");
        built.composer = Some(String::from("Sample Composer"));
        built.style = Some(String::from("Medium Swing"));
        built.key_signature = KeySignature {
            root: ChordRoot::natural('E').unwrap(),
            mode: KeyMode::Minor,
        };
        built.time_signature = TimeSignature::default();
        built.tempo = Some(120);
        built.transpose = 0;
        built.sections = vec![section];
        built
    }
}

// ---------------------------------------------------------------------------
// #2427: structured `JumpTarget` round-trip through JSON
// ---------------------------------------------------------------------------

/// Round-trips every recognised `JumpTarget` variant through the
/// full `IrealSong` JSON `ToJson` / `FromJson` pair (the bot-authored
/// `json_round_trip_handles_jump_target_variants` above tests the
/// `MusicalSymbol`-level round trip directly; this test wraps the
/// symbol inside a full song so the parent-object plumbing is also
/// exercised). Overflow ordinals (`AlEnding(11)`, `AlEnding(21)`,
/// `AlEnding(99)`, `AlEnding(255)`) lock the teen-exception and
/// 21+-recurrence branches of `ending_ordinal`.
#[test]
fn json_round_trip_handles_jump_target_variants_in_full_song() {
    use chordsketch_ireal::JumpTarget;
    let nz = |n: u8| std::num::NonZeroU8::new(n).expect("non-zero ordinal");
    let cases = [
        MusicalSymbol::DaCapo(JumpTarget::Unspecified),
        MusicalSymbol::DaCapo(JumpTarget::AlCoda),
        MusicalSymbol::DaCapo(JumpTarget::AlFine),
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(1))),
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(2))),
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(3))),
        MusicalSymbol::DalSegno(JumpTarget::Unspecified),
        MusicalSymbol::DalSegno(JumpTarget::AlCoda),
        MusicalSymbol::DalSegno(JumpTarget::AlFine),
        MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(1))),
        MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(2))),
        MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(3))),
        // Overflow ordinals — not in the spec's eleven phrases
        // but accepted by both the parser and JSON deserializer.
        // Locks the teen exception (11..=13 → "th") and the
        // 21+ recurrence (`st`/`nd`/`rd` reappear).
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(11))),
        MusicalSymbol::DaCapo(JumpTarget::AlEnding(nz(21))),
        MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(99))),
        MusicalSymbol::DalSegno(JumpTarget::AlEnding(nz(255))),
    ];
    for symbol in cases {
        let mut song = IrealSong::new();
        song.title = "JumpTarget JSON Round Trip".into();
        song.sections.push({
            let mut built = Section::new(SectionLabel::Letter('A'));
            built.bars = vec![{
                let mut built = Bar::new();
                built.symbol = Some(symbol);
                built
            }];
            built
        });
        let json = song.to_json_string();
        let parsed = IrealSong::from_json_str(&json)
            .unwrap_or_else(|e| panic!("JSON round-trip failed for {symbol:?}: {e:?}"));
        assert_eq!(
            parsed.sections[0].bars[0].symbol,
            Some(symbol),
            "JSON round-trip lost the JumpTarget for {symbol:?}"
        );
    }
}

/// Asserts each malformed JSON shape that `parse_jump_target` MUST
/// reject. Locks every error arm in `crates/ireal/src/json.rs`'s
/// `parse_jump_target` so a future refactor can't silently accept
/// adversarial input.
#[test]
fn json_rejects_malformed_jump_target() {
    // The JSON shape lives inside the `"symbol"` field. Construct
    // a minimum-shape song document with a hand-rolled symbol
    // string so each malformed case routes through `parse_jump_target`.
    let make_json = |symbol_str: &str| {
        format!(
            r#"{{"title":"T","composer":null,"style":null,"key_signature":{{"root":{{"note":"C","accidental":"natural"}},"mode":"major"}},"time_signature":{{"numerator":4,"denominator":4}},"tempo":null,"transpose":0,"sections":[{{"label":{{"kind":"letter","value":"A"}},"bars":[{{"start":"single","end":"single","chords":[],"ending":null,"symbol":"{symbol_str}"}}]}}]}}"#
        )
    };
    let cases = [
        // No `_end` suffix.
        "da_capo_al_1st",
        // No digit before suffix.
        "da_capo_al_th_end",
        // Suffix-number disagreement.
        "da_capo_al_2st_end",
        // Zero ordinal — violates NonZeroU8.
        "da_capo_al_0th_end",
        // Overflow u8.
        "da_capo_al_300th_end",
        // Empty `al_` target.
        "da_capo_al__end",
        // Unknown family.
        "fermata_al_coda",
    ];
    for s in cases {
        let json = make_json(s);
        let result = IrealSong::from_json_str(&json);
        assert!(
            result.is_err(),
            "malformed symbol `{s}` should fail but parsed: {result:?}"
        );
    }
}
