use super::test_support::render_song;
use super::*;

#[test]
fn pdf_title_hex_string_encodes_ascii_with_bom() {
    assert_eq!(pdf_title_hex_string("AB"), "<FEFF00410042>");
}

#[test]
fn pdf_title_hex_string_encodes_bmp_codepoints() {
    // U+65E5 日 + U+672C 本 → UTF-16BE 65E5 672C
    assert_eq!(pdf_title_hex_string("日本"), "<FEFF65E5672C>");
}

#[test]
fn pdf_title_hex_string_encodes_supplementary_plane_with_surrogate_pair() {
    // U+1F3B5 🎵 → high surrogate D83C, low surrogate DFB5
    assert_eq!(pdf_title_hex_string("🎵"), "<FEFFD83CDFB5>");
}

#[test]
fn render_song_emits_info_title_for_titled_song() {
    let input = "{title: Hello}\n\nHello world\n";
    let song = chordsketch_chordpro::parse(input).expect("parse");
    let pdf = render_song(&song);
    let s = String::from_utf8_lossy(&pdf);
    // /Info reference in trailer.
    assert!(
        s.contains("/Info "),
        "trailer should reference /Info when {{title}} is set; got: {s}"
    );
    // /Title hex literal with UTF-16BE BOM + ASCII codepoints of "Hello".
    // The hex case is pinned uppercase by `pdf_title_hex_string`'s
    // `{cp:04X}` formatter; if that ever changes, this assertion will
    // fail loudly rather than drift silently.
    assert!(
        s.contains("<FEFF00480065006C006C006F>"),
        "PDF should contain UTF-16BE-encoded title bytes; got: {s}"
    );
}

#[test]
fn set_doc_title_caps_oversized_input() {
    let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
    // Build a title 100x larger than the cap.
    let big = "A".repeat(PdfDocument::MAX_TITLE_CHARS * 100);
    doc.set_doc_title(Some(&big));
    let stored = doc.doc_title.expect("title should be stored");
    assert_eq!(
        stored.chars().count(),
        PdfDocument::MAX_TITLE_CHARS,
        "oversized title must be truncated to MAX_TITLE_CHARS"
    );
    // Hex output is bounded too: 5 (BOM literal) + 4*N + 1 (closing >).
    let hex = pdf_title_hex_string(&stored);
    let expected_max = 5 + 4 * PdfDocument::MAX_TITLE_CHARS + 1;
    assert!(
        hex.len() <= expected_max,
        "hex literal must be bounded; got {} bytes, max {expected_max}",
        hex.len()
    );
}

#[test]
fn set_doc_title_passes_through_at_cap_and_truncates_one_over() {
    let mut at_cap = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
    at_cap.set_doc_title(Some(&"A".repeat(PdfDocument::MAX_TITLE_CHARS)));
    assert_eq!(
        at_cap.doc_title.as_deref().map(|s| s.chars().count()),
        Some(PdfDocument::MAX_TITLE_CHARS),
        "input exactly at cap must pass through unchanged"
    );

    let mut over_cap = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
    over_cap.set_doc_title(Some(&"A".repeat(PdfDocument::MAX_TITLE_CHARS + 1)));
    assert_eq!(
        over_cap.doc_title.as_deref().map(|s| s.chars().count()),
        Some(PdfDocument::MAX_TITLE_CHARS),
        "input one char over cap must truncate"
    );
}

#[test]
fn set_doc_title_truncates_at_char_boundary_for_multibyte_input() {
    let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
    // Each '日' is 3 bytes in UTF-8 but counts as 1 char.
    let big: String = "日".repeat(PdfDocument::MAX_TITLE_CHARS + 50);
    doc.set_doc_title(Some(&big));
    let stored = doc.doc_title.expect("title should be stored");
    assert_eq!(stored.chars().count(), PdfDocument::MAX_TITLE_CHARS);
    // The truncation must not split a multi-byte codepoint.
    assert!(
        stored.is_char_boundary(stored.len()),
        "truncation produced an invalid UTF-8 boundary"
    );
}

#[test]
fn set_doc_title_trims_leading_and_trailing_whitespace() {
    let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
    doc.set_doc_title(Some("   Hello World   "));
    assert_eq!(doc.doc_title.as_deref(), Some("Hello World"));
}

#[test]
fn render_song_omits_info_when_title_missing() {
    let input = "Just a lyric line\n";
    let song = chordsketch_chordpro::parse(input).expect("parse");
    let pdf = render_song(&song);
    let s = String::from_utf8_lossy(&pdf);
    assert!(
        !s.contains("/Info "),
        "no /Info should be emitted when {{title}} is absent"
    );
    assert!(
        !s.contains("/Title "),
        "no /Title should be emitted when {{title}} is absent"
    );
}

#[test]
fn render_song_omits_info_for_whitespace_only_title() {
    let input = "{title:    }\n\nbody\n";
    let song = chordsketch_chordpro::parse(input).expect("parse");
    let pdf = render_song(&song);
    let s = String::from_utf8_lossy(&pdf);
    assert!(
        !s.contains("/Info "),
        "whitespace-only title must normalise to no /Info"
    );
}

#[test]
fn render_songs_omits_info_for_multi_song_output() {
    // Two songs trigger the multi-song TOC path. There is no songbook
    // abstraction, so /Info must NOT default to the first song's title.
    let input = "{title: One}\n\nfirst body\n\n{new_song}\n{title: Two}\n\nsecond body\n";
    let songs = chordsketch_chordpro::parse_multi(input).expect("parse_multi");
    assert!(songs.len() >= 2, "expected multi-song parse");
    let pdf = render_songs(&songs, &RenderOptions::new()).output;
    let s = String::from_utf8_lossy(&pdf);
    assert!(
        !s.contains("/Info "),
        "multi-song render must not emit /Info; got trailer fragment: {s}"
    );
}
