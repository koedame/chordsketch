use super::*;

fn any_note() -> Note {
    match kani::any_where(|n: &u8| *n < 7) {
        0 => Note::C,
        1 => Note::D,
        2 => Note::E,
        3 => Note::F,
        4 => Note::G,
        5 => Note::A,
        _ => Note::B,
    }
}

fn any_accidental() -> Option<Accidental> {
    match kani::any_where(|n: &u8| *n < 3) {
        0 => None,
        1 => Some(Accidental::Sharp),
        _ => Some(Accidental::Flat),
    }
}

fn pitch(spelling: (Note, Option<Accidental>)) -> i16 {
    i16::from(note_to_semitone(spelling.0, spelling.1))
}

fn any_detail() -> ChordDetail {
    ChordDetail {
        root: any_note(),
        root_accidental: any_accidental(),
        quality: ChordQuality::Major,
        extension: None,
        bass_note: if kani::any() {
            Some((any_note(), any_accidental()))
        } else {
            None
        },
    }
}

fn assert_shifted(before: &ChordDetail, after: &ChordDetail, semitones: i8) {
    let shift = i16::from(semitones);
    let root = pitch((before.root, before.root_accidental));
    let new_root = pitch((after.root, after.root_accidental));
    assert_eq!(new_root, (root + shift).rem_euclid(12));
    match (before.bass_note, after.bass_note) {
        (None, None) => {}
        (Some(bass), Some(new_bass)) => {
            assert_eq!(pitch(new_bass), (pitch(bass) + shift).rem_euclid(12));
        }
        _ => panic!("the bass note appeared or disappeared"),
    }
}

#[kani::proof]
fn every_transposed_chord_moves_by_exactly_the_requested_interval() {
    let detail = any_detail();
    let semitones: i8 = kani::any();
    assert_shifted(&detail, &transpose_detail(&detail, semitones), semitones);
}

#[kani::proof]
fn forcing_the_spelling_does_not_change_the_pitch() {
    let detail = any_detail();
    let semitones: i8 = kani::any();
    let prefer_flat: bool = kani::any();
    let moved = transpose_detail_with_style(&detail, semitones, prefer_flat);
    assert_shifted(&detail, &moved, semitones);
    let unwanted = if prefer_flat {
        Accidental::Sharp
    } else {
        Accidental::Flat
    };
    assert!(moved.root_accidental != Some(unwanted));
}

#[kani::proof]
fn the_canonical_key_spelling_names_the_same_pitch_for_every_semitone() {
    let semitone: u8 = kani::any();
    let spelling = canonical_key_spelling_for_mode(semitone, kani::any());
    assert_eq!(pitch(spelling), i16::from(semitone % 12));
}

#[kani::proof]
fn combined_offsets_are_exact_or_clamped_and_flagged() {
    let (file, cli): (i8, i8) = (kani::any(), kani::any());
    let result = combine_transpose(file, cli);
    let exact = i16::from(file) + i16::from(cli);
    assert_eq!(result.saturated, exact != i16::from(result.offset));
    assert_eq!(i16::from(result.offset), exact.clamp(-128, 127));
}

#[kani::proof]
fn a_capo_lowers_the_offset_exactly_or_the_result_is_flagged() {
    let (file, cli): (i8, i8) = (kani::any(), kani::any());
    let capo: u8 = kani::any_where(|c: &u8| *c <= 24);
    let result = effective_transpose(file, cli, capo);
    let exact = i16::from(file) + i16::from(cli) - i16::from(capo);
    assert_eq!(result.saturated, exact != i16::from(result.offset));
    assert_eq!(i16::from(result.offset), exact.clamp(-128, 127));
}
