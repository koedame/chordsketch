use super::*;

#[kani::proof]
#[kani::unwind(5)]
fn the_local_name_is_the_part_after_the_last_colon() {
    let bytes: [u8; 3] = kani::any();
    let len: usize = kani::any_where(|len: &usize| *len <= 3);
    let text = core::str::from_utf8(&bytes[..len]);
    kani::assume(text.is_ok());
    let name = text.unwrap();
    let local = local_name(name);
    let start = name.len() - local.len();
    let probe: usize = kani::any_where(|i: &usize| *i < 3);
    assert!(probe >= local.len() || local.as_bytes()[probe] != b':');
    assert!(start == 0 || name.as_bytes()[start - 1] == b':');
}

#[kani::proof]
fn a_control_character_is_never_allowed_from_a_reference() {
    let c: char = kani::any();
    let allowed = xml_char_allowed(c);
    assert_eq!(
        allowed,
        !(c < ' ' && !c.is_ascii_whitespace())
            && c != '\u{0C}'
            && c != '\u{FFFE}'
            && c != '\u{FFFF}'
    );
}
