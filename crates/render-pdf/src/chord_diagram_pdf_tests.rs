use super::test_support::{render_song, render_song_with_transpose};
use super::*;

#[test]
fn test_define_renders_diagram_in_pdf() {
    let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    // Should contain the chord name
    assert!(content.contains("Am"));
    // Should contain circle drawing operations (Bezier curves)
    assert!(content.contains(" c "));
}

#[test]
fn diagram_pdf_renders_full_fret_number_axis_and_drops_legacy_label() {
    // #2602/#2616: a high-position barre (base-fret 7, 5 visible frets)
    // labels each fret CELL with its press-position fret number 7..=11, in
    // both orientations. There is no `6` (the wire behind the window is not
    // a press position), and the legacy "{N}fr" single label is gone (the
    // axis subsumes it). The PDF content stream is uncompressed, so the
    // `(N) Tj` text operators are directly assertable.
    for cfg in ["", "{+config.diagrams.orientation: horizontal}\n"] {
        let input =
            format!("{cfg}{{define: Bm base-fret 7 frets x 1 3 3 2 1}}\n{{diagrams}}\n[Bm]Hi");
        let song = chordsketch_chordpro::parse(&input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        for n in 7..=11 {
            assert!(
                content.contains(&format!("({n}) Tj")),
                "expected fret-axis label {n} for cfg={cfg:?}"
            );
        }
        assert!(
            !content.contains("(6) Tj"),
            "wire-behind-window 6 is not a press position for cfg={cfg:?}"
        );
        assert!(
            !content.contains("fr) Tj"),
            "legacy '{{N}}fr' base-fret label must be gone for cfg={cfg:?}"
        );
    }
}

#[test]
fn pdf_diagram_rejects_out_of_range_base_fret() {
    // Sister to the SVG renderer's `render_rejects_out_of_range_base_fret`.
    // `base_fret` is a public field; an out-of-range value must draw
    // nothing (early return) rather than emit a negative/absurd fret-axis
    // label. The cursor y is the observable: the guard returns before
    // `advance_y`, so it stays put.
    use chordsketch_chordpro::{
        chord_diagram::{DiagramData, Orientation},
        internal::chord_diagram::MAX_BASE_FRET,
    };
    let make = |base_fret: u32| {
        let mut built = DiagramData::from_raw_infer("X", "base-fret 1 frets 0 0 0 0 0 0").unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = 6;
        built.frets_shown = 5;
        built.base_fret = base_fret;
        built.frets = vec![-1, 0, 2, 2, 1, 0];
        built.fingers = vec![];
        built
    };
    for bad in [0u32, MAX_BASE_FRET + 1] {
        for orientation in [Orientation::Vertical, Orientation::Horizontal] {
            let mut doc = PdfDocument::new();
            let y_before = doc.y();
            render_chord_diagram_pdf(&make(bad), &mut doc, orientation);
            assert_eq!(
                doc.y(),
                y_before,
                "out-of-range base_fret {bad} must draw nothing ({orientation:?})"
            );
        }
    }
    // Sanity: a valid base_fret DOES advance the cursor.
    let mut doc = PdfDocument::new();
    let y_before = doc.y();
    render_chord_diagram_pdf(&make(1), &mut doc, Orientation::Vertical);
    assert_ne!(doc.y(), y_before, "valid diagram must advance the cursor");
}

#[test]
fn test_define_keyboard_renders_in_pdf() {
    // {define: Am keys 0 3 7} should produce a valid PDF (keyboard diagram rendered).
    let input = "{define: Am keys 0 3 7}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_define_keyboard_seventh_pdf() {
    let input = "{define: Cmaj7 keys 0 4 7 11}\n[Cmaj7]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_diagrams_charango_directive_draws_charango_diagrams_pdf() {
    let render_with = |input: &str, config: &Config| {
        render_song_with_transpose(&chordsketch_chordpro::parse(input).unwrap(), 0, config)
    };
    let defaults = Config::defaults();
    let from_directive = render_with("{diagrams: charango}\n[Am]Hello", &defaults);
    let from_config = render_with(
        "{diagrams}\n[Am]Hello",
        &Config::defaults()
            .with_define("instrument.type=charango")
            .unwrap(),
    );
    assert!(from_directive.starts_with(b"%PDF-1.4"));
    assert_eq!(from_directive, from_config);
    assert_ne!(
        from_directive,
        render_with("{diagrams: guitar}\n[Am]Hello", &defaults)
    );
    assert_ne!(
        from_directive,
        render_with("{diagrams: ukulele}\n[Am]Hello", &defaults)
    );
}

#[test]
fn test_diagrams_piano_auto_inject_pdf() {
    let input = "{diagrams: piano}\n[Am]Hello [C]world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_define_diagram_valid_pdf() {
    let input = "{define: F base-fret 1 frets 1 1 2 3 3 1}\n[F]Lyrics";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_define_ukulele_diagram_in_pdf() {
    let input = "{define: C frets 0 0 0 3}\n[C]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("C"));
}

#[test]
fn test_define_banjo_diagram_in_pdf() {
    let input = "{define: G frets 0 0 0 0 0}\n[G]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn test_diagrams_frets_config_affects_pdf_output() {
    let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let config_4 = chordsketch_chordpro::config::Config::defaults()
        .with_define("diagrams.frets=4")
        .unwrap();
    let config_7 = chordsketch_chordpro::config::Config::defaults()
        .with_define("diagrams.frets=7")
        .unwrap();
    let bytes_4 = render_song_with_transpose(&song, 0, &config_4);
    let bytes_7 = render_song_with_transpose(&song, 0, &config_7);
    let content_4 = String::from_utf8_lossy(&bytes_4);
    let content_7 = String::from_utf8_lossy(&bytes_7);
    // Each grid line is a filled rect emitting "re f". Count grid-rect ops:
    // frets=4 → 5 horizontal + 6 vertical + 1 nut = 12 rects
    // frets=7 → 8 horizontal + 6 vertical + 1 nut = 15 rects
    // The difference of 3 corresponds to the 3 extra fret lines.
    let lines_4 = content_4.matches("re f").count();
    let lines_7 = content_7.matches("re f").count();
    assert!(
        lines_7 >= lines_4,
        "frets=7 ({lines_7}) should have at least as many grid-rect ops as frets=4 ({lines_4})"
    );
    assert_eq!(
        lines_7 - lines_4,
        3,
        "frets=7 should produce exactly 3 more grid-rect ops than frets=4 \
             (got {lines_7} vs {lines_4})"
    );
}

#[test]
fn test_render_chord_diagram_pdf_single_string_no_panic() {
    // Direct construction with strings=1 (below MIN_STRINGS) should
    // return early without panicking.
    let data = {
        let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
            "X",
            "base-fret 1 frets 0 0 0 0 0 0",
        )
        .unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = 1;
        built.frets_shown = 5;
        built.base_fret = 1;
        built.frets = vec![0];
        built.fingers = vec![];
        built
    };
    let mut doc = PdfDocument::new();
    render_chord_diagram_pdf(
        &data,
        &mut doc,
        chordsketch_chordpro::chord_diagram::Orientation::Vertical,
    );
    // No panic = pass. The guard returned early.
}

#[test]
fn test_render_chord_diagram_pdf_zero_strings_no_panic() {
    let data = {
        let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
            "X",
            "base-fret 1 frets 0 0 0 0 0 0",
        )
        .unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = 0;
        built.frets_shown = 5;
        built.base_fret = 1;
        built.frets = vec![];
        built.fingers = vec![];
        built
    };
    let mut doc = PdfDocument::new();
    render_chord_diagram_pdf(
        &data,
        &mut doc,
        chordsketch_chordpro::chord_diagram::Orientation::Vertical,
    );
    // No panic = pass. The guard returned early.
}

#[test]
fn test_render_chord_diagram_pdf_exceeding_max_strings_no_panic() {
    let data = {
        let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
            "X",
            "base-fret 1 frets 0 0 0 0 0 0",
        )
        .unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = chordsketch_chordpro::internal::chord_diagram::MAX_STRINGS + 1;
        built.frets_shown = 5;
        built.base_fret = 1;
        built.frets = vec![0; chordsketch_chordpro::internal::chord_diagram::MAX_STRINGS + 1];
        built.fingers = vec![];
        built
    };
    let mut doc = PdfDocument::new();
    render_chord_diagram_pdf(
        &data,
        &mut doc,
        chordsketch_chordpro::chord_diagram::Orientation::Vertical,
    );
    // No panic = pass. The guard returned early.
}

#[test]
fn test_render_chord_diagram_pdf_zero_frets_shown_no_panic() {
    let data = {
        let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
            "X",
            "base-fret 1 frets 0 0 0 0 0 0",
        )
        .unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = 6;
        built.frets_shown = 0;
        built.base_fret = 1;
        built.frets = vec![0; 6];
        built.fingers = vec![];
        built
    };
    let mut doc = PdfDocument::new();
    render_chord_diagram_pdf(
        &data,
        &mut doc,
        chordsketch_chordpro::chord_diagram::Orientation::Vertical,
    );
    // No panic = pass. The guard returned early.
}

#[test]
fn test_render_chord_diagram_pdf_exceeding_max_frets_shown_no_panic() {
    let data = {
        let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
            "X",
            "base-fret 1 frets 0 0 0 0 0 0",
        )
        .unwrap();
        built.name = "X".to_string();
        built.display_name = None;
        built.strings = 6;
        built.frets_shown = chordsketch_chordpro::internal::chord_diagram::MAX_FRETS_SHOWN + 1;
        built.base_fret = 1;
        built.frets = vec![0; 6];
        built.fingers = vec![];
        built
    };
    let mut doc = PdfDocument::new();
    render_chord_diagram_pdf(
        &data,
        &mut doc,
        chordsketch_chordpro::chord_diagram::Orientation::Vertical,
    );
    // No panic = pass. The guard returned early.
}

#[test]
fn test_define_chord_not_duplicated_in_auto_inject_grid() {
    // Regression test for #1211/#1247: a chord with a {define} entry rendered
    // inline must NOT appear a second time in the auto-inject grid.
    //
    // Strategy: render with {define: Am} + {diagrams} + [Am] lyrics and a
    // non-defined chord [G].  Count occurrences of "Am" in the PDF content
    // stream:
    //  - chord-over-lyrics text: 1 occurrence
    //  - inline diagram title at {define}: 1 occurrence
    //  - auto-inject grid (should be absent due to dedup): 0
    // Without the fix there would be 3 occurrences.
    let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n{diagrams}\n[Am]Hello [G]world\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"), "must produce a valid PDF");
    let content = String::from_utf8_lossy(&bytes);
    // G has no {define} and should appear in the auto-inject grid.
    assert!(content.contains("G"), "G should appear (auto-inject grid)");
    // Am should appear at most twice (chord label + inline diagram).
    // A third occurrence would mean it was also added to the auto-inject grid.
    let am_count = content.matches("Am").count();
    assert!(
        am_count <= 2,
        "Am should appear at most twice (chord label + inline diagram), got {am_count}"
    );
}

#[test]
fn test_define_after_nodiagrams_appears_in_grid() {
    // {define} encountered while show_diagrams=false must NOT be tracked as
    // inline-rendered; the chord should appear in the auto-inject grid.
    // Regression test for #1245 / parity with HTML renderer (#1251).
    let input =
        "{no_diagrams}\n{define: Am base-fret 1 frets x 0 2 2 1 0}\n{diagrams}\n[Am]Hello\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"), "must produce a valid PDF");
    let content = String::from_utf8_lossy(&bytes);
    // Am was NOT rendered inline ({no_diagrams} was active at {define} time).
    // It should appear in the auto-inject grid.
    // Count occurrences: chord-over-lyrics label (1) + auto-inject grid title (1) = 2.
    // If the bug is reintroduced, Am would be excluded from the grid (count = 1).
    let am_count = content.matches("Am").count();
    assert!(
        am_count >= 2,
        "Am should appear in the auto-inject grid (found {am_count} occurrences, expected ≥ 2)"
    );
}
