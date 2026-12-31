use super::test_support::render_song;
use super::*;

#[test]
fn test_new_page_directive_creates_two_pages() {
    let input = "{title: Test}\nPage one\n{new_page}\nPage two";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    // Should have /Count 2 in the Pages object
    assert!(content.contains("/Count 2"));
    assert!(content.contains("Page one"));
    assert!(content.contains("Page two"));
}

#[test]
fn test_new_physical_page_from_recto_inserts_blank() {
    // Page 1 (recto) -> {npp} -> blank page 2 (verso) -> page 3 (recto)
    let input = "Page one\n{new_physical_page}\nPage two";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("/Count 3"),
        "new_physical_page from recto should insert blank page to reach next recto"
    );
}

#[test]
fn test_new_physical_page_from_verso_no_extra_blank() {
    // Page 1 (recto) -> {np} -> page 2 (verso) -> {npp} -> page 3 (recto)
    let input = "Page one\n{new_page}\nPage two\n{new_physical_page}\nPage three";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("/Count 3"),
        "new_physical_page from verso should go directly to next recto (no extra blank)"
    );
}

#[test]
fn test_single_page_has_count_one() {
    let input = "{title: Short Song}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/Count 1"));
}

#[test]
fn test_automatic_page_break_for_long_content() {
    // Generate enough lines to overflow a single A4 page
    let mut lines = vec!["{title: Long Song}".to_string()];
    for i in 0..80 {
        lines.push(format!("[Am]Line number {i}"));
    }
    let input = lines.join("\n");
    let song = chordsketch_chordpro::parse(&input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Should have more than one page
    assert!(
        !content.contains("/Count 1"),
        "80 chord-lyrics lines should overflow one page"
    );
}

#[test]
fn test_multiple_new_page_directives() {
    let input = "Page 1\n{new_page}\nPage 2\n{new_page}\nPage 3";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/Count 3"));
}

#[test]
fn test_multipage_pdf_structure_valid() {
    let input = "First page\n{new_page}\nSecond page";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    // Verify both pages have content
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("First page"));
    assert!(content.contains("Second page"));
}

#[test]
fn test_page_count_method() {
    let mut doc = PdfDocument::new();
    assert_eq!(doc.page_count(), 1);
    doc.new_page();
    assert_eq!(doc.page_count(), 2);
    doc.new_page();
    assert_eq!(doc.page_count(), 3);
}

#[test]
fn test_new_page_respects_max_limit() {
    let mut doc = PdfDocument::new();
    // Already has 1 page; add MAX_PAGES more attempts.
    for _ in 0..MAX_PAGES {
        doc.new_page();
    }
    assert_eq!(doc.page_count(), MAX_PAGES);
}

#[test]
fn test_take_pages_preserves_invariant() {
    let mut doc = PdfDocument::new();
    doc.new_page();
    assert_eq!(doc.page_count(), 2);

    let taken = doc.take_pages();
    assert_eq!(taken.len(), 2);
    // Document is usable after take — invariant preserved.
    assert_eq!(doc.page_count(), 1);
    // current_page_mut must not panic.
    let _ = doc.current_page_mut();
}

#[test]
fn test_new_page_works_after_take_pages() {
    let mut doc = PdfDocument::new();
    let _ = doc.take_pages();
    doc.new_page();
    assert_eq!(doc.page_count(), 2);
}

#[test]
fn test_push_page_respects_max_limit() {
    let mut doc = PdfDocument::new();
    // Fill to MAX_PAGES via new_page.
    for _ in 1..MAX_PAGES {
        doc.new_page();
    }
    assert_eq!(doc.page_count(), MAX_PAGES);

    // push_page should be silently dropped.
    doc.push_page(vec!["BT (overflow) Tj ET".to_string()]);
    assert_eq!(doc.page_count(), MAX_PAGES);
}

#[test]
fn test_combined_toc_and_body_respects_max_limit() {
    let mut toc_doc = PdfDocument::new();
    // Simulate ToC with a few pages.
    for _ in 1..5 {
        toc_doc.new_page();
    }
    assert_eq!(toc_doc.page_count(), 5);

    let mut body_doc = PdfDocument::new();
    // Fill body to MAX_PAGES.
    for _ in 1..MAX_PAGES {
        body_doc.new_page();
    }
    assert_eq!(body_doc.page_count(), MAX_PAGES);

    // Combine: push body pages into toc_doc.
    for page_ops in body_doc.take_pages() {
        toc_doc.push_page(page_ops);
    }
    // Combined must not exceed MAX_PAGES.
    assert_eq!(toc_doc.page_count(), MAX_PAGES);
}

#[test]
fn test_page_control_not_replayed_in_chorus_recall() {
    // {new_page} inside a chorus must NOT create an extra page on {chorus} recall.
    let input = "\
{start_of_chorus}\n\
{new_page}\n\
[G]La la la\n\
{end_of_chorus}\n\
Verse text\n\
{chorus}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // The initial chorus {new_page} creates page 2.
    // The chorus recall should NOT create another page break.
    // Expected: exactly 2 pages (initial page + one {new_page}).
    assert!(
        content.contains("/Count 2"),
        "chorus recall must not replay page breaks"
    );
}
