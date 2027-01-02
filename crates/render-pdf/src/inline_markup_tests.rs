use super::test_support::render_song;
use super::*;

#[test]
fn test_bold_markup_uses_bold_font() {
    let input = "Hello <b>bold</b> world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // PDF should contain both Helvetica (regular) and HelveticaBold
    assert!(content.contains("/F1"));
    assert!(content.contains("/F2"));
    assert!(content.contains("bold"));
}

#[test]
fn test_italic_markup_uses_oblique_font() {
    let input = "Hello <i>italic</i> text";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/F3")); // HelveticaOblique
    assert!(content.contains("italic"));
}

#[test]
fn test_bold_italic_markup_uses_bold_oblique_font() {
    let input = "<b><i>bold italic</i></b>";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/F4")); // HelveticaBoldOblique
    assert!(content.contains("bold italic"));
}

#[test]
fn test_markup_with_chords_produces_valid_pdf() {
    let input = "[Am]Hello <b>bold</b> world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Am"));
    assert!(content.contains("bold"));
}

fn td_x_of(content: &str, literal: &str) -> f32 {
    let tj = format!("({literal}) Tj");
    let lines: Vec<&str> = content.lines().collect();
    let idx = lines
        .iter()
        .position(|l| *l == tj)
        .unwrap_or_else(|| panic!("no `{tj}` in content stream"));
    let td = lines[idx - 1];
    assert!(
        td.ends_with(" Td"),
        "expected a Td before `{tj}`, got `{td}`"
    );
    td.split_whitespace().next().unwrap().parse().unwrap()
}

#[test]
fn test_bold_span_advances_by_helvetica_bold_width() {
    let song = chordsketch_chordpro::parse("<b>Wonderful</b> day").unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    let left = td_x_of(&content, "Wonderful");
    let afm: [f32; 9] = [
        944.0, 611.0, 611.0, 611.0, 556.0, 389.0, 333.0, 611.0, 278.0,
    ];
    let expected = left + afm.iter().sum::<f32>() * LYRICS_SIZE / 1000.0;
    let actual = td_x_of(&content, " day");
    assert!(
        (actual - expected).abs() <= 0.011,
        "text after a bold span starts at {actual}, expected {expected} (Helvetica-Bold widths)"
    );
}

#[test]
fn test_bold_char_width_differs_from_regular() {
    assert!((char_width_bold('W') - 0.944).abs() < 1e-6);
    assert!((char_width_bold('a') - 0.556).abs() < 1e-6);
    assert!((char_width_bold('i') - 0.278).abs() < 1e-6);
    assert!(char_width_bold('A') > char_width('A'));
}

#[test]
fn test_chord_name_width_uses_bold_metrics() {
    let song = chordsketch_chordpro::parse("[Gsus4]a[D]b").unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    let first = td_x_of(&content, "Gsus4");
    let next = td_x_of(&content, "D");
    let afm: [f32; 5] = [778.0, 556.0, 611.0, 556.0, 556.0];
    let expected = first + afm.iter().sum::<f32>() * CHORD_SIZE / 1000.0 + 2.0;
    assert!(
        (next - expected).abs() <= 0.011,
        "next chord starts at {next}, expected {expected} (Helvetica-Bold widths)"
    );
}

#[test]
fn test_span_weight_bold_uses_bold_font() {
    let input = r#"<span weight="bold">weighted</span>"#;
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("/F2")); // HelveticaBold
    assert!(content.contains("weighted"));
}
