use super::test_support::render_song;

#[test]
fn test_comment_normal_renders_text() {
    let input = "{comment: This is normal}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("This is normal"),
        "normal comment text should appear in PDF"
    );
}

#[test]
fn test_comment_italic_renders_text() {
    let input = "{comment_italic: Italic note}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("Italic note"),
        "italic comment text should appear in PDF"
    );
}

#[test]
fn test_comment_box_renders_with_rect() {
    let input = "{comment_box: Boxed note}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("Boxed note"),
        "boxed comment text should appear in PDF"
    );
    // Boxed comments use "re S" (rect stroke) PDF operator.
    assert!(
        content.contains("re S"),
        "boxed comment should draw a rectangle border"
    );
}

#[test]
fn test_comment_normal_no_rect() {
    let input = "{comment: No box here}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        !content.contains("re S"),
        "normal comment should not draw a rectangle"
    );
}
