//! Properties of the three renderers: they return for every input, escape or
//! sanitise what they were given, and keep chords aligned over the lyric.

mod common;

use chordsketch_chordpro::parse_lenient;
use common::chordpro_text;
use proptest::prelude::*;

/// Fragments of hostile SVG. Each one is the shape of a bypass that was fixed
/// in the sanitiser (81e6926f, 949856e4, 9a61067c, 29e100a6, 144a943e).
fn hostile_svg() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "<svg>",
        "</svg>",
        "<rect width=\"1\"/>",
        "<script>",
        "</script>",
        "<SCRIPT>",
        "<script\n>",
        "<!--",
        "-->",
        "<![CDATA[",
        "]]>",
        "<foreignObject>",
        "</foreignObject>",
        "<a href=\"javascript:alert(1)\">",
        "<a href=\" JaVa\tScRiPt:alert(1)\">",
        "<a xlink:href=\"java&#x73;cript:alert(1)\">",
        "<rect onload=\"x()\"/>",
        "<rect onclick = 'x()'/>",
        "<use href=\"data:text/html,x\"/>",
        "<style>@import 'x'</style>",
        "<image href=\"http://x/y\"/>",
        "alert(1)",
        "\u{0}",
        "<",
        ">",
        "\"",
        "'",
        "&",
        "\u{65E5}\u{672C}",
    ]);
    prop::collection::vec(piece, 0..24).prop_map(|v| v.concat())
}

fn svg_song(svg: &str) -> String {
    format!("{{title: T}}\n{{start_of_svg}}\n{svg}\n{{end_of_svg}}\n")
}

proptest! {
    #![proptest_config(common::config())]

    /// Rendering returns for every input, in every renderer.
    #[test]
    fn rendering_arbitrary_text_never_panics(input in chordpro_text()) {
        let _ = chordsketch_render_text::render(&input);
        let _ = chordsketch_render_html::render(&input);
        let _ = chordsketch_render_pdf::try_render(&input);
    }

    /// A transpose directive with any value, combined with any CLI offset,
    /// renders without panicking and without overflowing the i8 range
    /// (f6aa85ed, 61507f0b, cd4d91f7, 43fe1e3d).
    #[test]
    fn transpose_directive_with_any_value_renders(value in "[ -~]{0,8}", cli in any::<i8>()) {
        let song = parse_lenient(&format!("{{transpose: {value}}}\n[C]la [Am7/G]la\n")).song;
        let config = chordsketch_chordpro::config::Config::defaults();
        let _ = chordsketch_render_text::render_song_with_warnings(&song, cli, &config);
        let _ = chordsketch_render_html::render_song_with_warnings(&song, cli, &config);
        let _ = chordsketch_render_pdf::render_song_with_warnings(&song, cli, &config);
    }

    /// The three renderers agree on whether a `{transpose}` value is worth a
    /// warning (an empty value is not).
    #[test]
    fn renderers_agree_on_transpose_warnings(value in "[ -~]{0,6}") {
        let song = parse_lenient(&format!("{{transpose: {value}}}\n[C]la\n")).song;
        let config = chordsketch_chordpro::config::Config::defaults();
        let text = !chordsketch_render_text::render_song_with_warnings(&song, 0, &config).warnings.is_empty();
        let html = !chordsketch_render_html::render_song_with_warnings(&song, 0, &config).warnings.is_empty();
        let pdf = !chordsketch_render_pdf::render_song_with_warnings(&song, 0, &config).warnings.is_empty();
        prop_assert_eq!(text, html);
        prop_assert_eq!(html, pdf);
    }

    /// Raw SVG in a `{start_of_svg}` section never reaches the HTML output
    /// as script, an event handler or a script URL, however it is cased,
    /// spaced or entity-encoded.
    #[test]
    fn html_output_has_no_active_content_from_svg_sections(svg in hostile_svg()) {
        let html = chordsketch_render_html::render(&svg_song(&svg)).to_ascii_lowercase();
        prop_assert!(!html.contains("<script"), "script in {html}");
        prop_assert!(!html.contains("javascript:"), "script URL in {html}");
        for handler in ["onload", "onclick", "onerror", "onmouseover"] {
            let at_attribute = html.match_indices(handler).any(|(i, _)| {
                html[i + handler.len()..].trim_start().starts_with('=')
                    && html[..i].ends_with(|c: char| c.is_whitespace() || c == '"' || c == '\'')
            });
            prop_assert!(!at_attribute, "{handler} attribute in {html}");
        }
    }

    /// Markup in titles and lyrics is escaped: no tag the author did not
    /// write as ChordPro reaches the HTML body.
    #[test]
    fn html_escapes_angle_brackets_in_titles_and_lyrics(text in "[a-z<>&\"' /=]{1,30}") {
        let html = chordsketch_render_html::render(&format!("{{title: {text}}}\n[C]{text}\n"));
        prop_assert!(!html.contains("<script"));
        prop_assert!(!html.to_ascii_lowercase().contains("<img"));
    }

    /// Chords stay over the character they were written before, measured in
    /// terminal columns: a full-width kana is two columns wide (0c6b604d).
    #[test]
    fn text_chord_sits_at_the_display_column_of_its_lyric(
        before in "[a-z\u{3042}-\u{3093}]{1,6}",
        after in "[a-z\u{3042}-\u{3093}]{1,6}",
    ) {
        let text = chordsketch_render_text::render(&format!("{before}[C]{after}\n"));
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        let [chords, lyrics] = lines[..] else {
            return Err(TestCaseError::fail(format!("expected two lines: {text:?}")));
        };
        let columns = |s: &str| s.chars().map(|c| if c.is_ascii() { 1 } else { 2 }).sum::<usize>();
        prop_assert_eq!(columns(&chords[..chords.find('C').unwrap()]), columns(&before));
        prop_assert_eq!(lyrics, format!("{before}{after}"));
    }

    /// Songs are separated by a bounded gap: rendering many songs never
    /// stacks three blank lines (68ae10c1).
    #[test]
    fn text_output_never_has_three_blank_lines_in_a_row(count in 1usize..5, eol in prop::sample::select(vec!["\n", "\r\n"])) {
        let input = (0..count)
            .map(|i| format!("{{title: S{i}}}{eol}[C]la{eol}"))
            .collect::<Vec<_>>()
            .join(&format!("{{new_song}}{eol}"));
        let songs = chordsketch_chordpro::parse_multi_lenient(&input).into_songs();
        let text = chordsketch_render_text::render_songs(&songs);
        prop_assert!(!text.contains("\n\n\n\n"), "{text:?}");
    }

    /// Every `/Length` the PDF declares is the real size of its stream, for
    /// any text, including multi-byte text (1763f0eb).
    #[test]
    fn pdf_stream_lengths_match_their_content(input in chordpro_text()) {
        let Ok(pdf) = chordsketch_render_pdf::try_render(&input) else { return Ok(()); };
        let find = |from: usize, needle: &[u8]| {
            pdf[from..].windows(needle.len()).position(|w| w == needle).map(|i| from + i)
        };
        let mut at = 0;
        while let Some(i) = find(at, b"/Length ") {
            let digits_from = i + b"/Length ".len();
            let digits: String = pdf[digits_from..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| b as char).collect();
            let declared: usize = digits.parse().expect("a /Length is a number");
            let stream = find(i, b"stream\n").expect("a stream follows /Length") + b"stream\n".len();
            let end = find(stream, b"\nendstream").expect("the stream ends");
            prop_assert_eq!(declared, end - stream);
            at = end;
        }
    }
}
