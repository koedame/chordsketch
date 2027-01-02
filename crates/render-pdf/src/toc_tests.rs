use super::test_support::render_song;
use super::*;

#[test]
fn test_toc_generated_for_multi_song() {
    let songs = chordsketch_chordpro::parse_multi(
        "{title: First}\nLyrics 1\n{new_song}\n{title: Second}\nLyrics 2",
    )
    .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Table of Contents"));
    assert!(content.contains("First"));
    assert!(content.contains("Second"));
}

#[test]
fn test_toc_not_generated_for_single_song() {
    let song = chordsketch_chordpro::parse("{title: Only Song}\nLyrics").unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(!content.contains("Table of Contents"));
}

#[test]
fn test_toc_page_numbers_present() {
    let songs = chordsketch_chordpro::parse_multi(
        "{title: Song A}\nA\n{new_song}\n{title: Song B}\nB\n{new_song}\n{title: Song C}\nC",
    )
    .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    let content = String::from_utf8_lossy(&bytes);
    // ToC is 1 page, then Song A=page 2, Song B=page 3, Song C=page 4
    assert!(content.contains("/Count 4"));
    assert!(content.contains("Table of Contents"));
}

#[test]
fn test_toc_valid_pdf_structure() {
    let songs = chordsketch_chordpro::parse_multi("{title: A}\nText\n{new_song}\n{title: B}\nText")
        .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_toc_with_custom_margins_produces_valid_pdf() {
    use chordsketch_chordpro::config::Config;
    let songs =
        chordsketch_chordpro::parse_multi("{title: Song A}\nA\n{new_song}\n{title: Song B}\nB")
            .unwrap();
    // Use large custom margins to exercise the from_config path in the ToC rebuild.
    let config = Config::parse(
            r#"{ "pdf": { "margintop": 100, "marginbottom": 100, "marginleft": 100, "marginright": 100 } }"#,
        )
        .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new().with_config(config)).output;
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Table of Contents"));
}

// -- adjacent dedup (R6.100.0, upstream commit 55398859, #2294) -------

#[test]
fn test_push_toc_entry_skips_adjacent_duplicate() {
    let mut entries = vec![("Song A".to_string(), 1)];
    push_toc_entry(&mut entries, "Song A".to_string(), 1);
    assert_eq!(entries, vec![("Song A".to_string(), 1)]);
}

#[test]
fn test_push_toc_entry_keeps_different_page() {
    let mut entries = vec![("Song A".to_string(), 1)];
    push_toc_entry(&mut entries, "Song A".to_string(), 2);
    assert_eq!(
        entries,
        vec![("Song A".to_string(), 1), ("Song A".to_string(), 2)]
    );
}

#[test]
fn test_push_toc_entry_keeps_different_title() {
    let mut entries = vec![("Song A".to_string(), 1)];
    push_toc_entry(&mut entries, "Song B".to_string(), 1);
    assert_eq!(
        entries,
        vec![("Song A".to_string(), 1), ("Song B".to_string(), 1)]
    );
}

#[test]
fn test_push_toc_entry_dedup_is_adjacent_only() {
    // Upstream uses `%prev = ()` reset on section breaks and only stores
    // the immediately preceding entry. Non-adjacent repeats MUST NOT be
    // deduped.
    let mut entries = vec![("Song A".to_string(), 1), ("Song B".to_string(), 2)];
    push_toc_entry(&mut entries, "Song A".to_string(), 1);
    assert_eq!(
        entries,
        vec![
            ("Song A".to_string(), 1),
            ("Song B".to_string(), 2),
            ("Song A".to_string(), 1),
        ],
        "adjacent-only dedup must keep non-adjacent repeats"
    );
}

#[test]
fn test_push_toc_entry_into_empty() {
    let mut entries: Vec<(String, usize)> = Vec::new();
    push_toc_entry(&mut entries, "Song A".to_string(), 1);
    assert_eq!(entries, vec![("Song A".to_string(), 1)]);
}

#[test]
fn test_toc_multi_song_cjk_includes_cid_font() {
    // Regression test for the HIGH finding: when CJK characters appear in body
    // pages of a multi-song document, render_songs_with_warnings must merge
    // body_doc.cid_glyphs into combined.cid_glyphs so that build_pdf() emits
    // the CID font objects. Without the merge, body pages reference /F5 but no
    // CID font dictionary is written, producing a corrupt PDF.
    let songs = chordsketch_chordpro::parse_multi(
        "{title: Song A}\nこんにちは\n{new_song}\n{title: Song B}\n日本語",
    )
    .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    let content = String::from_utf8_lossy(&bytes);
    // CID font chain must be present.
    assert!(
        content.contains("/Type /Font") && content.contains("/Subtype /Type0"),
        "multi-song CJK PDF must contain a Type0 CID font"
    );
    assert!(
        content.contains("Identity-H"),
        "multi-song CJK PDF must use Identity-H encoding"
    );
    assert!(
        content.contains("/ToUnicode"),
        "multi-song CJK PDF must contain a ToUnicode CMap"
    );
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}
