#![cfg(feature = "pdf")]

mod text;

use chordsketch_ireal::{
    Accidental, Bar, BarChord, BarLine, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize,
    IrealSong, KeyMode, KeySignature, MusicalSymbol, Section, SectionLabel, TimeSignature,
};
use chordsketch_render_ireal::pdf::{PdfError, PdfOptions, render_pdf};

const PDF_HEADER_PREFIX: &[u8] = b"%PDF-";
const PDF_EOF_MARKER: &[u8] = b"%%EOF";

/// Asserts the bytes look like a structurally valid PDF.
///
/// Confirms the `%PDF-X.Y` magic at offset 0, an `%%EOF` marker
/// near the tail, and that the byte stream is non-trivial in size
/// (svg2pdf produces at least a few KB for any real input). The
/// EOF marker may be followed by a single trailing newline /
/// carriage return per the PDF spec; scan the last 32 bytes rather
/// than the absolute tail.
fn assert_well_formed_pdf(bytes: &[u8]) {
    assert!(
        bytes.len() > 256,
        "PDF suspiciously small: {} bytes",
        bytes.len()
    );
    assert_eq!(
        &bytes[..PDF_HEADER_PREFIX.len()],
        PDF_HEADER_PREFIX,
        "missing PDF header"
    );
    let tail_window = &bytes[bytes.len().saturating_sub(32)..];
    assert!(
        tail_window
            .windows(PDF_EOF_MARKER.len())
            .any(|w| w == PDF_EOF_MARKER),
        "missing %%EOF marker in tail: {tail_window:?}"
    );
}

fn build_basic_song() -> IrealSong {
    let chord = Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Minor7);
    let bar_chord = BarChord::played(chord, BeatPosition::on_beat(1).unwrap(), ChordSize::Default);
    let bar = {
        let mut built = Bar::new();
        built.start = BarLine::OpenRepeat;
        built.end = BarLine::CloseRepeat;
        built.chords = vec![bar_chord];
        built.symbol = Some(MusicalSymbol::Segno);
        built.repeat_previous = false;
        built.no_chord = false;
        built.system_break_space = 0;
        built
    };
    {
        let mut built = IrealSong::new();
        built.title = "Sample Chart".into();
        built.composer = Some("Sample Composer".into());
        built.style = Some("Medium Swing".into());
        built.key_signature = KeySignature {
            root: ChordRoot::new('E', Accidental::Natural).unwrap(),
            mode: KeyMode::Minor,
        };
        built.time_signature = TimeSignature::default();
        built.tempo = Some(120);
        built.transpose = 0;
        built.sections = vec![{
            let mut built = Section::new(SectionLabel::Letter('A'));
            built.bars = vec![bar];
            built
        }];
        built
    }
}

#[test]
fn empty_song_produces_well_formed_pdf() {
    let song = IrealSong::new();
    let bytes = render_pdf(&song, &PdfOptions::default()).expect("render_pdf");
    assert_well_formed_pdf(&bytes);
}

#[test]
fn basic_song_produces_well_formed_pdf() {
    let song = build_basic_song();
    let bytes = render_pdf(&song, &PdfOptions::default()).expect("render_pdf");
    assert_well_formed_pdf(&bytes);
}

#[test]
fn pdf_version_is_a_known_release() {
    // The header is `%PDF-X.Y\n` for some `X.Y` (e.g. `1.4`,
    // `1.7`, `2.0`). Validate the digits after the prefix to catch
    // svg2pdf shipping a malformed header. Don't pin the exact
    // version because svg2pdf may bump it across patch releases.
    let song = IrealSong::new();
    let bytes = render_pdf(&song, &PdfOptions::default()).expect("render_pdf");
    let header = &bytes[..16];
    assert!(header.starts_with(PDF_HEADER_PREFIX));
    let version_byte_a = header[5];
    let dot = header[6];
    let version_byte_b = header[7];
    assert!(
        version_byte_a.is_ascii_digit(),
        "non-digit major in PDF version: {header:?}"
    );
    assert_eq!(dot, b'.', "missing dot in PDF version: {header:?}");
    assert!(
        version_byte_b.is_ascii_digit(),
        "non-digit minor in PDF version: {header:?}"
    );
}

#[test]
fn pdf_options_default_construction_round_trips() {
    let a = PdfOptions::default();
    let b = PdfOptions::default();
    assert_eq!(a, b);
    assert_eq!(format!("{a:?}"), format!("{b:?}"));
}

#[test]
fn pdf_error_display_covers_each_variant() {
    // The two variants only fire on internal-consistency failures
    // that no production input can reach via `render_pdf`.
    // Construct directly so a `Display` regression cannot slip
    // through.
    let svg = format!("{}", PdfError::SvgParse("unexpected token".into()));
    assert!(svg.contains("SVG parse failed"));
    assert!(svg.contains("unexpected token"));

    let conv = format!("{}", PdfError::Conversion("write failure".into()));
    assert!(conv.contains("PDF conversion failed"));
    assert!(conv.contains("write failure"));
}

#[test]
fn text_that_differs_between_two_charts_changes_the_document() {
    let options = PdfOptions::default();
    let unchanged: Vec<&str> = text::pairs_differing_only_in_text()
        .into_iter()
        .filter(|(_, a, b)| {
            render_pdf(a, &options).expect("render_pdf")
                == render_pdf(b, &options).expect("render_pdf")
        })
        .map(|(name, _, _)| name)
        .collect();
    assert!(unchanged.is_empty(), "not drawn: {unchanged:?}");
}

#[test]
fn text_is_set_in_the_bundled_fonts() {
    let mut song = build_basic_song();
    song.title = "\u{591C}\u{7A7A}".into();
    song.sections[0].bars[0].chords[0].chord.root = ChordRoot::new('B', Accidental::Flat).unwrap();
    let bytes = render_pdf(&song, &PdfOptions::default()).expect("render_pdf");
    let document = String::from_utf8_lossy(&bytes);
    let missing: Vec<&str> = [
        "Roboto",
        "ChordSketchChartSerif-Bold",
        "ChordSketchChartSerif-Italic",
        "NotoSansCJK",
        "NotoSansJP-Bold",
    ]
    .into_iter()
    .filter(|font| !document.contains(font))
    .collect();
    assert!(missing.is_empty(), "not embedded: {missing:?}");
}
