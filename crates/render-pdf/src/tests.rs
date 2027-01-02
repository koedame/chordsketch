use super::test_support::{render_song, render_song_with_warnings};
use super::*;

#[test]
fn unrecognised_diagrams_orientation_emits_warning_in_pdf_renderer() {
    // Sister test to render-html's
    // `unrecognised_diagrams_orientation_emits_warning_and_falls_back_to_vertical`.
    // PDF can't easily assert "no horizontal class" because the binary
    // stream is opaque, but it can assert the warning surfaces — which
    // is the user-visible signal that matters.
    let song = chordsketch_chordpro::parse(
        "{title: t}\n{+config.diagrams.orientation: horizonal}\n{diagrams}\n[Am]Hi",
    )
    .unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("diagrams.orientation")
                && w.message.contains("horizonal")
                && w.message.contains("default")),
        "expected a warning naming the bad value; got: {:?}",
        result.warnings,
    );
}

#[test]
fn empty_diagrams_orientation_emits_no_warning_in_pdf_renderer() {
    // Sister test to render-html's
    // `empty_diagrams_orientation_emits_no_warning`. The lenient
    // resolver treats `Some("")` the same as `None`; an explicit
    // empty config value must not produce a noisy warning in the
    // PDF renderer either.
    let song = chordsketch_chordpro::parse(
        "{title: t}\n{+config.diagrams.orientation: }\n{diagrams}\n[Am]Hi",
    )
    .unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.message.contains("diagrams.orientation")),
        "empty value must not warn; got: {:?}",
        result.warnings,
    );
}

#[test]
fn horizontal_string_order_config_key_is_ignored_in_pdf_renderer() {
    // Sister test to render-html's
    // `horizontal_string_order_config_key_is_ignored`. The
    // `diagrams.horizontal_string_order` key was retired together
    // with the player-view alternative. The PDF
    // renderer must therefore NOT warn on the unknown key.
    let song = chordsketch_chordpro::parse(
        "{title: t}\n{+config.diagrams.orientation: horizontal}\n\
             {+config.diagrams.horizontal_string_order: anything}\n{diagrams}\n[Am]Hi",
    )
    .unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        !result
            .warnings
            .iter()
            .any(|w| w.message.contains("diagrams.horizontal_string_order")),
        "horizontal_string_order key must not emit a warning; got: {:?}",
        result.warnings,
    );
}

#[test]
fn test_produces_valid_pdf() {
    let song = chordsketch_chordpro::parse("{title: Test}\n[Am]Hello [G]world").unwrap();
    let bytes = render_song(&song);
    assert!(!bytes.is_empty());
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
}

#[test]
fn test_empty_song() {
    let song = chordsketch_chordpro::parse("").unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn test_render_success() {
    let result = crate::render("{title: Test}\n[G]Hello", &RenderOptions::new())
        .expect("within the size limit");
    assert!(result.output.starts_with(b"%PDF"));
}

#[test]
fn test_render_error() {
    let result = crate::render("{unclosed", &RenderOptions::new()).expect("within the size limit");
    assert!(result.has_parse_errors());
}

#[test]
fn test_full_song() {
    let input = "\
{title: Amazing Grace}
{subtitle: Traditional}

{start_of_verse}
[G]Amazing [G7]grace
{end_of_verse}

{comment: Repeat}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    // Should contain the title text in the content stream
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Amazing Grace"));
}

#[test]
fn test_stream_length_matches_content() {
    let song = chordsketch_chordpro::parse("{title: Test}\n[Am]Hello").unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);

    // Find all /Length N declarations and verify they match the actual
    // stream content between "stream\n" and "\nendstream".
    for length_match in content.match_indices("/Length ") {
        let after = &content[length_match.0 + 8..];
        let end = after.find(' ').or_else(|| after.find('>')).unwrap();
        let declared_len: usize = after[..end].trim().parse().unwrap();

        // Find the stream start after this /Length
        let stream_start_offset =
            length_match.0 + content[length_match.0..].find("stream\n").unwrap() + 7;
        let endstream_offset =
            length_match.0 + content[length_match.0..].find("\nendstream").unwrap();
        let actual_len = endstream_offset - stream_start_offset;
        assert_eq!(
            declared_len, actual_len,
            "/Length {declared_len} does not match actual stream size {actual_len}"
        );
    }
}

#[test]
fn test_pdf_escape() {
    assert_eq!(pdf_escape("hello"), "hello");
    assert_eq!(pdf_escape("a(b)c"), "a\\(b\\)c");
    assert_eq!(pdf_escape("back\\slash"), "back\\\\slash");
}

#[test]
fn test_pdf_escape_latin1_accented() {
    // é (U+00E9) → octal 351
    assert_eq!(pdf_escape("café"), "caf\\351");
    // ü (U+00FC) → octal 374
    assert_eq!(pdf_escape("über"), "\\374ber");
    // ñ (U+00F1) → octal 361
    assert_eq!(pdf_escape("España"), "Espa\\361a");
    // ß (U+00DF) → octal 337
    assert_eq!(pdf_escape("Straße"), "Stra\\337e");
}

#[test]
fn test_pdf_escape_non_latin1_replaced() {
    // pdf_escape() handles WinAnsiEncoding only; CJK characters that arrive
    // here are replaced with '?'. In practice, `text_at*` methods route
    // non-Latin-1 characters to the CID font path (encode_cid_text) and
    // never call pdf_escape() on them.
    assert_eq!(pdf_escape("日本語"), "???");
    assert_eq!(pdf_escape("hello 世界"), "hello ??");
}

/// CJK characters in song titles and lyrics must appear in the PDF via the
/// CID composite font (/F5), not as '?' placeholders.
#[test]
fn test_cjk_renders_via_cid_font() {
    let song = chordsketch_chordpro::parse("{title: 桜}\n日本語の歌詞").unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"), "must produce a PDF");

    let text = String::from_utf8_lossy(&bytes);
    // The CID composite font object must be present.
    assert!(
        text.contains("/Subtype /CIDFontType0"),
        "CIDFontType0 object must appear when CJK glyphs are used"
    );
    assert!(
        text.contains("/Subtype /Type0"),
        "Type0 composite font wrapper must be present"
    );
    assert!(
        text.contains("/Encoding /Identity-H"),
        "Identity-H encoding must be specified for the CID font"
    );
    // CJK text is encoded as hex CID sequences, never as '?' literals.
    // The title '桜' is a single kanji; verify at least one <CCCC> sequence
    // appears (4 uppercase hex digits enclosed in angle brackets).
    assert!(
        bytes.windows(6).any(|w| {
            w[0] == b'<' && w[1..5].iter().all(|b| b.is_ascii_hexdigit()) && w[5] == b'>'
        }),
        "CID hex glyph sequence must appear in content stream"
    );
}

#[test]
fn test_cid_text_written_as_cids_when_the_font_is_cid_keyed() {
    // In the bundled CJK subset glyph IDs and CIDs differ; U+3042 is
    // CID 1461 (Adobe-Japan1), a content stream must name that CID.
    let (hex, mappings) = encode_cid_text(CidFont::Cjk, "\u{3042}");
    assert_eq!(hex, format!("{:04X}", 1461));
    assert_eq!(mappings, vec![(1461, '\u{3042}')]);
    assert_ne!(CidFont::Cjk.glyph_id('\u{3042}').0, 1461);
}

#[test]
fn test_accidentals_route_to_the_accidentals_font_of_the_same_weight() {
    assert_eq!(cid_font_for('♭', false), Some(CidFont::AccidentalsRegular));
    assert_eq!(cid_font_for('♮', true), Some(CidFont::AccidentalsBold));
    assert_eq!(cid_font_for('♯', true), Some(CidFont::AccidentalsBold));
    assert_eq!(cid_font_for('\u{3042}', true), Some(CidFont::Cjk));
    assert_eq!(cid_font_for('b', true), None);
    assert_eq!(cid_font_for('é', true), None);
}

#[test]
fn test_accidentals_fonts_cover_the_three_symbols() {
    for font in [CidFont::AccidentalsRegular, CidFont::AccidentalsBold] {
        for c in ['♭', '♮', '♯'] {
            assert_ne!(font.glyph_id(c).0, 0, "{font:?} lacks {c}");
            assert_ne!(font.cid(c), 0, "{font:?} has no CID for {c}");
        }
    }
}

#[test]
fn test_chord_accidentals_are_drawn_without_pulling_in_the_cjk_font() {
    let song = chordsketch_chordpro::parse("[Bb]Hello [F#m7b5]world").unwrap();
    let bytes = render_song(&song);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        text.contains("/BaseFont /NotoSansJP-Bold-Accidentals"),
        "chord names are bold, so the bold accidentals font must be embedded"
    );
    assert!(
        !text.contains("NotoSansCJK"),
        "a song with only accidentals must not embed the CJK font"
    );
    assert!(
        bytes.len() < 50_000,
        "accidentals-only PDF is {} bytes",
        bytes.len()
    );
    // ToUnicode maps the CIDs back to ♭ (U+266D) and ♯ (U+266F) so the
    // chord names stay searchable and copyable.
    assert!(text.contains("<266D>"), "ToUnicode must map to U+266D");
    assert!(text.contains("<266F>"), "ToUnicode must map to U+266F");
}

#[test]
fn test_chord_accidentals_and_cjk_lyrics_share_a_document() {
    let song = chordsketch_chordpro::parse("[Bb]\u{65E5}\u{672C}\u{8A9E} [Eb]lyrics").unwrap();
    let bytes = render_song(&song);
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/BaseFont /NotoSansCJK-Regular-Subset"));
    assert!(text.contains("/BaseFont /NotoSansJP-Bold-Accidentals"));
    let objects = text.matches(" 0 obj\n").count();
    let xref_entries = text
        .split("xref\n0 ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse::<usize>().ok())
        .unwrap();
    assert_eq!(xref_entries, objects + 1, "xref must count every object");
}

/// Mixed ASCII and CJK in the same song must produce a valid PDF that
/// contains both Helvetica segments and CID font segments.
#[test]
fn test_mixed_ascii_and_cjk() {
    let song =
        chordsketch_chordpro::parse("{title: Sakura 桜}\n[Am]Hello [G]世界\nEnd of song").unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let text = String::from_utf8_lossy(&bytes);
    // Both Latin-1 and CID fonts must be present.
    assert!(
        text.contains("Helvetica"),
        "Helvetica Type1 font must be present"
    );
    assert!(
        text.contains("CIDFontType0"),
        "CID font must be present for kanji"
    );
}

/// A song with only ASCII content must NOT include the CID font objects —
/// the CID font chain is a conditional overhead.
#[test]
fn test_ascii_only_has_no_cid_font() {
    let song = chordsketch_chordpro::parse("{title: Test}\n[G]Hello world").unwrap();
    let bytes = render_song(&song);
    let text = String::from_utf8_lossy(&bytes);
    assert!(
        !text.contains("CIDFontType0"),
        "CID font must not appear in ASCII-only PDFs"
    );
}

#[test]
fn test_missing_glyph_gid0_not_in_to_unicode_cmap() {
    // Regression test for #1676: characters absent from the bundled font map to
    // GID 0 (.notdef) in the content stream. GID 0 must NOT appear in the
    // ToUnicode CMap (PDF spec §9.10.3).
    //
    // U+1F600 (😀) and U+1F601 (😁) are emoji not present in the Noto Sans CJK
    // subset, so both produce GID 0 in the hex string. The CID font chain MUST
    // still be emitted (cid_needed=true) because /F5 was referenced in the
    // content stream — even though no non-GID-0 mappings exist.
    let song = chordsketch_chordpro::parse("{title: T}\n\u{1F600}\u{1F601}").unwrap();
    let bytes = render_song(&song);
    let text = String::from_utf8_lossy(&bytes);
    // The hex content stream should encode both characters as GID 0.
    assert!(
        text.contains("<00000000>"),
        "both missing glyphs should emit GID 0"
    );
    // GID 0 must not appear as a source entry in the ToUnicode CMap.
    assert!(
        !text.contains("<0000> <"),
        "GID 0 (.notdef) must not appear as a CMap source entry"
    );
    // The CID font chain must still be present because /F5 was used in the
    // content stream. Absence would produce an invalid PDF referencing an
    // undeclared font resource (PDF spec §7.8.3).
    assert!(
        text.contains("CIDFontType0"),
        "CID font chain must be emitted even when all glyphs map to GID 0"
    );
}

#[test]
fn test_pdf_escape_mixed_ascii_latin1() {
    assert_eq!(pdf_escape("résumé"), "r\\351sum\\351");
    // Non-breaking space (U+00A0) → octal 240
    assert_eq!(pdf_escape("a\u{00A0}b"), "a\\240b");
}

#[test]
fn test_pdf_escape_winansi_0x80_range() {
    // Euro sign (U+20AC → 0x80)
    assert_eq!(pdf_escape("\u{20AC}"), "\\200");
    // Left single quotation mark (U+2018 → 0x91)
    assert_eq!(pdf_escape("\u{2018}"), "\\221");
    // Right single quotation mark (U+2019 → 0x92)
    assert_eq!(pdf_escape("\u{2019}"), "\\222");
    // Left double quotation mark (U+201C → 0x93)
    assert_eq!(pdf_escape("\u{201C}"), "\\223");
    // Right double quotation mark (U+201D → 0x94)
    assert_eq!(pdf_escape("\u{201D}"), "\\224");
    // En dash (U+2013 → 0x96)
    assert_eq!(pdf_escape("\u{2013}"), "\\226");
    // Em dash (U+2014 → 0x97)
    assert_eq!(pdf_escape("\u{2014}"), "\\227");
    // Horizontal ellipsis (U+2026 → 0x85)
    assert_eq!(pdf_escape("\u{2026}"), "\\205");
    // Trade mark sign (U+2122 → 0x99)
    assert_eq!(pdf_escape("\u{2122}"), "\\231");
    // Bullet (U+2022 → 0x95)
    assert_eq!(pdf_escape("\u{2022}"), "\\225");
}

#[test]
fn test_pdf_escape_winansi_mixed() {
    // Smart quotes in lyrics: "Don't stop"
    assert_eq!(
        pdf_escape("\u{201C}Don\u{2019}t stop\u{201D}"),
        "\\223Don\\222t stop\\224"
    );
    // Price with Euro sign: €50
    assert_eq!(pdf_escape("\u{20AC}50"), "\\20050");
}

#[test]
fn test_render_grid_section() {
    let input = "{start_of_grid}\n| Am . | C . |\n{end_of_grid}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Grid"));
}

// --- Custom sections (#108) ---

#[test]
fn test_custom_section_in_pdf() {
    let input = "\
{title: Test}

{start_of_intro: Guitar}
[Am]Intro line
{end_of_intro}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Intro: Guitar"));
}

// --- Issue #109: {chorus} recall ---

#[test]
fn test_chorus_recall_produces_valid_pdf() {
    let input = "\
{start_of_chorus}
[G]La la la
{end_of_chorus}

{chorus}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF-1.4"));
    assert!(bytes.ends_with(b"%%EOF\n"));
    // "Chorus" label should appear at least twice in the content stream
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.matches("Chorus").count() >= 2);
}

#[test]
fn test_chorus_recall_with_label() {
    let input = "\
{start_of_chorus}
Sing along
{end_of_chorus}

{chorus: Repeat}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Chorus: Repeat"));
}

#[test]
fn test_chorus_recall_no_chorus_defined() {
    let input = "{chorus}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Chorus"));
}

#[test]
fn test_chorus_recall_limit_exceeded() {
    let mut input = String::from("{start_of_chorus}\nChorus line\n{end_of_chorus}\n");
    for _ in 0..1005 {
        input.push_str("{chorus}\n");
    }
    let song = chordsketch_chordpro::parse(&input).unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(result.output.starts_with(b"%PDF"));
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("chorus recall limit")),
        "should warn when chorus recall limit is exceeded"
    );
}

#[test]
fn test_chorus_recall_respects_diagrams_off() {
    // When {diagrams: off} is active, chorus recall should not render
    // chord diagrams from {define} directives inside the chorus body.
    let input = "\
{diagrams: off}
{start_of_chorus}
{define: Am base-fret 1 frets x 0 2 2 1 0}
[Am]Chorus line
{end_of_chorus}
{chorus}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Chord diagrams use Bezier curves for finger dots. When diagrams are
    // off, no circle drawing operations should appear from the diagram renderer.
    // Compare against a render with diagrams on to ensure the assertion is meaningful.
    let input_on = "\
{start_of_chorus}
{define: Am base-fret 1 frets x 0 2 2 1 0}
[Am]Chorus line
{end_of_chorus}
{chorus}";
    let song_on = chordsketch_chordpro::parse(input_on).unwrap();
    let bytes_on = render_song(&song_on);
    let content_on = String::from_utf8_lossy(&bytes_on);
    // "re f" counts PDF rectangle-fill operations emitted by
    // render_chord_diagram_pdf for the fret grid (nut, strings, frets are
    // filled rects). The two inputs differ only by the diagram, so the
    // delta is the grid.
    let diagram_lines_off = content.matches("re f").count();
    let diagram_lines_on = content_on.matches("re f").count();
    assert!(
        diagram_lines_on > diagram_lines_off,
        "diagrams=on should produce more grid-rect ops than diagrams=off"
    );
}

// --- Case-insensitive {diagrams} directive (#652) ---

#[test]
fn test_diagrams_off_case_insensitive_pdf() {
    let input = "{diagrams: Off}\n{define: Am base-fret 1 frets x 0 2 2 1 0}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // When diagrams are suppressed the chord-name title ("Am") written by
    // render_chord_diagram_pdf must not appear in the PDF content stream.
    // This input has no lyrics, so "Am" would only appear as the diagram title.
    assert!(
        !content.contains("Am"),
        "diagrams=Off should suppress diagrams in PDF (case-insensitive)"
    );
}

#[test]
fn test_diagrams_off_uppercase_pdf() {
    let input = "{diagrams: OFF}\n{define: Am base-fret 1 frets x 0 2 2 1 0}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // When diagrams are suppressed the chord-name title ("Am") written by
    // render_chord_diagram_pdf must not appear in the PDF content stream.
    // This input has no lyrics, so "Am" would only appear as the diagram title.
    assert!(
        !content.contains("Am"),
        "diagrams=OFF should suppress diagrams in PDF (case-insensitive)"
    );
}

#[test]
fn test_custom_section_solo_in_pdf() {
    let input = "{start_of_solo}\n[Em]Solo\n{end_of_solo}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Solo"));
}

#[test]
fn test_render_grid_section_with_label() {
    let input = "{start_of_grid: Intro}\n| Am |\n{end_of_grid}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Grid: Intro"));
}

#[test]
fn test_define_display_name_in_pdf_output() {
    let input = "{define: Am base-fret 1 frets x 0 2 2 1 0 display \"A minor\"}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(
        content.contains("A minor"),
        "display name should appear in rendered PDF output"
    );
}

#[test]
fn test_define_display_name_in_pdf_auto_diagram_title() {
    // `{diagrams: off}` keeps the define from drawing inline, so the
    // chord's diagram comes from the end-of-song block. The display name
    // then appears twice: once as the chord above the lyric, once as the
    // diagram's title.
    let input = "{diagrams: off}\n{define: Am base-fret 1 frets x 0 2 2 1 0 display \"Aminor\"}\n\
                     {diagrams: guitar}\n[Am]Hi";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert_eq!(
        content.matches("Aminor").count(),
        2,
        "the auto diagram's title must use the define's display name"
    );
}

#[test]
fn test_define_with_fingers_in_pdf_output() {
    let input = "{define: C base-fret 1 frets x 3 2 0 1 0 fingers 0 3 2 0 1 0}";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // PDF text streams should contain finger numbers
    assert!(
        content.contains("(3)"),
        "finger numbers should appear in rendered PDF output"
    );
}
