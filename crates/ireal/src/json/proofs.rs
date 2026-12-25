use super::*;

#[kani::proof]
#[kani::unwind(5)]
fn the_lead_byte_gives_the_width_of_every_character() {
    let c: char = kani::any();
    let mut buffer = [0u8; 4];
    let width = c.encode_utf8(&mut buffer).len();
    assert_eq!(utf8_lead_width(buffer[0]), Some(width));
}

#[kani::proof]
fn a_continuation_byte_is_never_a_lead_byte() {
    let byte: u8 = kani::any();
    let width = utf8_lead_width(byte);
    if byte & 0b1100_0000 == 0b1000_0000 || byte >= 0b1111_1000 {
        assert_eq!(width, None);
    } else {
        assert!(matches!(width, Some(1..=4)));
    }
}
