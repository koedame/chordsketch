use super::test_support::{render_song, render_song_with_transpose, render_song_with_warnings};
use super::*;
use chordsketch_chordpro::warning::MAX_WARNINGS;

/// Build a minimal valid JPEG byte sequence with a SOF0 marker.
///
/// This is not a displayable image but contains a structurally correct
/// JPEG header that `parse_jpeg_dimensions` can parse.
/// Uses 3 color components (RGB) by default.
fn minimal_jpeg(width: u16, height: u16) -> Vec<u8> {
    minimal_jpeg_with_components(width, height, 3)
}

/// Build a minimal JPEG with a specific number of color components.
fn minimal_jpeg_with_components(width: u16, height: u16, components: u8) -> Vec<u8> {
    let mut data = Vec::new();
    // SOI marker
    data.extend_from_slice(&[0xFF, 0xD8]);
    // APP0 marker (minimal, 2-byte length = 2 means no payload beyond length)
    data.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x02]);
    // SOF0 marker
    data.extend_from_slice(&[0xFF, 0xC0]);
    // Length: 8 bytes (length field itself + precision + height + width + components)
    data.extend_from_slice(&[0x00, 0x08]);
    // Precision: 8 bits
    data.push(0x08);
    // Height (big-endian)
    data.extend_from_slice(&height.to_be_bytes());
    // Width (big-endian)
    data.extend_from_slice(&width.to_be_bytes());
    // Number of components
    data.push(components);
    data
}

#[test]
fn test_parse_jpeg_dimensions_basic() {
    let jpeg = minimal_jpeg(640, 480);
    let dims = parse_jpeg_dimensions(&jpeg);
    assert_eq!(dims, Some((640, 480, 3)));
}

#[test]
fn test_parse_jpeg_dimensions_square() {
    let jpeg = minimal_jpeg(100, 100);
    let dims = parse_jpeg_dimensions(&jpeg);
    assert_eq!(dims, Some((100, 100, 3)));
}

#[test]
fn test_parse_jpeg_dimensions_too_short() {
    assert_eq!(parse_jpeg_dimensions(&[0xFF]), None);
    assert_eq!(parse_jpeg_dimensions(&[]), None);
}

#[test]
fn test_parse_jpeg_dimensions_not_jpeg() {
    // PNG signature
    assert_eq!(
        parse_jpeg_dimensions(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A]),
        None
    );
}

#[test]
fn test_parse_jpeg_dimensions_exceeds_scan_limit() {
    // Build a JPEG with valid SOI, then >64 KB of padding before the SOF.
    // The parser should bail out before reaching the SOF marker.
    let mut data = vec![0xFF, 0xD8]; // SOI
    // Fill with non-marker bytes (not 0xFF) to force byte-by-byte scanning
    data.resize(70_000, 0x00);
    // Append a valid SOF0 marker well past the 64 KB scan limit
    data.extend_from_slice(&[0xFF, 0xC0]);
    data.extend_from_slice(&[0x00, 0x08]);
    data.push(0x08);
    data.extend_from_slice(&100_u16.to_be_bytes());
    data.extend_from_slice(&200_u16.to_be_bytes());
    data.push(3);
    assert_eq!(
        parse_jpeg_dimensions(&data),
        None,
        "SOF beyond scan limit should not be found"
    );
}

#[test]
fn test_parse_jpeg_dimensions_sof2_progressive() {
    let mut data = Vec::new();
    // SOI
    data.extend_from_slice(&[0xFF, 0xD8]);
    // APP0 with minimal length
    data.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x02]);
    // SOF2 (progressive DCT)
    data.extend_from_slice(&[0xFF, 0xC2]);
    data.extend_from_slice(&[0x00, 0x08]);
    data.push(0x08);
    data.extend_from_slice(&300_u16.to_be_bytes()); // height
    data.extend_from_slice(&400_u16.to_be_bytes()); // width
    data.push(0x00); // components
    let dims = parse_jpeg_dimensions(&data);
    assert_eq!(dims, Some((400, 300, 0)));
}

/// Build a minimal valid JPEG byte sequence with an arbitrary SOF marker.
fn minimal_jpeg_with_sof(sof_marker: u8, width: u16, height: u16) -> Vec<u8> {
    let mut data = Vec::new();
    data.extend_from_slice(&[0xFF, 0xD8]); // SOI
    data.extend_from_slice(&[0xFF, 0xE0, 0x00, 0x02]); // APP0
    data.extend_from_slice(&[0xFF, sof_marker]); // SOF marker
    data.extend_from_slice(&[0x00, 0x08]); // length
    data.push(0x08); // precision
    data.extend_from_slice(&height.to_be_bytes());
    data.extend_from_slice(&width.to_be_bytes());
    data.push(0x00); // components
    data
}

#[test]
fn test_parse_jpeg_dimensions_sof1_extended_sequential() {
    let data = minimal_jpeg_with_sof(0xC1, 800, 600);
    assert_eq!(parse_jpeg_dimensions(&data), Some((800, 600, 0)));
}

#[test]
fn test_parse_jpeg_dimensions_sof3_lossless() {
    let data = minimal_jpeg_with_sof(0xC3, 1024, 768);
    assert_eq!(parse_jpeg_dimensions(&data), Some((1024, 768, 0)));
}

#[test]
fn test_parse_jpeg_dimensions_sof9_arithmetic_sequential() {
    let data = minimal_jpeg_with_sof(0xC9, 320, 240);
    assert_eq!(parse_jpeg_dimensions(&data), Some((320, 240, 0)));
}

#[test]
fn test_parse_jpeg_dimensions_sof10_arithmetic_progressive() {
    let data = minimal_jpeg_with_sof(0xCA, 1920, 1080);
    assert_eq!(parse_jpeg_dimensions(&data), Some((1920, 1080, 0)));
}

#[test]
fn test_parse_jpeg_dimensions_sof11_arithmetic_lossless() {
    let data = minimal_jpeg_with_sof(0xCB, 256, 256);
    assert_eq!(parse_jpeg_dimensions(&data), Some((256, 256, 0)));
}

#[test]
fn test_parse_jpeg_dimensions_all_sof_markers() {
    let sof_markers = [
        0xC0, 0xC1, 0xC2, 0xC3, // SOF0–SOF3
        0xC5, 0xC6, 0xC7, // SOF5–SOF7
        0xC9, 0xCA, 0xCB, // SOF9–SOF11
        0xCD, 0xCE, 0xCF, // SOF13–SOF15
    ];
    for marker in sof_markers {
        let data = minimal_jpeg_with_sof(marker, 500, 400);
        assert_eq!(
            parse_jpeg_dimensions(&data),
            Some((500, 400, 0)),
            "SOF marker 0x{marker:02X} should be recognized"
        );
    }
}

#[test]
fn test_parse_jpeg_dimensions_non_sof_markers_not_matched() {
    // 0xC4 (DHT), 0xC8 (reserved), 0xCC (DAC) must NOT be treated as SOF.
    for marker in [0xC4, 0xC8, 0xCC] {
        let data = minimal_jpeg_with_sof(marker, 500, 400);
        assert_eq!(
            parse_jpeg_dimensions(&data),
            None,
            "Marker 0x{marker:02X} should NOT be recognized as SOF"
        );
    }
}

#[test]
fn test_image_directive_nonexistent_file_no_crash() {
    let input = "{image: src=nonexistent_file_that_does_not_exist.jpg}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    // Should produce a valid PDF without crashing
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_image_directive_non_jpeg_skipped() {
    let input = "{image: src=photo.png}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_image_directive_dangerous_scheme_rejected() {
    // #1832: PDF must reject the same URI schemes the HTML / text
    // renderers reject via `is_safe_image_src`.
    let input = "{image: src=\"javascript:alert(1)\"}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    // No crash, no embedded image, no JS literal in the PDF stream.
    assert!(bytes.starts_with(b"%PDF-1.4"));
    let as_str = String::from_utf8_lossy(&bytes);
    assert!(
        !as_str.contains("javascript:"),
        "javascript: URI must not appear in PDF output"
    );
}

// -- {capo} validation parity (#1834) ---------------------------------

#[test]
fn test_capo_out_of_range_emits_warning() {
    let song = chordsketch_chordpro::parse("{title: T}\n{capo: 999}").unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("capo") && w.message.contains("999")),
        "expected out-of-range {{capo}} warning; got {:?}",
        result.warnings
    );
}

#[test]
fn test_capo_non_numeric_emits_warning() {
    let song = chordsketch_chordpro::parse("{title: T}\n{capo: foo}").unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("capo") && w.message.contains("foo")),
        "expected non-integer {{capo}} warning; got {:?}",
        result.warnings
    );
}

#[test]
fn test_capo_in_range_is_silent() {
    let song = chordsketch_chordpro::parse("{title: T}\n{capo: 5}").unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        !result.warnings.iter().any(|w| w.message.contains("capo")),
        "valid {{capo: 5}} should not warn; got {:?}",
        result.warnings
    );
}

// -- settings.strict missing-{key} warning (R6.100.0, #2291) ----------

#[test]
fn test_strict_off_with_missing_key_is_silent() {
    let song = chordsketch_chordpro::parse("{title: T}").unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.message.contains("settings.strict")),
        "default settings.strict=false must not warn on missing {{key}}; got {:?}",
        result.warnings
    );
}

#[test]
fn test_strict_on_with_missing_key_warns() {
    let song = chordsketch_chordpro::parse("{title: T}").unwrap();
    let cfg = Config::defaults()
        .with_define("settings.strict=true")
        .unwrap();
    let result = render_song_with_warnings(&song, 0, &cfg);
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("{key}") && w.message.contains("settings.strict")),
        "expected missing-{{key}} warning under settings.strict; got {:?}",
        result.warnings
    );
}

#[test]
fn test_strict_on_with_present_key_is_silent() {
    let song = chordsketch_chordpro::parse("{title: T}\n{key: G}").unwrap();
    let cfg = Config::defaults()
        .with_define("settings.strict=true")
        .unwrap();
    let result = render_song_with_warnings(&song, 0, &cfg);
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.message.contains("settings.strict")),
        "settings.strict warning must not fire when {{key}} is present; got {:?}",
        result.warnings
    );
}

// -- MAX_WARNINGS cap (#1833) -----------------------------------------

#[test]
fn test_max_warnings_truncates() {
    let mut input = String::from("{title: T}\n");
    for _ in 0..(MAX_WARNINGS + 50) {
        input.push_str("{transpose: not-a-number}\n");
    }
    let song = chordsketch_chordpro::parse(&input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert_eq!(
        result.warnings.len(),
        MAX_WARNINGS + 1,
        "expected exactly MAX_WARNINGS warnings plus one truncation marker"
    );
    assert!(
        result
            .warnings
            .last()
            .unwrap()
            .message
            .contains("MAX_WARNINGS"),
        "last entry must be the truncation marker; got {:?}",
        result.warnings.last()
    );
}

#[test]
fn test_validate_margin_respects_max_warnings_cap() {
    // #1899: `validate_margin` previously called `warnings.push` directly
    // and bypassed the `MAX_WARNINGS` cap. Regression guard: fill the
    // vector to exactly MAX_WARNINGS via the canonical `push_warning`
    // path (which appends the truncation marker on the first overflow),
    // then hit the margin validator with an invalid value. If the
    // function ever reverts to bypassing the cap, the vector will grow
    // past MAX_WARNINGS + 1 and this assertion will fire.
    let filler = |message: String| Warning::new(WarningKind::Unsupported, message);
    let mut warnings: Vec<Warning> = Vec::new();
    for i in 0..MAX_WARNINGS {
        push_warning(&mut warnings, filler(format!("filler warning {i}")));
    }
    // The cap helper appends a single truncation marker on the first
    // overflow and then short-circuits; future pushes must not grow
    // the vector further.
    push_warning(&mut warnings, filler("overflow warning".to_string()));
    assert_eq!(
        warnings.len(),
        MAX_WARNINGS + 1,
        "precondition: vector is at MAX_WARNINGS + 1 after first overflow",
    );

    // Now ask the margin validator for a value that would emit a
    // warning. Because the vector is already at the truncation point,
    // nothing must be appended.
    let _ = PdfDocument::validate_margin(-100.0, MARGIN_TOP, "top", &mut warnings);
    assert_eq!(
        warnings.len(),
        MAX_WARNINGS + 1,
        "validate_margin must route through push_warning and respect the cap",
    );
}

#[test]
fn test_embed_jpeg_produces_xobject() {
    let jpeg = minimal_jpeg(320, 240);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, 320, 240, 3);
    assert_eq!(idx, 0);
    doc.draw_image(idx, 56.0, 700.0, 320.0, 240.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    // The PDF should contain image XObject references
    assert!(content.contains("/XObject"));
    assert!(content.contains("/Im1"));
    assert!(content.contains("/DCTDecode"));
    assert!(content.contains("/Subtype /Image"));
}

#[test]
fn test_xobject_uses_actual_pixel_dimensions() {
    // Even if pixel dimensions exceed MAX_IMAGE_PIXELS, the XObject
    // /Width and /Height must reflect the actual JPEG stream data.
    let large_w: u32 = 20_000;
    let large_h: u32 = 15_000;
    let jpeg = minimal_jpeg_with_components(large_w as u16, large_h as u16, 3);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, large_w, large_h, 3);
    doc.draw_image(idx, 56.0, 700.0, 100.0, 75.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    let width_str = format!("/Width {large_w}");
    let height_str = format!("/Height {large_h}");
    assert!(
        content.contains(&width_str),
        "XObject must contain actual width {large_w}"
    );
    assert!(
        content.contains(&height_str),
        "XObject must contain actual height {large_h}"
    );
}

#[test]
fn test_embed_multiple_jpegs() {
    let jpeg1 = minimal_jpeg(100, 50);
    let jpeg2 = minimal_jpeg(200, 150);
    let mut doc = PdfDocument::new();
    let idx1 = doc.embed_jpeg(jpeg1, 100, 50, 3);
    let idx2 = doc.embed_jpeg(jpeg2, 200, 150, 3);
    assert_eq!(idx1, 0);
    assert_eq!(idx2, 1);
    doc.draw_image(idx1, 56.0, 700.0, 100.0, 50.0);
    doc.draw_image(idx2, 56.0, 600.0, 200.0, 150.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    assert!(content.contains("/Im1"));
    assert!(content.contains("/Im2"));
}

#[test]
fn test_embed_jpeg_grayscale_uses_device_gray() {
    let jpeg = minimal_jpeg_with_components(100, 100, 1);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, 100, 100, 1);
    doc.draw_image(idx, 56.0, 700.0, 100.0, 100.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    assert!(
        content.contains("/ColorSpace /DeviceGray"),
        "grayscale JPEG should use /DeviceGray"
    );
    assert!(
        !content.contains("/ColorSpace /DeviceRGB"),
        "grayscale JPEG should not use /DeviceRGB"
    );
}

#[test]
fn test_embed_jpeg_rgb_uses_device_rgb() {
    let jpeg = minimal_jpeg_with_components(100, 100, 3);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, 100, 100, 3);
    doc.draw_image(idx, 56.0, 700.0, 100.0, 100.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    assert!(
        content.contains("/ColorSpace /DeviceRGB"),
        "RGB JPEG should use /DeviceRGB"
    );
}

#[test]
fn test_embed_jpeg_cmyk_uses_device_cmyk() {
    let jpeg = minimal_jpeg_with_components(100, 100, 4);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, 100, 100, 4);
    doc.draw_image(idx, 56.0, 700.0, 100.0, 100.0);
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    assert!(
        content.contains("/ColorSpace /DeviceCMYK"),
        "CMYK JPEG should use /DeviceCMYK"
    );
}

#[test]
fn test_parse_jpeg_dimensions_grayscale_component_count() {
    let jpeg = minimal_jpeg_with_components(200, 150, 1);
    let dims = parse_jpeg_dimensions(&jpeg);
    assert_eq!(dims, Some((200, 150, 1)));
}

#[test]
fn test_no_images_no_xobject_dict() {
    let doc = PdfDocument::new();
    let pdf = doc.build_pdf();
    let content = String::from_utf8_lossy(&pdf);
    // Without images, there should be no XObject dictionary
    assert!(!content.contains("/XObject"));
}

#[test]
fn test_draw_image_emits_cm_do_operators() {
    let jpeg = minimal_jpeg(50, 50);
    let mut doc = PdfDocument::new();
    let idx = doc.embed_jpeg(jpeg, 50, 50, 3);
    doc.draw_image(idx, 100.0, 200.0, 50.0, 50.0);
    let ops = &doc.pages[0];
    assert!(ops.iter().any(|op| op == "q"));
    assert!(ops.iter().any(|op| op.contains("cm")));
    assert!(ops.iter().any(|op| op.contains("/Im1 Do")));
    assert!(ops.iter().any(|op| op == "Q"));
}

#[test]
fn test_anchor_line_uses_margin_left() {
    // anchor=line (default) should place image at margin_left.
    let mut doc = PdfDocument::new();
    let jpeg = minimal_jpeg(100, 100);
    let idx = doc.embed_jpeg(jpeg, 100, 100, 3);
    let x = doc.margin_left();
    doc.draw_image(idx, x, 500.0, 100.0, 100.0);
    let cm_op = doc.pages[0]
        .iter()
        .find(|op| op.contains("cm"))
        .expect("cm operator");
    // The cm matrix puts tx at position 5 (0-indexed): "w 0 0 h tx ty cm"
    let tx: f32 = cm_op.split_whitespace().nth(4).unwrap().parse().unwrap();
    assert!(
        (tx - MARGIN_LEFT).abs() < 0.01,
        "expected tx ~{MARGIN_LEFT}, got {tx}"
    );
}

#[test]
fn test_anchor_paper_centers_on_page() {
    // anchor=paper should place image centered on the full page width.
    let render_w: f32 = 200.0;
    let expected_x = (PAGE_W - render_w) / 2.0;
    let mut doc = PdfDocument::new();
    let jpeg = minimal_jpeg(200, 100);
    let idx = doc.embed_jpeg(jpeg, 200, 100, 3);
    doc.draw_image(idx, expected_x, 500.0, render_w, 100.0);
    let cm_op = doc.pages[0]
        .iter()
        .find(|op| op.contains("cm"))
        .expect("cm operator");
    let tx: f32 = cm_op.split_whitespace().nth(4).unwrap().parse().unwrap();
    assert!(
        (tx - expected_x).abs() < 0.01,
        "expected tx ~{expected_x}, got {tx}"
    );
}

#[test]
fn test_anchor_column_centers_in_column_multicolumn() {
    // In a 2-column layout, anchor=column should center the image within
    // the column width that accounts for COLUMN_GAP, matching the formula
    // used by margin_left() and column_width().
    let mut doc = PdfDocument::new();
    doc.set_columns(2);
    // Column 0
    let col_w = doc.column_width();
    let col_left = doc.margin_left();

    let render_w: f32 = 100.0;
    let expected_x = col_left + (col_w - render_w) / 2.0;

    let jpeg = minimal_jpeg(100, 100);
    let idx = doc.embed_jpeg(jpeg, 100, 100, 3);
    doc.draw_image(idx, expected_x, 500.0, render_w, 100.0);
    let cm_op = doc.pages[0]
        .iter()
        .find(|op| op.contains("cm"))
        .expect("cm operator");
    let tx: f32 = cm_op.split_whitespace().nth(4).unwrap().parse().unwrap();
    assert!(
        (tx - expected_x).abs() < 0.01,
        "expected tx ~{expected_x}, got {tx}"
    );
}

#[test]
fn test_column_width_single_column() {
    let doc = PdfDocument::new();
    let expected = PAGE_W - doc.margin_left - doc.margin_right;
    assert!((doc.column_width() - expected).abs() < 0.01);
}

#[test]
fn test_column_width_multi_column() {
    let mut doc = PdfDocument::new();
    doc.set_columns(2);
    let usable = PAGE_W - doc.margin_left - doc.margin_right;
    let expected = (usable - COLUMN_GAP) / 2.0;
    assert!((doc.column_width() - expected).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_explicit_width() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.src = "test.jpg".to_string();
        built.width = Some("200".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01); // preserves aspect ratio
}

#[test]
fn test_compute_image_dimensions_explicit_height() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.src = "test.jpg".to_string();
        built.height = Some("100".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 200.0, 2.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 100.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_scale() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.src = "test.jpg".to_string();
        built.scale = Some("0.5".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_native() {
    let attrs = ImageAttributes::default();
    let (w, h) = compute_image_dimensions(&attrs, 800.0, 600.0, 800.0 / 600.0);
    assert!((w - 800.0).abs() < 0.01);
    assert!((h - 600.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_percentage_width() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.width = Some("50%".to_string());
        built
    };
    // 50% of 400 = 200, height derived from aspect ratio.
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_percentage_height() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.height = Some("50%".to_string());
        built
    };
    // 50% of 300 = 150, width derived from aspect ratio.
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_percentage_both() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.width = Some("75%".to_string());
        built.height = Some("50%".to_string());
        built
    };
    // 75% of 400 = 300, 50% of 300 = 150
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 300.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01);
}

#[test]
fn test_parse_dimension_absolute() {
    assert!((parse_dimension("200", 400.0).unwrap() - 200.0).abs() < 0.01);
}

#[test]
fn test_parse_dimension_percentage() {
    assert!((parse_dimension("50%", 400.0).unwrap() - 200.0).abs() < 0.01);
    assert!((parse_dimension(" 25% ", 800.0).unwrap() - 200.0).abs() < 0.01);
}

#[test]
fn test_parse_dimension_invalid() {
    assert!(parse_dimension("", 400.0).is_none());
    assert!(parse_dimension("abc", 400.0).is_none());
    assert!(parse_dimension("-10", 400.0).is_none());
    assert!(parse_dimension("0%", 400.0).is_none());
    assert!(parse_dimension("-5%", 400.0).is_none());
}

#[test]
fn test_parse_dimension_rejects_non_finite() {
    // Infinity via str::parse::<f32>
    assert!(parse_dimension("inf", 400.0).is_none());
    assert!(parse_dimension("infinity", 400.0).is_none());
    assert!(parse_dimension("Infinity", 400.0).is_none());
    // NaN
    assert!(parse_dimension("NaN", 400.0).is_none());
    // Infinity percentage
    assert!(parse_dimension("inf%", 400.0).is_none());
}

#[test]
fn test_compute_image_dimensions_infinite_scale_rejected() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.src = String::new();
        built.scale = Some("inf".to_string());
        built
    };
    // With infinite scale rejected, should fall back to native dimensions.
    let (w, h) = compute_image_dimensions(&attrs, 100.0, 200.0, 0.5);
    assert!((w - 100.0).abs() < 0.01);
    assert!((h - 200.0).abs() < 0.01);
}

#[test]
fn test_compute_image_dimensions_nan_scale_rejected() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.src = String::new();
        built.scale = Some("NaN".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 100.0, 200.0, 0.5);
    assert!((w - 100.0).abs() < 0.01);
    assert!((h - 200.0).abs() < 0.01);
}

#[test]
fn test_oversized_image_file_is_skipped() {
    // Create a sparse file that exceeds MAX_IMAGE_FILE_SIZE using a
    // relative path so that is_safe_image_path() passes and the size
    // limit code path is actually exercised.
    //
    // Use a unique subdirectory name (PID + thread name) so parallel
    // test threads never collide on the same directory.
    let thread_name = std::thread::current()
        .name()
        .unwrap_or("main")
        .replace("::", "_");
    let subdir = format!("_test_oversized_img_{}_{}", std::process::id(), thread_name);
    let _ = std::fs::remove_dir_all(&subdir);
    std::fs::create_dir_all(&subdir).expect("create test dir");
    let rel_path = format!("{subdir}/huge.jpg");

    // Write a file that is exactly 1 byte over the limit.
    let f = std::fs::File::create(&rel_path).unwrap();
    f.set_len(MAX_IMAGE_FILE_SIZE + 1).unwrap();
    drop(f);

    let input = format!("{{image: src={rel_path}}}");
    let song = chordsketch_chordpro::parse(&input).unwrap();
    // Should not panic or crash — the oversized image is silently skipped.
    let pdf = render_song(&song);
    let content = String::from_utf8_lossy(&pdf);
    // The PDF must not contain an image XObject.
    assert!(
        !content.contains("/Subtype /Image"),
        "oversized image must be rejected"
    );

    let _ = std::fs::remove_dir_all(subdir);
}

#[test]
fn test_negative_scale_falls_back_to_native() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.scale = Some("-1".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    // Negative scale is rejected; native dimensions are used.
    assert!((w - 400.0).abs() < 0.01);
    assert!((h - 300.0).abs() < 0.01);
}

#[test]
fn test_negative_width_falls_back_to_native() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.width = Some("-200".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 400.0).abs() < 0.01);
    assert!((h - 300.0).abs() < 0.01);
}

#[test]
fn test_negative_height_falls_back_to_native() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.height = Some("-150".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 400.0).abs() < 0.01);
    assert!((h - 300.0).abs() < 0.01);
}

#[test]
fn test_zero_scale_falls_back_to_native() {
    let attrs = {
        let mut built = ImageAttributes::default();
        built.scale = Some("0".to_string());
        built
    };
    let (w, h) = compute_image_dimensions(&attrs, 400.0, 300.0, 400.0 / 300.0);
    assert!((w - 400.0).abs() < 0.01);
    assert!((h - 300.0).abs() < 0.01);
}

#[test]
fn test_clamp_to_printable_no_clamping_needed() {
    let (w, h) = clamp_to_printable_area(200.0, 150.0, 500.0, 700.0, 200.0 / 150.0);
    assert!((w - 200.0).abs() < 0.01);
    assert!((h - 150.0).abs() < 0.01);
}

#[test]
fn test_clamp_to_printable_width_exceeds() {
    // 800x200 image, max 500x700 area, aspect 4.0
    let (w, h) = clamp_to_printable_area(800.0, 200.0, 500.0, 700.0, 4.0);
    assert!((w - 500.0).abs() < 0.01);
    assert!((h - 125.0).abs() < 0.01); // 500 / 4.0
}

#[test]
fn test_clamp_to_printable_height_exceeds() {
    // 200x800 image, max 500x700 area, aspect 0.25
    let (w, h) = clamp_to_printable_area(200.0, 800.0, 500.0, 700.0, 0.25);
    assert!((w - 175.0).abs() < 0.01); // 700 * 0.25
    assert!((h - 700.0).abs() < 0.01); // 175 / 0.25
}

#[test]
fn test_clamp_to_printable_height_exceeds_extreme_aspect_reclamps_width() {
    // Extreme wide image: aspect 4.0, height clamped to 700 would produce
    // width 2800 which exceeds max_w 500. Width must be re-clamped.
    let (w, h) = clamp_to_printable_area(2800.0, 700.0, 500.0, 700.0, 4.0);
    // Width-clamping branch fires first (2800 > 500)
    assert!((w - 500.0).abs() < 0.01);
    assert!((h - 125.0).abs() < 0.01); // 500 / 4.0
}

#[test]
fn test_clamp_to_printable_height_clamp_triggers_width_reclamp() {
    // Image that only exceeds height: 400x800 in 500x700 area, aspect 4.0
    // height 800 > max_h 700, so height-clamping branch runs.
    // max_h * aspect = 700 * 4.0 = 2800, which exceeds max_w 500.
    // Width must be re-clamped to 500, height adjusted to 500 / 4.0 = 125.
    let (w, h) = clamp_to_printable_area(400.0, 800.0, 500.0, 700.0, 4.0);
    assert!(w <= 500.0, "width {} must not exceed max_w 500", w);
    assert!((w - 500.0).abs() < 0.01);
    assert!((h - 125.0).abs() < 0.01); // 500 / 4.0
}

#[test]
fn test_clamp_to_printable_width_exceeds_then_height_reclamps() {
    // Square image (aspect=1.0) in a very short printable area.
    // Width-clamping branch fires first (2000 > 500), computing
    // clamped_h = 500/1.0 = 500, but max_h is only 50.
    // Height must be clamped to 50, then width re-adjusted to 50.
    let (w, h) = clamp_to_printable_area(2000.0, 2000.0, 500.0, 50.0, 1.0);
    assert!((w - 50.0).abs() < 0.01, "width {} should be 50.0", w);
    assert!((h - 50.0).abs() < 0.01, "height {} should be 50.0", h);
}

#[test]
fn test_safe_image_path_relative() {
    assert!(is_safe_image_path("photo.jpg"));
    assert!(is_safe_image_path("images/photo.jpg"));
    assert!(is_safe_image_path("sub/dir/photo.jpg"));
}

#[test]
fn test_safe_image_path_rejects_empty() {
    assert!(!is_safe_image_path(""));
}

#[test]
fn test_safe_image_path_rejects_null_bytes() {
    assert!(!is_safe_image_path("photo\0.jpg"));
    assert!(!is_safe_image_path("images/photo.jpg\0../../etc/shadow"));
}

#[test]
fn test_safe_image_path_rejects_absolute() {
    assert!(!is_safe_image_path("/etc/shadow.jpeg"));
    assert!(!is_safe_image_path("/home/user/photo.jpg"));
}

#[test]
fn test_safe_image_path_rejects_traversal() {
    assert!(!is_safe_image_path("../photo.jpg"));
    assert!(!is_safe_image_path("images/../../etc/shadow.jpeg"));
    assert!(!is_safe_image_path("sub/../../../photo.jpg"));
}

#[test]
fn test_safe_image_path_windows_style_strings() {
    // Platform-agnostic string checks for Windows-style paths.
    // On Unix, `Path::is_absolute()` doesn't flag `C:\` as absolute,
    // but `C:\` starts with a prefix that std::path::Component::Prefix
    // detects on Windows. We test the string patterns here to ensure
    // coverage regardless of platform.

    // Backslash-separated relative paths: allowed (treated as a single
    // filename component on Unix, or valid relative on Windows).
    assert!(is_safe_image_path(r"images\photo.jpg"));

    // Unix-style absolute path with leading slash: always rejected.
    assert!(!is_safe_image_path("/images/photo.jpg"));
}

#[test]
fn test_safe_image_path_windows_absolute_rejected() {
    // String-level checks reject Windows-style absolute paths on all platforms.
    assert!(!is_safe_image_path(r"C:\photo.jpg"));
    assert!(!is_safe_image_path(r"D:\Users\photo.jpg"));
    assert!(!is_safe_image_path(r"\\server\share\photo.jpg"));
    assert!(!is_safe_image_path("C:/photo.jpg"));
}

#[test]
fn test_safe_image_path_backslash_traversal_rejected() {
    // The shared `has_traversal` helper splits on both `/` and `\`,
    // so backslash-based traversal is now detected on all platforms.
    assert!(!is_safe_image_path(r"..\photo.jpg"));
    assert!(!is_safe_image_path(r"images\..\..\photo.jpg"));
}

#[cfg(unix)]
#[test]
fn test_symlink_image_is_rejected() {
    use std::os::unix::fs::symlink;

    // Use a unique subdirectory name (PID + thread name) so parallel test
    // threads never collide on the same directory.  The path must be
    // relative because `is_safe_image_path()` rejects absolute paths.
    let subdir = format!(
        "_test_symlink_img_{}_{}",
        std::process::id(),
        std::thread::current().name().unwrap_or("main")
    );
    let _ = std::fs::remove_dir_all(&subdir);
    std::fs::create_dir_all(&subdir).expect("create test dir");

    let target = format!("{subdir}/real.jpg");
    std::fs::write(&target, b"\xFF\xD8\xFF").expect("write target");
    let link = format!("{subdir}/link.jpg");
    symlink(&target, &link).expect("create symlink");

    let input = format!("{{title: T}}\n{{image: src={link}}}");
    let song = chordsketch_chordpro::parse(&input).expect("parse");
    let pdf = render_song(&song);
    let content = String::from_utf8_lossy(&pdf);
    // Image must NOT be embedded because src is a symlink.
    assert!(
        !content.contains("/Subtype /Image"),
        "symlink images must be rejected"
    );

    let _ = std::fs::remove_dir_all(&subdir);
}

#[test]
fn test_custom_margins_from_config() {
    let config = Config::defaults()
        .with_define("pdf.margins.top=100")
        .unwrap();
    let doc = PdfDocument::from_config(&config);
    assert!((doc.margin_top - 100.0).abs() < 0.01);
    // Other margins should keep defaults.
    assert!((doc.margin_bottom - MARGIN_BOTTOM).abs() < 0.01);
    assert!((doc.margin_left - MARGIN_LEFT).abs() < 0.01);
    assert!((doc.margin_right - MARGIN_RIGHT).abs() < 0.01);
}

#[test]
fn test_negative_margin_falls_back_to_default() {
    let config = Config::defaults()
        .with_define("pdf.margins.top=-100")
        .unwrap();
    let doc = PdfDocument::from_config(&config);
    assert!((doc.margin_top - MARGIN_TOP).abs() < 0.01);
}

#[test]
fn test_zero_margin_is_valid() {
    let config = Config::defaults().with_define("pdf.margins.top=0").unwrap();
    let doc = PdfDocument::from_config(&config);
    assert!(doc.margin_top.abs() < 0.01);
}

#[test]
fn test_excessive_margin_falls_back_to_default() {
    let config = Config::defaults()
        .with_define("pdf.margins.left=1000")
        .unwrap();
    let doc = PdfDocument::from_config(&config);
    assert!((doc.margin_left - MARGIN_LEFT).abs() < 0.01);
}

#[test]
fn test_custom_margins_affect_output() {
    let song = chordsketch_chordpro::parse("{title: Test}\nHello").unwrap();
    let default_pdf = render_song(&song);
    let config = Config::defaults()
        .with_define("pdf.margins.top=200")
        .unwrap();
    let custom_pdf = render_song_with_transpose(&song, 0, &config);
    // Different margins produce different PDF output.
    assert_ne!(default_pdf, custom_pdf);
}

/// The text-positioning (`Td`) operators of a rendered PDF, in order.
/// Page content streams are written uncompressed.
fn td_operators(pdf: &[u8]) -> Vec<String> {
    String::from_utf8_lossy(pdf)
        .lines()
        .filter(|l| l.ends_with(" Td"))
        .map(str::to_string)
        .collect()
}

#[test]
fn test_song_margin_override_on_first_song_starts_its_first_page_at_the_override() {
    let songs = chordsketch_chordpro::parse_multi(
        "{title: A}\n{+config.pdf.margins.top: 200}\nHello\n{new_song}\n{title: B}\nWorld",
    )
    .unwrap();
    let pdf = render_songs(&songs, &RenderOptions::new()).output;
    let at_override = format!("56 {} Td", fmt_f32(PAGE_H - 200.0));
    let at_base = format!("56 {} Td", fmt_f32(PAGE_H - MARGIN_TOP));
    let ops = td_operators(&pdf);
    // Song B (last) has no override and starts at the base margin; song A
    // (before it) starts at the overridden one.
    let override_pos = ops.iter().position(|op| *op == at_override);
    let last_base_pos = ops.iter().rposition(|op| *op == at_base);
    assert!(
        override_pos.is_some() && override_pos < last_base_pos,
        "song A's first line must sit at the overridden top margin and song B's at the base \
             margin; got {ops:?}"
    );
}

#[test]
fn test_song_margin_override_on_later_song_starts_its_first_page_at_the_override() {
    let songs = chordsketch_chordpro::parse_multi(
        "{title: A}\nHello\n{new_song}\n{title: B}\n{+config.pdf.margins.top: 200}\nWorld",
    )
    .unwrap();
    let pdf = render_songs(&songs, &RenderOptions::new()).output;
    let at_override = format!("56 {} Td", fmt_f32(PAGE_H - 200.0));
    let ops = td_operators(&pdf);
    assert!(
        ops.contains(&at_override),
        "song B's first line must sit at the overridden top margin ({at_override}); got {ops:?}"
    );
}

#[test]
fn test_reset_margins_from_config_on_empty_page_moves_cursor_to_new_top_margin() {
    let mut warnings = Vec::new();
    let mut doc = PdfDocument::new();
    let config = Config::defaults()
        .with_define("pdf.margins.top=200")
        .unwrap();
    doc.reset_margins_from_config(&config, &mut warnings);
    assert!((doc.y() - (PAGE_H - 200.0)).abs() < 0.01);
}

#[test]
fn test_fmt_f32_nan_produces_zero() {
    assert_eq!(fmt_f32(f32::NAN), "0");
}

#[test]
fn test_fmt_f32_infinity_produces_zero() {
    assert_eq!(fmt_f32(f32::INFINITY), "0");
    assert_eq!(fmt_f32(f32::NEG_INFINITY), "0");
}

#[test]
fn test_fmt_f32_normal_values() {
    assert_eq!(fmt_f32(1.0), "1");
    assert_eq!(fmt_f32(3.25), "3.25");
    assert_eq!(fmt_f32(0.0), "0");
    assert_eq!(fmt_f32(-5.5), "-5.5");
}
