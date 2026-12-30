//! Which chord names the built-in voicings can draw faithfully.

use crate::chord::{ChordDetail, ChordQuality, parse_chord, plain_alterations};

const ADD_ONLY: [&str; 6] = ["add2", "add4", "add6", "add9", "add11", "add13"];

const MAJOR_SEVENTH_HEADS: [&str; 20] = [
    "maj13", "maj11", "maj9", "maj7", "Maj13", "Maj11", "Maj9", "Maj7", "M13", "M11", "M9", "M7",
    "Δ13", "Δ11", "Δ9", "Δ7", "^13", "^11", "^9", "^7",
];

const DIMINISHED_HEADS: [&str; 10] = ["ø7", "ø", "Ø7", "Ø", "h7", "h", "o7", "o", "º7", "º"];

const SIXTH_HEADS: [&str; 2] = ["6/9", "69"];

const NUMERIC_HEADS: [&str; 6] = ["7/9", "13", "11", "9", "7", "6"];

const SUSPENSIONS: [&str; 3] = ["sus2", "sus4", "sus"];

const FIFTHS: [&str; 2] = ["b5", "#5"];

const TENSIONS: [&str; 4] = ["b13", "#11", "b9", "#9"];

const PARENTHESISED: [&str; 11] = [
    "maj7", "M7", "b13", "13", "#11", "11", "b9", "#9", "9", "b5", "#5",
];

/// Whether `name` is a chord and every character of it contributes to the
/// tones the voicings are built from.
pub(crate) fn is_fully_read(name: &str) -> bool {
    parse_chord(name).is_some_and(|detail| extension_is_read(&detail))
}

fn extension_is_read(detail: &ChordDetail) -> bool {
    let Some(extension) = detail.extension.as_deref() else {
        return true;
    };
    let extension = plain_alterations(extension);
    let major = detail.quality == ChordQuality::Major;
    if (major && matches!(extension.as_str(), "5" | "maj"))
        || ADD_ONLY.contains(&extension.as_str())
    {
        return true;
    }

    let head = MAJOR_SEVENTH_HEADS
        .iter()
        .chain(&DIMINISHED_HEADS)
        .chain(&SIXTH_HEADS)
        .chain(&NUMERIC_HEADS)
        .find(|head| extension.starts_with(**head))
        .copied()
        .unwrap_or("");
    let sixth = head == "6" || SIXTH_HEADS.contains(&head);
    let seventh = matches!(head, "7" | "maj7" | "Maj7" | "M7" | "Δ7");

    let mut rest = &extension[head.len()..];
    while !rest.is_empty() {
        let token = SUSPENSIONS
            .iter()
            .chain(&FIFTHS)
            .copied()
            .chain(TENSIONS.iter().copied().filter(|_| !sixth))
            .chain(["alt"].into_iter().filter(|_| seventh))
            .chain(["add9", "add11", "add13"].into_iter().filter(|_| seventh))
            .chain(["add9"].into_iter().filter(|_| head == "6"))
            .find(|token| rest.starts_with(token));
        if let Some(token) = token {
            rest = &rest[token.len()..];
        } else if let Some((list, after)) = rest.strip_prefix('(').and_then(|r| r.split_once(')')) {
            let allowed = |item: &str| {
                let item = item.trim();
                PARENTHESISED.contains(&item) && (!sixth || item == "9")
            };
            if !list.split(',').all(allowed) {
                return false;
            }
            rest = after;
        } else {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_not_a_chord_is_not_read() {
        assert!(!is_fully_read("N.C."));
        assert!(!is_fully_read(""));
    }

    #[test]
    fn unicode_accidentals_in_the_extension_are_read() {
        assert!(is_fully_read("Cm7♭5"));
        assert!(is_fully_read("C7♯9"));
    }
}
