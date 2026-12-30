//! PDF renderer for ChordPro documents.
//!
//! Converts a parsed ChordPro AST into a PDF document. ASCII and Latin-1
//! characters are rendered using built-in Helvetica Type1 fonts. Characters
//! outside the Latin-1 range (e.g. CJK, Greek, Cyrillic) are rendered with a
//! bundled Noto Sans CJK JP subset font embedded as a CID composite font
//! (Type0 / CIDFontType0C). The accidentals `♭` `♮` `♯` of chord names come
//! from two tiny Noto Sans JP subsets (one per weight), so a song without
//! other non-Latin-1 text does not embed the CJK font. Uses `flate2` for PNG
//! image decompression.
//!
//! Supports multi-page output: content automatically flows to new pages when
//! the current page overflows, and `{new_page}` / `{new_physical_page}`
//! directives trigger explicit page breaks.

use chordsketch_chordpro::ast::{
    CommentStyle, Directive, DirectiveKind, ImageAttributes, Line, LyricsLine, Song,
};
use chordsketch_chordpro::chord_diagram::canonical_chord_name;
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::inline_markup::TextSpan;
use chordsketch_chordpro::internal::chord_diagram::{
    default_diagrams_instrument, resolve_diagrams_instrument,
};
use chordsketch_chordpro::internal::formatting::{
    BodySection, StyleProperty, StyleSheet, header_formatting, parse_font_size, style_target,
};
use chordsketch_chordpro::internal::grid::display_grid_row;
use chordsketch_chordpro::internal::song_info::song_info;
use chordsketch_chordpro::internal::song_walk::{
    ChorusReplay, ChorusTracker, NotationSkip, SongTranspose, Transposition, replay_chorus_body,
    transpose_walk, unclosed_sections,
};
use chordsketch_chordpro::internal::typography::{
    expand_tabs, tempo_marking_for, unicode_accidentals,
};
use chordsketch_chordpro::notation::NotationKind;
use chordsketch_chordpro::selector::apply_selectors;
use chordsketch_chordpro::warning::{Warning, WarningKind};
use chordsketch_chordpro::{
    Position, RenderError, RenderOptions, RenderResult,
    internal::render_result::{
        push_warning, render_source, validate_ambiguous_chords, validate_capo, validate_keys,
        validate_multiple_capo, validate_strict_key,
    },
};

use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Read as IoRead, Write as IoWrite};
use std::path::{Path, PathBuf};
use unicode_width::UnicodeWidthChar;

mod wrap;

use wrap::{Metrics, Run, Segment, wrap, wrap_text};

// ---------------------------------------------------------------------------
// Unicode CID font support
// ---------------------------------------------------------------------------

/// The embedded fonts that are written to the PDF as Type0 (CID) fonts.
///
/// Characters covered by WinAnsiEncoding use the built-in Helvetica Type1
/// fonts; every other character is routed to one of these by
/// [`cid_font_for`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CidFont {
    /// Bundled Noto Sans CJK JP subset (OFL-licensed).
    ///
    /// Covers Latin Extended A/B (U+0100–U+024F), Greek (U+0370–U+03FF),
    /// Cyrillic (U+0400–U+04FF), Hiragana (U+3040–U+309F), Katakana
    /// (U+30A0–U+30FF), and CJK Unified Ideographs (U+4E00–U+9FFF), plus
    /// CJK punctuation and fullwidth forms.
    Cjk,
    /// `♭` `♮` `♯` in Noto Sans JP Regular (OFL-licensed), about 3.6 KB.
    AccidentalsRegular,
    /// `♭` `♮` `♯` in Noto Sans JP Bold (OFL-licensed), about 3.6 KB.
    AccidentalsBold,
}

/// Every [`CidFont`], in the order their objects are written.
const CID_FONTS: [CidFont; 3] = [
    CidFont::Cjk,
    CidFont::AccidentalsRegular,
    CidFont::AccidentalsBold,
];

/// Number of PDF objects one embedded CID font takes (Type0 wrapper,
/// CIDFontType0 dictionary, FontDescriptor, FontFile3 stream, ToUnicode CMap).
const CID_OBJ_COUNT: usize = 5;

static CJK_FONT_BYTES: &[u8] = include_bytes!("../assets/NotoSansCJK-subset.otf");
static ACCIDENTALS_REGULAR_FONT_BYTES: &[u8] =
    include_bytes!("../assets/NotoSansJP-Accidentals-Regular.otf");
static ACCIDENTALS_BOLD_FONT_BYTES: &[u8] =
    include_bytes!("../assets/NotoSansJP-Accidentals-Bold.otf");

/// The bundled fonts that cover what a Latin text font lacks, in the order to
/// try them: the bold `♭` `♮` `♯` subset, then the Noto Sans CJK JP subset.
///
/// Both are under the SIL Open Font License 1.1. A renderer that draws its own
/// text can use them without carrying a second copy in the same binary.
#[must_use]
pub fn fallback_fonts() -> [&'static [u8]; 2] {
    [ACCIDENTALS_BOLD_FONT_BYTES, CJK_FONT_BYTES]
}

/// The accidentals that chord names are typeset with (`♭`, `♮`, `♯`).
fn is_accidental_symbol(c: char) -> bool {
    matches!(c, '\u{266D}'..='\u{266F}')
}

impl CidFont {
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Cjk => CJK_FONT_BYTES,
            Self::AccidentalsRegular => ACCIDENTALS_REGULAR_FONT_BYTES,
            Self::AccidentalsBold => ACCIDENTALS_BOLD_FONT_BYTES,
        }
    }

    /// The font resource name used in content streams (`/F5` is reserved for
    /// the CJK font; `/F6` is Courier).
    fn pdf_name(self) -> &'static str {
        match self {
            Self::Cjk => "/F5",
            Self::AccidentalsRegular => "/F7",
            Self::AccidentalsBold => "/F8",
        }
    }

    fn base_name(self) -> &'static str {
        match self {
            Self::Cjk => "NotoSansCJK-Regular-Subset",
            Self::AccidentalsRegular => "NotoSansJP-Regular-Accidentals",
            Self::AccidentalsBold => "NotoSansJP-Bold-Accidentals",
        }
    }

    /// Returns the parsed font face, parsed once and cached for the lifetime of
    /// the process. Panics if the bundled font data is corrupt, which should
    /// never happen with the shipped assets.
    fn face(self) -> &'static ttf_parser::Face<'static> {
        use std::sync::OnceLock;
        static FACES: [OnceLock<ttf_parser::Face<'static>>; 3] =
            [OnceLock::new(), OnceLock::new(), OnceLock::new()];
        FACES[self as usize].get_or_init(|| {
            ttf_parser::Face::parse(self.bytes(), 0).unwrap_or_else(|_| {
                panic!("bundled {} must be a valid font face", self.base_name())
            })
        })
    }

    /// The raw CFF table of the font.
    ///
    /// The PDF spec requires `FontFile3` with `/Subtype /CIDFontType0C` to
    /// contain the raw CFF table, not the OTF wrapper.
    fn cff_bytes(self) -> &'static [u8] {
        use std::sync::OnceLock;
        static CFFS: [OnceLock<&'static [u8]>; 3] =
            [OnceLock::new(), OnceLock::new(), OnceLock::new()];
        CFFS[self as usize].get_or_init(|| {
            extract_cff_table(self.bytes())
                .unwrap_or_else(|| panic!("bundled {} must contain a CFF table", self.base_name()))
        })
    }

    /// The glyph ID of `c`, `0` (`.notdef`) when the font lacks it.
    fn glyph_id(self, c: char) -> ttf_parser::GlyphId {
        self.face().glyph_index(c).unwrap_or(ttf_parser::GlyphId(0))
    }

    /// The CID that selects `c`'s glyph under `/Encoding /Identity-H`.
    ///
    /// The embedded programs are CID-keyed CFF fonts, whose glyph IDs and CIDs
    /// differ (Noto's CIDs follow the Adobe-Japan1 collection). A content
    /// stream names a glyph by CID, so writing the glyph ID instead selects an
    /// unrelated glyph. For a name-keyed CFF program the CID is the glyph ID.
    fn cid(self, c: char) -> u16 {
        let gid = self.glyph_id(c);
        self.face()
            .tables()
            .cff
            .and_then(|cff| cff.glyph_cid(gid))
            .unwrap_or(gid.0)
    }

    /// Advance width of `c` in 1/1000 em.
    fn advance(self, c: char) -> f32 {
        let face = self.face();
        face.glyph_hor_advance(self.glyph_id(c)).unwrap_or(1000) as f32 * 1000.0
            / face.units_per_em() as f32
    }
}

/// Extract the raw CFF table bytes from an OpenType font binary.
///
/// Returns `None` if `otf_bytes` is not a valid OTF file or contains no `CFF ` table.
/// The returned slice borrows from `otf_bytes`, so its lifetime matches the input.
fn extract_cff_table(otf_bytes: &[u8]) -> Option<&[u8]> {
    if otf_bytes.len() < 12 {
        return None;
    }
    let num_tables = u16::from_be_bytes([otf_bytes[4], otf_bytes[5]]) as usize;
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        if rec + 16 > otf_bytes.len() {
            return None;
        }
        if &otf_bytes[rec..rec + 4] == b"CFF " {
            let offset = u32::from_be_bytes(otf_bytes[rec + 8..rec + 12].try_into().ok()?) as usize;
            let length =
                u32::from_be_bytes(otf_bytes[rec + 12..rec + 16].try_into().ok()?) as usize;
            let end = offset.checked_add(length)?;
            if end <= otf_bytes.len() {
                return Some(&otf_bytes[offset..end]);
            }
        }
    }
    None
}

/// Returns the embedded CID font that must draw `c`, or `None` when the
/// built-in Helvetica fonts can.
///
/// Characters covered by WinAnsiEncoding (ASCII, Latin-1 Supplement
/// U+00A0–U+00FF, and the 0x80–0x9F WinAnsi special range) use the
/// built-in Helvetica Type1 fonts. `♭` `♮` `♯` use the small accidentals font
/// of the matching weight; every other non-ASCII character is routed to the
/// CJK font.
#[must_use]
fn cid_font_for(c: char, bold: bool) -> Option<CidFont> {
    let code = c as u32;
    if code <= 0x7F || (0xA0..=0xFF).contains(&code) || winansi_byte(c).is_some() {
        return None;
    }
    Some(match (is_accidental_symbol(c), bold) {
        (true, true) => CidFont::AccidentalsBold,
        (true, false) => CidFont::AccidentalsRegular,
        (false, _) => CidFont::Cjk,
    })
}

/// Split `text` into runs drawn with the same font.
///
/// Returns `(font, segment_text)` pairs: `None` is the built-in Helvetica
/// font, `Some(f)` an embedded CID font. Adjacent characters with the same
/// routing are merged into a single segment. `bold` selects the weight of the
/// accidentals font.
fn text_segments(text: &str, bold: bool) -> Vec<(Option<CidFont>, String)> {
    let mut result: Vec<(Option<CidFont>, String)> = Vec::new();
    let mut current_font = None;
    let mut current = String::new();
    for c in text.chars() {
        let font = cid_font_for(c, bold);
        if !current.is_empty() && font != current_font {
            result.push((current_font, std::mem::take(&mut current)));
        }
        current_font = font;
        current.push(c);
    }
    if !current.is_empty() {
        result.push((current_font, current));
    }
    result
}

/// Encode a CID text segment as a PDF hex string.
///
/// Each character is mapped to its CID in `font`. The output is a hex string
/// of 2-byte big-endian CIDs, suitable for use as `<CCCC…> Tj` in a PDF
/// content stream when the current font is the Identity-H encoded CID font.
///
/// Also returns a list of `(cid, char)` pairs for populating the ToUnicode CMap.
fn encode_cid_text(font: CidFont, text: &str) -> (String, Vec<(u16, char)>) {
    let mut hex = String::with_capacity(text.chars().count() * 4);
    let mut mappings: Vec<(u16, char)> = Vec::with_capacity(text.chars().count());
    for c in text.chars() {
        let cid = font.cid(c);
        hex.push_str(&format!("{:04X}", cid));
        mappings.push((cid, c));
    }
    (hex, mappings)
}

/// Compute the advance width (in PDF points) of a CID text string.
fn cid_text_width(font: CidFont, text: &str, font_size: f32) -> f32 {
    text.chars()
        .map(|c| font.advance(c) / 1000.0 * font_size)
        .sum()
}

/// Build a PDF ToUnicode CMap stream body mapping CIDs to Unicode codepoints.
///
/// The CMap uses `Identity` ordering so that the CID directly identifies the
/// character. Output is grouped in blocks of at most 100 entries as required
/// by the PDF spec.
fn build_to_unicode_cmap(cid_glyphs: &BTreeMap<u16, char>) -> String {
    let mut cmap = String::new();
    cmap.push_str("/CIDInit /ProcSet findresource begin\n");
    cmap.push_str("12 dict begin\n");
    cmap.push_str("begincmap\n");
    cmap.push_str("/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n");
    cmap.push_str("/CMapName /Adobe-Identity-UCS def\n");
    cmap.push_str("/CMapType 2 def\n");

    // CID 0 (.notdef) must never appear in a ToUnicode CMap (PDF spec §9.10.3).
    // Filter it here rather than at recording time so that cid_glyphs accurately
    // reflects whether the font was referenced in the content stream.
    let entries: Vec<_> = cid_glyphs.iter().filter(|&(&cid, _)| cid != 0).collect();
    for chunk in entries.chunks(100) {
        cmap.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for &(cid, ch) in chunk {
            let cp = *ch as u32;
            if cp <= 0xFFFF {
                cmap.push_str(&format!("<{:04X}> <{:04X}>\n", cid, cp));
            } else {
                // Encode as UTF-16BE surrogate pair
                let offset = cp - 0x10000;
                let hi = 0xD800u32 + (offset >> 10);
                let lo = 0xDC00u32 + (offset & 0x3FF);
                cmap.push_str(&format!("<{:04X}> <{:04X}{:04X}>\n", cid, hi, lo));
            }
        }
        cmap.push_str("endbfchar\n");
    }

    cmap.push_str("endcmap\n");
    cmap.push_str("CMapName currentdict /CMap defineresource pop\n");
    cmap.push_str("end\n"); // closes "12 dict begin"
    cmap.push_str("end\n"); // closes "/CIDInit /ProcSet findresource begin"
    cmap
}

/// Encode a string as a UTF-16BE PDF hex-string literal.
///
/// Returns a `<FEFF...>` literal: UTF-16BE bytes prefixed by a byte-order
/// mark, hex-encoded inside angle brackets. The hex form sidesteps PDF
/// string-escape rules for `(`, `)`, `\`, NUL and CR, so any title — ASCII
/// or otherwise — round-trips losslessly into the `/Info` dictionary.
///
/// Lone surrogates cannot reach this encoder because Rust's `char` is a
/// Unicode Scalar Value (U+D800..U+DFFF excluded by construction), which is
/// the load-bearing safety property for the surrogate-pair branch below.
fn pdf_title_hex_string(s: &str) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(5 + 4 * s.len() + 1);
    out.push_str("<FEFF");
    for ch in s.chars() {
        let cp = ch as u32;
        if cp <= 0xFFFF {
            // `write!` into a `String` is infallible.
            let _ = write!(out, "{cp:04X}");
        } else {
            // Encode supplementary-plane codepoints as UTF-16 surrogate pairs.
            let offset = cp - 0x10000;
            let hi = 0xD800u32 + (offset >> 10);
            let lo = 0xDC00u32 + (offset & 0x3FF);
            let _ = write!(out, "{hi:04X}{lo:04X}");
        }
    }
    out.push('>');
    out
}

// ---------------------------------------------------------------------------
// Formatting state
// ---------------------------------------------------------------------------

type Colour = (f32, f32, f32);

/// Tracks the current size and colour for an element type.
#[derive(Default, Clone, Copy)]
struct PdfElementStyle {
    size: Option<f32>,
    colour: Option<Colour>,
}

impl PdfElementStyle {
    fn or(self, fallback: Self) -> Self {
        Self {
            size: self.size.or(fallback.size),
            colour: self.colour.or(fallback.colour),
        }
    }

    fn size_or(self, default: f32) -> f32 {
        self.size.unwrap_or(default)
    }
}

/// Formatting state for PDF rendering.
#[derive(Default, Clone)]
struct PdfFormattingState(StyleSheet<PdfElementStyle>);

impl PdfFormattingState {
    /// Apply a formatting directive, updating the appropriate style.
    fn apply(&mut self, directive: &Directive, warnings: &mut Vec<Warning>) {
        let Directive {
            kind,
            value,
            position,
            ..
        } = directive;
        let Some((element, property)) = style_target(kind) else {
            return;
        };
        let style = self.0.element_mut(element);
        match property {
            StyleProperty::Font => {}
            StyleProperty::Size => style.size = parse_font_size(value.as_deref()),
            StyleProperty::Colour => {
                let name = value.as_deref().map(str::trim).filter(|v| !v.is_empty());
                style.colour = name.and_then(parse_colour);
                if let Some(name) = name
                    && style.colour.is_none()
                {
                    push_warning(
                        warnings,
                        Warning::new(
                            WarningKind::InvalidSetting,
                            format!(
                                "{{{}}}: unrecognised colour {name:?}; using black",
                                kind.canonical_name()
                            ),
                        )
                        .at(*position),
                    );
                }
            }
        }
    }

    fn body(&self, section: BodySection) -> PdfElementStyle {
        section
            .elements()
            .fold(PdfElementStyle::default(), |style, element| {
                style.or(*self.0.element(element))
            })
            .or(self.0.text)
    }
}

fn parse_colour(value: &str) -> Option<Colour> {
    let rgb = if let Some(hex) = value.strip_prefix('#') {
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let number = u32::from_str_radix(hex, 16).ok()?;
        match hex.len() {
            3 => [8, 4, 0].map(|shift| ((number >> shift) & 0xF) * 0x11),
            6 => [16, 8, 0].map(|shift| (number >> shift) & 0xFF),
            _ => return None,
        }
    } else {
        let packed: u32 = match value.to_ascii_lowercase().as_str() {
            "black" => 0x00_00_00,
            "white" => 0xFF_FF_FF,
            "gray" | "grey" => 0x80_80_80,
            "silver" => 0xC0_C0_C0,
            "red" => 0xFF_00_00,
            "maroon" => 0x80_00_00,
            "yellow" => 0xFF_FF_00,
            "olive" => 0x80_80_00,
            "lime" => 0x00_FF_00,
            "green" => 0x00_80_00,
            "aqua" | "cyan" => 0x00_FF_FF,
            "teal" => 0x00_80_80,
            "blue" => 0x00_00_FF,
            "navy" => 0x00_00_80,
            "fuchsia" | "magenta" => 0xFF_00_FF,
            "purple" => 0x80_00_80,
            "orange" => 0xFF_A5_00,
            "brown" => 0xA5_2A_2A,
            "pink" => 0xFF_C0_CB,
            _ => return None,
        };
        [16, 8, 0].map(|shift| (packed >> shift) & 0xFF)
    };
    let [r, g, b] = rgb.map(|c| c as f32 / 255.0);
    Some((r, g, b))
}

// ---------------------------------------------------------------------------
// Layout constants (units: PDF points, 1 pt = 1/72 inch)
// ---------------------------------------------------------------------------

/// A4 page width in points.
const PAGE_W: f32 = 595.0;
/// A4 page height in points.
const PAGE_H: f32 = 842.0;
/// Left margin in points.
const MARGIN_LEFT: f32 = 56.0;
/// Top margin (distance from top of page).
const MARGIN_TOP: f32 = 56.0;
/// Bottom margin — content below this Y coordinate triggers a new page.
const MARGIN_BOTTOM: f32 = 56.0;
/// Title font size.
const TITLE_SIZE: f32 = 18.0;
/// Subtitle font size.
const SUBTITLE_SIZE: f32 = 13.0;
/// Chord font size.
const CHORD_SIZE: f32 = 9.0;
/// Lyrics font size.
const LYRICS_SIZE: f32 = 11.0;
/// Section label font size.
const SECTION_SIZE: f32 = 10.0;
/// Comment font size.
const COMMENT_SIZE: f32 = 9.0;
/// Spacing between lines.
const CAP_HEIGHT: f32 = 0.72;
const LINE_GAP: f32 = 4.0;
/// Gap (pt) between the chord-name title baseline and the grid top in the
/// HORIZONTAL chord-diagram layout. Tighter than the vertical renderer's 15-pt
/// offset because the horizontal layout draws the open/muted glyphs in the left
/// gutter, not in an above-nut band the title has to clear. Sister value to the
/// SVG renderer's `DiagramMetrics::top_margin_horizontal`.
const HORIZONTAL_DIAGRAM_TITLE_GAP: f32 = 6.0;
/// Vertical budget (pt) above the grid in the horizontal chord-diagram layout:
/// the title band plus the title-to-grid gap, with ~1 pt of fret-label-descent
/// slack below the grid. Kept as `HORIZONTAL_DIAGRAM_TITLE_GAP + 10` so the two
/// stay coupled — the `10` is the title band height + label slack that is
/// independent of the gap.
const HORIZONTAL_DIAGRAM_TITLE_BUDGET: f32 = HORIZONTAL_DIAGRAM_TITLE_GAP + 10.0;
/// Per-character width as fraction of font size for Helvetica.
///
/// Uses standard Helvetica AFM glyph widths (divided by 1000) for ASCII
/// printable characters. Other characters use the embedded font's advance or
/// [`winansi_width`].
#[must_use]
fn char_width(c: char) -> f32 {
    // Helvetica AFM widths for ASCII 32–126, divided by 1000.
    #[rustfmt::skip]
    const WIDTHS: [f32; 95] = [
        0.278, // space
        0.278, // !
        0.355, // "
        0.556, // #
        0.556, // $
        0.889, // %
        0.667, // &
        0.191, // '
        0.333, // (
        0.333, // )
        0.389, // *
        0.584, // +
        0.278, // ,
        0.333, // -
        0.278, // .
        0.278, // /
        0.556, // 0
        0.556, // 1
        0.556, // 2
        0.556, // 3
        0.556, // 4
        0.556, // 5
        0.556, // 6
        0.556, // 7
        0.556, // 8
        0.556, // 9
        0.278, // :
        0.278, // ;
        0.584, // <
        0.584, // =
        0.584, // >
        0.556, // ?
        1.015, // @
        0.667, // A
        0.667, // B
        0.722, // C
        0.722, // D
        0.667, // E
        0.611, // F
        0.778, // G
        0.722, // H
        0.278, // I
        0.500, // J
        0.667, // K
        0.556, // L
        0.833, // M
        0.722, // N
        0.778, // O
        0.667, // P
        0.778, // Q
        0.722, // R
        0.667, // S
        0.611, // T
        0.722, // U
        0.667, // V
        0.944, // W
        0.667, // X
        0.667, // Y
        0.611, // Z
        0.278, // [
        0.278, // backslash
        0.278, // ]
        0.469, // ^
        0.556, // _
        0.333, // `
        0.556, // a
        0.556, // b
        0.500, // c
        0.556, // d
        0.556, // e
        0.278, // f
        0.556, // g
        0.556, // h
        0.222, // i
        0.222, // j
        0.500, // k
        0.222, // l
        0.833, // m
        0.556, // n
        0.556, // o
        0.556, // p
        0.556, // q
        0.333, // r
        0.500, // s
        0.278, // t
        0.556, // u
        0.500, // v
        0.722, // w
        0.500, // x
        0.500, // y
        0.500, // z
        0.334, // {
        0.260, // |
        0.334, // }
        0.584, // ~
    ];
    let code = c as u32;
    if (32..=126).contains(&code) {
        return WIDTHS[(code - 32) as usize];
    }
    // Non-ASCII characters: use the CID font metrics if available, otherwise
    // fall back to an approximation of Helvetica's average character width.
    if let Some(font) = cid_font_for(c, false) {
        return font.advance(c) / 1000.0;
    }
    winansi_width(c, false)
}

#[must_use]
fn char_width_bold(c: char) -> f32 {
    #[rustfmt::skip]
    const WIDTHS: [f32; 95] = [
        0.278, 0.333, 0.474, 0.556, 0.556, 0.889, 0.722, 0.238,
        0.333, 0.333, 0.389, 0.584, 0.278, 0.333, 0.278, 0.278,
        0.556, 0.556, 0.556, 0.556, 0.556, 0.556, 0.556, 0.556, 0.556, 0.556,
        0.333, 0.333, 0.584, 0.584, 0.584, 0.611, 0.975,
        0.722, 0.722, 0.722, 0.722, 0.667, 0.611, 0.778, 0.722, 0.278, 0.556,
        0.722, 0.611, 0.833, 0.722, 0.778, 0.667, 0.778, 0.722, 0.667, 0.611,
        0.722, 0.667, 0.944, 0.667, 0.667, 0.611,
        0.333, 0.278, 0.333, 0.584, 0.556, 0.333,
        0.556, 0.611, 0.556, 0.611, 0.556, 0.333, 0.611, 0.611, 0.278, 0.278,
        0.556, 0.278, 0.889, 0.611, 0.611, 0.611, 0.611, 0.389, 0.556, 0.333,
        0.611, 0.556, 0.778, 0.556, 0.556, 0.500,
        0.389, 0.280, 0.389, 0.584,
    ];
    let code = c as u32;
    if (32..=126).contains(&code) {
        return WIDTHS[(code - 32) as usize];
    }
    if let Some(font) = cid_font_for(c, true) {
        return font.advance(c) / 1000.0;
    }
    winansi_width(c, true)
}

/// Helvetica advances, in thousandths of the font size, of the WinAnsi
/// characters above ASCII. Characters outside WinAnsi get an average width.
#[must_use]
fn winansi_width(c: char, bold: bool) -> f32 {
    #[rustfmt::skip]
    const LATIN_1: [[u16; 96]; 2] = [[
        278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 333, 737, 333,
        400, 584, 333, 333, 333, 556, 537, 278, 333, 333, 365, 556, 834, 834, 834, 611,
        667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
        722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
        556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278,
        556, 556, 556, 556, 556, 556, 556, 584, 611, 556, 556, 556, 556, 500, 556, 500,
    ], [
        278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 333, 737, 333,
        400, 584, 333, 333, 333, 611, 556, 278, 333, 333, 365, 556, 834, 834, 834, 611,
        722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278,
        722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611,
        556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278,
        611, 611, 611, 611, 611, 611, 611, 584, 611, 611, 611, 611, 611, 556, 611, 556,
    ]];
    const EXTRAS: &str = "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ";
    #[rustfmt::skip]
    const EXTRA_WIDTHS: [[u16; 27]; 2] = [[
        556, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 611, 222, 222, 333,
        333, 350, 556, 1000, 333, 1000, 500, 333, 944, 500, 667,
    ], [
        556, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 611, 278, 278, 500,
        500, 350, 556, 1000, 333, 1000, 556, 333, 944, 500, 667,
    ]];
    let weight = usize::from(bold);
    let thousandths = match u32::from(c) {
        code @ 0xA0..=0xFF => LATIN_1[weight][(code - 0xA0) as usize],
        _ => EXTRAS
            .chars()
            .position(|extra| extra == c)
            .map_or(520, |i| EXTRA_WIDTHS[weight][i]),
    };
    f32::from(thousandths) / 1000.0
}

fn char_width_for(c: char, bold: bool) -> f32 {
    if bold {
        char_width_bold(c)
    } else {
        char_width(c)
    }
}

#[must_use]
fn text_width_bold(s: &str, font_size: f32, bold: bool) -> f32 {
    s.chars().map(|c| char_width_for(c, bold) * font_size).sum()
}

#[must_use]
fn text_width_in(s: &str, font_size: f32, font: Font) -> f32 {
    if matches!(font, Font::Courier) {
        return s.chars().count() as f32 * COURIER_ADVANCE * font_size;
    }
    text_width_bold(s, font_size, font.is_bold())
}

fn cid_run_width(cid_font: CidFont, text: &str, font: Font, font_size: f32) -> f32 {
    let accidentals = matches!(
        cid_font,
        CidFont::AccidentalsRegular | CidFont::AccidentalsBold
    );
    if accidentals && matches!(font, Font::Courier) {
        text_width_in(text, font_size, font)
    } else {
        cid_text_width(cid_font, text, font_size)
    }
}

const COURIER_ADVANCE: f32 = 0.6;

/// The width [`PdfDocument::text_at`] covers when it draws `text`.
#[must_use]
fn drawn_width(text: &str, font: Font, size: f32) -> f32 {
    text_segments(text, font.is_bold())
        .iter()
        .map(|(cid_font, run)| match cid_font {
            Some(cid_font) => cid_run_width(*cid_font, run, font, size),
            None => text_width_in(run, size, font),
        })
        .sum()
}

#[must_use]
fn text_width(s: &str, font_size: f32) -> f32 {
    text_width_bold(s, font_size, false)
}

/// Table of Contents entry font size.
const TOC_ENTRY_SIZE: f32 = 11.0;
/// Maximum number of pages a single document can contain.
/// Prevents resource exhaustion from malicious input.
const MAX_PAGES: usize = 10_000;
/// Maximum number of columns allowed.
/// Prevents degenerate layout and f32 overflow from extreme values.
const MAX_COLUMNS: u32 = 32;
/// Maximum image file size in bytes (50 MB).
const MAX_IMAGE_FILE_SIZE: u64 = 50 * 1024 * 1024;
/// Maximum native image dimension in pixels.  JPEG headers can report up to
/// 65535 pixels; without explicit width/height/scale this maps 1:1 to PDF
/// points, producing a ~23-metre image.  Clamping to 10 000 keeps the default
/// within a few A0-sized pages while still being generous for real photographs.
const MAX_IMAGE_PIXELS: u32 = 10_000;
/// Maximum number of images that can be embedded in a single PDF document.
/// Prevents memory exhaustion from documents with many large image directives.
const MAX_IMAGES: usize = 1_000;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Render a ChordPro source to PDF bytes.
///
/// Every song of the source (split at `{new_song}`) is rendered, as
/// [`render_songs`] does. A line the parser cannot read is left out of the
/// document, and the warnings start with one `parse-error` for each; see
/// [`RenderResult::has_parse_errors`].
///
/// [`RenderOptions::image_dirs`] holds the folder of the source: its first
/// entry is used for the `{image}` directives of every song.
///
/// ```
/// use chordsketch_chordpro::RenderOptions;
///
/// let result = chordsketch_render_pdf::render("[G]Hello", &RenderOptions::new())?;
/// assert!(result.output.starts_with(b"%PDF"));
/// # Ok::<(), chordsketch_chordpro::RenderError>(())
/// ```
///
/// # Errors
///
/// [`RenderError::InputTooLarge`] when the source is over the input size
/// limit.
#[must_use = "callers must handle the input size error"]
pub fn render(input: &str, options: &RenderOptions) -> Result<RenderResult<Vec<u8>>, RenderError> {
    render_source(input, |songs| match options.image_dirs.first() {
        Some(dir) => render_songs(
            songs,
            &options
                .clone()
                .with_image_dirs(vec![dir.clone(); songs.len()]),
        ),
        None => render_songs(songs, options),
    })
}

fn render_one_song(
    song: &Song,
    cli_transpose: i8,
    config: &Config,
    image_dir: Option<&Path>,
) -> RenderResult<Vec<u8>> {
    let mut warnings = Vec::new();
    let song = &*apply_selectors(song, config);
    // Apply song-level config overrides before creating the document.
    let song_overrides = song.config_overrides();
    let song_config;
    let effective_config = if song_overrides.is_empty() {
        config
    } else {
        song_config = config
            .clone()
            .with_song_overrides(&song_overrides, &mut warnings);
        &song_config
    };
    let mut doc = PdfDocument::from_config_with_warnings(effective_config, &mut warnings);
    // Mirror upstream ChordPro R6.101.0: default PDF /Title to the song's
    // {title}, if any. Whitespace-only and missing titles are normalised by
    // `set_doc_title` to "no /Info object emitted".
    doc.set_doc_title(song.metadata.title.as_deref());
    let transpose = SongTranspose::new(song, config, cli_transpose, &mut warnings);
    doc.image_dir = image_dir.map(Path::to_path_buf);
    render_song_into_doc(song, transpose, effective_config, &mut doc, &mut warnings);
    RenderResult::with_warnings(doc.build_pdf(), warnings)
}

/// Push a `(title, page)` tuple into the ToC entry list, skipping the
/// candidate when it equals the previous entry (adjacent-only dedup).
///
/// Mirrors upstream ChordPro `(PDF) Dedup lines in tables of contents
/// and outlines.` (commit `55398859`, R6.100.0). The Perl implementation
/// guards `push @{ $song->{body} }, { ... }` with
/// `unless %prev && $prev{title} eq $title && $prev{pageno} eq $pageno`,
/// where `%prev` only retains the immediately preceding entry — so a
/// non-adjacent repeat is intentionally NOT deduped.
fn push_toc_entry(entries: &mut Vec<(String, usize)>, title: String, page: usize) {
    let candidate = (title, page);
    if entries.last() != Some(&candidate) {
        entries.push(candidate);
    }
}

/// Render parsed songs into one PDF document.
///
/// The fonts are built in or bundled; no external font files are needed. Long
/// songs flow across pages, `{new_page}` and `{new_physical_page}` break
/// them, and `{chorus}` draws the most recently defined chorus again. Each
/// song starts on a new page, and two or more songs get a table of contents
/// in front.
///
/// No songs give no bytes. Relative `{image}` sources are read from
/// [`RenderOptions::image_dirs`].
///
/// # PDF `/Title` metadata
///
/// A single song with a `{title}` sets the document's `/Title`. With two or
/// more songs the `/Info` dictionary is left out: there is no songbook title
/// to use, and the first song's title would be wrong in a viewer's title bar.
/// Upstream ChordPro R6.101.0 allows leaving it out.
pub fn render_songs(songs: &[Song], options: &RenderOptions) -> RenderResult<Vec<u8>> {
    let (cli_transpose, config) = (options.transpose, &options.config);
    let image_dirs = options.image_dirs.as_slice();
    let mut warnings = Vec::new();

    if songs.len() <= 1 {
        return songs
            .first()
            .map(|s| {
                let image_dir = image_dirs.first().map(PathBuf::as_path);
                render_one_song(s, cli_transpose, config, image_dir)
            })
            .unwrap_or_else(|| RenderResult::with_warnings(Vec::new(), warnings));
    }

    // Phase 1: render all songs and record which page each starts on.
    let mut body_doc = PdfDocument::from_config_with_warnings(config, &mut warnings);
    let mut toc_entries: Vec<(String, usize)> = Vec::new(); // (title, page_index)

    for (i, song) in songs.iter().enumerate() {
        let song = &*apply_selectors(song, config);
        // Apply per-song config overrides (e.g. pdf.margins.*), always
        // resetting to the base-config margins first so that song N's
        // overrides do not bleed into song N+1. The margins are reset before
        // the song's first page is opened so that page starts at the song's
        // own top margin.
        let song_overrides = song.config_overrides();
        let song_config;
        let effective_config = if song_overrides.is_empty() {
            config
        } else {
            song_config = config
                .clone()
                .with_song_overrides(&song_overrides, &mut warnings);
            &song_config
        };
        body_doc.reset_margins_from_config(effective_config, &mut warnings);
        if i > 0 {
            body_doc.new_page();
        }
        let start_page = body_doc.page_count();
        let title = song
            .metadata
            .title
            .as_deref()
            .unwrap_or("Untitled")
            .to_string();
        push_toc_entry(&mut toc_entries, title, start_page);
        let transpose = SongTranspose::new(song, config, cli_transpose, &mut warnings);
        body_doc.image_dir = image_dirs.get(i).cloned();
        render_song_into_doc(
            song,
            transpose,
            effective_config,
            &mut body_doc,
            &mut warnings,
        );
    }

    // Phase 2: generate ToC pages.
    let mut toc_doc = PdfDocument::from_config_with_warnings(config, &mut warnings);
    toc_doc.text("Table of Contents", Font::HelveticaBold, TITLE_SIZE);
    toc_doc.newline(TITLE_SIZE + LINE_GAP * 2.0);

    let toc_page_count = {
        for (title, body_page_idx) in &toc_entries {
            toc_doc.ensure_space(TOC_ENTRY_SIZE + LINE_GAP);
            // Page number = toc pages + body page index
            // (we'll calculate toc_page_count after this loop)
            let page_num_placeholder = body_page_idx + 1; // 1-based, offset added later
            let entry_text = format!("{title}  ......  {page_num_placeholder}");
            toc_doc.text(&entry_text, Font::Helvetica, TOC_ENTRY_SIZE);
            toc_doc.newline(TOC_ENTRY_SIZE + LINE_GAP);
        }
        toc_doc.page_count()
    };

    // Phase 3: rebuild ToC with correct page numbers (offset by toc_page_count).
    let mut toc_doc = PdfDocument::from_config_with_warnings(config, &mut warnings);
    toc_doc.text("Table of Contents", Font::HelveticaBold, TITLE_SIZE);
    toc_doc.newline(TITLE_SIZE + LINE_GAP * 2.0);

    for (title, body_page_idx) in &toc_entries {
        toc_doc.ensure_space(TOC_ENTRY_SIZE + LINE_GAP);
        let page_num = body_page_idx + toc_page_count; // 1-based page number
        let x = toc_doc.margin_left();
        let y = toc_doc.y();

        // Render page number right-aligned
        let num_str = page_num.to_string();
        let num_width = text_width(&num_str, TOC_ENTRY_SIZE);
        let right_x = PAGE_W - toc_doc.margin_right - num_width;
        toc_doc.text_at(&num_str, Font::Helvetica, TOC_ENTRY_SIZE, right_x, y);

        let title_width = right_x - x - TOC_ENTRY_SIZE;
        for row in wrap_text(title, Font::Helvetica, TOC_ENTRY_SIZE, title_width) {
            toc_doc.text(&row, Font::Helvetica, TOC_ENTRY_SIZE);
            toc_doc.newline(TOC_ENTRY_SIZE + LINE_GAP);
        }
    }

    // Phase 4: combine ToC pages + body pages.
    let mut combined = toc_doc;
    combined.images = std::mem::take(&mut body_doc.images);
    // Merge CID glyph map from body into combined so build_pdf() can emit the full
    // ToUnicode CMap and FontDescriptor for all glyphs referenced in the document.
    for (font, glyphs) in body_doc.cid_glyphs.iter() {
        let merged = combined.cid_glyphs.entry(*font).or_default();
        for (cid, ch) in glyphs {
            merged.entry(*cid).or_insert(*ch);
        }
    }
    for page_ops in body_doc.take_pages() {
        combined.push_page(page_ops);
    }

    RenderResult::with_warnings(combined.build_pdf(), warnings)
}

/// Render a single song's content into an existing [`PdfDocument`].
///
/// Shared by the single-song and the multi-song path of [`render_songs`]. It
/// does not call `build_pdf`; the caller finalises the document.
fn render_song_into_doc(
    song: &Song,
    mut transpose: SongTranspose,
    config: &Config,
    doc: &mut PdfDocument,
    warnings: &mut Vec<Warning>,
) {
    // Capo subtracts from the effective transpose so the
    // displayed chord names match the shapes a guitarist holds at fret N.
    let transpose_at_top = transpose.clone();
    let mut fmt_state = PdfFormattingState::default();

    // Read configurable frets_shown for chord diagrams.
    let diagram_frets = config.get_path("diagrams.frets").as_f64().map_or(
        chordsketch_chordpro::internal::chord_diagram::DEFAULT_FRETS_SHOWN,
        |n| (n as usize).max(1),
    );

    // Diagram orientation (#2572). Horizontal mode is reader-view only
    // (high pitch on top); the player-view alternative is not exposed as a
    // config knob. Sister-site: `crates/render-html/src/lib.rs` reads
    // the same key and emits the same warning.
    let raw_orientation = config.get_path("diagrams.orientation").as_str();
    if let Some(s) = raw_orientation
        && !s.trim().is_empty()
        && chordsketch_chordpro::internal::chord_diagram::try_parse_orientation_value(Some(s))
            .is_none()
    {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::InvalidSetting,
                format!(
                    "diagrams.orientation: unrecognised value {s:?}; \
                     using default (vertical)"
                ),
            ),
        );
    }
    let diagram_orientation =
        chordsketch_chordpro::internal::chord_diagram::resolve_orientation(raw_orientation);

    validate_capo(song, warnings);
    validate_keys(song, warnings);
    validate_multiple_capo(song, warnings);
    validate_ambiguous_chords(song, warnings);
    validate_strict_key(&song.metadata, config, warnings);

    let mut header_fmt = PdfFormattingState::default();
    for directive in header_formatting(song) {
        header_fmt.apply(directive, &mut Vec::new());
    }

    // Title
    if let Some(title) = &song.metadata.title {
        let size = header_fmt.0.title.size_or(TITLE_SIZE);
        doc.source_line = title_line(song);
        for row in wrap_text(title, Font::HelveticaBold, size, doc.column_width()) {
            doc.start_line(size, TITLE_SIZE, size + LINE_GAP);
            doc.in_colour(header_fmt.0.title.colour, |doc| {
                doc.text(&row, Font::HelveticaBold, size);
            });
            doc.newline(size + LINE_GAP);
        }
        doc.source_line = None;
    }
    // Subtitles
    for subtitle in &song.metadata.subtitles {
        doc.wrapped_text(subtitle, Font::Helvetica, SUBTITLE_SIZE);
    }
    for (label, value) in song_info(&song.metadata) {
        doc.wrapped_text(&format!("{label}: {value}"), Font::Helvetica, COMMENT_SIZE);
    }

    // Controls whether chord diagrams are rendered. Set by {diagrams: off/on}.
    let mut show_diagrams = true;

    // Instrument for the auto-inject diagram block at end of song.
    let default_instrument = default_diagrams_instrument(config);
    let mut auto_diagrams_instrument: Option<String> = None;
    // Canonical chord names (sharp form) that were actually rendered inline via
    // {define} while show_diagrams was true.  Used to exclude them from the
    // auto-inject grid and avoid duplicates.
    let mut inline_defined: std::collections::HashSet<String> = std::collections::HashSet::new();

    // The most recently defined chorus body, replayed on `{chorus}`.
    let mut chorus = ChorusTracker::default();
    let mut saved_fmt_state: Option<PdfFormattingState> = None;
    let mut section = BodySection::default();

    // #1825: the HTML renderer invokes external tools (abc2svg / lilypond /
    // musescore) to render notation blocks into embedded SVG. The PDF
    // renderer currently has no SVG-to-PDF pipeline, so it can't render
    // the inner content. Rather than spilling the raw notation source
    // into the PDF as plain text (which is visually noise and almost
    // certainly what nobody wants), we skip the body of the block and
    // emit exactly one structured warning per notation kind it sees.
    // The section label (already produced by `render_section_label`) is
    // retained so the reader can at least see where the notation would
    // have been.
    //
    // While `notation_skip` has a block open the main loop is inside
    // a `{start_of_<kind>} … {end_of_<kind>}` pair and must discard
    // every non-End-directive line until the matching End.
    let mut notation_skip = NotationSkip::default();

    // True while the loop is inside a `{start_of_tab}`, `{start_of_grid}`,
    // or `{start_of_textblock}` block. Body lines in those sections render
    // through `render_lyrics` with `verbatim = true` so column alignment
    // (fret rows, chord-grid bars) is preserved by Courier. The body of
    // ABC/Lilypond/SVG/MusicXML blocks is suppressed via `notation_skip`
    // (#1825), so they don't need the same treatment here.
    let mut in_verbatim_section = false;

    let ignored = unclosed_sections(song, warnings);

    for (index, line) in song.lines.iter().enumerate() {
        // If we are inside a notation block, discard every line until
        // the matching `EndOf…` directive is seen. The section label
        // has already been emitted at StartOf…; the body cannot be
        // rendered (no SVG→PDF pipeline yet — see #1825), so spilling
        // the raw notation source into the PDF would just be noise.
        if ignored.contains(&index) || notation_skip.consume(line) {
            continue;
        }
        match line {
            Line::Lyrics(lyrics) => {
                chorus.record(line);
                render_lyrics(
                    lyrics,
                    transpose.at(&song.metadata),
                    &fmt_state,
                    section,
                    doc,
                    in_verbatim_section,
                );
            }
            // ChordPro spec: `{key}` / `{tempo}` / `{time}` are
            // `[Nx] [Pos]`; render a small italic line at the
            // directive's position so the *position* aspect is
            // visible (Phase B of #2454, sister-site to
            // `crates/render-html/src/lib.rs` and
            // `crates/render-text/src/lib.rs`).
            Line::Directive(d)
                if d.kind.is_metadata()
                    && matches!(
                        d.kind,
                        DirectiveKind::Key | DirectiveKind::Tempo | DirectiveKind::Time
                    ) =>
            {
                if let Some(value) = d.value.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
                    // Sister-site comment: the HTML / React surfaces
                    // drop the `Tempo:` text label because the
                    // metronome glyph carries the signal — PDF
                    // doesn't render the glyph, so the label is
                    // intentionally retained here. Same for
                    // `Key:` / `Time:`.
                    let line = match d.kind {
                        DirectiveKind::Key => {
                            // Apply the active transpose offset to the
                            // displayed key so it matches the chord
                            // lines (transposed via
                            // `transpose_chord_with_style`). Uses the
                            // `_with_style` variant with the same
                            // song-wide `prefer_flat` chord lines use,
                            // so multi-`{key}` songs spell the
                            // displayed key consistently with the
                            // surrounding chord lines (#2522 §validation
                            // parity). The helper also preserves modal
                            // qualifiers (`{key: C dorian}` ↦
                            // `D dorian`), the trailing word `minor`
                            // (`{key: Bb minor}` ↦ `C minor`), and the
                            // slash-bass (`{key: G/B}` ↦ `A/C#`). Falls
                            // back to the authored value when the
                            // directive value doesn't start with a note
                            // letter. Sister-site to render-text /
                            // render-html / the React JSX walker;
                            // closes #2522.
                            // Render the canonical key: lenient
                            // input, canonical `Gm` / `G` / `C dorian` output,
                            // with the song-wide flat/sharp side applied under
                            // transpose. Verbatim fallback when not a key.
                            let displayed = transpose
                                .at(&song.metadata)
                                .key(value)
                                .unwrap_or_else(|| value.to_string());
                            format!("Key: {}", unicode_accidentals(&displayed))
                        }
                        DirectiveKind::Tempo => {
                            // Append the Italian tempo marking when
                            // the BPM matches a conventional band.
                            let marking = value
                                .parse::<f32>()
                                .ok()
                                .and_then(tempo_marking_for)
                                .map(|m| format!(" ({m})"))
                                .unwrap_or_default();
                            format!("Tempo: {value} BPM{marking}")
                        }
                        DirectiveKind::Time => format!("Time: {value}"),
                        _ => unreachable!(),
                    };
                    doc.source_line = d.position.map(|p| p.line);
                    doc.wrapped_text(&line, Font::HelveticaOblique, COMMENT_SIZE);
                }
            }
            Line::Directive(d) if !d.kind.is_metadata() => {
                section.apply(&d.kind);
                if d.kind == DirectiveKind::Diagrams {
                    auto_diagrams_instrument =
                        resolve_diagrams_instrument(d.value.as_deref(), &default_instrument);
                    show_diagrams = auto_diagrams_instrument.is_some();
                    continue;
                }
                if d.kind == DirectiveKind::NoDiagrams {
                    show_diagrams = false;
                    auto_diagrams_instrument = None;
                    continue;
                }
                if d.kind == DirectiveKind::Transpose {
                    transpose.apply_directive(d, warnings);
                    continue;
                }
                if d.kind.is_font_size_color() {
                    chorus.record(line);
                    fmt_state.apply(d, warnings);
                    continue;
                }
                // #1825 — Notation blocks: emit the section label
                // (so readers see where the block would have been),
                // push a structured warning, render a short
                // placeholder line, and enter skip-until-end mode so
                // the body source does not land in the PDF as plain
                // text.
                if let Some(kind) = NotationKind::from_start_directive(&d.kind) {
                    render_section_label(d, fmt_state.0.label, doc);
                    let placeholder = notation_skip.begin(kind, "PDF", d.position, warnings);
                    doc.wrapped_text(&placeholder, Font::HelveticaOblique, LYRICS_SIZE);
                    continue;
                }
                match &d.kind {
                    DirectiveKind::StartOfChorus => {
                        render_section_label(d, fmt_state.0.label, doc);
                        chorus.start();
                        saved_fmt_state = Some(fmt_state.clone());
                    }
                    DirectiveKind::EndOfChorus => {
                        chorus.end();
                        if let Some(saved) = saved_fmt_state.take() {
                            fmt_state = saved;
                        }
                    }
                    DirectiveKind::Chorus => {
                        if chorus.try_recall(d.position, warnings) {
                            render_chorus_recall(
                                &d.label_value(),
                                &ChorusRecallCtx {
                                    chorus_body: chorus.body(),
                                    at: transpose.at(&song.metadata),
                                    fmt_state: &fmt_state,
                                    show_diagrams,
                                    diagram_frets,
                                    diagram_orientation,
                                    song,
                                    instrument: auto_diagrams_instrument
                                        .as_deref()
                                        .unwrap_or(&default_instrument),
                                },
                                doc,
                            );
                        }
                    }
                    // All page control directives ({new_page}, {new_physical_page},
                    // {column_break}, {columns}) are intentionally excluded from the
                    // chorus buffer. These affect global page/column layout, and
                    // replaying them during {chorus} recall would produce unexpected
                    // layout changes (e.g., duplicate page breaks, column resets).
                    DirectiveKind::NewPage => {
                        doc.new_page();
                    }
                    DirectiveKind::NewPhysicalPage => {
                        doc.new_page();
                        // In duplex printing, recto pages are odd-numbered
                        // (1, 3, 5, …).  If the new page is even (verso),
                        // insert a blank page so the next content starts on
                        // a recto page.
                        if doc.page_count().is_multiple_of(2) {
                            doc.new_page();
                        }
                    }
                    DirectiveKind::Columns => {
                        // Clamp to 1..=MAX_COLUMNS to prevent degenerate layout.
                        // Parsing as u32 already rejects non-numeric and negative input;
                        // explicit clamping here mirrors the HTML renderer for parity and
                        // makes the constraint visible at the call site.
                        let n: u32 = d
                            .value
                            .as_deref()
                            .and_then(|v| v.trim().parse().ok())
                            .unwrap_or(1)
                            .clamp(1, MAX_COLUMNS);
                        doc.set_columns(n);
                    }
                    DirectiveKind::ColumnBreak => {
                        doc.column_break();
                    }
                    // Verbatim sections (#1825 covers ABC/Lilypond/SVG/MusicXML
                    // separately via `notation_skip`; tab/grid/textblock
                    // bodies still flow through the lyrics path and need the
                    // mono-font flag flipped so column alignment survives).
                    DirectiveKind::StartOfTab
                    | DirectiveKind::StartOfGrid
                    | DirectiveKind::StartOfTextblock => {
                        chorus.record(line);
                        in_verbatim_section = true;
                        render_directive(d, fmt_state.0.label, doc);
                    }
                    DirectiveKind::EndOfTab
                    | DirectiveKind::EndOfGrid
                    | DirectiveKind::EndOfTextblock => {
                        chorus.record(line);
                        in_verbatim_section = false;
                    }
                    _ => {
                        chorus.record(line);
                        if d.kind == DirectiveKind::Define && show_diagrams {
                            let instrument = auto_diagrams_instrument
                                .as_deref()
                                .unwrap_or(&default_instrument);
                            if let Some(name) = render_defined_diagram(
                                song,
                                d,
                                instrument,
                                diagram_frets,
                                diagram_orientation,
                                doc,
                            ) {
                                inline_defined.insert(canonical_chord_name(&name));
                            }
                        }
                        render_directive(d, fmt_state.0.label, doc);
                    }
                }
            }
            Line::Comment(style, text) => {
                chorus.record(line);
                render_comment(*style, text, fmt_state.body(section), doc);
            }
            Line::SourceComment(_) => {}
            Line::Empty => {
                chorus.record(line);
                doc.newline(LINE_GAP * 2.0);
            }
            _ => {}
        }
    }

    // Auto-inject diagram block when {diagrams} (or {diagrams: piano/guitar/ukulele/charango}) was seen.
    doc.source_line = None;
    if let Some(ref instrument) = auto_diagrams_instrument {
        let walked = transpose_walk(song, transpose_at_top, &mut Vec::new());
        let fretted_defines = walked.song.fretted_defines();
        let keyboard_defines = walked.song.keyboard_defines();
        let diagrams_off = walked.song.diagrams_off();
        // Skip chords rendered inline via {define} while show_diagrams was true.
        let chord_names: Vec<String> = walked
            .used_chord_names()
            .into_iter()
            .filter(|name| {
                let canonical = canonical_chord_name(name);
                !inline_defined.contains(&canonical) && !diagrams_off.contains(&canonical)
            })
            .collect();
        for name in &chord_names {
            if let Some(warning) = chordsketch_chordpro::diagram_warning(
                name,
                &fretted_defines,
                &keyboard_defines,
                instrument,
                diagram_frets,
            ) {
                push_warning(warnings, warning);
            }
        }

        if instrument == "piano" {
            let displays = walked.song.define_displays();
            for name in chord_names {
                if let Some(mut voicing) =
                    chordsketch_chordpro::lookup_keyboard_voicing(&name, &keyboard_defines)
                {
                    if let Some(display) = displays.get(&name) {
                        voicing.display_name = Some(display.clone());
                    }
                    render_keyboard_diagram_pdf(&voicing, doc);
                }
            }
        } else {
            let displays = walked.song.define_displays();
            for name in chord_names {
                if let Some(mut diagram) = chordsketch_chordpro::lookup_diagram(
                    &name,
                    &fretted_defines,
                    instrument,
                    diagram_frets,
                ) {
                    if let Some(display) = displays.get(&name) {
                        diagram.display_name = Some(display.clone());
                    }
                    render_chord_diagram_pdf(&diagram, doc, diagram_orientation);
                }
            }
        }
    }

    // A replayed chorus draws the same lines again.
    let mut drawing = doc.take_warnings();
    let mut seen = Vec::new();
    drawing.retain(|warning| {
        let new = !seen.contains(warning);
        seen.push(warning.clone());
        new
    });
    for warning in drawing {
        push_warning(warnings, warning);
    }
    doc.source_line = None;
}

// ---------------------------------------------------------------------------
// Content builders
// ---------------------------------------------------------------------------

fn title_line(song: &Song) -> Option<usize> {
    song.lines.iter().rev().find_map(|line| match line {
        Line::Directive(d) if d.kind == DirectiveKind::Title => d.position.map(|p| p.line),
        _ => None,
    })
}

fn render_lyrics(
    lyrics: &LyricsLine,
    at: Transposition,
    fmt_state: &PdfFormattingState,
    section: BodySection,
    doc: &mut PdfDocument,
    verbatim: bool,
) {
    let body = fmt_state.body(section);
    let lyrics_size = body.size_or(LYRICS_SIZE);
    let chord_size = fmt_state.0.chord.size_or(CHORD_SIZE);
    let has_chords = lyrics.has_chords();
    doc.source_line = lyrics
        .segments
        .first()
        .and_then(|seg| seg.position)
        .map(|p| p.line);
    // Verbatim sections (`{start_of_tab}`, `{start_of_grid}`,
    // `{start_of_textblock}`) carry whitespace-significant content where
    // column alignment matters; switch to Courier so fret diagrams and
    // chord-grid bars stay aligned in the rendered PDF.
    let body_font = if verbatim && !has_chords {
        Font::Courier
    } else {
        Font::Helvetica
    };

    let mut column = 0;
    let mut expand = |text: &str| {
        let (expanded, next) = expand_tabs(text, column, |c| c.width().unwrap_or(0));
        column = next;
        expanded
    };
    let segments: Vec<Segment> = if !has_chords && section.is_grid() {
        vec![Segment {
            chord: None,
            runs: vec![Run {
                text: expand(&display_grid_row(&lyrics.text(), at)),
                font: body_font,
            }],
        }]
    } else {
        lyrics
            .segments
            .iter()
            .map(|seg| {
                let mut runs = Vec::new();
                if seg.has_markup() {
                    collect_runs(seg.spans(), false, false, &mut runs);
                } else {
                    runs.push(Run {
                        text: seg.text().to_string(),
                        font: body_font,
                    });
                }
                for run in &mut runs {
                    run.text = expand(&run.text);
                }
                Segment {
                    chord: seg.chord.as_ref().map(|c| at.chord(c).typeset_name()),
                    runs,
                }
            })
            .collect()
    };

    let metrics = Metrics {
        lyrics_size,
        chord_size,
        width: doc.column_width(),
    };
    for row in wrap(&segments, &metrics) {
        // A row with chords needs space for the chord row and the lyrics row.
        let row_gap = (chord_size + 2.0).max(lyrics_size);
        if row.chords.is_empty() {
            doc.start_line(lyrics_size, LYRICS_SIZE, lyrics_size + LINE_GAP);
        } else {
            doc.start_line(chord_size, CHORD_SIZE, row_gap + lyrics_size + LINE_GAP);
            let left = doc.margin_left();
            let y = doc.y();
            doc.in_colour(fmt_state.0.chord.colour, |doc| {
                doc.in_column_clip(|doc| {
                    for (x, name) in &row.chords {
                        doc.text_at(name, Font::HelveticaBold, chord_size, left + x, y);
                    }
                });
            });
            doc.advance_y(row_gap);
            doc.last_line_size = lyrics_size;
        }
        let left = doc.margin_left();
        let y = doc.y();
        doc.in_colour(body.colour, |doc| {
            doc.in_column_clip(|doc| {
                for (x, text, font) in &row.lyrics {
                    doc.text_at(text, *font, lyrics_size, left + x, y);
                }
            });
        });
        doc.newline(lyrics_size + LINE_GAP);
    }
    doc.source_line = None;
}

/// Flattens inline markup into runs of one font each.
fn collect_runs(spans: &[TextSpan], bold: bool, italic: bool, runs: &mut Vec<Run>) {
    for span in spans {
        match span {
            TextSpan::Plain(text) => {
                let font = match (bold, italic) {
                    (true, true) => Font::HelveticaBoldOblique,
                    (true, false) => Font::HelveticaBold,
                    (false, true) => Font::HelveticaOblique,
                    (false, false) => Font::Helvetica,
                };
                runs.push(Run {
                    text: text.clone(),
                    font,
                });
            }
            TextSpan::Bold(children) => collect_runs(children, true, italic, runs),
            TextSpan::Italic(children) => collect_runs(children, bold, true, runs),
            // Highlight/comment have no distinct visual in basic PDF.
            TextSpan::Highlight(children) | TextSpan::Comment(children) => {
                collect_runs(children, bold, italic, runs);
            }
            TextSpan::Span(attrs, children) => {
                let span_bold = bold
                    || attrs
                        .weight
                        .as_deref()
                        .is_some_and(|w| w.eq_ignore_ascii_case("bold"));
                let span_italic = italic
                    || attrs
                        .style
                        .as_deref()
                        .is_some_and(|s| s.eq_ignore_ascii_case("italic"));
                collect_runs(children, span_bold, span_italic, runs);
            }
            _ => {
                let plain = [TextSpan::Plain(span.plain_text())];
                collect_runs(&plain, bold, italic, runs);
            }
        }
    }
}

/// Render the section label for a start-of-section directive.
fn render_section_label(
    directive: &chordsketch_chordpro::ast::Directive,
    style: PdfElementStyle,
    doc: &mut PdfDocument,
) {
    doc.source_line = directive.position.map(|p| p.line);
    if let Some(heading) = directive.section_heading() {
        let text = match heading.value {
            Some(v) if !v.is_empty() => format!("{}: {v}", heading.label),
            _ => heading.label.into_owned(),
        };
        draw_label(&text, style, doc);
    }
}

fn draw_label(text: &str, style: PdfElementStyle, doc: &mut PdfDocument) {
    let size = style.size_or(SECTION_SIZE);
    for row in wrap_text(text, Font::HelveticaBoldOblique, size, doc.column_width()) {
        doc.start_line(size, SECTION_SIZE, size + LINE_GAP);
        doc.in_colour(style.colour, |doc| {
            doc.text(&row, Font::HelveticaBoldOblique, size);
        });
        doc.newline(size + LINE_GAP);
    }
}

fn render_directive(
    directive: &chordsketch_chordpro::ast::Directive,
    label_style: PdfElementStyle,
    doc: &mut PdfDocument,
) {
    doc.source_line = directive.position.map(|p| p.line);
    if let DirectiveKind::Image(ref attrs) = directive.kind {
        if let Err((kind, reason)) = render_image(attrs, doc) {
            let warning = Warning::new(kind, format!("{{image}} {:?}: {reason}", attrs.src));
            doc.warnings.push(warning.at(directive.position));
        }
        return;
    }

    render_section_label(directive, label_style, doc);
}

/// Draws the diagram a `{define}` shows where it stands, returning the name of
/// the chord it drew.
fn render_defined_diagram(
    song: &Song,
    directive: &chordsketch_chordpro::ast::Directive,
    instrument: &str,
    diagram_frets: usize,
    diagram_orientation: chordsketch_chordpro::chord_diagram::Orientation,
    doc: &mut PdfDocument,
) -> Option<String> {
    doc.source_line = directive.position.map(|p| p.line);
    let value = directive.value.as_deref()?;
    match chordsketch_chordpro::defined_directive_diagram(song, value, instrument, diagram_frets)? {
        chordsketch_chordpro::DefinedDiagram::Fretted(diagram) => {
            render_chord_diagram_pdf(&diagram, doc, diagram_orientation);
            Some(diagram.name)
        }
        chordsketch_chordpro::DefinedDiagram::Keyboard(voicing) => {
            render_keyboard_diagram_pdf(&voicing, doc);
            Some(voicing.name)
        }
    }
}

/// Check whether an image path is safe to open.
///
/// Rejects empty paths, paths containing null bytes, absolute paths, and
/// paths containing `..` components to prevent directory traversal attacks.
/// Only relative paths that stay within (or below) the current working
/// directory are accepted.
fn is_safe_image_path(path: &str) -> bool {
    // Reject empty paths and paths with null bytes (defense-in-depth).
    if path.is_empty() || path.contains('\0') {
        return false;
    }

    // Reject Windows-style absolute paths on all platforms.  On Unix,
    // `Path::is_absolute()` does not flag `C:\…` or `\\…` as absolute,
    // so we perform string-level checks for drive letters and UNC paths.
    if chordsketch_chordpro::internal::image_path::is_windows_absolute(path) {
        return false;
    }

    let p = std::path::Path::new(path);

    // Reject absolute paths (Unix `/…` and Windows `C:\…`).
    // Also explicitly check for leading `/` since `is_absolute()` on Windows
    // does not consider Unix-style root paths as absolute.
    if p.is_absolute() || path.starts_with('/') {
        return false;
    }

    // Reject directory traversal (`..` path components).
    // Uses the shared helper that splits on both `/` and `\`, so
    // backslash-separated traversal like `images\..\..\etc\passwd` is
    // also caught on Unix (where `Path::components()` treats `\` as a
    // literal character).
    if chordsketch_chordpro::internal::image_path::has_traversal(path) {
        return false;
    }

    true
}

/// Read an image file, rejecting symlinks and files exceeding
/// [`MAX_IMAGE_FILE_SIZE`].
///
/// On Unix the file is opened with `O_NOFOLLOW` so that opening a symlink
/// fails with `ELOOP`, and the size is checked via `fstat` on the open file
/// descriptor.  This eliminates the TOCTOU window that would exist if
/// `symlink_metadata` and `read` were separate operations on the path.
///
/// On non-Unix platforms, the function falls back to `symlink_metadata`
/// followed by `std::fs::read`, which has a theoretical race window but is
/// the best available option.
fn read_image_file(path: &Path) -> Option<Vec<u8>> {
    #[cfg(unix)]
    {
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;

        // O_NOFOLLOW: the open call itself fails if path is a symlink.
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(path)
            .ok()?;

        // fstat on the fd — no TOCTOU with the open above.
        let meta = file.metadata().ok()?;
        if meta.len() > MAX_IMAGE_FILE_SIZE {
            return None;
        }

        let mut buf = Vec::with_capacity(meta.len() as usize);
        file.read_to_end(&mut buf).ok()?;

        // Belt-and-suspenders: verify actual bytes read.
        if buf.len() as u64 > MAX_IMAGE_FILE_SIZE {
            return None;
        }
        Some(buf)
    }

    #[cfg(not(unix))]
    {
        // Fallback: symlink_metadata + read (has a theoretical TOCTOU gap).
        let meta = std::fs::symlink_metadata(path).ok()?;
        if meta.file_type().is_symlink() {
            return None;
        }
        if meta.len() > MAX_IMAGE_FILE_SIZE {
            return None;
        }
        let data = std::fs::read(path).ok()?;
        if data.len() as u64 > MAX_IMAGE_FILE_SIZE {
            return None;
        }
        Some(data)
    }
}

/// Render an `{image}` directive by embedding an image file into the PDF.
///
/// Supported formats: JPEG (`.jpg`/`.jpeg`) and PNG (`.png`). A source is read
/// relative to the document's image directory.
///
/// The `anchor` attribute controls horizontal alignment: `"line"` (default)
/// places the image at the column margin, `"column"` centres it within the
/// column, and `"paper"` centres it on the full page.
///
/// # Errors
///
/// Returns why the image was left out: the source is refused, or the file
/// cannot be read as a supported image.
fn render_image(
    attrs: &ImageAttributes,
    doc: &mut PdfDocument,
) -> Result<(), (WarningKind, &'static str)> {
    let unreadable = |reason| (WarningKind::UnreadableImage, reason);
    let rejected = |reason| (WarningKind::RejectedImage, reason);

    if !attrs.has_src() {
        return Err(unreadable("names no file"));
    }

    // Limit the number of embedded images to prevent memory exhaustion.
    if doc.images.len() >= MAX_IMAGES {
        return Err(unreadable("the document has too many images"));
    }

    // Apply the same allowlist the HTML and text renderers use, so a
    // single `.cho` cannot produce three different image-handling
    // behaviours.
    // `is_safe_image_src` blocks dangerous URI schemes (`javascript:`,
    // `file:`, `data:`, `blob:`, `vbscript:`, `mhtml:`) up front.
    if !chordsketch_chordpro::internal::image_path::is_safe_image_src(&attrs.src) {
        return Err(rejected("the source is not allowed"));
    }
    if attrs.src.contains("://") {
        return Err(unreadable("remote images are not fetched"));
    }

    // Then the PDF-specific filesystem check — rejects absolute paths
    // and `..` traversal because the PDF renderer actually reads the
    // file from disk.
    if !is_safe_image_path(&attrs.src) {
        return Err(rejected("the source is not allowed"));
    }

    let src_lower = attrs.src.to_ascii_lowercase();
    let is_jpeg = src_lower.ends_with(".jpg") || src_lower.ends_with(".jpeg");
    let is_png = src_lower.ends_with(".png");
    if !is_jpeg && !is_png {
        return Err(unreadable("only JPEG and PNG images are supported"));
    }

    // Read the image file, rejecting symlinks and oversized files.
    let path = match &doc.image_dir {
        Some(dir) => dir.join(&attrs.src),
        None => PathBuf::from(&attrs.src),
    };
    let data = read_image_file(&path).ok_or_else(|| unreadable("the file cannot be read"))?;
    let invalid = || unreadable("the file is not a valid image");

    // Parse image dimensions and embed based on format.
    let (pixel_w, pixel_h, img_idx) = if is_jpeg {
        let (w, h, components) = match parse_jpeg_dimensions(&data) {
            Some(dims) => dims,
            None => return Err(invalid()),
        };
        if w == 0 || h == 0 {
            return Err(invalid());
        }
        let idx = doc.embed_jpeg(data, w, h, components);
        (w, h, idx)
    } else {
        let info = match parse_png(&data) {
            Some(info) => info,
            None => return Err(invalid()),
        };
        if info.width == 0 || info.height == 0 {
            return Err(invalid());
        }
        let w = info.width;
        let h = info.height;
        let idx = doc.embed_png(info);
        (w, h, idx)
    };

    // Clamp native pixel dimensions for rendering, but preserve originals
    // for the PDF XObject metadata (which must match the actual stream).
    let clamped_w = pixel_w.min(MAX_IMAGE_PIXELS);
    let clamped_h = pixel_h.min(MAX_IMAGE_PIXELS);

    // Compute rendered dimensions in PDF points (1 pt = 1/72 inch).
    let native_w = clamped_w as f32;
    let native_h = clamped_h as f32;
    let aspect = native_w / native_h;

    let (render_w, render_h) = compute_image_dimensions(attrs, native_w, native_h, aspect);

    // Clamp to printable area (per-column width in multi-column layouts).
    let max_w = doc.column_width();
    let max_h = PAGE_H - doc.margin_top - doc.margin_bottom;
    let (render_w, render_h) = clamp_to_printable_area(render_w, render_h, max_w, max_h, aspect);

    doc.ensure_space(render_h + LINE_GAP);

    // Compute horizontal position based on the anchor attribute.
    let x = match attrs.anchor.as_deref() {
        Some("column") => {
            let col_left = doc.margin_left();
            let col_w = doc.column_width();
            col_left + (col_w - render_w) / 2.0
        }
        Some("paper") => (PAGE_W - render_w) / 2.0,
        _ => doc.margin_left(),
    };

    // PDF images are placed with the origin at the bottom-left corner.
    let y = doc.y() - render_h;
    doc.draw_image(img_idx, x, y, render_w, render_h);
    doc.advance_y(render_h);
    doc.newline(LINE_GAP);
    Ok(())
}

/// Clamp rendered image dimensions to fit within the printable area while
/// preserving the aspect ratio.
///
/// If width exceeds `max_w`, it is clamped and height is scaled down
/// proportionally (then clamped to `max_h` if still too tall).
/// If height exceeds `max_h`, it is clamped and width is scaled down
/// proportionally (then clamped to `max_w` if still too wide).
fn clamp_to_printable_area(w: f32, h: f32, max_w: f32, max_h: f32, aspect: f32) -> (f32, f32) {
    if w > max_w {
        let clamped_h = max_w / aspect;
        if clamped_h > max_h {
            let clamped_w = (max_h * aspect).min(max_w);
            (clamped_w, max_h)
        } else {
            (max_w, clamped_h)
        }
    } else if h > max_h {
        let clamped_w = (max_h * aspect).min(max_w);
        (clamped_w, clamped_w / aspect)
    } else {
        (w, h)
    }
}

/// Parse a dimension value that may be an absolute number or a percentage.
///
/// Returns `None` if the value is not a valid positive number (or percentage).
/// Percentage values (e.g. `"50%"`) are resolved against `reference`.
fn parse_dimension(value: &str, reference: f32) -> Option<f32> {
    let trimmed = value.trim();
    if let Some(pct_str) = trimmed.strip_suffix('%') {
        let pct: f32 = pct_str.trim().parse().ok()?;
        let result = reference * pct / 100.0;
        if result > 0.0 && result.is_finite() {
            Some(result)
        } else {
            None
        }
    } else {
        let v: f32 = trimmed.parse().ok()?;
        if v > 0.0 && v.is_finite() {
            Some(v)
        } else {
            None
        }
    }
}

/// Compute the rendered width and height of an image based on the directive
/// attributes (`width`, `height`, `scale`).
///
/// Priority: explicit width/height > scale > native dimensions.
/// Width and height values may be absolute points or percentages of the
/// native image dimensions (e.g. `"50%"`).
fn compute_image_dimensions(
    attrs: &ImageAttributes,
    native_w: f32,
    native_h: f32,
    aspect: f32,
) -> (f32, f32) {
    let parsed_w = attrs
        .width
        .as_deref()
        .and_then(|v| parse_dimension(v, native_w));
    let parsed_h = attrs
        .height
        .as_deref()
        .and_then(|v| parse_dimension(v, native_h));
    let parsed_scale = attrs.scale.as_deref().and_then(|v| parse_dimension(v, 1.0));

    match (parsed_w, parsed_h) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w / aspect),
        (None, Some(h)) => (h * aspect, h),
        (None, None) => {
            if let Some(s) = parsed_scale {
                (native_w * s, native_h * s)
            } else {
                (native_w, native_h)
            }
        }
    }
}

/// Resolved layout for a (possibly stacked) PDF chord-diagram title (#2719).
///
/// Mirrors the SVG renderer's stacked-title behaviour
/// (`chordsketch_chordpro::internal::chord_diagram::decompose_diagram_title`): a long
/// name like `Dmaj7(9,11,13)` is split into a base drawn at full size plus a
/// small column of tensions, stacked ascending bottom-to-top inside
/// parentheses. The tension column and the bracketing parentheses are drawn
/// *above* the title baseline (where the base name's glyph already sits), so
/// the open/muted marker band below the title — and therefore the grid — is
/// untouched and the single-line path stays byte-identical.
struct PdfTitleLayout {
    /// Base chord name drawn at `base_font`.
    base: String,
    /// Tension tokens, ascending by degree (`tensions[0]` on the bottom row).
    tensions: Vec<String>,
    /// Base-name font size (points).
    base_font: f32,
    /// Tension-token font size (points).
    tension_font: f32,
    /// Line pitch of the tension column (points).
    line_h: f32,
    /// Font size of the bracketing parentheses (points).
    paren_font: f32,
    /// Extra vertical space (points) the stack needs ABOVE the title baseline,
    /// beyond the base glyph's own cap height. `0.0` for a single-line title.
    extra_above: f32,
}

impl PdfTitleLayout {
    fn new(title: &str, base_font: f32) -> Self {
        let d = chordsketch_chordpro::internal::chord_diagram::decompose_diagram_title(title);
        if d.tensions.is_empty() {
            return Self {
                base: d.base,
                tensions: Vec::new(),
                base_font,
                tension_font: 0.0,
                line_h: 0.0,
                paren_font: 0.0,
                extra_above: 0.0,
            };
        }
        let tension_font = base_font * 0.62;
        let line_h = tension_font * 1.2;
        let n = d.tensions.len() as f32;
        // Top tension baseline sits (n-1)*line_h above the base baseline; its
        // glyph cap reaches ~0.72*tension_font higher. Reserve that minus the
        // base glyph's own cap (already accounted for by the caller) so the
        // ensure_space budget covers the stack.
        let extra_above = ((n - 1.0) * line_h + tension_font * 0.72 - base_font * 0.72).max(0.0);
        let paren_font = (n * line_h).max(base_font);
        Self {
            base: d.base,
            tensions: d.tensions,
            base_font,
            tension_font,
            line_h,
            paren_font,
            extra_above,
        }
    }

    /// Draw the title with its base-name baseline at (`base_x`, `baseline_y`).
    /// For a single-line title this is exactly the historical
    /// `text_at(title, …, base_x, baseline_y)` call.
    fn draw(&self, doc: &mut PdfDocument, base_x: f32, baseline_y: f32) {
        doc.text_at(
            &self.base,
            Font::HelveticaBold,
            self.base_font,
            base_x,
            baseline_y,
        );
        if self.tensions.is_empty() {
            return;
        }
        let gap = 1.0;
        let x0 = base_x + text_width_in(&self.base, self.base_font, Font::HelveticaBold) + gap;
        // Tension column — bottom row baseline aligned with the base baseline,
        // higher degrees stacked upward (PDF y increases upward).
        let col_w = self
            .tensions
            .iter()
            .map(|t| text_width(t, self.tension_font))
            .fold(0.0_f32, f32::max);
        let paren_w = text_width_in("(", self.paren_font, Font::HelveticaBold);
        let col_x = x0 + paren_w + gap;
        for (i, t) in self.tensions.iter().enumerate() {
            let baseline = baseline_y + i as f32 * self.line_h;
            let tw = text_width(t, self.tension_font);
            doc.text_at(
                t,
                Font::Helvetica,
                self.tension_font,
                col_x + (col_w - tw) / 2.0,
                baseline,
            );
        }
        // Parentheses bracket the stack. Their baseline is lowered from the
        // stack's vertical centre by ~0.32*font so the glyph (which extends
        // mostly above its baseline) is centred on the column.
        let stack_center = baseline_y + (self.tensions.len() as f32 - 1.0) * self.line_h / 2.0;
        let paren_baseline = stack_center - self.paren_font * 0.32;
        doc.text_at(
            "(",
            Font::HelveticaBold,
            self.paren_font,
            x0,
            paren_baseline,
        );
        doc.text_at(
            ")",
            Font::HelveticaBold,
            self.paren_font,
            col_x + col_w + gap,
            paren_baseline,
        );
    }
}

/// Render a chord diagram directly into the PDF content stream.
///
/// Uses PDF filled-rect, circle, and line drawing operations to reproduce
/// the chord grid (filled rects), finger dots and open-string rings
/// (circles), the muted-string `X` (crossing strokes), and the chord name
/// (text). The
/// `orientation` argument mirrors the SVG renderer's behaviour at
/// `chordsketch_chordpro::chord_diagram::render_svg_with_orientation`, so a
/// song that renders horizontally in HTML renders horizontally in PDF too.
fn render_chord_diagram_pdf(
    data: &chordsketch_chordpro::chord_diagram::DiagramData,
    doc: &mut PdfDocument,
    orientation: chordsketch_chordpro::chord_diagram::Orientation,
) {
    use chordsketch_chordpro::chord_diagram::Orientation;

    // Guard: mirror render_svg bounds checks for strings, frets_shown, and
    // base_fret (a public field a direct caller can set out of range, which
    // would otherwise produce a negative or absurd fret-axis label).
    if data.strings < chordsketch_chordpro::internal::chord_diagram::MIN_STRINGS
        || data.strings > chordsketch_chordpro::internal::chord_diagram::MAX_STRINGS
        || data.frets_shown < chordsketch_chordpro::internal::chord_diagram::MIN_FRETS_SHOWN
        || data.frets_shown > chordsketch_chordpro::internal::chord_diagram::MAX_FRETS_SHOWN
        || data.base_fret < 1
        || data.base_fret > chordsketch_chordpro::internal::chord_diagram::MAX_BASE_FRET
    {
        return;
    }

    match orientation {
        Orientation::Vertical => render_chord_diagram_pdf_vertical(data, doc),
        Orientation::Horizontal => render_chord_diagram_pdf_horizontal(data, doc),
        // `Orientation` is `#[non_exhaustive]` and lives in a different
        // crate, so the wildcard is the only forward-compat shape the
        // compiler accepts here. A future variant (e.g. `HorizontalLefty`)
        // that this renderer has not yet learned about falls back to the
        // safe legacy layout so the diagram still prints — but the silent
        // fallback would be invisible in release builds with only a
        // `debug_assert!`, so the wildcard also writes a stderr line that
        // surfaces in both debug AND release builds. The `debug_assert!`
        // additionally fails any test run that hits this arm, so a fellow
        // renderer crate adding the variant without an explicit match arm
        // fails CI rather than silently degrading.
        other => {
            eprintln!(
                "chordsketch-render-pdf: unknown Orientation variant {other:?} \
                 fell through to vertical layout; teach render_chord_diagram_pdf \
                 about it",
            );
            debug_assert!(
                false,
                "render_chord_diagram_pdf: unknown Orientation variant {other:?} \
                 fell through to vertical; teach this renderer about it",
            );
            render_chord_diagram_pdf_vertical(data, doc);
        }
    }
}

/// Vertical PDF chord-diagram layout (the legacy default). Nut on top, frets
/// running downward. Coordinates are PDF-space (origin bottom-left, y
/// increases upward).
fn render_chord_diagram_pdf_vertical(
    data: &chordsketch_chordpro::chord_diagram::DiagramData,
    doc: &mut PdfDocument,
) {
    // PDF cell dimensions in points (1 pt = 1/72 inch). Intentionally
    // smaller than the SVG renderer's 16x20 px because PDF targets printed
    // pages where diagrams sit alongside text and must be compact.
    let cell_w: f32 = 10.0;
    let cell_h: f32 = 12.0;
    let num_strings = data.strings;
    let num_frets = data.frets_shown;
    let grid_w = (num_strings - 1) as f32 * cell_w;
    let grid_h = num_frets as f32 * cell_h;
    // Stacked-tension title (#2719): a long name's tensions are drawn small
    // and stacked above the title baseline, so the marker/grid bands below are
    // unchanged. `extra_above` reserves the extra height the stack needs.
    let title = PdfTitleLayout::new(data.title(), 9.0);
    let total_h = grid_h + 25.0 + title.extra_above; // title + top markers + grid

    doc.ensure_space(total_h);

    let base_x = doc.margin_left();
    // PDF Y is bottom-up, so top of diagram is at doc.y; the stack rises into
    // the reserved `extra_above` headroom above the baseline.
    let top_y = doc.y() - title.extra_above;

    // Chord name (uses display override if present)
    title.draw(doc, base_x, top_y);

    let grid_top = top_y - 15.0; // below the name

    // Grid lines are filled rects (not stroked lines) so perpendicular
    // edges union cleanly at corners — see `PdfDocument::filled_rect`. The
    // horizontal lines (nut + frets) are widened by `line_w` (half the
    // string stroke at each end) to cover the outer strings' corners.
    let line_w: f32 = 0.5;
    let nut_w: f32 = 2.0;

    // Nut (thick for open position). When the diagram starts above fret 1
    // the full fret-number axis below already labels the first visible
    // fret, so no separate base-fret label is drawn.
    if data.base_fret == 1 {
        doc.filled_rect(
            base_x - line_w / 2.0,
            grid_top - nut_w / 2.0,
            grid_w + line_w,
            nut_w,
        );
    }

    // Fret-number axis: label every visible fret CELL with the absolute fret
    // number a finger presses there (`base_fret - 1 + j` for cell
    // `j ∈ 1..=frets_shown`), centred on the cell — matching the SVG renderer.
    // Right-aligned in the left margin (clamped to x >= 0 to stay on-page) so
    // 1- and 2-digit numbers sit a consistent gap from the grid.
    for j in 1..=num_frets {
        let fret_number = data.base_fret as i32 - 1 + j as i32;
        let label = fret_number.to_string();
        // Approx Helvetica digit advance at font size 6 (~0.556 em).
        let label_w = label.len() as f32 * 6.0 * 0.556;
        let label_x = (base_x - 3.0 - label_w).max(0.0);
        let y = grid_top - (j as f32 - 0.5) * cell_h;
        // Baseline-centre the label on the cell row.
        doc.text_at(&label, Font::Helvetica, 6.0, label_x, y - 2.0);
    }

    // Vertical lines (strings) — exact grid height.
    for i in 0..num_strings {
        let x = base_x + i as f32 * cell_w;
        doc.filled_rect(x - line_w / 2.0, grid_top - grid_h, line_w, grid_h);
    }

    // Horizontal lines (frets) — widened to cover the outer strings' corners.
    for j in 0..=num_frets {
        let y = grid_top - j as f32 * cell_h;
        doc.filled_rect(
            base_x - line_w / 2.0,
            y - line_w / 2.0,
            grid_w + line_w,
            line_w,
        );
    }

    // Finger positions, open, and muted markers
    for (i, &fret) in data.frets.iter().enumerate() {
        if i >= num_strings {
            break;
        }
        let x = base_x + i as f32 * cell_w;
        if fret == -1 {
            // Muted: crossing strokes above the nut, centred where the
            // open-string ring sits, matching the SVG renderer's shape-based
            // muted marker (rather than a font-dependent "X" glyph).
            let r = 2.5;
            let cy = grid_top + 6.0;
            doc.line_at(x - r, cy - r, x + r, cy + r, 0.7);
            doc.line_at(x - r, cy + r, x + r, cy - r, 0.7);
        } else if fret == 0 {
            // Open: circle above nut
            doc.stroked_circle_at(x, grid_top + 6.0, 2.5);
        } else {
            // Fretted: filled dot
            let y = grid_top - (fret as f32 - 0.5) * cell_h;
            doc.filled_circle_at(x, y, 3.0);
            // Finger number inside the dot (if available and non-zero)
            if let Some(label) = data
                .fingers
                .get(i)
                .copied()
                .and_then(chordsketch_chordpro::internal::chord_diagram::finger_label)
            {
                doc.white_text_at(&label, Font::Helvetica, 5.0, x - 1.5, y - 1.5);
            }
        }
    }

    doc.advance_y(total_h);
    doc.newline(LINE_GAP);
}

/// Horizontal PDF chord-diagram layout (#2572). Nut on the left, frets
/// running rightward. Mirrors the SVG horizontal renderer's geometry.
///
/// Reader-view only: high pitch on top, matching tablature stave order.
/// No row-order knob is exposed: one fixed layout keeps every binding and
/// config surface free of a second string-order setting.
fn render_chord_diagram_pdf_horizontal(
    data: &chordsketch_chordpro::chord_diagram::DiagramData,
    doc: &mut PdfDocument,
) {
    // Semantic axis pitches in horizontal mode (mirrors the SVG renderer):
    // the fret axis is the wider dimension and the string axis is the
    // tighter one. The vertical PDF renderer uses `cell_w=10` (string
    // pitch) and `cell_h=12` (fret pitch); the horizontal layout keeps
    // the same proportions by routing each dimension to the matching
    // axis. Result is a wider-than-tall fretboard at the same physical
    // scale as the vertical layout — a real fretboard rotated 90°, not
    // a vertical diagram with the labels rearranged.
    let fret_pitch: f32 = 12.0;
    let string_pitch: f32 = 10.0;
    let num_strings = data.strings;
    let num_frets = data.frets_shown;
    let grid_w = num_frets as f32 * fret_pitch;
    let grid_h = (num_strings - 1) as f32 * string_pitch;
    // Horizontal mode draws the open/muted glyphs in the LEFT gutter (left of
    // the nut), not above the grid, so the title band only has to clear the
    // chord name — there is no above-nut marker band to budget for. The gap to
    // grid_top is therefore the tighter `HORIZONTAL_DIAGRAM_TITLE_GAP` rather
    // than the vertical renderer's 15 pt, mirroring the SVG renderer's
    // `top_margin_horizontal` tightening.
    //
    // Stacked-tension title (#2719) — same split as the vertical renderer.
    let title = PdfTitleLayout::new(data.title(), 9.0);
    let total_h = grid_h + HORIZONTAL_DIAGRAM_TITLE_BUDGET + title.extra_above;

    doc.ensure_space(total_h);

    let base_x = doc.margin_left();
    let top_y = doc.y() - title.extra_above;

    // Chord name (uses display override if present). Centred above the
    // fretboard, same baseline rule as the vertical renderer.
    title.draw(doc, base_x, top_y);

    // Top of the grid sits a tight gap below the title — the horizontal layout
    // has no above-nut marker band, unlike the vertical renderer's 15 pt offset.
    let grid_top = top_y - HORIZONTAL_DIAGRAM_TITLE_GAP;
    let grid_bottom = grid_top - grid_h;

    // Grid lines are filled rects (not stroked lines) so perpendicular
    // edges union cleanly at corners — see `PdfDocument::filled_rect`. Here
    // the vertical lines (nut + frets) are the ones lengthened by `line_w`
    // (half the string stroke at each end) to cover the outer strings'
    // corners.
    let line_w: f32 = 0.5;
    let nut_w: f32 = 2.0;

    // Nut (left edge at the open position). When starting above fret 1 the
    // fret-number axis below the grid already labels the first visible fret
    // — no separate label is drawn.
    let nut_x = base_x;
    if data.base_fret == 1 {
        doc.filled_rect(
            nut_x - nut_w / 2.0,
            grid_bottom - line_w / 2.0,
            nut_w,
            grid_h + line_w,
        );
    }

    // Fret-number axis: label every visible fret CELL below the grid with the
    // absolute fret number a finger presses there (`base_fret - 1 + j` for
    // cell `j ∈ 1..=frets_shown`), centred on the cell — matching the SVG
    // renderer. Sits within the existing bottom budget of `total_h`.
    for j in 1..=num_frets {
        let fret_number = data.base_fret as i32 - 1 + j as i32;
        let label = fret_number.to_string();
        // Approx Helvetica digit advance at font size 6 (~0.556 em).
        let label_w = label.len() as f32 * 6.0 * 0.556;
        let x = nut_x + (j as f32 - 0.5) * fret_pitch - label_w / 2.0;
        doc.text_at(&label, Font::Helvetica, 6.0, x, grid_bottom - 7.0);
    }

    // Horizontal lines (strings) — exact grid width.
    for i in 0..num_strings {
        let y = grid_top - i as f32 * string_pitch;
        doc.filled_rect(nut_x, y - line_w / 2.0, grid_w, line_w);
    }

    // Vertical lines (frets) — lengthened to cover the outer strings' corners.
    for j in 0..=num_frets {
        let x = nut_x + j as f32 * fret_pitch;
        doc.filled_rect(
            x - line_w / 2.0,
            grid_bottom - line_w / 2.0,
            line_w,
            grid_h + line_w,
        );
    }

    // Finger positions, open, and muted markers. ChordPro convention orders
    // `data.frets` low-to-high (i=0 is the 6th string for guitar). Reader-
    // view places the high pitch on top so the i-th string maps to row
    // `num_strings - 1 - i`.
    for (i, &fret) in data.frets.iter().enumerate() {
        if i >= num_strings {
            break;
        }
        let row = num_strings - 1 - i;
        let y = grid_top - row as f32 * string_pitch;
        if fret == -1 {
            // Muted: crossing strokes to the left of the nut, one per string
            // row, centred where the open-string ring sits (matching the SVG
            // renderer's shape-based muted marker).
            let r = 2.5;
            let cx = nut_x - 6.0;
            doc.line_at(cx - r, y - r, cx + r, y + r, 0.7);
            doc.line_at(cx - r, y + r, cx + r, y - r, 0.7);
        } else if fret == 0 {
            // Open: circle to the left of nut, one per string row.
            doc.stroked_circle_at(nut_x - 6.0, y, 2.5);
        } else {
            // Fretted: filled dot at the centre of its fret cell.
            let x = nut_x + (fret as f32 - 0.5) * fret_pitch;
            doc.filled_circle_at(x, y, 3.0);
            if let Some(label) = data
                .fingers
                .get(i)
                .copied()
                .and_then(chordsketch_chordpro::internal::chord_diagram::finger_label)
            {
                doc.white_text_at(&label, Font::Helvetica, 5.0, x - 1.5, y - 1.5);
            }
        }
    }

    doc.advance_y(total_h);
    doc.newline(LINE_GAP);
}

/// Render a keyboard (piano) chord diagram directly into the PDF content stream.
///
/// Draws a 2-octave piano keyboard strip with filled rectangles for each key,
/// highlighting chord tones in blue and the root key in darker blue.
fn render_keyboard_diagram_pdf(
    voicing: &chordsketch_chordpro::chord_diagram::KeyboardVoicing,
    doc: &mut PdfDocument,
) {
    if voicing.keys.is_empty() {
        return;
    }

    // Normalise pitch-class keys (0–11) to octave 4.
    let (keys, root) = chordsketch_chordpro::internal::chord_diagram::normalise_keyboard_keys(
        &voicing.keys,
        voicing.root_key,
    );

    let min_key = *keys.iter().min().unwrap_or(&60);
    let max_key = *keys.iter().max().unwrap_or(&71);
    let start_octave = u32::from(min_key / 12);
    let end_octave = u32::from(max_key / 12);
    let num_octaves = ((end_octave - start_octave) + 1).clamp(2, 3) as usize;
    let start_midi = (start_octave * 12) as u8;

    // PDF layout (points). Smaller than SVG to fit on the printed page.
    let white_w: f32 = 8.0;
    let white_h: f32 = 30.0;
    let black_w: f32 = 5.0;
    let black_h: f32 = 18.0;
    let name_h: f32 = 10.0;
    // Stacked-tension title (#2719), consistent with the fretted PDF diagrams.
    let title = PdfTitleLayout::new(voicing.title(), 7.0);
    let total_h = name_h + white_h + 6.0 + title.extra_above;

    doc.ensure_space(total_h);

    let base_x = doc.margin_left();
    let top_y = doc.y() - title.extra_above;

    // Chord name
    title.draw(doc, base_x, top_y);

    // Y for top of keyboard (PDF Y goes down when we subtract)
    let kbd_top_y = top_y - name_h;

    // White key semitone offsets within an octave and x-offset from octave start.
    const WHITE_KEYS_PDF: [(u8, f32); 7] = [
        (0, 0.0),  // C
        (2, 1.0),  // D
        (4, 2.0),  // E
        (5, 3.0),  // F
        (7, 4.0),  // G
        (9, 5.0),  // A
        (11, 6.0), // B
    ];
    // Black key semitone offsets and x-offsets within octave.
    const BLACK_KEYS_PDF: [(u8, f32); 5] = [
        (1, 0.6),  // C#
        (3, 1.6),  // D#
        (6, 3.6),  // F#
        (8, 4.6),  // G#
        (10, 5.6), // A#
    ];

    // Colors used for highlighting keys.
    const ROOT_BLUE: (f32, f32, f32) = (0.102, 0.373, 0.706); // dark blue: root key
    const CHORD_BLUE: (f32, f32, f32) = (0.290, 0.565, 0.886); // medium blue: chord tone
    const WHITE_KEY: (f32, f32, f32) = (1.0, 1.0, 1.0); // unlit white key
    const DARK_KEY: (f32, f32, f32) = (0.133, 0.133, 0.133); // unlit black key

    // Draw white keys
    for oct in 0..num_octaves {
        let oct_midi = start_midi.saturating_add((oct * 12) as u8);
        let oct_x = base_x + oct as f32 * 7.0 * white_w;
        for (semitone, x_idx) in WHITE_KEYS_PDF {
            let midi = oct_midi.saturating_add(semitone);
            let x = oct_x + x_idx * white_w;
            let highlighted = keys.contains(&midi);
            let is_root = highlighted && midi == root;
            // PDF bottom-up: key bottom is kbd_top_y - white_h
            let y_bottom = kbd_top_y - white_h;
            let color = if is_root {
                ROOT_BLUE
            } else if highlighted {
                CHORD_BLUE
            } else {
                WHITE_KEY
            };
            doc.filled_rect_color(x, y_bottom, white_w - 0.5, white_h, color);
            doc.rect_stroke(x, y_bottom, white_w - 0.5, white_h, 0.3);
        }
    }

    // Draw black keys on top
    for oct in 0..num_octaves {
        let oct_midi = start_midi.saturating_add((oct * 12) as u8);
        let oct_x = base_x + oct as f32 * 7.0 * white_w;
        for (semitone, x_idx) in BLACK_KEYS_PDF {
            let midi = oct_midi.saturating_add(semitone);
            let x = oct_x + x_idx * white_w;
            let highlighted = keys.contains(&midi);
            let is_root = highlighted && midi == root;
            let y_bottom = kbd_top_y - black_h;
            let color = if is_root {
                ROOT_BLUE
            } else if highlighted {
                CHORD_BLUE
            } else {
                DARK_KEY
            };
            doc.filled_rect_color(x, y_bottom, black_w, black_h, color);
        }
    }

    doc.advance_y(total_h);
    doc.newline(LINE_GAP);
}

/// Render a `{chorus}` recall directive in the PDF.
///
/// Emits a "Chorus" label (with optional custom label) followed by the content
/// of the most recently defined chorus section.
/// Per-call rendering context for `render_chorus_recall`.
///
/// Bundles the rendering knobs into one struct so the function
/// signature stays under clippy's `too_many_arguments`
/// threshold without a per-call `#[allow]`. Sister-site to the
/// equivalent `ChorusRecallCtx` in `crates/render-html`.
struct ChorusRecallCtx<'a> {
    chorus_body: &'a [Line],
    at: Transposition,
    fmt_state: &'a PdfFormattingState,
    show_diagrams: bool,
    diagram_frets: usize,
    diagram_orientation: chordsketch_chordpro::chord_diagram::Orientation,
    song: &'a Song,
    instrument: &'a str,
}

fn render_chorus_recall(value: &Option<String>, ctx: &ChorusRecallCtx<'_>, doc: &mut PdfDocument) {
    let text = match value {
        Some(v) if !v.is_empty() => format!("{}: {v}", DirectiveKind::CHORUS_LABEL),
        _ => DirectiveKind::CHORUS_LABEL.to_string(),
    };
    draw_label(&text, ctx.fmt_state.0.label, doc);

    // Replay the stored chorus body lines.
    let mut section = BodySection::default();
    section.apply(&DirectiveKind::StartOfChorus);
    replay_chorus_body(
        ctx.chorus_body,
        &mut PdfReplay {
            ctx,
            fmt_state: ctx.fmt_state.clone(),
            section,
            doc,
        },
    );
}

/// [`ChorusReplay`] sink that draws the recalled chorus into the PDF.
struct PdfReplay<'a, 'b> {
    ctx: &'a ChorusRecallCtx<'b>,
    fmt_state: PdfFormattingState,
    section: BodySection,
    doc: &'a mut PdfDocument,
}

impl ChorusReplay for PdfReplay<'_, '_> {
    fn lyrics(&mut self, line: &LyricsLine) {
        render_lyrics(
            line,
            self.ctx.at,
            &self.fmt_state,
            self.section,
            self.doc,
            self.section.is_verbatim(),
        );
    }

    fn comment(&mut self, style: CommentStyle, text: &str) {
        render_comment(style, text, self.fmt_state.body(self.section), self.doc);
    }

    fn empty(&mut self) {
        self.doc.newline(LINE_GAP * 2.0);
    }

    fn directive(&mut self, directive: &Directive) {
        self.section.apply(&directive.kind);
        if directive.kind.is_font_size_color() {
            self.fmt_state.apply(directive, &mut Vec::new());
            return;
        }
        if directive.kind == DirectiveKind::Define && self.ctx.show_diagrams {
            render_defined_diagram(
                self.ctx.song,
                directive,
                self.ctx.instrument,
                self.ctx.diagram_frets,
                self.ctx.diagram_orientation,
                self.doc,
            );
            return;
        }
        render_directive(directive, self.fmt_state.0.label, self.doc);
    }
}

fn render_comment(style: CommentStyle, text: &str, body: PdfElementStyle, doc: &mut PdfDocument) {
    let size = body.size_or(COMMENT_SIZE);
    let font = match style {
        CommentStyle::Normal => Font::Helvetica,
        CommentStyle::Italic | CommentStyle::Boxed => Font::HelveticaOblique,
        // `{highlight}` is rendered in bold to give it the spec-described
        // stronger visual emphasis without dragging in a separate font.
        // Sister-site to `chordsketch-render-html`'s
        // `comment--highlight` class.
        CommentStyle::Highlight => Font::HelveticaBold,
        _ => Font::Helvetica,
    };
    let (text, _) = expand_tabs(text, 0, |c| c.width().unwrap_or(0));
    // Comments carry no source position of their own.
    doc.source_line = None;
    if style == CommentStyle::Boxed {
        let padding = 3.0_f32;
        // Approximate Helvetica metrics: cap-height ≈ 0.72 em, descent
        // ≈ 0.21 em. The original implementation placed `rect_y` at
        // `text_y - size - padding`, which treated the entire em
        // box as descent below the baseline. The box bottom landed
        // ~10 pt too low and the box top fell below the cap line, so
        // characters like `B` and `f` poked above the rectangle.
        let cap_height = size * 0.72;
        let descent = size * 0.21;
        let box_h = cap_height + descent + padding * 2.0;
        let width = doc.column_width() - padding * 2.0;
        for row in wrap_text(&text, font, size, width) {
            doc.start_line(size, COMMENT_SIZE, box_h + LINE_GAP);
            let x = doc.margin_left();
            let text_y = doc.y();
            // PDF rect y is bottom-left; text_y is the glyph baseline.
            let rect_y = text_y - descent - padding;
            let box_w = drawn_width(&row, font, size) + padding * 2.0;
            doc.rect_stroke(x, rect_y, box_w, box_h, 0.5);
            doc.in_colour(body.colour, |doc| {
                doc.text_at(&row, font, size, x + padding, text_y);
            });
            doc.newline(box_h + LINE_GAP);
        }
    } else {
        for row in wrap_text(&text, font, size, doc.column_width()) {
            doc.start_line(size, COMMENT_SIZE, size + LINE_GAP);
            doc.in_colour(body.colour, |doc| doc.text(&row, font, size));
            doc.newline(size + LINE_GAP);
        }
    }
}

// ---------------------------------------------------------------------------
// Multi-page PDF document builder
// ---------------------------------------------------------------------------

/// Right margin in points.
const MARGIN_RIGHT: f32 = 56.0;
/// Gap between columns in points.
const COLUMN_GAP: f32 = 20.0;

// ---------------------------------------------------------------------------
// JPEG header parsing
// ---------------------------------------------------------------------------

/// Parse JPEG dimensions and component count from raw file data by locating a
/// Start of Frame marker.
///
/// JPEG files consist of a sequence of markers. This function scans for any
/// valid SOF marker (SOF0–SOF3, SOF5–SOF7, SOF9–SOF11, SOF13–SOF15) and reads
/// the image height (2 bytes at marker+3), width (2 bytes at marker+5), and
/// number of color components (1 byte at marker+7).
///
/// Returns `(width, height, components)` or `None` if the data is too short
/// or no SOF marker is found.
fn parse_jpeg_dimensions(data: &[u8]) -> Option<(u32, u32, u8)> {
    // Maximum number of bytes to scan for the SOF marker.  Real JPEG files
    // contain the SOF within the first few KB.  This limit prevents a crafted
    // file from forcing a byte-by-byte scan through megabytes of data.
    const MAX_SCAN_BYTES: usize = 64 * 1024;

    // Minimum valid JPEG: SOI (2 bytes) + at least one marker segment
    if data.len() < 4 {
        return None;
    }
    // Verify JPEG SOI marker
    if data[0] != 0xFF || data[1] != 0xD8 {
        return None;
    }

    let scan_limit = data.len().min(MAX_SCAN_BYTES);
    let mut i = 2;
    while i + 1 < scan_limit {
        if data[i] != 0xFF {
            // Not a valid marker prefix — skip byte
            i += 1;
            continue;
        }
        let marker = data[i + 1];

        // Skip padding 0xFF bytes
        if marker == 0xFF {
            i += 1;
            continue;
        }

        // Any SOF marker (SOF0–SOF3, SOF5–SOF7, SOF9–SOF11, SOF13–SOF15).
        // Excludes 0xC4 (DHT), 0xC8 (JPG reserved), and 0xCC (DAC).
        if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
            // Need at least 8 more bytes after the marker:
            // length(2) + precision(1) + height(2) + width(2) + components(1)
            if i + 10 > data.len() {
                return None;
            }
            let height = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
            let width = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
            let components = data[i + 9];
            return Some((width, height, components));
        }

        // SOS marker — image data follows, no more headers to scan
        if marker == 0xDA {
            return None;
        }

        // Other markers: skip using the length field
        if i + 3 >= data.len() {
            return None;
        }
        let length = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
        i += 2 + length;
    }

    None
}

// ---------------------------------------------------------------------------
// PNG parsing
// ---------------------------------------------------------------------------

/// PNG file signature (8 bytes).
const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

/// The IHDR interlace method for a non-interlaced image. Adam7 (1) stores
/// the pixels in seven passes, which the `/FlateDecode` predictor cannot
/// read as rows.
const PNG_NO_INTERLACE: u8 = 0;

/// Parsed PNG image data ready for PDF embedding.
struct PngInfo {
    /// Image width in pixels.
    width: u32,
    /// Image height in pixels.
    height: u32,
    /// Bit depth per channel.
    bit_depth: u8,
    /// Number of color channels in the output stream (after alpha removal).
    /// 1 = grayscale, 3 = RGB.  Indexed images are expanded to RGB.
    colors: u8,
    /// Zlib-compressed pixel data for the main image (alpha stripped if present).
    idat_data: Vec<u8>,
    /// PLTE chunk data for indexed color images (color type 3).
    palette: Option<Vec<u8>>,
    /// Zlib-compressed alpha channel data (color types 4 and 6, and indexed
    /// images with a `tRNS` chunk).
    smask: Option<Vec<u8>>,
    /// Bit depth of the alpha channel in `smask`.
    smask_bit_depth: u8,
    /// Transparent color key from a `tRNS` chunk (gray: 1 value, RGB: 3
    /// values, in sample units), written as the PDF `/Mask` array.
    color_key: Option<Vec<u16>>,
}

/// Parse a PNG file and prepare its data for PDF embedding.
///
/// Extracts dimensions from the IHDR chunk, concatenates IDAT chunks, and
/// handles alpha separation for color types 4 (gray+alpha) and 6 (RGBA).
///
/// Returns `None` if the data is not a valid PNG or cannot be processed.
fn parse_png(data: &[u8]) -> Option<PngInfo> {
    // Verify PNG signature.
    if data.len() < 8 || data[..8] != PNG_SIGNATURE {
        return None;
    }

    // Parse IHDR (must be the first chunk after the signature).
    if data.len() < 8 + 4 + 4 + 13 {
        return None;
    }
    let ihdr_len = u32::from_be_bytes([data[8], data[9], data[10], data[11]]) as usize;
    if ihdr_len < 13 {
        return None;
    }
    let chunk_type = &data[12..16];
    if chunk_type != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
    let height = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
    let bit_depth = data[24];
    let color_type = data[25];
    let interlace_method = data[28];
    if interlace_method != PNG_NO_INTERLACE {
        return None;
    }

    // Collect IDAT chunks and optionally PLTE.
    let mut idat_chunks: Vec<u8> = Vec::new();
    let mut palette: Option<Vec<u8>> = None;
    let mut trns: Option<Vec<u8>> = None;
    let mut pos = 8; // skip signature

    while pos + 12 <= data.len() {
        let chunk_len =
            u32::from_be_bytes([data[pos], data[pos + 1], data[pos + 2], data[pos + 3]]) as usize;
        let ctype = &data[pos + 4..pos + 8];

        let chunk_data_start = pos + 8;
        let Some(chunk_data_end) = chunk_data_start
            .checked_add(chunk_len)
            .filter(|&end| end <= data.len())
        else {
            break;
        };

        if ctype == b"IDAT" {
            idat_chunks.extend_from_slice(&data[chunk_data_start..chunk_data_end]);
        } else if ctype == b"PLTE" {
            palette = Some(data[chunk_data_start..chunk_data_end].to_vec());
        } else if ctype == b"tRNS" {
            trns = Some(data[chunk_data_start..chunk_data_end].to_vec());
        } else if ctype == b"IEND" {
            break;
        }

        // 4 (length) + 4 (type) + chunk_len + 4 (CRC)
        pos = chunk_data_end + 4;
    }

    if idat_chunks.is_empty() {
        return None;
    }

    let has_alpha = color_type == 4 || color_type == 6;

    if has_alpha {
        // Decompress IDAT, separate color and alpha, recompress both.
        separate_alpha(&idat_chunks, width, height, bit_depth, color_type)
    } else {
        // Color types 0 (gray), 2 (RGB), 3 (indexed): IDAT passthrough.
        let colors = match color_type {
            0 => 1, // grayscale
            3 => 3, // indexed → presented as RGB via palette lookup in PDF
            _ => 3, // RGB
        };
        // A `tRNS` chunk makes some pixels transparent: indexed images get a
        // per-pixel alpha (SMask) from the palette lookup, gray / RGB images
        // a single transparent color (a PDF color key mask).
        let mut smask = None;
        let mut color_key = None;
        match (color_type, trns.as_deref()) {
            (3, Some(trns)) => {
                smask = Some(indexed_alpha(&idat_chunks, width, height, bit_depth, trns)?);
            }
            (0, Some(trns)) if trns.len() == 2 => {
                color_key = Some(vec![u16::from_be_bytes([trns[0], trns[1]])]);
            }
            (2, Some(trns)) if trns.len() == 6 => {
                color_key = Some(
                    (0..3)
                        .map(|i| u16::from_be_bytes([trns[2 * i], trns[2 * i + 1]]))
                        .collect(),
                );
            }
            _ => {}
        }
        Some(PngInfo {
            width,
            height,
            bit_depth,
            colors,
            idat_data: idat_chunks,
            palette,
            smask,
            smask_bit_depth: 8,
            color_key,
        })
    }
}

/// Decompress PNG IDAT data and separate color from alpha channels.
///
/// For color type 4 (gray+alpha), splits into 1-channel gray + 1-channel alpha.
/// For color type 6 (RGBA), splits into 3-channel RGB + 1-channel alpha.
///
/// Both output streams are zlib-compressed with PNG sub-filter byte prefixes
/// suitable for PDF `/FlateDecode` with `/Predictor 15`.
fn separate_alpha(
    idat_data: &[u8],
    width: u32,
    height: u32,
    bit_depth: u8,
    color_type: u8,
) -> Option<PngInfo> {
    let w = width as usize;
    let h = height as usize;
    let bytes_per_sample = if bit_depth == 16 { 2 } else { 1 };

    // Compute expected decompressed size from IHDR dimensions and apply a
    // safety cap to prevent memory exhaustion from high-compression-ratio PNGs.
    // Each row has a 1-byte filter prefix plus (width * channels * bytes_per_sample).
    let channels: usize = match color_type {
        4 => 2, // gray + alpha
        6 => 4, // RGBA
        _ => return None,
    };
    let expected_size = h.checked_mul(1 + w * channels * bytes_per_sample)?;
    // Hard cap at 256 MB regardless of declared dimensions.
    const MAX_DECOMPRESSED_SIZE: u64 = 256 * 1024 * 1024;
    let limit = (expected_size as u64).min(MAX_DECOMPRESSED_SIZE);

    // Decompress the IDAT zlib stream with size limit.
    let mut decoder = ZlibDecoder::new(idat_data).take(limit + 1);
    let mut raw = Vec::new();
    if decoder.read_to_end(&mut raw).is_err() || raw.len() as u64 > limit {
        return None;
    }

    // Channels in the raw decompressed data (including alpha).
    let (color_channels, alpha_channels) = match color_type {
        4 => (1, 1), // gray + alpha
        6 => (3, 1), // RGB + alpha
        _ => return None,
    };
    let total_channels = color_channels + alpha_channels;

    // Un-filter all rows at once, then separate channels.
    let bpp = total_channels * bytes_per_sample;
    let row_bytes = w * total_channels * bytes_per_sample;
    let decoded = unfilter_scanlines(&raw, h, row_bytes, bpp)?;

    // Separate color and alpha channels, writing with filter 0 (None).
    let color_stride = 1 + w * color_channels * bytes_per_sample;
    let alpha_stride = 1 + w * bytes_per_sample;
    let mut color_raw = Vec::with_capacity(h * color_stride);
    let mut alpha_raw = Vec::with_capacity(h * alpha_stride);

    for row in 0..h {
        color_raw.push(0); // filter byte = None
        alpha_raw.push(0); // filter byte = None
        let row_start = row * row_bytes;
        for x in 0..w {
            let pixel_start = row_start + x * total_channels * bytes_per_sample;
            // Color channels
            for c in 0..color_channels {
                let offset = pixel_start + c * bytes_per_sample;
                color_raw.extend_from_slice(&decoded[offset..offset + bytes_per_sample]);
            }
            // Alpha channel
            let alpha_offset = pixel_start + color_channels * bytes_per_sample;
            alpha_raw.extend_from_slice(&decoded[alpha_offset..alpha_offset + bytes_per_sample]);
        }
    }

    // Recompress both streams with zlib.
    let idat_data = zlib_compress(&color_raw)?;
    let smask = zlib_compress(&alpha_raw)?;

    Some(PngInfo {
        width,
        height,
        bit_depth,
        colors: color_channels as u8,
        idat_data,
        palette: None,
        smask: Some(smask),
        smask_bit_depth: bit_depth,
        color_key: None,
    })
}

/// Reverse the PNG scanline filters (types 0–4) of decompressed IDAT data.
///
/// `raw` holds `height` rows, each a 1-byte filter type followed by
/// `row_bytes` bytes. `bpp` is the filter's "bytes per complete pixel"
/// (at least 1). Returns the unfiltered rows without the filter bytes, or
/// `None` if the data is too short or a filter type is unknown.
fn unfilter_scanlines(raw: &[u8], height: usize, row_bytes: usize, bpp: usize) -> Option<Vec<u8>> {
    let src_stride = 1 + row_bytes;
    if raw.len() < height.checked_mul(src_stride)? {
        return None;
    }
    let mut decoded = vec![0u8; height * row_bytes];

    for row in 0..height {
        let src_start = row * src_stride;
        let filter = raw[src_start];
        let src_row = &raw[src_start + 1..src_start + src_stride];
        let dst_start = row * row_bytes;

        decoded[dst_start..dst_start + row_bytes].copy_from_slice(src_row);

        match filter {
            0 => {} // None
            1 => {
                // Sub
                for i in bpp..row_bytes {
                    decoded[dst_start + i] =
                        decoded[dst_start + i].wrapping_add(decoded[dst_start + i - bpp]);
                }
            }
            2 => {
                // Up
                if row > 0 {
                    let prev_start = (row - 1) * row_bytes;
                    for i in 0..row_bytes {
                        decoded[dst_start + i] =
                            decoded[dst_start + i].wrapping_add(decoded[prev_start + i]);
                    }
                }
            }
            3 => {
                // Average
                let prev_start = if row > 0 { (row - 1) * row_bytes } else { 0 };
                for i in 0..row_bytes {
                    let left = if i >= bpp {
                        decoded[dst_start + i - bpp]
                    } else {
                        0
                    };
                    let up = if row > 0 { decoded[prev_start + i] } else { 0 };
                    decoded[dst_start + i] =
                        decoded[dst_start + i].wrapping_add(((left as u16 + up as u16) / 2) as u8);
                }
            }
            4 => {
                // Paeth
                let prev_start = if row > 0 { (row - 1) * row_bytes } else { 0 };
                for i in 0..row_bytes {
                    let left = if i >= bpp {
                        decoded[dst_start + i - bpp] as i16
                    } else {
                        0
                    };
                    let up = if row > 0 {
                        decoded[prev_start + i] as i16
                    } else {
                        0
                    };
                    let up_left = if i >= bpp && row > 0 {
                        decoded[prev_start + i - bpp] as i16
                    } else {
                        0
                    };
                    decoded[dst_start + i] =
                        decoded[dst_start + i].wrapping_add(paeth_predictor(left, up, up_left));
                }
            }
            _ => return None,
        }
    }
    Some(decoded)
}

/// Build the alpha channel of an indexed PNG (color type 3) with a `tRNS`
/// chunk: one 8-bit alpha value per pixel, looked up from the palette index.
/// Palette entries beyond the end of `tRNS` are fully opaque.
///
/// Returns the zlib-compressed rows (filter byte 0), ready for `/SMask`.
fn indexed_alpha(
    idat_data: &[u8],
    width: u32,
    height: u32,
    bit_depth: u8,
    trns: &[u8],
) -> Option<Vec<u8>> {
    if !matches!(bit_depth, 1 | 2 | 4 | 8) {
        return None;
    }
    let w = width as usize;
    let h = height as usize;
    let bits = bit_depth as usize;
    let row_bytes = (w.checked_mul(bits)?).div_ceil(8);
    let expected_size = h.checked_mul(1 + row_bytes)?;
    const MAX_DECOMPRESSED_SIZE: u64 = 256 * 1024 * 1024;
    let limit = (expected_size as u64).min(MAX_DECOMPRESSED_SIZE);
    // The mask has one byte per pixel; it stays within the same limit.
    let alpha_size = h.checked_mul(w.checked_add(1)?)?;
    if alpha_size as u64 > MAX_DECOMPRESSED_SIZE {
        return None;
    }

    let mut decoder = ZlibDecoder::new(idat_data).take(limit + 1);
    let mut raw = Vec::new();
    if decoder.read_to_end(&mut raw).is_err() || raw.len() as u64 > limit {
        return None;
    }
    let decoded = unfilter_scanlines(&raw, h, row_bytes, 1)?;

    let mut alpha_raw = Vec::with_capacity(alpha_size);
    for row in 0..h {
        alpha_raw.push(0); // filter byte = None
        let row_data = &decoded[row * row_bytes..(row + 1) * row_bytes];
        for x in 0..w {
            let bit_pos = x * bits;
            let shift = 8 - bits - (bit_pos % 8);
            let index = ((row_data[bit_pos / 8] >> shift) & ((1u16 << bits) - 1) as u8) as usize;
            alpha_raw.push(trns.get(index).copied().unwrap_or(255));
        }
    }
    zlib_compress(&alpha_raw)
}

/// Paeth predictor function used by PNG filter type 4.
fn paeth_predictor(a: i16, b: i16, c: i16) -> u8 {
    let p = a + b - c;
    let pa = (p - a).unsigned_abs();
    let pb = (p - b).unsigned_abs();
    let pc = (p - c).unsigned_abs();
    if pa <= pb && pa <= pc {
        a as u8
    } else if pb <= pc {
        b as u8
    } else {
        c as u8
    }
}

/// Compress data with zlib (deflate).
fn zlib_compress(data: &[u8]) -> Option<Vec<u8>> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    if encoder.write_all(data).is_err() {
        return None;
    }
    encoder.finish().ok()
}

// ---------------------------------------------------------------------------
// Embedded image types
// ---------------------------------------------------------------------------

/// Format-specific data for an embedded image.
enum ImageFormat {
    /// Raw JPEG data — embedded with `/DCTDecode` (passthrough, no re-encoding).
    Jpeg {
        /// Raw JPEG file bytes.
        data: Vec<u8>,
        /// Number of color components (1 = gray, 3 = RGB, 4 = CMYK).
        components: u8,
    },
    /// PNG image data — IDAT chunks concatenated, embedded with `/FlateDecode`.
    Png {
        /// Concatenated raw IDAT chunk payloads (zlib-compressed pixel data).
        idat_data: Vec<u8>,
        /// Bit depth (typically 8).
        bit_depth: u8,
        /// Number of color channels (1 = gray, 3 = RGB) after alpha removal.
        colors: u8,
        /// PLTE chunk data for indexed color images (color type 3).
        palette: Option<Vec<u8>>,
        /// Zlib-compressed alpha channel for images with transparency.
        /// Stored as a separate `/FlateDecode` stream for the PDF SMask.
        smask: Option<Vec<u8>>,
        /// Bit depth of the alpha channel in `smask`.
        smask_bit_depth: u8,
        /// Transparent color key (`/Mask` array values), if any.
        color_key: Option<Vec<u16>>,
    },
}

/// An embedded image with its pixel dimensions and format-specific data.
struct EmbeddedImage {
    /// Image width in pixels.
    width: u32,
    /// Image height in pixels.
    height: u32,
    /// Format-specific data.
    format: ImageFormat,
}

impl EmbeddedImage {
    /// Returns the number of PDF objects this image will produce.
    ///
    /// JPEG images and PNG images without alpha need 1 object (the XObject).
    /// PNG images with an alpha channel need 2 objects (XObject + SMask).
    fn num_pdf_objects(&self) -> usize {
        match &self.format {
            ImageFormat::Jpeg { .. } => 1,
            ImageFormat::Png { smask, .. } => {
                if smask.is_some() {
                    2
                } else {
                    1
                }
            }
        }
    }
}

/// Accumulates content across multiple pages and builds the final PDF.
///
/// Each page has its own content stream. When the Y cursor drops below the
/// bottom margin, content flows to the next column (if multi-column) or a
/// new page is started.
struct PdfDocument {
    /// Content-stream operations for each page.
    pages: Vec<Vec<String>>,
    /// Current Y position on the current page.
    y: f32,
    /// Number of columns (1 = single-column layout).
    num_columns: u32,
    /// Current column index (0-based).
    current_column: u32,
    /// Y position at which every column of the current layout starts.
    column_top: f32,
    /// Lowest Y position reached by the columns already left behind.
    column_low: f32,
    /// Embedded images (JPEG or PNG).
    images: Vec<EmbeddedImage>,
    /// Layout margins (in points), overridable via config.
    margin_top: f32,
    margin_bottom: f32,
    margin_left: f32,
    margin_right: f32,
    /// CID → char mappings for the glyphs drawn with each embedded font.
    ///
    /// Populated when CID-font segments are rendered (any character outside
    /// the WinAnsiEncoding range). Used in `build_pdf` to emit the ToUnicode
    /// CMap and the glyph-width `/W` array of each embedded CID font, and to
    /// decide which fonts are written at all.
    ///
    /// **CID 0 (`.notdef`) entries may be present.** Characters absent from
    /// the font fall back to CID 0 in the content stream, and those entries
    /// are recorded here so that a font stays in the output whenever it was
    /// referenced — even when every glyph it was asked for maps to `.notdef`.
    /// CID 0 is excluded from the ToUnicode CMap in `build_to_unicode_cmap`
    /// (PDF spec §9.10.3 forbids it as a source entry).
    cid_glyphs: BTreeMap<CidFont, BTreeMap<u16, char>>,
    /// Optional document title for the PDF `/Info` dictionary `/Title` entry.
    ///
    /// Set via [`set_doc_title`](Self::set_doc_title). When non-empty, an
    /// `/Info` indirect object is emitted in [`build_pdf`](Self::build_pdf)
    /// and referenced from the trailer. When `None`, no `/Info` object is
    /// emitted — matching upstream ChordPro R6.101.0 ("default PDF title
    /// to songbook title, if any") and avoiding a misleading title for
    /// multi-song output, which has no aggregate title concept.
    doc_title: Option<String>,
    text_colour: Option<Colour>,
    last_line_size: f32,
    /// The directory `{image}` sources are relative to; the working directory
    /// when `None`.
    image_dir: Option<PathBuf>,
    /// The source line of what is being drawn, when it is known.
    source_line: Option<usize>,
    line_clipped: bool,
    /// Characters no font has a glyph for, by source line.
    missing_glyphs: BTreeMap<Option<usize>, BTreeSet<char>>,
    /// Problems found while drawing, waiting for [`Self::take_warnings`].
    warnings: Vec<Warning>,
}

impl PdfDocument {
    /// Create a new document with one empty page using default margins.
    #[cfg(test)]
    fn new() -> Self {
        Self::with_margins(MARGIN_TOP, MARGIN_BOTTOM, MARGIN_LEFT, MARGIN_RIGHT)
    }

    /// Create a new document with one empty page and custom margins.
    fn with_margins(top: f32, bottom: f32, left: f32, right: f32) -> Self {
        Self {
            text_colour: None,
            last_line_size: 0.0,
            image_dir: None,
            source_line: None,
            line_clipped: false,
            missing_glyphs: BTreeMap::new(),
            warnings: Vec::new(),
            pages: vec![Vec::new()],
            y: PAGE_H - top,
            num_columns: 1,
            current_column: 0,
            column_top: PAGE_H - top,
            column_low: PAGE_H - top,
            images: Vec::new(),
            margin_top: top,
            margin_bottom: bottom,
            margin_left: left,
            margin_right: right,
            cid_glyphs: BTreeMap::new(),
            doc_title: None,
        }
    }

    /// Maximum number of input chars accepted for the PDF `/Info` `/Title`.
    ///
    /// PDF readers truncate long titles in their title bar well below this
    /// bound. The UTF-16BE hex encoder emits 4 hex bytes per BMP char and
    /// 8 per supplementary-plane char, so the strict upper bound on the
    /// emitted hex literal is `8 * MAX_TITLE_CHARS + 6` (worst case: all
    /// supplementary-plane chars, plus `<FEFF` BOM prefix and closing `>`) —
    /// well under any DoS-relevant size. The cap defends against pathological
    /// `{title:...}` directives in untrusted `.cho` input.
    const MAX_TITLE_CHARS: usize = 1024;

    /// Set the document title used in the PDF `/Info` dictionary `/Title` entry.
    ///
    /// `None`, the empty string, and whitespace-only strings normalise to no
    /// `/Info` emission — matching upstream ChordPro R6.101.0's "if any"
    /// clause. The chordpro parser already trims directive values (per
    /// `parser.rs`'s `value.map(|v| v.trim().to_string())`), but `trim()` is
    /// applied here too so this method is robust on its own to any future
    /// caller that doesn't pre-normalise.
    ///
    /// Inputs longer than [`MAX_TITLE_CHARS`](Self::MAX_TITLE_CHARS) are
    /// truncated at a char boundary to bound `/Info` allocation.
    ///
    /// The string is later encoded as a UTF-16BE PDF hex literal so any
    /// Unicode title is preserved without escape concerns.
    fn set_doc_title(&mut self, title: Option<&str>) {
        self.doc_title = title.and_then(|t| {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                None
            } else if trimmed.chars().count() > Self::MAX_TITLE_CHARS {
                Some(trimmed.chars().take(Self::MAX_TITLE_CHARS).collect())
            } else {
                Some(trimmed.to_string())
            }
        });
    }

    /// Maximum allowed margin value in points. A4 short side is 595pt, so
    /// margins above half that are unreasonable.
    const MAX_MARGIN: f32 = 297.0;

    /// Validate and clamp a margin value. Returns the default if the value is
    /// negative, non-finite, or exceeds `MAX_MARGIN`.
    ///
    /// The warning push is routed through the module-level
    /// [`push_warning`] helper so it participates in the `MAX_WARNINGS`
    /// cap (issue #1873). Before this fix a pathological config that
    /// already filled the warnings vector could produce up to
    /// `MAX_WARNINGS + 1 + 4 * N` entries, where `N` is the number of
    /// `from_config_with_warnings` calls per render. The extra 4-per-N
    /// term came from this function bypassing the cap.
    fn validate_margin(value: f32, default: f32, name: &str, warnings: &mut Vec<Warning>) -> f32 {
        if !value.is_finite() || !(0.0..=Self::MAX_MARGIN).contains(&value) {
            push_warning(
                warnings,
                Warning::new(
                    WarningKind::InvalidSetting,
                    format!("invalid pdf.margins.{name} value {value}, using default {default}"),
                ),
            );
            default
        } else {
            value
        }
    }

    /// Create a new document reading margins from config.
    ///
    /// Warnings are printed to stderr. Use [`from_config_with_warnings`](Self::from_config_with_warnings)
    /// to capture them programmatically.
    #[cfg(test)]
    fn from_config(config: &Config) -> Self {
        let mut warnings = Vec::new();
        let doc = Self::from_config_with_warnings(config, &mut warnings);
        for w in &warnings {
            eprintln!("warning: {w}");
        }
        doc
    }

    /// Create a new document reading margins from config, collecting warnings.
    fn from_config_with_warnings(config: &Config, warnings: &mut Vec<Warning>) -> Self {
        let top = config
            .get_path("pdf.margins.top")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_TOP, "top", warnings))
            .unwrap_or(MARGIN_TOP);
        let bottom = config
            .get_path("pdf.margins.bottom")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_BOTTOM, "bottom", warnings))
            .unwrap_or(MARGIN_BOTTOM);
        let left = config
            .get_path("pdf.margins.left")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_LEFT, "left", warnings))
            .unwrap_or(MARGIN_LEFT);
        let right = config
            .get_path("pdf.margins.right")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_RIGHT, "right", warnings))
            .unwrap_or(MARGIN_RIGHT);
        Self::with_margins(top, bottom, left, right)
    }

    /// Reset the document margins from a config, falling back to the built-in
    /// defaults for any margin not explicitly set. Used in multi-song rendering
    /// so that per-song overrides from song N do not bleed into song N+1.
    ///
    /// When the current page is still empty the cursor moves to the new top
    /// margin, so a song's first page honours its own `pdf.margins.top`. A
    /// page that already has content keeps its cursor; call this before
    /// [`new_page`](Self::new_page) to apply the margins to the next page.
    fn reset_margins_from_config(&mut self, config: &Config, warnings: &mut Vec<Warning>) {
        self.margin_top = config
            .get_path("pdf.margins.top")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_TOP, "top", warnings))
            .unwrap_or(MARGIN_TOP);
        self.margin_bottom = config
            .get_path("pdf.margins.bottom")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_BOTTOM, "bottom", warnings))
            .unwrap_or(MARGIN_BOTTOM);
        self.margin_left = config
            .get_path("pdf.margins.left")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_LEFT, "left", warnings))
            .unwrap_or(MARGIN_LEFT);
        self.margin_right = config
            .get_path("pdf.margins.right")
            .as_f64()
            .map(|v| Self::validate_margin(v as f32, MARGIN_RIGHT, "right", warnings))
            .unwrap_or(MARGIN_RIGHT);
        if self.pages.last().is_some_and(Vec::is_empty) {
            self.move_to_page_top();
        }
    }

    fn note_missing_glyphs(&mut self, font: CidFont, text: &str) {
        let face = font.face();
        for c in text
            .chars()
            .filter(|&c| !c.is_control() && face.glyph_index(c).is_none())
        {
            self.missing_glyphs
                .entry(self.source_line)
                .or_default()
                .insert(c);
        }
    }

    /// Returns what drawing has found wrong since the last call.
    fn take_warnings(&mut self) -> Vec<Warning> {
        let mut warnings = std::mem::take(&mut self.warnings);
        for (line, characters) in std::mem::take(&mut self.missing_glyphs) {
            let list: Vec<String> = characters
                .iter()
                .map(|&c| format!("{c} (U+{:04X})", u32::from(c)))
                .collect();
            let position = line.map(|line| Position::new(line, 1));
            warnings.push(
                Warning::new(
                    WarningKind::MissingGlyph,
                    format!("no font has a glyph for {}", list.join(", ")),
                )
                .at(position),
            );
        }
        warnings
    }

    /// Returns the current Y position.
    fn y(&self) -> f32 {
        self.y
    }

    /// Returns the number of pages.
    fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Returns the left margin for the current column.
    fn margin_left(&self) -> f32 {
        if self.num_columns <= 1 {
            return self.margin_left;
        }
        let col_width = self.column_width();
        let result = self.margin_left + self.current_column as f32 * (col_width + COLUMN_GAP);
        debug_assert!(
            result.is_finite(),
            "margin_left() produced non-finite value"
        );
        result
    }

    /// Returns the width of a single column in points.
    ///
    /// For single-column layouts this equals the full printable width.
    /// For multi-column layouts it accounts for inter-column gaps.
    fn column_width(&self) -> f32 {
        let usable_width = PAGE_W - self.margin_left - self.margin_right;
        if self.num_columns <= 1 {
            return usable_width;
        }
        let total_gaps = (self.num_columns - 1) as f32 * COLUMN_GAP;
        ((usable_width - total_gaps) / self.num_columns as f32).max(0.0)
    }

    /// Set the number of columns (clamped to 1..=[`MAX_COLUMNS`]) from here on.
    ///
    /// The new columns start at column 0, below everything already on the page.
    fn set_columns(&mut self, n: u32) {
        self.num_columns = n.clamp(1, MAX_COLUMNS);
        self.current_column = 0;
        self.y = self.y.min(self.column_low);
        self.column_top = self.y;
        self.column_low = self.y;
    }

    /// Put the cursor at the top of the page, in the first column.
    fn move_to_page_top(&mut self) {
        self.last_line_size = 0.0;
        self.y = PAGE_H - self.margin_top;
        self.current_column = 0;
        self.column_top = self.y;
        self.column_low = self.y;
    }

    /// Force a column break. Advances to the next column, or to a new page
    /// if already in the last column.
    fn column_break(&mut self) {
        self.next_column_or_page();
    }

    /// Ensure there is at least `needed` points of vertical space remaining.
    /// If not, advance to next column or start a new page.
    fn ensure_space(&mut self, needed: f32) {
        if self.y - needed < self.margin_bottom {
            self.next_column_or_page();
            if self.y - needed < self.margin_bottom && self.column_top < PAGE_H - self.margin_top {
                self.new_page();
            }
        }
    }

    fn start_line(&mut self, size: f32, default_size: f32, height: f32) {
        let extra = (size - self.last_line_size.max(default_size)).max(0.0) * CAP_HEIGHT;
        self.ensure_space(extra + height);
        self.advance_y(extra);
        self.last_line_size = size;
    }

    /// Advance to the next column, or to a new page if in the last column.
    fn next_column_or_page(&mut self) {
        if self.current_column + 1 < self.num_columns {
            self.current_column += 1;
            self.column_low = self.column_low.min(self.y);
            self.y = self.column_top;
        } else {
            self.new_page();
        }
    }

    /// Start a new page, resetting the Y cursor and column index.
    ///
    /// Silently does nothing when [`MAX_PAGES`] has been reached so that
    /// malicious input cannot cause unbounded memory allocation.
    fn new_page(&mut self) {
        if self.pages.len() >= MAX_PAGES {
            return;
        }
        self.pages.push(Vec::new());
        self.move_to_page_top();
    }

    fn in_colour(&mut self, colour: Option<Colour>, draw: impl FnOnce(&mut Self)) {
        self.text_colour = colour;
        draw(self);
        self.text_colour = None;
    }

    fn fill_op(&self) -> Option<String> {
        self.text_colour
            .map(|(r, g, b)| format!("{} {} {} rg", fmt_f32(r), fmt_f32(g), fmt_f32(b)))
    }

    /// Emit text at the column margin, wrapped at the column width, and move
    /// below it.
    fn wrapped_text(&mut self, text: &str, font: Font, size: f32) {
        for row in wrap_text(text, font, size, self.column_width()) {
            self.ensure_space(size + LINE_GAP);
            self.text(&row, font, size);
            self.newline(size + LINE_GAP);
        }
    }

    /// Emit text at the current column margin and Y position.
    fn text(&mut self, text: &str, font: Font, size: f32) {
        let x = self.margin_left();
        self.text_at(text, font, size, x, self.y);
    }

    /// Emit text at an explicit (x, y) position.
    ///
    /// In multi-column layouts, a clipping rectangle is applied to prevent
    /// text from overflowing the column boundary into adjacent columns.
    ///
    /// Text is split into Latin-1 and non-Latin-1 segments; non-Latin-1
    /// characters use the embedded CID font `/F5`.
    fn text_at(&mut self, text: &str, font: Font, size: f32, x: f32, y: f32) {
        let clip = self.num_columns > 1 && !self.line_clipped;
        let col_right = if clip {
            self.margin_left() + self.column_width()
        } else {
            0.0
        };
        let segments = text_segments(text, font.is_bold());
        let mut cid_mappings: Vec<(CidFont, u16, char)> = Vec::new();
        let mut ops_batch: Vec<String> = Vec::new();
        if clip {
            let clip_w = (col_right - x).max(0.0);
            ops_batch.push("q".to_string());
            ops_batch.push(format!(
                "{} {} {} {} re W n",
                fmt_f32(x),
                fmt_f32(0.0),
                fmt_f32(clip_w),
                fmt_f32(PAGE_H)
            ));
        }
        let fill = self.fill_op();
        let mut cur_x = x;
        for (cid_font, seg) in &segments {
            ops_batch.push("BT".to_string());
            ops_batch.extend(fill.clone());
            if let Some(cid_font) = *cid_font {
                self.note_missing_glyphs(cid_font, seg);
                let (hex, mappings) = encode_cid_text(cid_font, seg);
                cid_mappings.extend(mappings.into_iter().map(|(cid, ch)| (cid_font, cid, ch)));
                ops_batch.push(format!("{} {} Tf", cid_font.pdf_name(), fmt_f32(size)));
                ops_batch.push(format!("{} {} Td", fmt_f32(cur_x), fmt_f32(y)));
                ops_batch.push(format!("<{}> Tj", hex));
                cur_x += cid_run_width(cid_font, seg, font, size);
            } else {
                ops_batch.push(format!("{} {} Tf", font.pdf_name(), fmt_f32(size)));
                ops_batch.push(format!("{} {} Td", fmt_f32(cur_x), fmt_f32(y)));
                ops_batch.push(format!("({}) Tj", pdf_escape(seg)));
                cur_x += text_width_in(seg, size, font);
            }
            ops_batch.push("ET".to_string());
            if fill.is_some() {
                ops_batch.push("0 0 0 rg".to_string());
            }
        }
        if clip {
            ops_batch.push("Q".to_string());
        }
        self.current_page_mut().extend(ops_batch);
        for (cid_font, cid, ch) in cid_mappings {
            // Record all CIDs (including CID 0 for .notdef) so that the font stays in
            // the output whenever it was referenced in the content stream.
            // CID 0 is filtered out of the ToUnicode CMap in build_to_unicode_cmap.
            self.cid_glyphs
                .entry(cid_font)
                .or_default()
                .entry(cid)
                .or_insert(ch);
        }
    }

    /// Draws one output line under a single clip when the page has columns.
    fn in_column_clip(&mut self, draw: impl FnOnce(&mut Self)) {
        if self.num_columns <= 1 {
            draw(self);
            return;
        }
        let clip = format!(
            "{} {} {} {} re W n",
            fmt_f32(self.margin_left()),
            fmt_f32(0.0),
            fmt_f32(self.column_width()),
            fmt_f32(PAGE_H)
        );
        self.current_page_mut().extend(["q".to_string(), clip]);
        self.line_clipped = true;
        draw(self);
        self.line_clipped = false;
        self.current_page_mut().push("Q".to_string());
    }

    /// Emit a text string at absolute coordinates in white.
    ///
    /// Used for finger numbers inside filled dots in chord diagrams.
    /// In multi-column layouts, applies the same clipping as [`text_at`].
    ///
    /// Text is split into Latin-1 and non-Latin-1 segments; non-Latin-1
    /// characters use the embedded CID font `/F5`.
    fn white_text_at(&mut self, text: &str, font: Font, size: f32, x: f32, y: f32) {
        let clip = self.num_columns > 1;
        let col_right = if clip {
            self.margin_left() + self.column_width()
        } else {
            0.0
        };
        let segments = text_segments(text, font.is_bold());
        let mut cid_mappings: Vec<(CidFont, u16, char)> = Vec::new();
        let mut ops_batch: Vec<String> = Vec::new();
        if clip {
            let clip_w = (col_right - x).max(0.0);
            ops_batch.push("q".to_string());
            ops_batch.push(format!(
                "{} {} {} {} re W n",
                fmt_f32(x),
                fmt_f32(0.0),
                fmt_f32(clip_w),
                fmt_f32(PAGE_H)
            ));
        }
        let mut cur_x = x;
        for (cid_font, seg) in &segments {
            ops_batch.push("BT".to_string());
            ops_batch.push("1 1 1 rg".to_string()); // white fill
            if let Some(cid_font) = *cid_font {
                self.note_missing_glyphs(cid_font, seg);
                let (hex, mappings) = encode_cid_text(cid_font, seg);
                cid_mappings.extend(mappings.into_iter().map(|(cid, ch)| (cid_font, cid, ch)));
                ops_batch.push(format!("{} {} Tf", cid_font.pdf_name(), fmt_f32(size)));
                ops_batch.push(format!("{} {} Td", fmt_f32(cur_x), fmt_f32(y)));
                ops_batch.push(format!("<{}> Tj", hex));
                cur_x += cid_run_width(cid_font, seg, font, size);
            } else {
                ops_batch.push(format!("{} {} Tf", font.pdf_name(), fmt_f32(size)));
                ops_batch.push(format!("{} {} Td", fmt_f32(cur_x), fmt_f32(y)));
                ops_batch.push(format!("({}) Tj", pdf_escape(seg)));
                cur_x += text_width_in(seg, size, font);
            }
            ops_batch.push("ET".to_string());
            ops_batch.push("0 0 0 rg".to_string()); // reset to black
        }
        if clip {
            ops_batch.push("Q".to_string());
        }
        self.current_page_mut().extend(ops_batch);
        for (cid_font, cid, ch) in cid_mappings {
            // Record all CIDs (including CID 0 for .notdef) so that the font stays in
            // the output whenever it was referenced in the content stream.
            // CID 0 is filtered out of the ToUnicode CMap in build_to_unicode_cmap.
            self.cid_glyphs
                .entry(cid_font)
                .or_default()
                .entry(cid)
                .or_insert(ch);
        }
    }

    /// Move the Y cursor down. May trigger a column/page break if past bottom margin.
    fn newline(&mut self, amount: f32) {
        self.y -= amount;
        if self.y < self.margin_bottom {
            self.next_column_or_page();
        }
    }

    /// Advance Y cursor without triggering auto page break.
    ///
    /// Used for intra-element positioning (e.g., chord row to lyrics row).
    fn advance_y(&mut self, amount: f32) {
        self.y -= amount;
    }

    /// Draw a filled rectangle with an RGB colour.
    ///
    /// `color` is `(r, g, b)` with each component in the 0.0–1.0 range.
    /// The fill is solid with no stroke. Wraps the operation in `q`/`Q`
    /// to avoid colour leakage.
    fn filled_rect_color(&mut self, x: f32, y: f32, w: f32, h: f32, color: (f32, f32, f32)) {
        let (r, g, b) = color;
        let ops = self.current_page_mut();
        ops.push("q".to_string());
        ops.push(format!("{} {} {} rg", fmt_f32(r), fmt_f32(g), fmt_f32(b)));
        ops.push(format!(
            "{} {} {} {} re f",
            fmt_f32(x),
            fmt_f32(y),
            fmt_f32(w),
            fmt_f32(h)
        ));
        ops.push("Q".to_string());
    }

    /// Draw a stroked line from `(x1, y1)` to `(x2, y2)`.
    ///
    /// Used for the diagonal muted-string `X` (a pair of crossing strokes),
    /// matching the SVG renderer's muted marker. Axis-aligned grid lines use
    /// [`filled_rect`](Self::filled_rect) instead so their corners union
    /// cleanly. Wrapped in `q`/`Q` so the line width does not leak.
    fn line_at(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32) {
        let ops = self.current_page_mut();
        ops.push("q".to_string());
        ops.push(format!("{} w", fmt_f32(width)));
        ops.push(format!(
            "{} {} m {} {} l S",
            fmt_f32(x1),
            fmt_f32(y1),
            fmt_f32(x2),
            fmt_f32(y2)
        ));
        ops.push("Q".to_string());
    }

    /// Draw a black filled rectangle (lower-left corner `(x, y)`).
    ///
    /// Used for chord-diagram grid lines: a filled rect spanning the full
    /// grid extent unions cleanly at right-angle corners, unlike a stroked
    /// line whose butt caps leave an unfilled notch where two perpendicular
    /// edges meet.
    fn filled_rect(&mut self, x: f32, y: f32, w: f32, h: f32) {
        self.filled_rect_color(x, y, w, h, (0.0, 0.0, 0.0));
    }

    /// Draw a stroked (unfilled) rectangle.
    ///
    /// Wraps the operation in `q`/`Q` (save/restore graphics state) so the
    /// line width does not leak to subsequent drawing operations.
    fn rect_stroke(&mut self, x: f32, y: f32, w: f32, h: f32, line_width: f32) {
        let ops = self.current_page_mut();
        ops.push("q".to_string());
        ops.push(format!("{} w", fmt_f32(line_width)));
        ops.push(format!(
            "{} {} {} {} re S",
            fmt_f32(x),
            fmt_f32(y),
            fmt_f32(w),
            fmt_f32(h)
        ));
        ops.push("Q".to_string());
    }

    /// Draw a filled circle at (cx, cy) with the given radius.
    fn filled_circle_at(&mut self, cx: f32, cy: f32, r: f32) {
        // Approximate circle with 4 Bezier curves (kappa = 0.5523)
        let k = r * 0.5523;
        let ops = self.current_page_mut();
        ops.push(format!(
            "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c f",
            fmt_f32(cx + r), fmt_f32(cy),
            fmt_f32(cx + r), fmt_f32(cy + k), fmt_f32(cx + k), fmt_f32(cy + r), fmt_f32(cx), fmt_f32(cy + r),
            fmt_f32(cx - k), fmt_f32(cy + r), fmt_f32(cx - r), fmt_f32(cy + k), fmt_f32(cx - r), fmt_f32(cy),
            fmt_f32(cx - r), fmt_f32(cy - k), fmt_f32(cx - k), fmt_f32(cy - r), fmt_f32(cx), fmt_f32(cy - r),
            fmt_f32(cx + k), fmt_f32(cy - r), fmt_f32(cx + r), fmt_f32(cy - k), fmt_f32(cx + r), fmt_f32(cy),
        ));
    }

    /// Draw a stroked (unfilled) circle at (cx, cy) with the given radius.
    fn stroked_circle_at(&mut self, cx: f32, cy: f32, r: f32) {
        let k = r * 0.5523;
        let ops = self.current_page_mut();
        ops.push("0.5 w".to_string());
        ops.push(format!(
            "{} {} m {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c {} {} {} {} {} {} c S",
            fmt_f32(cx + r), fmt_f32(cy),
            fmt_f32(cx + r), fmt_f32(cy + k), fmt_f32(cx + k), fmt_f32(cy + r), fmt_f32(cx), fmt_f32(cy + r),
            fmt_f32(cx - k), fmt_f32(cy + r), fmt_f32(cx - r), fmt_f32(cy + k), fmt_f32(cx - r), fmt_f32(cy),
            fmt_f32(cx - r), fmt_f32(cy - k), fmt_f32(cx - k), fmt_f32(cy - r), fmt_f32(cx), fmt_f32(cy - r),
            fmt_f32(cx + k), fmt_f32(cy - r), fmt_f32(cx + r), fmt_f32(cy - k), fmt_f32(cx + r), fmt_f32(cy),
        ));
    }

    /// Store a JPEG image and return its index for later drawing.
    ///
    /// The raw JPEG bytes are stored as-is; the PDF will use `/DCTDecode`
    /// (JPEG passthrough) so no re-encoding is needed.
    fn embed_jpeg(&mut self, data: Vec<u8>, width: u32, height: u32, components: u8) -> usize {
        let idx = self.images.len();
        self.images.push(EmbeddedImage {
            width,
            height,
            format: ImageFormat::Jpeg { data, components },
        });
        idx
    }

    /// Store a PNG image and return its index for later drawing.
    ///
    /// The IDAT data is stored as zlib-compressed bytes; the PDF will use
    /// `/FlateDecode` with PNG predictor parameters.
    fn embed_png(&mut self, info: PngInfo) -> usize {
        let idx = self.images.len();
        self.images.push(EmbeddedImage {
            width: info.width,
            height: info.height,
            format: ImageFormat::Png {
                idat_data: info.idat_data,
                bit_depth: info.bit_depth,
                colors: info.colors,
                palette: info.palette,
                smask: info.smask,
                smask_bit_depth: info.smask_bit_depth,
                color_key: info.color_key,
            },
        });
        idx
    }

    /// Draw a previously embedded image at the given position and size.
    ///
    /// Emits PDF `cm` (concat matrix) and `Do` (paint XObject) operators
    /// wrapped in `q`/`Q` (save/restore graphics state).
    fn draw_image(&mut self, img_idx: usize, x: f32, y: f32, w: f32, h: f32) {
        let name = format!("/Im{}", img_idx + 1);
        let ops = self.current_page_mut();
        ops.push("q".to_string());
        ops.push(format!(
            "{} 0 0 {} {} {} cm",
            fmt_f32(w),
            fmt_f32(h),
            fmt_f32(x),
            fmt_f32(y)
        ));
        ops.push(format!("{name} Do"));
        ops.push("Q".to_string());
    }

    /// Returns a mutable reference to the current page's operations.
    fn current_page_mut(&mut self) -> &mut Vec<String> {
        // pages always has at least one element (initialized in new())
        self.pages.last_mut().expect("pages is never empty")
    }

    /// Take all pages out of this document, replacing them with a single
    /// empty page so that the "pages is never empty" invariant is preserved.
    fn take_pages(&mut self) -> Vec<Vec<String>> {
        let pages = std::mem::take(&mut self.pages);
        self.pages.push(Vec::new());
        self.move_to_page_top();
        pages
    }

    /// Append a pre-built page to this document.
    ///
    /// Silently drops the page when [`MAX_PAGES`] has been reached, consistent
    /// with [`new_page`](Self::new_page).
    fn push_page(&mut self, ops: Vec<String>) {
        if self.pages.len() >= MAX_PAGES {
            return;
        }
        self.pages.push(ops);
    }

    /// Build the complete multi-page PDF document.
    fn build_pdf(&self) -> Vec<u8> {
        let num_pages = self.pages.len();
        let num_images = self.images.len();
        // One CID font chain (Type0 + CIDFontType0 + FontDescriptor + FontFile3 +
        // ToUnicode) per embedded font, emitted only for the fonts whose glyphs
        // were actually used in the document.
        let used_cid_fonts: Vec<CidFont> = CID_FONTS
            .into_iter()
            .filter(|font| self.cid_glyphs.get(font).is_some_and(|g| !g.is_empty()))
            .collect();
        let extra_objs = CID_OBJ_COUNT * used_cid_fonts.len();
        let mut offsets: Vec<usize> = Vec::new();
        let mut pdf = Vec::<u8>::new();

        // Header
        pdf.extend_from_slice(b"%PDF-1.4\n");

        // Object 1: Catalog
        offsets.push(pdf.len());
        pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");

        // Object 2: Pages (parent of all page objects)
        offsets.push(pdf.len());
        let font_refs: String = FONTS
            .iter()
            .enumerate()
            .map(|(i, _)| format!("{} {} 0 R", FONTS[i].pdf_name(), i + 3))
            .collect::<Vec<_>>()
            .join(" ");

        // Add each used CID composite font. The Type0 wrapper of the n-th one is
        // object 3 + FONTS.len() + n * CID_OBJ_COUNT (the first objects after the
        // Type1 font block).
        let cid_font_ref: String = used_cid_fonts
            .iter()
            .enumerate()
            .map(|(n, font)| {
                format!(
                    " {} {} 0 R",
                    font.pdf_name(),
                    3 + FONTS.len() + n * CID_OBJ_COUNT
                )
            })
            .collect();

        // Image XObject references for the Resources dict.
        // Each image is referenced as /Im{i+1}. We compute the actual object
        // number by accumulating num_pdf_objects() for each preceding image.
        let image_obj_base = 3 + FONTS.len() + extra_objs; // first image object number
        let xobject_refs = if num_images > 0 {
            let mut refs = Vec::new();
            let mut obj_offset = 0;
            for (i, img) in self.images.iter().enumerate() {
                refs.push(format!("/Im{} {} 0 R", i + 1, image_obj_base + obj_offset));
                obj_offset += img.num_pdf_objects();
            }
            format!(" /XObject << {} >>", refs.join(" "))
        } else {
            String::new()
        };

        let procset = if num_images > 0 {
            "/ProcSet [/PDF /Text /ImageB /ImageC]"
        } else {
            "/ProcSet [/PDF /Text]"
        };

        // Kids: page objects start after fonts + CID objects (if any) + images.
        let total_image_objects: usize = self.images.iter().map(|img| img.num_pdf_objects()).sum();
        let page_obj_start = 3 + FONTS.len() + extra_objs + total_image_objects;
        let kids: String = (0..num_pages)
            .map(|i| format!("{} 0 R", page_obj_start + i * 2))
            .collect::<Vec<_>>()
            .join(" ");
        let obj2 = format!(
            "2 0 obj\n<< /Type /Pages /MediaBox [0 0 {} {}] /Resources << /Font << {}{} >>{} {} >> /Kids [{}] /Count {} >>\nendobj\n",
            fmt_f32(PAGE_W),
            fmt_f32(PAGE_H),
            font_refs,
            cid_font_ref,
            xobject_refs,
            procset,
            kids,
            num_pages
        );
        pdf.extend_from_slice(obj2.as_bytes());

        // Font dictionaries: objects 3 .. 3+FONTS.len()-1
        for font in &FONTS {
            offsets.push(pdf.len());
            let obj_num = offsets.len();
            let obj = format!(
                "{} 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding >>\nendobj\n",
                obj_num,
                font.base_name()
            );
            pdf.extend_from_slice(obj.as_bytes());
        }

        // CID composite font chains (CID_OBJ_COUNT objects each), emitted only
        // for the fonts that were used. Object layout of the n-th font, relative
        // to 3 + FONTS.len() + n * CID_OBJ_COUNT:
        //   +0: Type0 wrapper   (/F5, /F7 or /F8)
        //   +1: CIDFontType0 dictionary
        //   +2: FontDescriptor
        //   +3: FontFile3 stream (raw CFF bytes from the bundled OTF)
        //   +4: ToUnicode CMap stream
        for (n, &cid_font) in used_cid_fonts.iter().enumerate() {
            let cid_glyphs = &self.cid_glyphs[&cid_font];
            let base_name = cid_font.base_name();
            let f5_obj = 3 + FONTS.len() + n * CID_OBJ_COUNT;
            let cid_dict_obj = f5_obj + 1;
            let desc_obj = f5_obj + 2;
            let font_file_obj = f5_obj + 3;
            let to_unicode_obj = f5_obj + 4;

            // Derive scaled font metrics from the bundled face.
            //
            // The `scale()` closure converts design-unit values to PDF glyph-space
            // units (1/1000 em) correctly for any UPM. However, the /W array below
            // uses raw glyph_hor_advance values without scaling, which is only correct
            // when UPM=1000. If a bundled font is ever swapped for one with a
            // different UPM (e.g. 2048), /W would silently produce wrong metrics.
            // The debug_assert fires before any metric computation to catch this.
            let face = cid_font.face();
            debug_assert_eq!(
                face.units_per_em(),
                1000,
                "CID font /W values assume UPM=1000; scale advances by 1000/upe if the font changes"
            );
            let upe = face.units_per_em() as i32;
            // Scale a font-design-unit value to PDF glyph-space units (1/1000 em).
            let scale = |v: i32| v * 1000 / upe;
            let ascender = scale(face.ascender() as i32);
            let descender = scale(face.descender() as i32);
            let cap_height = scale(
                face.capital_height()
                    .map(|h| h as i32)
                    .unwrap_or(face.ascender() as i32),
            );
            let bbox = face.global_bounding_box();
            let llx = scale(bbox.x_min as i32);
            let lly = scale(bbox.y_min as i32);
            let urx = scale(bbox.x_max as i32);
            let ury = scale(bbox.y_max as i32);

            // Build /W width array for glyphs that differ from the default (1000).
            // Format: cid [width] cid [width] ...
            // Values are raw advances from ttf-parser, valid in PDF glyph-space units
            // only because UPM=1000 (see debug_assert above).
            const DW: u16 = 1000;
            let width_array: String = {
                let entries: Vec<String> = cid_glyphs
                    .iter()
                    .filter_map(|(&cid, &ch)| {
                        let advance = face.glyph_hor_advance(cid_font.glyph_id(ch)).unwrap_or(DW);
                        if advance != DW {
                            Some(format!("{} [{}]", cid, advance))
                        } else {
                            None
                        }
                    })
                    .collect();
                if entries.is_empty() {
                    String::new()
                } else {
                    format!(" /W [{}]", entries.join(" "))
                }
            };

            // Object Type0 (composite) font wrapper.
            offsets.push(pdf.len());
            pdf.extend_from_slice(
                format!(
                    "{f5_obj} 0 obj\n<< /Type /Font /Subtype /Type0 \
                     /BaseFont /{base_name} /Encoding /Identity-H \
                     /DescendantFonts [{cid_dict_obj} 0 R] \
                     /ToUnicode {to_unicode_obj} 0 R >>\nendobj\n"
                )
                .as_bytes(),
            );

            // Object CIDFontType0: CFF-based CIDFont.
            offsets.push(pdf.len());
            pdf.extend_from_slice(
                format!(
                    "{cid_dict_obj} 0 obj\n<< /Type /Font /Subtype /CIDFontType0 \
                     /BaseFont /{base_name} \
                     /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
                     /FontDescriptor {desc_obj} 0 R /DW {DW}{width_array} >>\nendobj\n"
                )
                .as_bytes(),
            );

            // Object FontDescriptor.
            offsets.push(pdf.len());
            pdf.extend_from_slice(
                format!(
                    "{desc_obj} 0 obj\n<< /Type /FontDescriptor \
                     /FontName /{base_name} /Flags 6 \
                     /FontBBox [{llx} {lly} {urx} {ury}] /ItalicAngle 0 \
                     /Ascent {ascender} /Descent {descender} /CapHeight {cap_height} \
                     /StemV 80 /FontFile3 {font_file_obj} 0 R >>\nendobj\n"
                )
                .as_bytes(),
            );

            // Object FontFile3: raw CFF table bytes (not the full OTF wrapper).
            // PDF spec §9.9 requires /FontFile3 with /Subtype /CIDFontType0C to contain
            // the bare CFF font program, not a complete OpenType container.
            let cff_bytes = cid_font.cff_bytes();
            offsets.push(pdf.len());
            pdf.extend_from_slice(
                format!(
                    "{font_file_obj} 0 obj\n<< /Subtype /CIDFontType0C /Length {} >>\nstream\n",
                    cff_bytes.len()
                )
                .as_bytes(),
            );
            pdf.extend_from_slice(cff_bytes);
            pdf.extend_from_slice(b"\nendstream\nendobj\n");

            // Object ToUnicode CMap: maps CIDs back to Unicode for text extraction.
            offsets.push(pdf.len());
            let cmap_body = build_to_unicode_cmap(cid_glyphs);
            pdf.extend_from_slice(
                format!(
                    "{to_unicode_obj} 0 obj\n<< /Length {} >>\nstream\n",
                    cmap_body.len()
                )
                .as_bytes(),
            );
            pdf.extend_from_slice(cmap_body.as_bytes());
            pdf.extend_from_slice(b"\nendstream\nendobj\n");
        }

        // Image XObject streams
        for img in &self.images {
            match &img.format {
                ImageFormat::Jpeg { data, components } => {
                    offsets.push(pdf.len());
                    let obj_num = offsets.len();
                    let color_space = match components {
                        1 => "/DeviceGray",
                        4 => "/DeviceCMYK",
                        _ => "/DeviceRGB",
                    };
                    let header = format!(
                        "{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                        obj_num,
                        img.width,
                        img.height,
                        color_space,
                        data.len()
                    );
                    pdf.extend_from_slice(header.as_bytes());
                    pdf.extend_from_slice(data);
                    pdf.extend_from_slice(b"\nendstream\nendobj\n");
                }
                ImageFormat::Png {
                    idat_data,
                    bit_depth,
                    colors,
                    palette,
                    smask,
                    smask_bit_depth,
                    color_key,
                } => {
                    // The image XObject comes first: the resources dict
                    // refers to the first object of each image, and that
                    // object must be the image itself, not its SMask. The
                    // SMask follows as the next object.
                    offsets.push(pdf.len());
                    let obj_num = offsets.len();

                    let color_space = match (colors, palette) {
                        (_, Some(pal)) => {
                            // Indexed color: /ColorSpace [/Indexed /DeviceRGB N <hex>]
                            let num_entries = pal.len() / 3;
                            let max_idx = if num_entries > 0 { num_entries - 1 } else { 0 };
                            let hex: String = pal.iter().map(|b| format!("{b:02x}")).collect();
                            format!("[/Indexed /DeviceRGB {} <{}>]", max_idx, hex)
                        }
                        (1, None) => "/DeviceGray".to_string(),
                        _ => "/DeviceRGB".to_string(),
                    };
                    // PNG predictors work on whole pixels. An indexed image
                    // has one sample (the palette index) per pixel even though
                    // `colors` counts the RGB channels it expands to.
                    let predictor_colors = if palette.is_some() { 1 } else { *colors };

                    let smask_ref = if smask.is_some() {
                        format!(" /SMask {} 0 R", obj_num + 1)
                    } else {
                        String::new()
                    };
                    let mask_ref = match color_key {
                        Some(key) => {
                            let ranges: Vec<String> =
                                key.iter().map(|v| format!("{v} {v}")).collect();
                            format!(" /Mask [{}]", ranges.join(" "))
                        }
                        None => String::new(),
                    };

                    let header = format!(
                        "{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace {} /BitsPerComponent {} /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors {} /BitsPerComponent {} /Columns {} >>{}{} /Length {} >>\nstream\n",
                        obj_num,
                        img.width,
                        img.height,
                        color_space,
                        bit_depth,
                        predictor_colors,
                        bit_depth,
                        img.width,
                        smask_ref,
                        mask_ref,
                        idat_data.len()
                    );
                    pdf.extend_from_slice(header.as_bytes());
                    pdf.extend_from_slice(idat_data);
                    pdf.extend_from_slice(b"\nendstream\nendobj\n");

                    if let Some(smask_data) = smask {
                        offsets.push(pdf.len());
                        let smask_header = format!(
                            "{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent {} /Filter /FlateDecode /DecodeParms << /Predictor 15 /Colors 1 /BitsPerComponent {} /Columns {} >> /Length {} >>\nstream\n",
                            offsets.len(),
                            img.width,
                            img.height,
                            smask_bit_depth,
                            smask_bit_depth,
                            img.width,
                            smask_data.len()
                        );
                        pdf.extend_from_slice(smask_header.as_bytes());
                        pdf.extend_from_slice(smask_data);
                        pdf.extend_from_slice(b"\nendstream\nendobj\n");
                    }
                }
            }
        }

        // Page + content stream pairs
        for (i, page_ops) in self.pages.iter().enumerate() {
            let page_obj_num = page_obj_start + i * 2;
            let content_obj_num = page_obj_num + 1;

            // Page object
            offsets.push(pdf.len());
            let page_obj = format!(
                "{} 0 obj\n<< /Type /Page /Parent 2 0 R /Contents {} 0 R >>\nendobj\n",
                page_obj_num, content_obj_num
            );
            pdf.extend_from_slice(page_obj.as_bytes());

            // Content stream
            let content = page_ops.join("\n");
            offsets.push(pdf.len());
            // Per ISO 32000: /Length is the number of bytes between `stream\n`
            // and the EOL marker before `endstream`. The `\n` preceding
            // `endstream` is excluded from the length.
            let stream_obj = format!(
                "{} 0 obj\n<< /Length {} >>\nstream\n{}\nendstream\nendobj\n",
                content_obj_num,
                content.len(),
                content
            );
            pdf.extend_from_slice(stream_obj.as_bytes());
        }

        // /Info dictionary (optional, last object before xref).
        //
        // Placed after the page+content streams so prior object byte offsets
        // are unchanged when /Info is added or removed; only the new object's
        // offset and the trailer's `startxref` value shift.
        //
        // Mirrors upstream ChordPro R6.101.0 emergency-fix item "Default PDF
        // title property to songbook title, if any." `set_doc_title` already
        // normalised None / empty / whitespace-only to `None`, so reaching
        // this branch implies a non-empty title to embed.
        let info_obj_num = if let Some(title) = &self.doc_title {
            offsets.push(pdf.len());
            let n = offsets.len();
            let title_hex = pdf_title_hex_string(title);
            pdf.extend_from_slice(
                format!("{n} 0 obj\n<< /Title {title_hex} >>\nendobj\n").as_bytes(),
            );
            Some(n)
        } else {
            None
        };

        // Cross-reference table
        let xref_offset = pdf.len();
        let num_objects = offsets.len() + 1; // +1 for object 0
        pdf.extend_from_slice(format!("xref\n0 {num_objects}\n").as_bytes());
        pdf.extend_from_slice(b"0000000000 65535 f \n");
        for offset in &offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }

        // Trailer
        let info_ref = info_obj_num
            .map(|n| format!(" /Info {n} 0 R"))
            .unwrap_or_default();
        pdf.extend_from_slice(
            format!(
                "trailer\n<< /Size {num_objects} /Root 1 0 R{info_ref} >>\nstartxref\n{xref_offset}\n%%EOF\n"
            )
            .as_bytes(),
        );

        pdf
    }
}

// ---------------------------------------------------------------------------
// Font enum
// ---------------------------------------------------------------------------

/// Built-in PDF Type1 fonts (available in all conforming PDF readers).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Font {
    Helvetica,
    HelveticaBold,
    HelveticaOblique,
    HelveticaBoldOblique,
    /// Monospace Type1 font used for verbatim sections
    /// (`{start_of_tab}`, `{start_of_grid}`, `{start_of_textblock}`)
    /// where column alignment matters.
    Courier,
}

impl Font {
    /// Returns the PDF font resource name (must match the page Resources dict).
    ///
    /// `/F5`, `/F7` and `/F8` are reserved for the conditionally-emitted Type0
    /// CID fonts ([`CidFont`]), so Courier takes `/F6` to avoid colliding with
    /// them.
    fn pdf_name(self) -> &'static str {
        match self {
            Self::Helvetica => "/F1",
            Self::HelveticaBold => "/F2",
            Self::HelveticaOblique => "/F3",
            Self::HelveticaBoldOblique => "/F4",
            Self::Courier => "/F6",
        }
    }

    /// Returns `true` for the bold Helvetica faces; the accidentals font of
    /// the same weight is used next to them.
    fn is_bold(self) -> bool {
        matches!(self, Self::HelveticaBold | Self::HelveticaBoldOblique)
    }

    /// Returns the PDF BaseFont name for the font dictionary.
    fn base_name(self) -> &'static str {
        match self {
            Self::Helvetica => "Helvetica",
            Self::HelveticaBold => "Helvetica-Bold",
            Self::HelveticaOblique => "Helvetica-Oblique",
            Self::HelveticaBoldOblique => "Helvetica-BoldOblique",
            Self::Courier => "Courier",
        }
    }
}

/// The Type1 fonts emitted in the output. Courier (index 4) is included
/// here so it gets its Resources/Font entry alongside the Helvetica
/// family; the `/F5`, `/F7` and `/F8` slots stay open for the optional Type0 CID fonts.
const FONTS: [Font; 5] = [
    Font::Helvetica,
    Font::HelveticaBold,
    Font::HelveticaOblique,
    Font::HelveticaBoldOblique,
    Font::Courier,
];

// ---------------------------------------------------------------------------
// PDF helpers
// ---------------------------------------------------------------------------

/// Escape a string for inclusion in a PDF literal string `(...)`.
///
/// Characters are handled as follows:
/// - ASCII (U+0000–U+007F): passed through (with `\`, `(`, `)` escaped).
/// - WinAnsiEncoding 0x80–0x9F: Unicode characters that map to bytes 0x80–0x9F
///   in WinAnsiEncoding (Euro sign, smart quotes, dashes, etc.).
/// - Latin-1 Supplement (U+00A0–U+00FF): encoded as PDF octal escapes
///   (`\NNN`) for WinAnsiEncoding compatibility. This covers most accented
///   European characters (é, ü, ñ, ß, etc.).
/// - All other non-ASCII characters: replaced with `?` because the built-in
///   Type1 fonts (Helvetica) only support WinAnsiEncoding.
fn pdf_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            _ if c.is_ascii() => out.push(c),
            // Latin-1 Supplement: WinAnsiEncoding byte equals the code point.
            '\u{00A0}'..='\u{00FF}' => {
                let byte = c as u32;
                out.push_str(&format!("\\{byte:03o}"));
            }
            // WinAnsiEncoding 0x80–0x9F: Unicode characters that don't match
            // their code points but have specific byte mappings.
            _ => {
                if let Some(byte) = winansi_byte(c) {
                    out.push_str(&format!("\\{byte:03o}"));
                } else {
                    out.push('?');
                }
            }
        }
    }
    out
}

/// Map Unicode characters to WinAnsiEncoding bytes in the 0x80–0x9F range.
///
/// These characters have code points outside the Latin-1 Supplement range but
/// are assigned specific byte values in WinAnsiEncoding. Common in song lyrics:
/// smart quotes, em/en dashes, Euro sign, etc.
fn winansi_byte(c: char) -> Option<u32> {
    match c {
        '\u{20AC}' => Some(0x80), // € Euro sign
        '\u{201A}' => Some(0x82), // ‚ Single low-9 quotation mark
        '\u{0192}' => Some(0x83), // ƒ Latin small f with hook
        '\u{201E}' => Some(0x84), // „ Double low-9 quotation mark
        '\u{2026}' => Some(0x85), // … Horizontal ellipsis
        '\u{2020}' => Some(0x86), // † Dagger
        '\u{2021}' => Some(0x87), // ‡ Double dagger
        '\u{02C6}' => Some(0x88), // ˆ Modifier letter circumflex accent
        '\u{2030}' => Some(0x89), // ‰ Per mille sign
        '\u{0160}' => Some(0x8A), // Š Latin capital S with caron
        '\u{2039}' => Some(0x8B), // ‹ Single left-pointing angle quotation
        '\u{0152}' => Some(0x8C), // Œ Latin capital ligature OE
        '\u{017D}' => Some(0x8E), // Ž Latin capital Z with caron
        '\u{2018}' => Some(0x91), // ' Left single quotation mark
        '\u{2019}' => Some(0x92), // ' Right single quotation mark
        '\u{201C}' => Some(0x93), // " Left double quotation mark
        '\u{201D}' => Some(0x94), // " Right double quotation mark
        '\u{2022}' => Some(0x95), // • Bullet
        '\u{2013}' => Some(0x96), // – En dash
        '\u{2014}' => Some(0x97), // — Em dash
        '\u{02DC}' => Some(0x98), // ˜ Small tilde
        '\u{2122}' => Some(0x99), // ™ Trade mark sign
        '\u{0161}' => Some(0x9A), // š Latin small s with caron
        '\u{203A}' => Some(0x9B), // › Single right-pointing angle quotation
        '\u{0153}' => Some(0x9C), // œ Latin small ligature oe
        '\u{017E}' => Some(0x9E), // ž Latin small z with caron
        '\u{0178}' => Some(0x9F), // Ÿ Latin capital Y with diaeresis
        _ => None,
    }
}

/// Format f32 without trailing zeros for compact PDF output.
///
/// Non-finite values (NaN, ±Infinity) are replaced with `"0"` to prevent
/// malformed PDF operators.
fn fmt_f32(v: f32) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let s = format!("{v:.2}");
    // Trim trailing zeros after decimal point.
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        s
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod test_support;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod comment_style_tests;

#[cfg(test)]
mod transpose_tests;

#[cfg(test)]
mod delegate_tests;

#[cfg(test)]
mod inline_markup_tests;

#[cfg(test)]
mod formatting_directive_tests;

#[cfg(test)]
mod multipage_tests;

#[cfg(test)]
mod column_tests;

#[cfg(test)]
mod toc_tests;

#[cfg(test)]
mod chord_diagram_pdf_tests;

#[cfg(test)]
mod jpeg_tests;

#[cfg(test)]
mod png_tests;

#[cfg(test)]
mod info_title_tests;

#[cfg(test)]
mod png_transparency_tests;

#[cfg(test)]
mod configured_transpose_tests;
