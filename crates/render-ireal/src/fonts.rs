use std::sync::{Arc, OnceLock};

#[cfg(not(feature = "png"))]
use svg2pdf::usvg;

#[cfg(feature = "png")]
use resvg::usvg;

const SERIF_FAMILY: &str = "ChordSketch Chart Serif";
const SANS_SERIF_FAMILY: &str = "Roboto";

const LATIN_FONTS: [&[u8]; 4] = [
    include_bytes!("../assets/Roboto-Regular.ttf"),
    include_bytes!("../assets/Roboto-Bold.ttf"),
    include_bytes!("../assets/ChordSketchChartSerif-Bold.ttf"),
    include_bytes!("../assets/ChordSketchChartSerif-Italic.ttf"),
];

pub(crate) fn usvg_options() -> usvg::Options<'static> {
    static DATABASE: OnceLock<Arc<usvg::fontdb::Database>> = OnceLock::new();
    let database = DATABASE.get_or_init(|| {
        let mut database = usvg::fontdb::Database::new();
        for data in LATIN_FONTS
            .into_iter()
            .chain(chordsketch_render_pdf::fallback_fonts())
        {
            database.load_font_source(usvg::fontdb::Source::Binary(Arc::new(data)));
        }
        database.set_serif_family(SERIF_FAMILY);
        database.set_sans_serif_family(SANS_SERIF_FAMILY);
        Arc::new(database)
    });
    usvg::Options {
        fontdb: Arc::clone(database),
        ..usvg::Options::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{usvg, usvg_options};
    use crate::{RenderOptions, render_svg};
    use chordsketch_ireal::{
        Bar, BarChord, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize, Ending, IrealSong,
        MusicalSymbol, Section, SectionLabel, StaffText,
    };

    fn collect(group: &usvg::Group, drawn: &mut usize, missing: &mut Vec<String>) {
        for node in group.children() {
            match node {
                usvg::Node::Group(group) => collect(group, drawn, missing),
                usvg::Node::Text(text) => {
                    for glyph in text.layouted().iter().flat_map(|s| &s.positioned_glyphs) {
                        *drawn += 1;
                        if glyph.id.0 == 0 {
                            missing.push(glyph.text.clone());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    fn missing_glyphs(song: &IrealSong) -> Vec<String> {
        let svg = render_svg(song, &RenderOptions::default());
        let tree = usvg::Tree::from_str(&svg, &usvg_options()).expect("valid SVG");
        let (mut drawn, mut missing) = (0, Vec::new());
        collect(tree.root(), &mut drawn, &mut missing);
        assert!(drawn > 0, "no text was laid out");
        missing
    }

    fn chord(quality: &str) -> BarChord {
        let mut chord = Chord::triad(
            ChordRoot::natural('C').unwrap(),
            ChordQuality::Custom(quality.into()),
        );
        chord.bass = Some(ChordRoot::natural('G').unwrap());
        BarChord::played(chord, BeatPosition::on_beat(1).unwrap(), ChordSize::Default)
    }

    #[test]
    fn every_quality_sign_the_chart_prints_has_a_glyph() {
        let mut bars = Vec::new();
        for quality in ["#5b9", "^7", "h7", "o7", "-7", "+", "sus4", "\u{25B3}7"] {
            let mut bar = Bar::new();
            bar.chords = vec![chord(quality)];
            bar.symbol = Some(MusicalSymbol::Fine);
            bar.ending = Ending::new(1);
            bars.push(bar);
        }
        let mut section = Section::new(SectionLabel::Verse);
        section.bars = bars;
        let mut song = IrealSong::new();
        song.sections = vec![section];
        assert_eq!(missing_glyphs(&song), Vec::<String>::new());
    }

    #[test]
    fn mixed_scripts_in_one_line_keep_every_character() {
        let mut bar = Bar::new();
        bar.staff_texts = vec![StaffText::plain(
            "fine \u{591C}\u{7A7A} \u{266D}VII \u{2019}til Ω Ж",
        )];
        let mut section = Section::new(SectionLabel::Custom("Łódź".into()));
        section.bars = vec![bar];
        let mut song = IrealSong::new();
        song.title = "Dvořák’s fifth \u{591C}\u{306E}\u{6563}\u{6B69}".into();
        song.composer = Some("ff \u{5C71}\u{7530}\u{592A}\u{90CE} – Œuvre".into());
        song.style = Some("\u{30DC}\u{30B5}\u{30CE}\u{30D0}".into());
        song.sections = vec![section];
        assert_eq!(missing_glyphs(&song), Vec::<String>::new());
    }
}
