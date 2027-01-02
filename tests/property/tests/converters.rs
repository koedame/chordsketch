//! Properties of the importers and converters: MusicXML, iReal Pro and the
//! string-to-string conversions the bindings expose.

#[path = "common/chords.rs"]
mod chords;
mod common;

use chords::chord_name;
use chordsketch_chordpro::{parse_lenient, parse_multi_lenient};
use chordsketch_convert::musicxml::{MAX_INPUT_BYTES, from_musicxml, to_musicxml};
use common::chordpro_text;
use proptest::prelude::*;

/// XML 1.0 `Char`: the only code points a document may contain.
fn is_xml_char(c: char) -> bool {
    matches!(c, '\u{9}' | '\u{A}' | '\u{D}' | '\u{20}'..='\u{D7FF}' | '\u{E000}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}')
}

/// Code points around the edges of the XML 1.0 `Char` production, where the
/// forbidden ones sit, plus anything at all.
fn char_reference_number() -> impl Strategy<Value = u32> {
    prop_oneof![
        0u32..0x30,
        0xD7F0u32..0xE010,
        0xFFF0u32..0x10010,
        0x10FFF0u32..0x110010,
        any::<u32>(),
    ]
}

fn musicxml_with_title(title: &str) -> String {
    format!(
        "<?xml version=\"1.0\"?><score-partwise><work><work-title>{title}</work-title></work>\
         <part-list><score-part id=\"P1\"><part-name>x</part-name></score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"/></part></score-partwise>"
    )
}

proptest! {
    #![proptest_config(common::config())]

    /// MusicXML import returns for every input (the entity decoder had
    /// panics on numeric references: 744688a7, eb5dc641).
    #[test]
    fn importing_arbitrary_text_as_musicxml_never_panics(input in chordpro_text()) {
        let _ = from_musicxml(&input);
    }

    /// Character references, valid or not, never put a code point into the
    /// song that XML 1.0 forbids, and never panic (744688a7, eb5dc641).
    #[test]
    fn character_references_never_produce_forbidden_characters(
        refs in prop::collection::vec(
            prop_oneof![
                char_reference_number().prop_map(|n| format!("&#{n};")),
                char_reference_number().prop_map(|n| format!("&#x{n:X};")),
                prop::sample::select(vec!["&amp;", "&lt;", "&gt;", "&quot;", "&apos;", "&bogus;", "&", "&#;", "&#x;", "&#xD800;"]).prop_map(str::to_owned),
                "[a-z ]{0,4}",
            ],
            0..8,
        ),
    ) {
        let xml = musicxml_with_title(&refs.concat());
        if let Ok(imported) = from_musicxml(&xml) {
            let song = imported.output;
            for title in song.metadata.title.iter() {
                prop_assert!(title.chars().all(is_xml_char), "{title:?}");
            }
        }
    }

    /// Plain text with no `&` in it is read back unchanged.
    #[test]
    fn text_without_ampersands_is_read_back_unchanged(title in "[A-Za-z0-9]+( [A-Za-z0-9]+)?") {
        let song = from_musicxml(&musicxml_with_title(&title)).unwrap().output;
        prop_assert_eq!(song.metadata.title.as_deref(), Some(title.as_str()));
    }

    /// Exporting a parsed song produces a document the importer accepts, and
    /// the chords come back in the same order.
    #[test]
    fn exported_musicxml_imports_with_the_same_chords_in_order(
        title in "[A-Za-z0-9]{1,12}",
        chords in prop::collection::vec(chord_name(), 1..6),
    ) {
        let source = format!(
            "{{title: {title}}}\n{}\n",
            chords.iter().map(|c| format!("[{c}]la")).collect::<String>(),
        );
        let song = parse_lenient(&source).song;
        let back = from_musicxml(&to_musicxml(&song).output)
            .expect("exported MusicXML imports")
            .output;
        prop_assert_eq!(back.metadata.title.as_deref(), Some(title.as_str()));
        let names = |s: &chordsketch_chordpro::ast::Song| -> Vec<String> {
            s.lines.iter().filter_map(|l| match l {
                chordsketch_chordpro::ast::Line::Lyrics(l) => Some(l.segments.iter().filter_map(|g| g.chord.as_ref().map(|c| c.name().to_string())).collect::<Vec<_>>()),
                _ => None,
            }).flatten().collect()
        };
        prop_assert_eq!(names(&back), names(&song));
    }

    /// Section labels keep their order through a MusicXML round trip
    /// (eb5dc641).
    #[test]
    fn section_order_survives_a_musicxml_round_trip(kinds in prop::collection::vec(prop::sample::select(vec!["verse", "chorus", "bridge"]), 1..5)) {
        let source: String = kinds.iter().map(|k| format!("{{start_of_{k}}}\n[C]la\n{{end_of_{k}}}\n")).collect();
        let song = parse_lenient(&source).song;
        let back = from_musicxml(&to_musicxml(&song).output)
            .expect("exported MusicXML imports")
            .output;
        let order = |s: &chordsketch_chordpro::ast::Song| -> Vec<String> {
            s.lines.iter().filter_map(|l| match l {
                chordsketch_chordpro::ast::Line::Directive(d) if d.name.starts_with("start_of_") => Some(d.name.clone()),
                _ => None,
            }).collect()
        };
        prop_assert_eq!(order(&back), order(&song));
    }

    /// iReal Pro URL parsing returns for every input.
    #[test]
    fn parsing_arbitrary_text_as_an_ireal_url_never_panics(input in chordpro_text()) {
        let _ = chordsketch_ireal::parse(&input);
        let _ = chordsketch_ireal::parse_collection(&input);
        let _ = chordsketch_convert::strings::irealb_to_chordpro_text(&input);
    }

    /// A damaged `irealb://` URL (cut anywhere, with a byte replaced) fails
    /// cleanly instead of panicking.
    #[test]
    fn damaged_ireal_urls_never_panic(cut in 0usize..400, insert in prop::option::of(("[ -~]{1,3}", 0usize..400))) {
        let url = chordsketch_convert::strings::chordpro_text_to_irealb("{title: T}\n{key: C}\n| C | G | Am | F |\n").map(|c| c.output).unwrap_or_default();
        let mut damaged: String = url.chars().take(cut).collect();
        if let Some((text, at)) = insert {
            let at = at.min(damaged.len());
            if damaged.is_char_boundary(at) {
                damaged.insert_str(at, &text);
            }
        }
        let _ = chordsketch_ireal::parse(&damaged);
        let _ = chordsketch_convert::strings::irealb_to_chordpro_text(&damaged);
    }

    /// ChordPro text converts to an iReal URL, and the URL parses back to
    /// the same chart.
    #[test]
    fn a_converted_ireal_chart_survives_serialise_and_parse(
        title in "[A-Za-z0-9]{1,12}",
        cells in prop::collection::vec(chord_name(), 1..9),
    ) {
        let source = format!(
            "{{title: {title}}}\n{{key: C}}\n{{start_of_grid}}\n| {} |\n{{end_of_grid}}\n",
            cells.join(" | "),
        );
        let song = parse_multi_lenient(&source).into_songs().remove(0);
        if let Ok(converted) = chordsketch_convert::chordpro_to_ireal(&song) {
            let url = chordsketch_ireal::irealb_serialize(&converted.output);
            let reparsed = chordsketch_ireal::parse(&url).expect("our own URL parses");
            // The serialiser fills in defaults (composer, style), so compare
            // what the chart says, and require the URL to be a fixed point.
            prop_assert_eq!(&reparsed.title, &converted.output.title);
            prop_assert_eq!(&reparsed.sections, &converted.output.sections);
            prop_assert_eq!(chordsketch_ireal::irealb_serialize(&reparsed), url);
        }
    }

    #[test]
    fn converting_arbitrary_chordpro_to_ireal_never_panics(input in chordpro_text()) {
        let _ = chordsketch_convert::strings::chordpro_text_to_irealb(&input);
    }
}

proptest! {
    // Each case builds a document of tens of thousands of elements or the 50 MiB
    // size limit, so fewer cases are drawn than in the block above.
    #![proptest_config(ProptestConfig { cases: 16, ..common::config() })]

    /// Deeply nested elements are refused or read, never a stack overflow.
    #[test]
    fn deeply_nested_musicxml_does_not_overflow_the_stack(depth in 1usize..20_000) {
        let xml = format!("{}{}", "<a>".repeat(depth), "</a>".repeat(depth));
        let _ = from_musicxml(&xml);
    }

    /// A document over the size limit is refused, whatever it holds
    /// (c3b631e6). Checked just over the boundary, where an off-by-one would hide.
    #[test]
    fn oversized_musicxml_is_refused(extra in 1usize..16) {
        let mut xml = musicxml_with_title("t");
        xml.push_str(&" ".repeat(MAX_INPUT_BYTES + extra - xml.len()));
        prop_assert!(from_musicxml(&xml).is_err());
    }
}
