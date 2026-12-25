use super::*;

fn any_text<const N: usize>(bytes: &[u8; N]) -> &str {
    let len: usize = kani::any_where(|len: &usize| *len <= N);
    let text = core::str::from_utf8(&bytes[..len]);
    kani::assume(text.is_ok());
    text.unwrap()
}

#[kani::proof]
fn every_byte_is_recovered_from_its_two_hex_digits() {
    let byte: u8 = kani::any();
    let upper = b"0123456789ABCDEF";
    let lower = b"0123456789abcdef";
    let digits = if kani::any() { upper } else { lower };
    let high = hex_digit(digits[usize::from(byte >> 4)]).unwrap();
    let low = hex_digit(digits[usize::from(byte & 0x0F)]).unwrap();
    assert_eq!((high << 4) | low, byte);
}

#[kani::proof]
fn only_hex_digits_are_accepted_as_hex_digits() {
    let byte: u8 = kani::any();
    assert_eq!(hex_digit(byte).is_ok(), byte.is_ascii_hexdigit());
}

#[kani::proof]
#[kani::unwind(6)]
fn a_chord_token_ends_on_a_character_boundary_inside_the_input() {
    let bytes: [u8; 4] = kani::any();
    let input = any_text(&bytes);
    kani::assume(!input.is_empty());
    let end = consume_chord_token(input);
    assert!(end >= 1 && end <= input.len());
    assert!(input.is_char_boundary(end));
}

#[kani::proof]
#[kani::unwind(6)]
fn a_bass_slash_is_a_slash_that_is_not_between_two_digits() {
    let bytes: [u8; 4] = kani::any();
    let input = any_text(&bytes);
    let raw = input.as_bytes();
    let separates = |i: usize| {
        raw[i] == b'/'
            && !(i > 0
                && i + 1 < raw.len()
                && raw[i - 1].is_ascii_digit()
                && raw[i + 1].is_ascii_digit())
    };
    let probe: usize = kani::any_where(|i: &usize| *i < 4);
    match find_bass_slash(input) {
        Some(found) => {
            assert!(separates(found));
            assert!(probe >= found || !separates(probe));
        }
        None => assert!(probe >= raw.len() || !separates(probe)),
    }
}

#[kani::proof]
#[kani::unwind(6)]
fn the_chord_root_is_a_prefix_of_the_chord() {
    let bytes: [u8; 4] = kani::any();
    let input = any_text(&bytes);
    let root = chord_root_str(input);
    assert!(root.len() <= input.len());
    assert_eq!(root.is_empty(), input.is_empty());
}
