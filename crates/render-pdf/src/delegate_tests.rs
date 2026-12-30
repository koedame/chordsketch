use super::test_support::{render_song, render_song_with_warnings};
use super::*;

#[test]
fn test_abc_section_in_pdf() {
    let input = "{start_of_abc: Melody}\nX:1\n{end_of_abc}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("ABC: Melody"));
}

#[test]
fn test_ly_section_in_pdf() {
    let input = "{start_of_ly}\nnotes\n{end_of_ly}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Lilypond"));
}

#[test]
fn test_svg_section_in_pdf() {
    let input = "{start_of_svg}\n<svg/>\n{end_of_svg}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("SVG"));
}

#[test]
fn test_textblock_section_in_pdf() {
    let input = "{start_of_textblock}\nText\n{end_of_textblock}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Textblock"));
}

#[test]
fn test_musicxml_section_in_pdf() {
    let input = "{start_of_musicxml: Score}\n<score-partwise/>\n{end_of_musicxml}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("MusicXML"));
}

// #1825 — Notation blocks emit a structured warning AND skip the
// body source so it does not land in the PDF as plain text.

#[test]
fn test_abc_block_emits_warning_and_skips_body() {
    let input = "{start_of_abc: Melody}\nX:1\nK:C\nCDEF\n{end_of_abc}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("ABC") && w.message.contains("omitted")),
        "expected at least one warning mentioning `ABC` and `omitted`; got {:?}",
        result.warnings,
    );
    let content = String::from_utf8_lossy(&result.output);
    // The section label must still appear (so readers see where
    // the block was), but the notation source must not.
    assert!(content.contains("ABC: Melody"));
    assert!(
        !content.contains("CDEF"),
        "ABC body content must not leak into the PDF as plain text",
    );
    // The explanatory placeholder line must reach the output.
    assert!(content.contains("[ABC block omitted"));
}

#[test]
fn test_ly_block_emits_warning_and_skips_body() {
    let input = "{start_of_ly}\n\\relative c' { c4 d }\n{end_of_ly}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("Lilypond"))
    );
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("[Lilypond block omitted"));
    assert!(
        !content.contains("\\relative"),
        "Lilypond body content must not leak into the PDF"
    );
}

#[test]
fn test_svg_block_emits_warning_and_skips_body() {
    let input = "{start_of_svg}\n<svg><circle r=\"10\"/></svg>\n{end_of_svg}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(result.warnings.iter().any(|w| w.message.contains("SVG")));
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("[SVG block omitted"));
    assert!(
        !content.contains("<circle"),
        "SVG body content must not leak into the PDF"
    );
}

#[test]
fn test_musicxml_block_emits_warning_and_skips_body() {
    let input =
        "{start_of_musicxml: Score}\n<score-partwise>notes</score-partwise>\n{end_of_musicxml}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("MusicXML"))
    );
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("[MusicXML block omitted"));
    assert!(
        !content.contains("<score-partwise"),
        "MusicXML body content must not leak into the PDF",
    );
}

#[test]
fn test_content_after_notation_block_still_renders() {
    // The skip-until-end window must close at the matching
    // `EndOf…` directive. Content after the block is rendered
    // normally.
    let input = "{title: T}\n{start_of_abc}\nbody\n{end_of_abc}\n[C]Hello world\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(result.warnings.iter().any(|w| w.message.contains("ABC")));
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("Hello world"));
    assert!(!content.contains("body"));
}

// #1969 — edge-case coverage for the notation-block skip window.

#[test]
fn test_notation_block_inside_chorus_is_excluded_from_recall() {
    // A notation block INSIDE a chorus body must:
    //   (a) still produce its structured warning at the initial
    //       render, and
    //   (b) NOT be replayed by a subsequent `{chorus}` recall —
    //       lines are only appended to the chorus buffer from the
    //       default match arm, which the notation-block
    //       short-circuit bypasses. A recall after this source
    //       therefore only replays the surrounding lyrics, not
    //       the placeholder.
    let input = "{start_of_chorus}\n\
                     [G]Sing along\n\
                     {start_of_abc}\n\
                     X:1\n\
                     {end_of_abc}\n\
                     [C]another line\n\
                     {end_of_chorus}\n\
                     {chorus}\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    // One ABC block seen once → at most one ABC warning. The
    // recall must NOT produce a second.
    let abc_warnings = result
        .warnings
        .iter()
        .filter(|w| w.message.contains("ABC"))
        .count();
    assert_eq!(
        abc_warnings, 1,
        "exactly one ABC warning expected (recall must not re-emit); got {:?}",
        result.warnings,
    );
    let content = String::from_utf8_lossy(&result.output);
    // The surrounding chorus lyrics are recalled normally.
    assert!(content.contains("Sing along"));
    assert!(content.contains("another line"));
}

#[test]
fn test_unterminated_block_keeps_the_rest_of_the_song_and_is_reported() {
    let input = "{title: T}\n[C]Before\n{start_of_abc}\n[G]After\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.kind == WarningKind::UnclosedSection),
        "{:?}",
        result.warnings,
    );
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("Before"));
    assert!(content.contains("After"));
    assert!(!content.contains("block omitted"));
}

#[test]
fn test_stray_end_of_notation_is_silently_ignored() {
    // A stray `{end_of_abc}` outside any notation block must not
    // panic and must not produce a spurious warning. The skip
    // state is `None` at that point, so the End directive flows
    // through the default match arm (which treats it like any
    // other unknown directive — rendered via `render_directive`
    // but with no special behaviour for EndOf variants).
    let input = "{title: T}\n[C]Hello\n{end_of_abc}\n[D]World\n";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.message.contains("ABC") && w.message.contains("omitted")),
        "stray `end_of_abc` must not trigger the notation-block warning; got {:?}",
        result.warnings,
    );
    let content = String::from_utf8_lossy(&result.output);
    assert!(content.contains("Hello"));
    assert!(content.contains("World"));
}
