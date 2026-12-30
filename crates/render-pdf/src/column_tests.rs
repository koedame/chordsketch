use super::test_support::render_song;
use super::*;

#[test]
fn test_columns_directive_produces_valid_pdf() {
    let input = "{columns: 2}\nColumn one\n{column_break}\nColumn two";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Column one"));
    assert!(content.contains("Column two"));
}

#[test]
fn test_column_break_in_single_column_creates_new_page() {
    let input = "Page one\n{column_break}\nPage two";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/Count 2"));
}

#[test]
fn test_columns_reset_to_one() {
    let input = "{columns: 2}\nTwo cols\n{columns: 1}\nOne col";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Two cols"));
    assert!(content.contains("One col"));
}

#[test]
fn test_margin_left_single_column() {
    let doc = PdfDocument::new();
    assert!((doc.margin_left() - MARGIN_LEFT).abs() < 0.01);
}

#[test]
fn test_margin_left_multi_column() {
    let mut doc = PdfDocument::new();
    doc.set_columns(2);
    // First column should start at MARGIN_LEFT
    assert!((doc.margin_left() - MARGIN_LEFT).abs() < 0.01);
    // Second column should be offset
    doc.current_column = 1;
    assert!(doc.margin_left() > MARGIN_LEFT);
}

#[test]
fn test_margin_left_all_column_counts_positive() {
    for n in 1..=MAX_COLUMNS {
        let mut doc = PdfDocument::new();
        doc.set_columns(n);
        for col in 0..n {
            doc.current_column = col;
            let m = doc.margin_left();
            assert!(
                m >= 0.0 && m.is_finite(),
                "margin_left() must be non-negative and finite for columns={n}, col={col}, got {m}"
            );
        }
    }
}

#[test]
fn test_column_break_advances_column() {
    let mut doc = PdfDocument::new();
    doc.set_columns(2);
    assert_eq!(doc.current_column, 0);
    doc.column_break();
    assert_eq!(doc.current_column, 1);
}

#[test]
fn test_set_columns_clamps_to_max() {
    let mut doc = PdfDocument::new();
    doc.set_columns(999);
    assert_eq!(doc.num_columns, MAX_COLUMNS);
}

#[test]
fn test_set_columns_clamps_zero_to_one() {
    let mut doc = PdfDocument::new();
    doc.set_columns(0);
    assert_eq!(doc.num_columns, 1);
}

#[test]
fn test_margin_left_at_max_columns_no_overflow() {
    let mut doc = PdfDocument::new();
    doc.set_columns(MAX_COLUMNS);
    // Verify margin_left produces a finite, non-negative value for every column.
    for col in 0..MAX_COLUMNS {
        doc.current_column = col;
        let m = doc.margin_left();
        assert!(m.is_finite(), "margin_left must be finite for column {col}");
        assert!(
            m >= 0.0,
            "margin_left must be non-negative for column {col}"
        );
    }
}

#[test]
fn test_column_break_last_column_new_page() {
    let mut doc = PdfDocument::new();
    doc.set_columns(2);
    doc.column_break(); // → column 1
    assert_eq!(doc.page_count(), 1);
    doc.column_break(); // → new page, column 0
    assert_eq!(doc.page_count(), 2);
    assert_eq!(doc.current_column, 0);
}

fn text_positions(input: &str) -> std::collections::HashMap<String, (f32, f32)> {
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = content.lines().collect();
    lines
        .windows(2)
        .filter_map(|pair| {
            let (x, y) = pair[0].strip_suffix(" Td")?.split_once(' ')?;
            let text = pair[1].strip_prefix('(')?.strip_suffix(") Tj")?;
            Some((text.to_string(), (x.parse().ok()?, y.parse().ok()?)))
        })
        .collect()
}

#[test]
fn test_columns_set_mid_page_start_every_column_below_the_text_above() {
    let at = text_positions("{title: T}\nIntro\n{columns: 2}\nLeft\n{column_break}\nRight");
    assert!(at["Right"].0 > at["Left"].0, "{at:?}");
    assert_eq!(at["Right"].1, at["Left"].1, "{at:?}");
    assert!(at["Left"].1 < at["Intro"].1, "{at:?}");
}

#[test]
fn test_text_after_columns_end_starts_below_the_longest_column() {
    let at = text_positions(
        "{columns: 2}\nL1\nL2\nL3\n{column_break}\nR1\n{columns: 1}\nAfter one\n\
             {columns: 2}\nL4\n{column_break}\nR4\nR5\n{columns: 1}\nAfter two",
    );
    assert!(at["After one"].1 < at["L3"].1, "{at:?}");
    assert_eq!(at["R4"].1, at["L4"].1, "{at:?}");
    assert!(at["L4"].1 < at["After one"].1, "{at:?}");
    assert!(at["After two"].1 < at["R5"].1, "{at:?}");
}

#[test]
fn test_columns_on_a_new_page_start_at_the_top_margin() {
    let at = text_positions(
        "{title: T}\nIntro\n{columns: 2}\nLeft\n{new_page}\nNext\n{column_break}\nRight",
    );
    assert_eq!(at["Next"].1, PAGE_H - MARGIN_TOP, "{at:?}");
    assert_eq!(at["Right"].1, PAGE_H - MARGIN_TOP, "{at:?}");
}

#[test]
fn test_ensure_space_starts_a_new_page_when_no_column_has_room() {
    let mut doc = PdfDocument::new();
    doc.advance_y(doc.y() - doc.margin_bottom - 50.0);
    doc.set_columns(2);
    doc.ensure_space(100.0);
    assert_eq!(doc.page_count(), 2);
    assert_eq!(doc.current_column, 0);
    assert_eq!(doc.y(), PAGE_H - doc.margin_top);
}

#[test]
fn test_columns_non_numeric_defaults_to_one() {
    let input = "{columns: abc}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Non-numeric value defaults to 1 column — should still render.
    assert!(content.contains("Am"));
    assert!(content.contains("Hello"));
}

#[test]
fn test_columns_out_of_range_clamped() {
    // An absurdly large {columns} value must not cause a panic or degenerate
    // layout — it is clamped to MAX_COLUMNS at the directive call site.
    let input = "{columns: 4294967295}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Am"));
    assert!(content.contains("Hello"));
}

#[test]
fn test_multi_column_text_clipped() {
    // In a 2-column layout, text_at should emit clipping operators
    // (q/re W n/Q) to prevent overflow into adjacent columns.
    let input = "{columns: 2}\n[Am]Hello world this is a very long line of lyrics";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Multi-column layout should include clipping rectangle operator.
    assert!(
        content.contains("re W n"),
        "multi-column PDF should contain clipping rectangle operator"
    );
    // Verify clipping rectangle has reasonable column width.
    // Default 2-column: usable = 595 - 56 - 56 = 483, col_w = (483-20)/2 = 231.5
    // The clip rect should contain a width value around 231.
    let clip_line = content
        .lines()
        .find(|l| l.contains("re W n"))
        .expect("should find clip rect line");
    let parts: Vec<&str> = clip_line.split_whitespace().collect();
    // Format: "{x} {y} {w} {h} re W n"
    assert!(parts.len() >= 6, "clip rect should have x y w h re W n");
    let w: f32 = parts[2].parse().expect("width should be a number");
    assert!(
        w > 100.0 && w < 300.0,
        "clip width {w} should be a reasonable column width"
    );
}

#[test]
fn test_single_column_no_clipping() {
    // Single-column layout should NOT emit clipping operators.
    let input = "[Am]Hello world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        !content.contains("re W n"),
        "single-column PDF should not contain clipping operator"
    );
}

#[test]
fn test_multi_column_inline_markup_single_clip_per_line() {
    // A lyrics line with inline markup (no chords) in 2-column mode
    // should produce exactly 1 clip rect from render_lyrics_spans,
    // not one per markup segment.
    let input = "{columns: 2}\nHello <b>bold</b> and <i>italic</i> text";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    let clip_count = content.matches("re W n").count();
    assert_eq!(
        clip_count, 1,
        "inline markup line should produce exactly 1 clip rect (got {clip_count})"
    );
}

// --- Multi-song rendering ---

#[test]
fn test_render_songs_single() {
    let songs = chordsketch_chordpro::parse_multi("{title: Only}\n[Am]Hello").unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    // Single song: output should match render_song
    assert_eq!(bytes, render_song(&songs[0]));
}

#[test]
fn test_render_songs_two_songs_multi_page() {
    let songs = chordsketch_chordpro::parse_multi(
        "{title: Song A}\n[Am]Hello\n{new_song}\n{title: Song B}\n[G]World",
    )
    .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new()).output;
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    let content = String::from_utf8_lossy(&bytes);
    // Both songs should be present
    assert!(content.contains("Song A"));
    assert!(content.contains("Song B"));
    // ToC page + 2 song pages = 3 pages
    assert!(content.contains("/Count 3"));
    // Should contain "Table of Contents"
    assert!(content.contains("Table of Contents"));
}

#[test]
fn test_render_songs_with_transpose() {
    let songs =
        chordsketch_chordpro::parse_multi("{title: S1}\n[C]Do\n{new_song}\n{title: S2}\n[G]Re")
            .unwrap();
    let bytes = render_songs(&songs, &RenderOptions::new().with_transpose(2)).output;
    let content = String::from_utf8_lossy(&bytes);
    // C+2=D, G+2=A — both transposed chords should appear
    assert!(content.contains("(D)"));
    assert!(content.contains("(A)"));
}

#[test]
fn test_render_song_into_doc_helper() {
    let song = chordsketch_chordpro::parse("{title: Test}\n[Am]Hello").unwrap();
    let mut doc = PdfDocument::new();
    let mut warnings = Vec::new();
    let config = Config::defaults();
    let transpose = SongTranspose::new(&song, &config, 0, &mut warnings);
    render_song_into_doc(&song, transpose, &config, &mut doc, &mut warnings);
    // Document should have 1 page with content
    assert_eq!(doc.page_count(), 1);
    let pdf = doc.build_pdf();
    assert!(pdf.starts_with(b"%PDF-1.4"));
    let content = String::from_utf8_lossy(&pdf);
    assert!(content.contains("Test"));
}
