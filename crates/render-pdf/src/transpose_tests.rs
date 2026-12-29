use super::test_support::{render_song, render_song_with_transpose, render_song_with_warnings};
use super::*;

#[test]
fn test_transpose_directive_produces_pdf() {
    let input = "{transpose: 2}\n[G]Hello [C]world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    // Transposed chords should appear in the PDF content: G+2=A, C+2=D
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("(A)"));
    assert!(content.contains("(D)"));
}

#[test]
fn test_transpose_with_cli_offset() {
    let input = "{transpose: 2}\n[C]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song_with_transpose(&song, 3, &Config::defaults());
    // 2+3=5, C+5=F
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("(F)"));
}

/// Closes #2522 (sister-site to render-text + render-html): the
/// `Key:` inline marker in the PDF body MUST follow the active
/// transpose offset so it agrees with the chord lines. Tested via
/// substring search on the PDF content-stream bytes (the same
/// trick `test_transpose_with_cli_offset` uses one test up).
#[test]
fn test_inline_key_marker_follows_transpose() {
    let input = "{key: G}\n[G]hi [D]world";
    let song = chordsketch_chordpro::parse(input).unwrap();

    // No transpose: authored value preserved, canonicalised.
    let zero = render_song_with_transpose(&song, 0, &Config::defaults());
    let zero_content = String::from_utf8_lossy(&zero);
    assert!(
        zero_content.contains("Key: G major"),
        "no-transpose case must preserve authored `Key: G major`"
    );

    // +2 semitones: G → A.
    let up_two = render_song_with_transpose(&song, 2, &Config::defaults());
    let up_two_content = String::from_utf8_lossy(&up_two);
    assert!(
        up_two_content.contains("Key: A major"),
        "+2 transpose must surface `Key: A major` in PDF stream"
    );
    assert!(
        !up_two_content.contains("Key: G major"),
        "+2 transpose must NOT leave authored `Key: G major` in PDF stream"
    );

    // −3 semitones: G → E. Negative offsets must work
    // symmetrically with positive ones (all ASCII, safe to search
    // in the raw PDF stream).
    let down_three = render_song_with_transpose(&song, -3, &Config::defaults());
    let down_three_content = String::from_utf8_lossy(&down_three);
    assert!(
        down_three_content.contains("Key: E major"),
        "-3 transpose must surface `Key: E major` in PDF stream"
    );

    // Unparseable key falls back to the authored value. The PDF
    // builder embeds the full text "Key: Hidden" in the content
    // stream as ASCII, so a substring search is reliable here.
    let nonchord = chordsketch_chordpro::parse("{key: Hidden}\n[C]hi").unwrap();
    let nonchord_bytes = render_song_with_transpose(&nonchord, 2, &Config::defaults());
    let nonchord_content = String::from_utf8_lossy(&nonchord_bytes);
    assert!(
        nonchord_content.contains("Key: Hidden"),
        "unparseable key must fall back to authored value in PDF stream"
    );
}

/// Closes #2522 HIGH-2 (silent-failure audit): modal qualifiers and
/// slash-bass notes MUST be preserved when the inline `Key:` marker is
/// transposed. Per issue #2665 a malformed key (spelled-out `minor`, a
/// chord extension) is instead rendered verbatim and untransposed.
/// Sister-site to render-text and render-html.
#[test]
fn test_inline_key_marker_preserves_modal_extension_and_bass() {
    // Modal qualifier preserved.
    let modal = chordsketch_chordpro::parse("{key: C dorian}\n[C]hi").unwrap();
    let modal_out = render_song_with_transpose(&modal, 2, &Config::defaults());
    let modal_content = String::from_utf8_lossy(&modal_out);
    assert!(
        modal_content.contains("D dorian"),
        "modal qualifier must round-trip"
    );

    // Lenient: word `minor` is accepted and rendered in the
    // spelled-out canonical form, transposed — `Bb minor` at +2
    // → `C minor`. The authored verbatim `Bb minor` must NOT survive: the
    // transposed root is `C`, so the canonical-vs-verbatim distinction is
    // the root, not the word `minor` (which the canonical form now carries
    // too).
    let bb_minor = chordsketch_chordpro::parse("{key: Bb minor}\n[Bb]hi").unwrap();
    let bb_minor_out = render_song_with_transpose(&bb_minor, 2, &Config::defaults());
    let bb_minor_content = String::from_utf8_lossy(&bb_minor_out);
    assert!(
        bb_minor_content.contains("C minor") && !bb_minor_content.contains("Bb minor"),
        "lenient `Bb minor` must render canonical transposed `C minor` (not verbatim `Bb minor`)"
    );

    // Malformed: an extension on a key (`G7`) is rejected — renders verbatim.
    let seventh = chordsketch_chordpro::parse("{key: G7}\n[G]hi").unwrap();
    let seventh_out = render_song_with_transpose(&seventh, 2, &Config::defaults());
    let seventh_content = String::from_utf8_lossy(&seventh_out);
    assert!(
        seventh_content.contains("G7"),
        "extension-key `G7` must render verbatim, untransposed"
    );
}

#[test]
fn test_transpose_out_of_i8_range_emits_warning() {
    // 999 cannot be represented as i8; should fall back to 0 with a warning
    let input = "{transpose: 999}\n[G]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    // G + 0 transposition = G
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("(G)"), "chord should be untransposed");
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("\"999\"")),
        "expected warning about out-of-range value, got: {:?}",
        result.warnings
    );
}

#[test]
fn test_capo_subtracts_in_composition_with_cli_transpose() {
    // Composition rule: file + cli - capo. cli=+4 and
    // {capo: 2} compose to effective +2, so [C] renders as D.
    // Sister-site to render-text / render-html.
    let input = "{key: C}\n{capo: 2}\n[C]Hi";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song_with_transpose(&song, 4, &Config::defaults());
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("(D)"),
        "cli=+4, capo=2 must net +2 so [C] shifts to D, got PDF text stream"
    );
}

#[test]
fn test_capo_top_level_saturation_emits_warning() {
    // Sister-site to render-text / render-html. Top-level
    // `effective_transpose` saturation must surface a warning
    // (Finding 1).
    let input = "{capo: 5}\n[C]Hi";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, i8::MIN, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("exceeds i8 range") && w.message.contains("capo")),
        "expected top-level saturation warning citing capo, got: {:?}",
        result.warnings,
    );
}

#[test]
fn test_transpose_directive_with_capo_saturation_emits_warning() {
    // `file + cli - capo` overflows i8 — the
    // saturation arm rewired through `effective_transpose` must
    // surface a warning that cites the capo value alongside
    // the {transpose} value.
    let input = "{capo: 5}\n{transpose: 120}\n[C]Hi";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 20, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("exceeds i8 range")
                && w.message.contains("capo")
                && w.message.contains("120")),
        "expected saturation warning citing capo and 120, got: {:?}",
        result.warnings,
    );
}

#[test]
fn test_transpose_no_value_treated_as_zero() {
    // {transpose} with no value should silently reset to 0, no warning.
    let input = "{transpose}\n[G]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("(G)"), "chord should be untransposed");
    assert!(
        result.warnings.is_empty(),
        "missing {{transpose}} value should not emit a warning; got: {:?}",
        result.warnings
    );
}

#[test]
fn test_transpose_whitespace_value_treated_as_zero() {
    // {transpose:   } with whitespace-only value should silently reset to 0,
    // no warning emitted. The parser trims whitespace → Some(""), which the
    // Some("") arm converts to 0.
    let input = "{transpose:   }\n[G]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("(G)"), "chord should be untransposed");
    assert!(
        result.warnings.is_empty(),
        "whitespace-only {{transpose}} value should not emit a warning; got: {:?}",
        result.warnings
    );
}
