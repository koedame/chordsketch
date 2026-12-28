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
    Position, RenderResult,
    internal::render_result::{
        push_warning, validate_ambiguous_chords, validate_capo, validate_keys,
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

/// Maximum number of warnings the renderer accumulates per render pass.
/// Re-exported from `chordsketch-chordpro::render_result` so callers can
/// keep importing `chordsketch_render_pdf::MAX_WARNINGS` unchanged
/// (issue #1874).
pub use chordsketch_chordpro::internal::render_result::MAX_WARNINGS;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Render a [`Song`] AST to PDF bytes.
///
/// Returns a complete PDF document as `Vec<u8>` using built-in Helvetica
/// fonts. No external font files are required.
///
/// The `{chorus}` directive recalls the most recently defined chorus section,
/// re-rendering its content with a "Chorus" label.
///
/// Long songs automatically flow across multiple pages. The `{new_page}` and
/// `{new_physical_page}` directives trigger explicit page breaks.
#[must_use]
pub fn render_song(song: &Song) -> Vec<u8> {
    render_song_with_transpose(song, 0, &Config::defaults())
}

/// Render a [`Song`] AST to PDF bytes with an additional CLI transposition offset.
///
/// The `cli_transpose` parameter is added to any in-file `{transpose}` directive
/// values, allowing the CLI `--transpose` flag to combine with in-file directives.
///
/// Warnings are printed to stderr via `eprintln!`. Use
/// [`render_song_with_warnings`] to capture them programmatically.
#[must_use]
pub fn render_song_with_transpose(song: &Song, cli_transpose: i8, config: &Config) -> Vec<u8> {
    let result = render_song_with_warnings(song, cli_transpose, config);
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    result.output
}

/// Render a [`Song`] AST to PDF bytes, returning warnings programmatically.
///
/// This is the structured variant of [`render_song_with_transpose`]. Instead
/// of printing warnings to stderr, they are collected into
/// [`RenderResult::warnings`].
#[must_use = "caller must check warnings in the returned RenderResult"]
pub fn render_song_with_warnings(
    song: &Song,
    cli_transpose: i8,
    config: &Config,
) -> RenderResult<Vec<u8>> {
    render_one_song(song, cli_transpose, config, None)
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

/// Render multiple [`Song`]s into a single multi-page PDF document.
///
/// Each song starts on a new page.
#[must_use]
pub fn render_songs(songs: &[Song]) -> Vec<u8> {
    render_songs_with_transpose(songs, 0, &Config::defaults())
}

/// Render multiple [`Song`]s into a single PDF with transposition.
///
/// Each song starts on a new page (except the first). When there are two or
/// more songs, a Table of Contents page is prepended with song titles and
/// page numbers.
///
/// Warnings are printed to stderr via `eprintln!`. Use
/// [`render_songs_with_warnings`] to capture them programmatically.
#[must_use]
pub fn render_songs_with_transpose(songs: &[Song], cli_transpose: i8, config: &Config) -> Vec<u8> {
    let result = render_songs_with_warnings(songs, cli_transpose, config);
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    result.output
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

/// Render multiple [`Song`]s into a single PDF, returning warnings programmatically.
///
/// This is the structured variant of [`render_songs_with_transpose`]. Instead
/// of printing warnings to stderr, they are collected into
/// [`RenderResult::warnings`].
///
/// # PDF `/Title` metadata
///
/// When `songs.len() >= 2`, the produced PDF intentionally omits the `/Info`
/// dictionary. chordsketch has no songbook abstraction, so there is no
/// aggregate title to embed, and defaulting `/Title` to the first song's
/// `{title}` would silently lie in viewers' title bars (and would change
/// when songs are reordered). Upstream ChordPro R6.101.0's "if any" clause
/// authorises omission when no songbook title exists.
///
/// When `songs.len() == 1`, delegates to [`render_song_with_warnings`],
/// which does emit `/Title` from the single song's `{title}`. When
/// `songs.len() == 0`, returns an empty result with no PDF bytes (and
/// therefore no `/Info` either).
#[must_use = "caller must check warnings in the returned RenderResult"]
pub fn render_songs_with_warnings(
    songs: &[Song],
    cli_transpose: i8,
    config: &Config,
) -> RenderResult<Vec<u8>> {
    render_songs_with_image_dirs(songs, &[], cli_transpose, config)
}

/// Like [`render_songs_with_warnings`], with the directory the `{image}`
/// sources of each song are relative to.
///
/// `image_dirs[i]` belongs to `songs[i]`. A song without one reads its images
/// relative to the working directory. Absolute sources and `..` are refused
/// either way.
#[must_use = "caller must check warnings in the returned RenderResult"]
pub fn render_songs_with_image_dirs(
    songs: &[Song],
    image_dirs: &[PathBuf],
    cli_transpose: i8,
    config: &Config,
) -> RenderResult<Vec<u8>> {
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
/// This is the shared implementation used by both [`render_song_with_transpose`]
/// and [`render_songs_with_transpose`]. It does not call `build_pdf`; the caller
/// is responsible for finalising the document.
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
        // Skip chords rendered inline via {define} while show_diagrams was true.
        let chord_names: Vec<String> = walked
            .used_chord_names()
            .into_iter()
            .filter(|name| !inline_defined.contains(&canonical_chord_name(name)))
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

/// Parse and render a ChordPro source string to PDF bytes.
#[must_use = "parse errors should be handled"]
pub fn try_render(input: &str) -> Result<Vec<u8>, chordsketch_chordpro::ParseError> {
    let song = chordsketch_chordpro::parse(input)?;
    Ok(render_song(&song))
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
mod tests {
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
    fn test_try_render_success() {
        let result = try_render("{title: Test}\n[G]Hello");
        assert!(result.is_ok());
        assert!(result.unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn test_try_render_error() {
        let result = try_render("{unclosed");
        assert!(result.is_err());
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
            chordsketch_chordpro::parse("{title: Sakura 桜}\n[Am]Hello [G]世界\nEnd of song")
                .unwrap();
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
        let input = "{define: Am base-fret 1 frets x 0 2 2 1 0 display=\"A minor\"}";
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
        let input = "{diagrams: off}\n{define: Am base-fret 1 frets x 0 2 2 1 0 display=\"Aminor\"}\n\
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
}

#[cfg(test)]
mod comment_style_tests {
    use super::*;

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
}

#[cfg(test)]
mod transpose_tests {
    use super::*;

    #[test]
    fn test_transpose_directive_produces_pdf() {
        let input = "{transpose: 2}\n[G]Hello [C]world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        // Transposed chords should appear in the PDF content: G+2=A, C+2=D
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("(A)"));
        assert!(content.contains("(D)"));
    }

    #[test]
    fn test_transpose_with_cli_offset() {
        let input = "{transpose: 2}\n[C]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song_with_transpose(&song, 3, &Config::defaults());
        // 2+3=5, C+5=F
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("(F)"));
    }

    /// Closes #2522 (sister-site to render-text + render-html): the
    /// `Key:` inline marker in the PDF body MUST follow the active
    /// transpose offset so it agrees with the chord lines. Tested via
    /// substring search on the PDF content-stream bytes (the same
    /// trick `test_transpose_with_cli_offset` uses one test up).
    #[test]
    fn test_inline_key_marker_follows_transpose() {
        let input = "{key: G}\n[G]hi [D]world";
        let song = chordsketch_chordpro::parse(input).unwrap();

        // No transpose: authored value preserved, canonicalised.
        let zero = render_song_with_transpose(&song, 0, &Config::defaults());
        let zero_content = String::from_utf8_lossy(&zero);
        assert!(
            zero_content.contains("Key: G major"),
            "no-transpose case must preserve authored `Key: G major`"
        );

        // +2 semitones: G → A.
        let up_two = render_song_with_transpose(&song, 2, &Config::defaults());
        let up_two_content = String::from_utf8_lossy(&up_two);
        assert!(
            up_two_content.contains("Key: A major"),
            "+2 transpose must surface `Key: A major` in PDF stream"
        );
        assert!(
            !up_two_content.contains("Key: G major"),
            "+2 transpose must NOT leave authored `Key: G major` in PDF stream"
        );

        // −3 semitones: G → E. Negative offsets must work
        // symmetrically with positive ones (all ASCII, safe to search
        // in the raw PDF stream).
        let down_three = render_song_with_transpose(&song, -3, &Config::defaults());
        let down_three_content = String::from_utf8_lossy(&down_three);
        assert!(
            down_three_content.contains("Key: E major"),
            "-3 transpose must surface `Key: E major` in PDF stream"
        );

        // Unparseable key falls back to the authored value. The PDF
        // builder embeds the full text "Key: Hidden" in the content
        // stream as ASCII, so a substring search is reliable here.
        let nonchord = chordsketch_chordpro::parse("{key: Hidden}\n[C]hi").unwrap();
        let nonchord_bytes = render_song_with_transpose(&nonchord, 2, &Config::defaults());
        let nonchord_content = String::from_utf8_lossy(&nonchord_bytes);
        assert!(
            nonchord_content.contains("Key: Hidden"),
            "unparseable key must fall back to authored value in PDF stream"
        );
    }

    /// Closes #2522 HIGH-2 (silent-failure audit): modal qualifiers and
    /// slash-bass notes MUST be preserved when the inline `Key:` marker is
    /// transposed. Per issue #2665 a malformed key (spelled-out `minor`, a
    /// chord extension) is instead rendered verbatim and untransposed.
    /// Sister-site to render-text and render-html.
    #[test]
    fn test_inline_key_marker_preserves_modal_extension_and_bass() {
        // Modal qualifier preserved.
        let modal = chordsketch_chordpro::parse("{key: C dorian}\n[C]hi").unwrap();
        let modal_out = render_song_with_transpose(&modal, 2, &Config::defaults());
        let modal_content = String::from_utf8_lossy(&modal_out);
        assert!(
            modal_content.contains("D dorian"),
            "modal qualifier must round-trip"
        );

        // Lenient: word `minor` is accepted and rendered in the
        // spelled-out canonical form, transposed — `Bb minor` at +2
        // → `C minor`. The authored verbatim `Bb minor` must NOT survive: the
        // transposed root is `C`, so the canonical-vs-verbatim distinction is
        // the root, not the word `minor` (which the canonical form now carries
        // too).
        let bb_minor = chordsketch_chordpro::parse("{key: Bb minor}\n[Bb]hi").unwrap();
        let bb_minor_out = render_song_with_transpose(&bb_minor, 2, &Config::defaults());
        let bb_minor_content = String::from_utf8_lossy(&bb_minor_out);
        assert!(
            bb_minor_content.contains("C minor") && !bb_minor_content.contains("Bb minor"),
            "lenient `Bb minor` must render canonical transposed `C minor` (not verbatim `Bb minor`)"
        );

        // Malformed: an extension on a key (`G7`) is rejected — renders verbatim.
        let seventh = chordsketch_chordpro::parse("{key: G7}\n[G]hi").unwrap();
        let seventh_out = render_song_with_transpose(&seventh, 2, &Config::defaults());
        let seventh_content = String::from_utf8_lossy(&seventh_out);
        assert!(
            seventh_content.contains("G7"),
            "extension-key `G7` must render verbatim, untransposed"
        );
    }

    #[test]
    fn test_transpose_out_of_i8_range_emits_warning() {
        // 999 cannot be represented as i8; should fall back to 0 with a warning
        let input = "{transpose: 999}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        // G + 0 transposition = G
        let content = String::from_utf8_lossy(&result.output);
        assert!(content.contains("(G)"), "chord should be untransposed");
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("\"999\"")),
            "expected warning about out-of-range value, got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_capo_subtracts_in_composition_with_cli_transpose() {
        // Composition rule: file + cli - capo. cli=+4 and
        // {capo: 2} compose to effective +2, so [C] renders as D.
        // Sister-site to render-text / render-html.
        let input = "{key: C}\n{capo: 2}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song_with_transpose(&song, 4, &Config::defaults());
        let content = String::from_utf8_lossy(&bytes);
        assert!(
            content.contains("(D)"),
            "cli=+4, capo=2 must net +2 so [C] shifts to D, got PDF text stream"
        );
    }

    #[test]
    fn test_capo_top_level_saturation_emits_warning() {
        // Sister-site to render-text / render-html. Top-level
        // `effective_transpose` saturation must surface a warning
        // (Finding 1).
        let input = "{capo: 5}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, i8::MIN, &Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("exceeds i8 range") && w.message.contains("capo")),
            "expected top-level saturation warning citing capo, got: {:?}",
            result.warnings,
        );
    }

    #[test]
    fn test_transpose_directive_with_capo_saturation_emits_warning() {
        // `file + cli - capo` overflows i8 — the
        // saturation arm rewired through `effective_transpose` must
        // surface a warning that cites the capo value alongside
        // the {transpose} value.
        let input = "{capo: 5}\n{transpose: 120}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 20, &Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("exceeds i8 range")
                    && w.message.contains("capo")
                    && w.message.contains("120")),
            "expected saturation warning citing capo and 120, got: {:?}",
            result.warnings,
        );
    }

    #[test]
    fn test_transpose_no_value_treated_as_zero() {
        // {transpose} with no value should silently reset to 0, no warning.
        let input = "{transpose}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        let content = String::from_utf8_lossy(&result.output);
        assert!(content.contains("(G)"), "chord should be untransposed");
        assert!(
            result.warnings.is_empty(),
            "missing {{transpose}} value should not emit a warning; got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_transpose_whitespace_value_treated_as_zero() {
        // {transpose:   } with whitespace-only value should silently reset to 0,
        // no warning emitted. The parser trims whitespace → Some(""), which the
        // Some("") arm converts to 0.
        let input = "{transpose:   }\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        let content = String::from_utf8_lossy(&result.output);
        assert!(content.contains("(G)"), "chord should be untransposed");
        assert!(
            result.warnings.is_empty(),
            "whitespace-only {{transpose}} value should not emit a warning; got: {:?}",
            result.warnings
        );
    }
}

#[cfg(test)]
mod delegate_tests {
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
}

#[cfg(test)]
mod inline_markup_tests {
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
}

#[cfg(test)]
mod formatting_directive_tests {
    use super::*;

    #[test]
    fn test_textsize_directive_changes_font_size() {
        let input = "{textsize: 14}\nHello world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // The PDF should use 14pt for lyrics text
        assert!(content.contains("14"));
        assert!(content.contains("Hello world"));
    }

    #[test]
    fn test_chordsize_directive_changes_chord_size() {
        let input = "{chordsize: 16}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Am"));
    }

    #[test]
    fn test_formatting_directive_produces_valid_pdf() {
        let input = "{textsize: 14}\n{chordsize: 12}\n[Am]Hello <b>bold</b> world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn test_textsize_clamped_to_max() {
        let input = "{textsize: 99999}\nHello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // Font size must be clamped to MAX_FONT_SIZE (200), not 99999.
        assert!(!content.contains("99999"));
        assert!(content.contains("200"));
    }

    #[test]
    fn test_textsize_clamped_to_min() {
        let input = "{textsize: -5}\nHello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // Negative size must be clamped to MIN_FONT_SIZE (0.5).
        assert!(content.contains("0.5"));
    }

    #[test]
    fn test_nan_textsize_is_ignored_like_any_non_numeric_size() {
        let song = chordsketch_chordpro::parse("{textsize: NaN}\nHello").unwrap();
        let default = render_song(&chordsketch_chordpro::parse("Hello").unwrap());
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(!content.contains("NaN"), "NaN must not reach the page");
        assert_eq!(
            content.matches(" Tf").count(),
            String::from_utf8_lossy(&default).matches(" Tf").count(),
            "a NaN size leaves the default font size in force"
        );
    }

    #[test]
    fn test_chordsize_clamped_to_max() {
        let input = "{chordsize: 500}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(!content.contains("500"));
        assert!(content.contains("200"));
    }

    fn text_runs(input: &str) -> Vec<(String, String, String)> {
        let song = chordsketch_chordpro::parse(input).unwrap();
        let content = String::from_utf8_lossy(&render_song(&song)).into_owned();
        let mut runs = Vec::new();
        let (mut colour, mut size) = (String::new(), String::new());
        for line in content.lines() {
            if line == "BT" {
                colour.clear();
            } else if let Some(rgb) = line.strip_suffix(" rg") {
                colour = rgb.to_string();
            } else if let Some(font) = line.strip_suffix(" Tf") {
                size = font
                    .split_once(' ')
                    .map(|(_, s)| s.to_string())
                    .unwrap_or_default();
            } else if let Some(text) = line.strip_suffix(") Tj") {
                let text = text.trim_start_matches('(').to_string();
                runs.push((text, size.clone(), colour.clone()));
            }
        }
        runs
    }

    fn run_of(input: &str, text: &str) -> (String, String) {
        text_runs(input)
            .into_iter()
            .find(|(t, _, _)| t == text)
            .map(|(_, size, colour)| (size, colour))
            .unwrap_or_else(|| panic!("no text run {text:?} in {input:?}"))
    }

    fn styled(size: &str, colour: &str) -> (String, String) {
        (size.to_string(), colour.to_string())
    }

    #[test]
    fn test_each_element_takes_its_own_size_and_colour() {
        let red = "1 0 0";
        for (input, text) in [
            (
                "{title: Song}\n{titlesize: 30}\n{titlecolour: red}\nla",
                "Song",
            ),
            (
                "{chorussize: 30}\n{choruscolour: red}\n{soc}\nla\n{eoc}",
                "la",
            ),
            ("{tabsize: 30}\n{tabcolour: red}\n{sot}\nla\n{eot}", "la"),
            ("{gridsize: 30}\n{gridcolour: red}\n{sog}\nla\n{eog}", "la"),
            (
                "{labelsize: 30}\n{labelcolour: red}\n{sov: Verse 1}\nla\n{eov}",
                "Verse: Verse 1",
            ),
            ("{chordsize: 30}\n{chordcolour: red}\n[Am]la", "Am"),
            ("{textsize: 30}\n{textcolour: red}\n{comment: note}", "note"),
            (
                "{textsize: 30}\n{textcolour: red}\n{comment_box: note}",
                "note",
            ),
        ] {
            assert_eq!(run_of(input, text), styled("30", red), "{input:?}");
        }
    }

    #[test]
    fn test_section_style_falls_back_to_text_style_per_property() {
        let input =
            "{textsize: 20}\n{textcolour: blue}\n{tabcolour: red}\n{sot}\ntab\n{eot}\nplain";
        assert_eq!(run_of(input, "tab"), styled("20", "1 0 0"));
        assert_eq!(run_of(input, "plain"), styled("20", "0 0 1"));
    }

    #[test]
    fn test_section_style_does_not_reach_outside_the_section() {
        let input = "{choruscolour: red}\n{soc}\nin\n{eoc}\nout";
        assert_eq!(run_of(input, "out"), styled("11", ""));
    }

    #[test]
    fn test_chorus_recall_keeps_directives_set_inside_the_chorus() {
        let input = "{soc}\n{textcolour: red}\nla\n{eoc}\n{chorus}\nafter";
        let colours: Vec<String> = text_runs(input)
            .into_iter()
            .filter(|(text, _, _)| text == "la")
            .map(|(_, _, colour)| colour)
            .collect();
        assert_eq!(colours, ["1 0 0", "1 0 0"]);
        assert_eq!(run_of(input, "after"), styled("11", ""));
    }

    #[test]
    fn test_hex_and_named_colours_are_parsed() {
        for (value, expected) in [
            ("#f00", Some((1.0, 0.0, 0.0))),
            ("#0000FF", Some((0.0, 0.0, 1.0))),
            ("White", Some((1.0, 1.0, 1.0))),
            ("#12345", None),
            ("#+ff", None),
            ("rgb(1,2,3)", None),
        ] {
            assert_eq!(parse_colour(value), expected, "{value:?}");
        }
    }

    #[test]
    fn test_unrecognised_colour_warns_and_draws_black() {
        let song = chordsketch_chordpro::parse("{textcolour: blurple}\nla").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("blurple")),
            "{:?}",
            result.warnings
        );
        assert_eq!(run_of("{textcolour: blurple}\nla", "la"), styled("11", ""));
    }

    fn baselines(input: &str) -> Vec<(String, f32)> {
        let song = chordsketch_chordpro::parse(input).unwrap();
        let content = String::from_utf8_lossy(&render_song(&song)).into_owned();
        let mut y = 0.0;
        let mut out = Vec::new();
        for line in content.lines() {
            if let Some(position) = line.strip_suffix(" Td") {
                y = position.split(' ').nth(1).unwrap().parse().unwrap();
            } else if let Some(text) = line.strip_suffix(") Tj") {
                out.push((text.trim_start_matches('(').to_string(), y));
            }
        }
        out
    }

    #[test]
    fn test_enlarged_text_does_not_overlap_the_line_above_it() {
        for (input, above, below, size) in [
            ("small\n{textsize: 30}\nbig", "small", "big", 30.0),
            ("[Am]big", "Am", "big", 11.0),
            ("{textsize: 30}\n[Am]big", "Am", "big", 30.0),
            ("{chordsize: 30}\nsmall\n[Am]la", "small", "Am", 30.0),
            ("{chorussize: 30}\n{soc}\nbig\n{eoc}", "Chorus", "big", 30.0),
            (
                "small\n{labelsize: 30}\n{soc}\nla\n{eoc}",
                "small",
                "Chorus",
                30.0,
            ),
            (
                "small\n{textsize: 30}\n{comment: big}",
                "small",
                "big",
                30.0,
            ),
        ] {
            let lines = baselines(input);
            let y = |text: &str| lines.iter().find(|(t, _)| t == text).unwrap().1;
            assert!(
                y(above) - y(below) >= size * CAP_HEIGHT,
                "{input:?}: {above} at {}, {below} at {}",
                y(above),
                y(below)
            );
        }
    }
}

#[cfg(test)]
mod multipage_tests {
    use super::*;

    #[test]
    fn test_new_page_directive_creates_two_pages() {
        let input = "{title: Test}\nPage one\n{new_page}\nPage two";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        let content = String::from_utf8_lossy(&bytes);
        // Should have /Count 2 in the Pages object
        assert!(content.contains("/Count 2"));
        assert!(content.contains("Page one"));
        assert!(content.contains("Page two"));
    }

    #[test]
    fn test_new_physical_page_from_recto_inserts_blank() {
        // Page 1 (recto) -> {npp} -> blank page 2 (verso) -> page 3 (recto)
        let input = "Page one\n{new_physical_page}\nPage two";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(
            content.contains("/Count 3"),
            "new_physical_page from recto should insert blank page to reach next recto"
        );
    }

    #[test]
    fn test_new_physical_page_from_verso_no_extra_blank() {
        // Page 1 (recto) -> {np} -> page 2 (verso) -> {npp} -> page 3 (recto)
        let input = "Page one\n{new_page}\nPage two\n{new_physical_page}\nPage three";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(
            content.contains("/Count 3"),
            "new_physical_page from verso should go directly to next recto (no extra blank)"
        );
    }

    #[test]
    fn test_single_page_has_count_one() {
        let input = "{title: Short Song}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("/Count 1"));
    }

    #[test]
    fn test_automatic_page_break_for_long_content() {
        // Generate enough lines to overflow a single A4 page
        let mut lines = vec!["{title: Long Song}".to_string()];
        for i in 0..80 {
            lines.push(format!("[Am]Line number {i}"));
        }
        let input = lines.join("\n");
        let song = chordsketch_chordpro::parse(&input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // Should have more than one page
        assert!(
            !content.contains("/Count 1"),
            "80 chord-lyrics lines should overflow one page"
        );
    }

    #[test]
    fn test_multiple_new_page_directives() {
        let input = "Page 1\n{new_page}\nPage 2\n{new_page}\nPage 3";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("/Count 3"));
    }

    #[test]
    fn test_multipage_pdf_structure_valid() {
        let input = "First page\n{new_page}\nSecond page";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        // Verify both pages have content
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("First page"));
        assert!(content.contains("Second page"));
    }

    #[test]
    fn test_page_count_method() {
        let mut doc = PdfDocument::new();
        assert_eq!(doc.page_count(), 1);
        doc.new_page();
        assert_eq!(doc.page_count(), 2);
        doc.new_page();
        assert_eq!(doc.page_count(), 3);
    }

    #[test]
    fn test_new_page_respects_max_limit() {
        let mut doc = PdfDocument::new();
        // Already has 1 page; add MAX_PAGES more attempts.
        for _ in 0..MAX_PAGES {
            doc.new_page();
        }
        assert_eq!(doc.page_count(), MAX_PAGES);
    }

    #[test]
    fn test_take_pages_preserves_invariant() {
        let mut doc = PdfDocument::new();
        doc.new_page();
        assert_eq!(doc.page_count(), 2);

        let taken = doc.take_pages();
        assert_eq!(taken.len(), 2);
        // Document is usable after take — invariant preserved.
        assert_eq!(doc.page_count(), 1);
        // current_page_mut must not panic.
        let _ = doc.current_page_mut();
    }

    #[test]
    fn test_new_page_works_after_take_pages() {
        let mut doc = PdfDocument::new();
        let _ = doc.take_pages();
        doc.new_page();
        assert_eq!(doc.page_count(), 2);
    }

    #[test]
    fn test_push_page_respects_max_limit() {
        let mut doc = PdfDocument::new();
        // Fill to MAX_PAGES via new_page.
        for _ in 1..MAX_PAGES {
            doc.new_page();
        }
        assert_eq!(doc.page_count(), MAX_PAGES);

        // push_page should be silently dropped.
        doc.push_page(vec!["BT (overflow) Tj ET".to_string()]);
        assert_eq!(doc.page_count(), MAX_PAGES);
    }

    #[test]
    fn test_combined_toc_and_body_respects_max_limit() {
        let mut toc_doc = PdfDocument::new();
        // Simulate ToC with a few pages.
        for _ in 1..5 {
            toc_doc.new_page();
        }
        assert_eq!(toc_doc.page_count(), 5);

        let mut body_doc = PdfDocument::new();
        // Fill body to MAX_PAGES.
        for _ in 1..MAX_PAGES {
            body_doc.new_page();
        }
        assert_eq!(body_doc.page_count(), MAX_PAGES);

        // Combine: push body pages into toc_doc.
        for page_ops in body_doc.take_pages() {
            toc_doc.push_page(page_ops);
        }
        // Combined must not exceed MAX_PAGES.
        assert_eq!(toc_doc.page_count(), MAX_PAGES);
    }

    #[test]
    fn test_page_control_not_replayed_in_chorus_recall() {
        // {new_page} inside a chorus must NOT create an extra page on {chorus} recall.
        let input = "\
{start_of_chorus}\n\
{new_page}\n\
[G]La la la\n\
{end_of_chorus}\n\
Verse text\n\
{chorus}";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // The initial chorus {new_page} creates page 2.
        // The chorus recall should NOT create another page break.
        // Expected: exactly 2 pages (initial page + one {new_page}).
        assert!(
            content.contains("/Count 2"),
            "chorus recall must not replay page breaks"
        );
    }
}

#[cfg(test)]
mod column_tests {
    use super::*;

    #[test]
    fn test_columns_directive_produces_valid_pdf() {
        let input = "{columns: 2}\nColumn one\n{column_break}\nColumn two";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Column one"));
        assert!(content.contains("Column two"));
    }

    #[test]
    fn test_column_break_in_single_column_creates_new_page() {
        let input = "Page one\n{column_break}\nPage two";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("/Count 2"));
    }

    #[test]
    fn test_columns_reset_to_one() {
        let input = "{columns: 2}\nTwo cols\n{columns: 1}\nOne col";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Two cols"));
        assert!(content.contains("One col"));
    }

    #[test]
    fn test_margin_left_single_column() {
        let doc = PdfDocument::new();
        assert!((doc.margin_left() - MARGIN_LEFT).abs() < 0.01);
    }

    #[test]
    fn test_margin_left_multi_column() {
        let mut doc = PdfDocument::new();
        doc.set_columns(2);
        // First column should start at MARGIN_LEFT
        assert!((doc.margin_left() - MARGIN_LEFT).abs() < 0.01);
        // Second column should be offset
        doc.current_column = 1;
        assert!(doc.margin_left() > MARGIN_LEFT);
    }

    #[test]
    fn test_margin_left_all_column_counts_positive() {
        for n in 1..=MAX_COLUMNS {
            let mut doc = PdfDocument::new();
            doc.set_columns(n);
            for col in 0..n {
                doc.current_column = col;
                let m = doc.margin_left();
                assert!(
                    m >= 0.0 && m.is_finite(),
                    "margin_left() must be non-negative and finite for columns={n}, col={col}, got {m}"
                );
            }
        }
    }

    #[test]
    fn test_column_break_advances_column() {
        let mut doc = PdfDocument::new();
        doc.set_columns(2);
        assert_eq!(doc.current_column, 0);
        doc.column_break();
        assert_eq!(doc.current_column, 1);
    }

    #[test]
    fn test_set_columns_clamps_to_max() {
        let mut doc = PdfDocument::new();
        doc.set_columns(999);
        assert_eq!(doc.num_columns, MAX_COLUMNS);
    }

    #[test]
    fn test_set_columns_clamps_zero_to_one() {
        let mut doc = PdfDocument::new();
        doc.set_columns(0);
        assert_eq!(doc.num_columns, 1);
    }

    #[test]
    fn test_margin_left_at_max_columns_no_overflow() {
        let mut doc = PdfDocument::new();
        doc.set_columns(MAX_COLUMNS);
        // Verify margin_left produces a finite, non-negative value for every column.
        for col in 0..MAX_COLUMNS {
            doc.current_column = col;
            let m = doc.margin_left();
            assert!(m.is_finite(), "margin_left must be finite for column {col}");
            assert!(
                m >= 0.0,
                "margin_left must be non-negative for column {col}"
            );
        }
    }

    #[test]
    fn test_column_break_last_column_new_page() {
        let mut doc = PdfDocument::new();
        doc.set_columns(2);
        doc.column_break(); // → column 1
        assert_eq!(doc.page_count(), 1);
        doc.column_break(); // → new page, column 0
        assert_eq!(doc.page_count(), 2);
        assert_eq!(doc.current_column, 0);
    }

    fn text_positions(input: &str) -> std::collections::HashMap<String, (f32, f32)> {
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        let lines: Vec<&str> = content.lines().collect();
        lines
            .windows(2)
            .filter_map(|pair| {
                let (x, y) = pair[0].strip_suffix(" Td")?.split_once(' ')?;
                let text = pair[1].strip_prefix('(')?.strip_suffix(") Tj")?;
                Some((text.to_string(), (x.parse().ok()?, y.parse().ok()?)))
            })
            .collect()
    }

    #[test]
    fn test_columns_set_mid_page_start_every_column_below_the_text_above() {
        let at = text_positions("{title: T}\nIntro\n{columns: 2}\nLeft\n{column_break}\nRight");
        assert!(at["Right"].0 > at["Left"].0, "{at:?}");
        assert_eq!(at["Right"].1, at["Left"].1, "{at:?}");
        assert!(at["Left"].1 < at["Intro"].1, "{at:?}");
    }

    #[test]
    fn test_text_after_columns_end_starts_below_the_longest_column() {
        let at = text_positions(
            "{columns: 2}\nL1\nL2\nL3\n{column_break}\nR1\n{columns: 1}\nAfter one\n\
             {columns: 2}\nL4\n{column_break}\nR4\nR5\n{columns: 1}\nAfter two",
        );
        assert!(at["After one"].1 < at["L3"].1, "{at:?}");
        assert_eq!(at["R4"].1, at["L4"].1, "{at:?}");
        assert!(at["L4"].1 < at["After one"].1, "{at:?}");
        assert!(at["After two"].1 < at["R5"].1, "{at:?}");
    }

    #[test]
    fn test_columns_on_a_new_page_start_at_the_top_margin() {
        let at = text_positions(
            "{title: T}\nIntro\n{columns: 2}\nLeft\n{new_page}\nNext\n{column_break}\nRight",
        );
        assert_eq!(at["Next"].1, PAGE_H - MARGIN_TOP, "{at:?}");
        assert_eq!(at["Right"].1, PAGE_H - MARGIN_TOP, "{at:?}");
    }

    #[test]
    fn test_ensure_space_starts_a_new_page_when_no_column_has_room() {
        let mut doc = PdfDocument::new();
        doc.advance_y(doc.y() - doc.margin_bottom - 50.0);
        doc.set_columns(2);
        doc.ensure_space(100.0);
        assert_eq!(doc.page_count(), 2);
        assert_eq!(doc.current_column, 0);
        assert_eq!(doc.y(), PAGE_H - doc.margin_top);
    }

    #[test]
    fn test_columns_non_numeric_defaults_to_one() {
        let input = "{columns: abc}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // Non-numeric value defaults to 1 column — should still render.
        assert!(content.contains("Am"));
        assert!(content.contains("Hello"));
    }

    #[test]
    fn test_columns_out_of_range_clamped() {
        // An absurdly large {columns} value must not cause a panic or degenerate
        // layout — it is clamped to MAX_COLUMNS at the directive call site.
        let input = "{columns: 4294967295}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Am"));
        assert!(content.contains("Hello"));
    }

    #[test]
    fn test_multi_column_text_clipped() {
        // In a 2-column layout, text_at should emit clipping operators
        // (q/re W n/Q) to prevent overflow into adjacent columns.
        let input = "{columns: 2}\n[Am]Hello world this is a very long line of lyrics";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        // Multi-column layout should include clipping rectangle operator.
        assert!(
            content.contains("re W n"),
            "multi-column PDF should contain clipping rectangle operator"
        );
        // Verify clipping rectangle has reasonable column width.
        // Default 2-column: usable = 595 - 56 - 56 = 483, col_w = (483-20)/2 = 231.5
        // The clip rect should contain a width value around 231.
        let clip_line = content
            .lines()
            .find(|l| l.contains("re W n"))
            .expect("should find clip rect line");
        let parts: Vec<&str> = clip_line.split_whitespace().collect();
        // Format: "{x} {y} {w} {h} re W n"
        assert!(parts.len() >= 6, "clip rect should have x y w h re W n");
        let w: f32 = parts[2].parse().expect("width should be a number");
        assert!(
            w > 100.0 && w < 300.0,
            "clip width {w} should be a reasonable column width"
        );
    }

    #[test]
    fn test_single_column_no_clipping() {
        // Single-column layout should NOT emit clipping operators.
        let input = "[Am]Hello world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(
            !content.contains("re W n"),
            "single-column PDF should not contain clipping operator"
        );
    }

    #[test]
    fn test_multi_column_inline_markup_single_clip_per_line() {
        // A lyrics line with inline markup (no chords) in 2-column mode
        // should produce exactly 1 clip rect from render_lyrics_spans,
        // not one per markup segment.
        let input = "{columns: 2}\nHello <b>bold</b> and <i>italic</i> text";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        let clip_count = content.matches("re W n").count();
        assert_eq!(
            clip_count, 1,
            "inline markup line should produce exactly 1 clip rect (got {clip_count})"
        );
    }

    // --- Multi-song rendering ---

    #[test]
    fn test_render_songs_single() {
        let songs = chordsketch_chordpro::parse_multi("{title: Only}\n[Am]Hello").unwrap();
        let bytes = render_songs(&songs);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        // Single song: output should match render_song
        assert_eq!(bytes, render_song(&songs[0]));
    }

    #[test]
    fn test_render_songs_two_songs_multi_page() {
        let songs = chordsketch_chordpro::parse_multi(
            "{title: Song A}\n[Am]Hello\n{new_song}\n{title: Song B}\n[G]World",
        )
        .unwrap();
        let bytes = render_songs(&songs);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let content = String::from_utf8_lossy(&bytes);
        // Both songs should be present
        assert!(content.contains("Song A"));
        assert!(content.contains("Song B"));
        // ToC page + 2 song pages = 3 pages
        assert!(content.contains("/Count 3"));
        // Should contain "Table of Contents"
        assert!(content.contains("Table of Contents"));
    }

    #[test]
    fn test_render_songs_with_transpose() {
        let songs =
            chordsketch_chordpro::parse_multi("{title: S1}\n[C]Do\n{new_song}\n{title: S2}\n[G]Re")
                .unwrap();
        let bytes = render_songs_with_transpose(&songs, 2, &Config::defaults());
        let content = String::from_utf8_lossy(&bytes);
        // C+2=D, G+2=A — both transposed chords should appear
        assert!(content.contains("(D)"));
        assert!(content.contains("(A)"));
    }

    #[test]
    fn test_render_song_into_doc_helper() {
        let song = chordsketch_chordpro::parse("{title: Test}\n[Am]Hello").unwrap();
        let mut doc = PdfDocument::new();
        let mut warnings = Vec::new();
        let config = Config::defaults();
        let transpose = SongTranspose::new(&song, &config, 0, &mut warnings);
        render_song_into_doc(&song, transpose, &config, &mut doc, &mut warnings);
        // Document should have 1 page with content
        assert_eq!(doc.page_count(), 1);
        let pdf = doc.build_pdf();
        assert!(pdf.starts_with(b"%PDF-1.4"));
        let content = String::from_utf8_lossy(&pdf);
        assert!(content.contains("Test"));
    }
}

#[cfg(test)]
mod toc_tests {
    use super::*;

    #[test]
    fn test_toc_generated_for_multi_song() {
        let songs = chordsketch_chordpro::parse_multi(
            "{title: First}\nLyrics 1\n{new_song}\n{title: Second}\nLyrics 2",
        )
        .unwrap();
        let bytes = render_songs(&songs);
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Table of Contents"));
        assert!(content.contains("First"));
        assert!(content.contains("Second"));
    }

    #[test]
    fn test_toc_not_generated_for_single_song() {
        let song = chordsketch_chordpro::parse("{title: Only Song}\nLyrics").unwrap();
        let bytes = render_song(&song);
        let content = String::from_utf8_lossy(&bytes);
        assert!(!content.contains("Table of Contents"));
    }

    #[test]
    fn test_toc_page_numbers_present() {
        let songs = chordsketch_chordpro::parse_multi(
            "{title: Song A}\nA\n{new_song}\n{title: Song B}\nB\n{new_song}\n{title: Song C}\nC",
        )
        .unwrap();
        let bytes = render_songs(&songs);
        let content = String::from_utf8_lossy(&bytes);
        // ToC is 1 page, then Song A=page 2, Song B=page 3, Song C=page 4
        assert!(content.contains("/Count 4"));
        assert!(content.contains("Table of Contents"));
    }

    #[test]
    fn test_toc_valid_pdf_structure() {
        let songs =
            chordsketch_chordpro::parse_multi("{title: A}\nText\n{new_song}\n{title: B}\nText")
                .unwrap();
        let bytes = render_songs(&songs);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn test_toc_with_custom_margins_produces_valid_pdf() {
        use chordsketch_chordpro::config::Config;
        let songs =
            chordsketch_chordpro::parse_multi("{title: Song A}\nA\n{new_song}\n{title: Song B}\nB")
                .unwrap();
        // Use large custom margins to exercise the from_config path in the ToC rebuild.
        let config = Config::parse(
            r#"{ "pdf": { "margintop": 100, "marginbottom": 100, "marginleft": 100, "marginright": 100 } }"#,
        )
        .unwrap();
        let bytes = render_songs_with_transpose(&songs, 0, &config);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("Table of Contents"));
    }

    // -- adjacent dedup (R6.100.0, upstream commit 55398859, #2294) -------

    #[test]
    fn test_push_toc_entry_skips_adjacent_duplicate() {
        let mut entries = vec![("Song A".to_string(), 1)];
        push_toc_entry(&mut entries, "Song A".to_string(), 1);
        assert_eq!(entries, vec![("Song A".to_string(), 1)]);
    }

    #[test]
    fn test_push_toc_entry_keeps_different_page() {
        let mut entries = vec![("Song A".to_string(), 1)];
        push_toc_entry(&mut entries, "Song A".to_string(), 2);
        assert_eq!(
            entries,
            vec![("Song A".to_string(), 1), ("Song A".to_string(), 2)]
        );
    }

    #[test]
    fn test_push_toc_entry_keeps_different_title() {
        let mut entries = vec![("Song A".to_string(), 1)];
        push_toc_entry(&mut entries, "Song B".to_string(), 1);
        assert_eq!(
            entries,
            vec![("Song A".to_string(), 1), ("Song B".to_string(), 1)]
        );
    }

    #[test]
    fn test_push_toc_entry_dedup_is_adjacent_only() {
        // Upstream uses `%prev = ()` reset on section breaks and only stores
        // the immediately preceding entry. Non-adjacent repeats MUST NOT be
        // deduped.
        let mut entries = vec![("Song A".to_string(), 1), ("Song B".to_string(), 2)];
        push_toc_entry(&mut entries, "Song A".to_string(), 1);
        assert_eq!(
            entries,
            vec![
                ("Song A".to_string(), 1),
                ("Song B".to_string(), 2),
                ("Song A".to_string(), 1),
            ],
            "adjacent-only dedup must keep non-adjacent repeats"
        );
    }

    #[test]
    fn test_push_toc_entry_into_empty() {
        let mut entries: Vec<(String, usize)> = Vec::new();
        push_toc_entry(&mut entries, "Song A".to_string(), 1);
        assert_eq!(entries, vec![("Song A".to_string(), 1)]);
    }

    #[test]
    fn test_toc_multi_song_cjk_includes_cid_font() {
        // Regression test for the HIGH finding: when CJK characters appear in body
        // pages of a multi-song document, render_songs_with_warnings must merge
        // body_doc.cid_glyphs into combined.cid_glyphs so that build_pdf() emits
        // the CID font objects. Without the merge, body pages reference /F5 but no
        // CID font dictionary is written, producing a corrupt PDF.
        let songs = chordsketch_chordpro::parse_multi(
            "{title: Song A}\nこんにちは\n{new_song}\n{title: Song B}\n日本語",
        )
        .unwrap();
        let bytes = render_songs(&songs);
        let content = String::from_utf8_lossy(&bytes);
        // CID font chain must be present.
        assert!(
            content.contains("/Type /Font") && content.contains("/Subtype /Type0"),
            "multi-song CJK PDF must contain a Type0 CID font"
        );
        assert!(
            content.contains("Identity-H"),
            "multi-song CJK PDF must use Identity-H encoding"
        );
        assert!(
            content.contains("/ToUnicode"),
            "multi-song CJK PDF must contain a ToUnicode CMap"
        );
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }
}

#[cfg(test)]
mod chord_diagram_pdf_tests {
    use super::*;

    #[test]
    fn test_define_renders_diagram_in_pdf() {
        let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        let content = String::from_utf8_lossy(&bytes);
        // Should contain the chord name
        assert!(content.contains("Am"));
        // Should contain circle drawing operations (Bezier curves)
        assert!(content.contains(" c "));
    }

    #[test]
    fn diagram_pdf_renders_full_fret_number_axis_and_drops_legacy_label() {
        // #2602/#2616: a high-position barre (base-fret 7, 5 visible frets)
        // labels each fret CELL with its press-position fret number 7..=11, in
        // both orientations. There is no `6` (the wire behind the window is not
        // a press position), and the legacy "{N}fr" single label is gone (the
        // axis subsumes it). The PDF content stream is uncompressed, so the
        // `(N) Tj` text operators are directly assertable.
        for cfg in ["", "{+config.diagrams.orientation: horizontal}\n"] {
            let input =
                format!("{cfg}{{define: Bm base-fret 7 frets x 1 3 3 2 1}}\n{{diagrams}}\n[Bm]Hi");
            let song = chordsketch_chordpro::parse(&input).unwrap();
            let bytes = render_song(&song);
            let content = String::from_utf8_lossy(&bytes);
            for n in 7..=11 {
                assert!(
                    content.contains(&format!("({n}) Tj")),
                    "expected fret-axis label {n} for cfg={cfg:?}"
                );
            }
            assert!(
                !content.contains("(6) Tj"),
                "wire-behind-window 6 is not a press position for cfg={cfg:?}"
            );
            assert!(
                !content.contains("fr) Tj"),
                "legacy '{{N}}fr' base-fret label must be gone for cfg={cfg:?}"
            );
        }
    }

    #[test]
    fn pdf_diagram_rejects_out_of_range_base_fret() {
        // Sister to the SVG renderer's `render_rejects_out_of_range_base_fret`.
        // `base_fret` is a public field; an out-of-range value must draw
        // nothing (early return) rather than emit a negative/absurd fret-axis
        // label. The cursor y is the observable: the guard returns before
        // `advance_y`, so it stays put.
        use chordsketch_chordpro::{
            chord_diagram::{DiagramData, Orientation},
            internal::chord_diagram::MAX_BASE_FRET,
        };
        let make = |base_fret: u32| {
            let mut built =
                DiagramData::from_raw_infer("X", "base-fret 1 frets 0 0 0 0 0 0").unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = 6;
            built.frets_shown = 5;
            built.base_fret = base_fret;
            built.frets = vec![-1, 0, 2, 2, 1, 0];
            built.fingers = vec![];
            built
        };
        for bad in [0u32, MAX_BASE_FRET + 1] {
            for orientation in [Orientation::Vertical, Orientation::Horizontal] {
                let mut doc = PdfDocument::new();
                let y_before = doc.y();
                render_chord_diagram_pdf(&make(bad), &mut doc, orientation);
                assert_eq!(
                    doc.y(),
                    y_before,
                    "out-of-range base_fret {bad} must draw nothing ({orientation:?})"
                );
            }
        }
        // Sanity: a valid base_fret DOES advance the cursor.
        let mut doc = PdfDocument::new();
        let y_before = doc.y();
        render_chord_diagram_pdf(&make(1), &mut doc, Orientation::Vertical);
        assert_ne!(doc.y(), y_before, "valid diagram must advance the cursor");
    }

    #[test]
    fn test_define_keyboard_renders_in_pdf() {
        // {define: Am keys 0 3 7} should produce a valid PDF (keyboard diagram rendered).
        let input = "{define: Am keys 0 3 7}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn test_define_keyboard_absolute_midi_pdf() {
        let input = "{define: Cmaj7 keys 60 64 67 71}\n[Cmaj7]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn test_diagrams_charango_directive_draws_charango_diagrams_pdf() {
        let render_with = |input: &str, config: &Config| {
            render_song_with_transpose(&chordsketch_chordpro::parse(input).unwrap(), 0, config)
        };
        let defaults = Config::defaults();
        let from_directive = render_with("{diagrams: charango}\n[Am]Hello", &defaults);
        let from_config = render_with(
            "{diagrams}\n[Am]Hello",
            &Config::defaults()
                .with_define("instrument.type=charango")
                .unwrap(),
        );
        assert!(from_directive.starts_with(b"%PDF-1.4"));
        assert_eq!(from_directive, from_config);
        assert_ne!(
            from_directive,
            render_with("{diagrams: guitar}\n[Am]Hello", &defaults)
        );
        assert_ne!(
            from_directive,
            render_with("{diagrams: ukulele}\n[Am]Hello", &defaults)
        );
    }

    #[test]
    fn test_diagrams_piano_auto_inject_pdf() {
        let input = "{diagrams: piano}\n[Am]Hello [C]world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn test_define_diagram_valid_pdf() {
        let input = "{define: F base-fret 1 frets 1 1 2 3 3 1}\n[F]Lyrics";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"));
        assert!(bytes.ends_with(b"%%EOF\n"));
    }

    #[test]
    fn test_define_ukulele_diagram_in_pdf() {
        let input = "{define: C frets 0 0 0 3}\n[C]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
        let content = String::from_utf8_lossy(&bytes);
        assert!(content.contains("C"));
    }

    #[test]
    fn test_define_banjo_diagram_in_pdf() {
        let input = "{define: G frets 0 0 0 0 0}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn test_diagrams_frets_config_affects_pdf_output() {
        let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let config_4 = chordsketch_chordpro::config::Config::defaults()
            .with_define("diagrams.frets=4")
            .unwrap();
        let config_7 = chordsketch_chordpro::config::Config::defaults()
            .with_define("diagrams.frets=7")
            .unwrap();
        let bytes_4 = render_song_with_transpose(&song, 0, &config_4);
        let bytes_7 = render_song_with_transpose(&song, 0, &config_7);
        let content_4 = String::from_utf8_lossy(&bytes_4);
        let content_7 = String::from_utf8_lossy(&bytes_7);
        // Each grid line is a filled rect emitting "re f". Count grid-rect ops:
        // frets=4 → 5 horizontal + 6 vertical + 1 nut = 12 rects
        // frets=7 → 8 horizontal + 6 vertical + 1 nut = 15 rects
        // The difference of 3 corresponds to the 3 extra fret lines.
        let lines_4 = content_4.matches("re f").count();
        let lines_7 = content_7.matches("re f").count();
        assert!(
            lines_7 >= lines_4,
            "frets=7 ({lines_7}) should have at least as many grid-rect ops as frets=4 ({lines_4})"
        );
        assert_eq!(
            lines_7 - lines_4,
            3,
            "frets=7 should produce exactly 3 more grid-rect ops than frets=4 \
             (got {lines_7} vs {lines_4})"
        );
    }

    #[test]
    fn test_render_chord_diagram_pdf_single_string_no_panic() {
        // Direct construction with strings=1 (below MIN_STRINGS) should
        // return early without panicking.
        let data = {
            let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
                "X",
                "base-fret 1 frets 0 0 0 0 0 0",
            )
            .unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = 1;
            built.frets_shown = 5;
            built.base_fret = 1;
            built.frets = vec![0];
            built.fingers = vec![];
            built
        };
        let mut doc = PdfDocument::new();
        render_chord_diagram_pdf(
            &data,
            &mut doc,
            chordsketch_chordpro::chord_diagram::Orientation::Vertical,
        );
        // No panic = pass. The guard returned early.
    }

    #[test]
    fn test_render_chord_diagram_pdf_zero_strings_no_panic() {
        let data = {
            let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
                "X",
                "base-fret 1 frets 0 0 0 0 0 0",
            )
            .unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = 0;
            built.frets_shown = 5;
            built.base_fret = 1;
            built.frets = vec![];
            built.fingers = vec![];
            built
        };
        let mut doc = PdfDocument::new();
        render_chord_diagram_pdf(
            &data,
            &mut doc,
            chordsketch_chordpro::chord_diagram::Orientation::Vertical,
        );
        // No panic = pass. The guard returned early.
    }

    #[test]
    fn test_render_chord_diagram_pdf_exceeding_max_strings_no_panic() {
        let data = {
            let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
                "X",
                "base-fret 1 frets 0 0 0 0 0 0",
            )
            .unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = chordsketch_chordpro::internal::chord_diagram::MAX_STRINGS + 1;
            built.frets_shown = 5;
            built.base_fret = 1;
            built.frets = vec![0; chordsketch_chordpro::internal::chord_diagram::MAX_STRINGS + 1];
            built.fingers = vec![];
            built
        };
        let mut doc = PdfDocument::new();
        render_chord_diagram_pdf(
            &data,
            &mut doc,
            chordsketch_chordpro::chord_diagram::Orientation::Vertical,
        );
        // No panic = pass. The guard returned early.
    }

    #[test]
    fn test_render_chord_diagram_pdf_zero_frets_shown_no_panic() {
        let data = {
            let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
                "X",
                "base-fret 1 frets 0 0 0 0 0 0",
            )
            .unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = 6;
            built.frets_shown = 0;
            built.base_fret = 1;
            built.frets = vec![0; 6];
            built.fingers = vec![];
            built
        };
        let mut doc = PdfDocument::new();
        render_chord_diagram_pdf(
            &data,
            &mut doc,
            chordsketch_chordpro::chord_diagram::Orientation::Vertical,
        );
        // No panic = pass. The guard returned early.
    }

    #[test]
    fn test_render_chord_diagram_pdf_exceeding_max_frets_shown_no_panic() {
        let data = {
            let mut built = chordsketch_chordpro::chord_diagram::DiagramData::from_raw_infer(
                "X",
                "base-fret 1 frets 0 0 0 0 0 0",
            )
            .unwrap();
            built.name = "X".to_string();
            built.display_name = None;
            built.strings = 6;
            built.frets_shown = chordsketch_chordpro::internal::chord_diagram::MAX_FRETS_SHOWN + 1;
            built.base_fret = 1;
            built.frets = vec![0; 6];
            built.fingers = vec![];
            built
        };
        let mut doc = PdfDocument::new();
        render_chord_diagram_pdf(
            &data,
            &mut doc,
            chordsketch_chordpro::chord_diagram::Orientation::Vertical,
        );
        // No panic = pass. The guard returned early.
    }

    #[test]
    fn test_define_chord_not_duplicated_in_auto_inject_grid() {
        // Regression test for #1211/#1247: a chord with a {define} entry rendered
        // inline must NOT appear a second time in the auto-inject grid.
        //
        // Strategy: render with {define: Am} + {diagrams} + [Am] lyrics and a
        // non-defined chord [G].  Count occurrences of "Am" in the PDF content
        // stream:
        //  - chord-over-lyrics text: 1 occurrence
        //  - inline diagram title at {define}: 1 occurrence
        //  - auto-inject grid (should be absent due to dedup): 0
        // Without the fix there would be 3 occurrences.
        let input = "{define: Am base-fret 1 frets x 0 2 2 1 0}\n{diagrams}\n[Am]Hello [G]world\n";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"), "must produce a valid PDF");
        let content = String::from_utf8_lossy(&bytes);
        // G has no {define} and should appear in the auto-inject grid.
        assert!(content.contains("G"), "G should appear (auto-inject grid)");
        // Am should appear at most twice (chord label + inline diagram).
        // A third occurrence would mean it was also added to the auto-inject grid.
        let am_count = content.matches("Am").count();
        assert!(
            am_count <= 2,
            "Am should appear at most twice (chord label + inline diagram), got {am_count}"
        );
    }

    #[test]
    fn test_define_after_nodiagrams_appears_in_grid() {
        // {define} encountered while show_diagrams=false must NOT be tracked as
        // inline-rendered; the chord should appear in the auto-inject grid.
        // Regression test for #1245 / parity with HTML renderer (#1251).
        let input =
            "{no_diagrams}\n{define: Am base-fret 1 frets x 0 2 2 1 0}\n{diagrams}\n[Am]Hello\n";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let bytes = render_song(&song);
        assert!(bytes.starts_with(b"%PDF-1.4"), "must produce a valid PDF");
        let content = String::from_utf8_lossy(&bytes);
        // Am was NOT rendered inline ({no_diagrams} was active at {define} time).
        // It should appear in the auto-inject grid.
        // Count occurrences: chord-over-lyrics label (1) + auto-inject grid title (1) = 2.
        // If the bug is reintroduced, Am would be excluded from the grid (count = 1).
        let am_count = content.matches("Am").count();
        assert!(
            am_count >= 2,
            "Am should appear in the auto-inject grid (found {am_count} occurrences, expected ≥ 2)"
        );
    }
}

#[cfg(test)]
mod jpeg_tests {
    use super::*;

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
        let pdf = render_songs_with_warnings(&songs, 0, &Config::defaults()).output;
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
        let pdf = render_songs_with_warnings(&songs, 0, &Config::defaults()).output;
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
}

#[cfg(test)]
mod png_tests {
    use super::*;

    /// Build a minimal valid PNG file with the given pixel data.
    ///
    /// `color_type`: 0=gray, 2=RGB, 4=gray+alpha, 6=RGBA
    /// `pixels`: raw pixel data (row-major, no filter bytes — filter 0 is added).
    fn build_png(width: u32, height: u32, bit_depth: u8, color_type: u8, pixels: &[u8]) -> Vec<u8> {
        let channels: usize = match color_type {
            0 => 1,
            2 => 3,
            4 => 2,
            6 => 4,
            _ => panic!("unsupported color type"),
        };
        let bytes_per_sample = if bit_depth == 16 { 2 } else { 1 };
        let row_bytes = width as usize * channels * bytes_per_sample;

        // Build raw data with filter byte 0 (None) per row.
        let mut raw = Vec::new();
        for row in 0..height as usize {
            raw.push(0); // filter None
            let start = row * row_bytes;
            raw.extend_from_slice(&pixels[start..start + row_bytes]);
        }

        // Compress with zlib.
        let idat_payload = zlib_compress(&raw).expect("compression should succeed");

        let mut png = Vec::new();
        png.extend_from_slice(&PNG_SIGNATURE);

        // IHDR
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(bit_depth);
        ihdr.push(color_type);
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        write_png_chunk(&mut png, b"IHDR", &ihdr);

        // IDAT
        write_png_chunk(&mut png, b"IDAT", &idat_payload);

        // IEND
        write_png_chunk(&mut png, b"IEND", &[]);

        png
    }

    /// Build a minimal indexed PNG (color type 3) with a PLTE chunk.
    fn build_indexed_png(width: u32, height: u32, palette: &[u8], indices: &[u8]) -> Vec<u8> {
        let row_bytes = width as usize;

        let mut raw = Vec::new();
        for row in 0..height as usize {
            raw.push(0); // filter None
            let start = row * row_bytes;
            raw.extend_from_slice(&indices[start..start + row_bytes]);
        }

        let idat_payload = zlib_compress(&raw).expect("compression should succeed");

        let mut png = Vec::new();
        png.extend_from_slice(&PNG_SIGNATURE);

        // IHDR
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&width.to_be_bytes());
        ihdr.extend_from_slice(&height.to_be_bytes());
        ihdr.push(8); // bit depth
        ihdr.push(3); // color type indexed
        ihdr.push(0);
        ihdr.push(0);
        ihdr.push(0);
        write_png_chunk(&mut png, b"IHDR", &ihdr);

        // PLTE
        write_png_chunk(&mut png, b"PLTE", palette);

        // IDAT
        write_png_chunk(&mut png, b"IDAT", &idat_payload);

        // IEND
        write_png_chunk(&mut png, b"IEND", &[]);

        png
    }

    fn write_png_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(chunk_type);
        out.extend_from_slice(data);
        // CRC32 over type + data
        let mut crc_data = Vec::new();
        crc_data.extend_from_slice(chunk_type);
        crc_data.extend_from_slice(data);
        let crc = crc32(&crc_data);
        out.extend_from_slice(&crc.to_be_bytes());
    }

    /// Simple CRC-32 (PNG uses CRC-32/ISO-3309).
    fn crc32(data: &[u8]) -> u32 {
        let mut crc: u32 = 0xFFFF_FFFF;
        for &byte in data {
            crc ^= byte as u32;
            for _ in 0..8 {
                if crc & 1 != 0 {
                    crc = (crc >> 1) ^ 0xEDB8_8320;
                } else {
                    crc >>= 1;
                }
            }
        }
        !crc
    }

    #[test]
    fn test_parse_png_rgb() {
        // 2x2 RGB image (color type 2)
        let pixels = vec![
            255, 0, 0, 0, 255, 0, // row 0: red, green
            0, 0, 255, 255, 255, 255, // row 1: blue, white
        ];
        let png = build_png(2, 2, 8, 2, &pixels);
        let info = parse_png(&png).expect("should parse");
        assert_eq!(info.width, 2);
        assert_eq!(info.height, 2);
        assert_eq!(info.bit_depth, 8);
        assert_eq!(info.colors, 3);
        assert!(info.palette.is_none());
        assert!(info.smask.is_none());
    }

    #[test]
    fn test_parse_png_grayscale() {
        // 3x1 grayscale image (color type 0)
        let pixels = vec![0, 128, 255];
        let png = build_png(3, 1, 8, 0, &pixels);
        let info = parse_png(&png).expect("should parse");
        assert_eq!(info.width, 3);
        assert_eq!(info.height, 1);
        assert_eq!(info.colors, 1);
        assert!(info.smask.is_none());
    }

    #[test]
    fn test_parse_png_rgba_separates_alpha() {
        // 2x1 RGBA image (color type 6)
        let pixels = vec![
            255, 0, 0, 128, // red, alpha 128
            0, 255, 0, 255, // green, alpha 255
        ];
        let png = build_png(2, 1, 8, 6, &pixels);
        let info = parse_png(&png).expect("should parse RGBA");
        assert_eq!(info.width, 2);
        assert_eq!(info.height, 1);
        assert_eq!(info.colors, 3); // RGB after alpha removal
        assert!(info.smask.is_some());

        // Verify the color data by decompressing the IDAT.
        let mut decoder = ZlibDecoder::new(info.idat_data.as_slice());
        let mut color = Vec::new();
        decoder.read_to_end(&mut color).unwrap();
        // Row: filter(0) + R G B R G B
        assert_eq!(color, vec![0, 255, 0, 0, 0, 255, 0]);

        // Verify alpha data.
        let mut decoder = ZlibDecoder::new(info.smask.as_ref().unwrap().as_slice());
        let mut alpha = Vec::new();
        decoder.read_to_end(&mut alpha).unwrap();
        // Row: filter(0) + alpha alpha
        assert_eq!(alpha, vec![0, 128, 255]);
    }

    #[test]
    fn test_parse_png_gray_alpha() {
        // 2x1 gray+alpha image (color type 4)
        let pixels = vec![
            100, 200, // gray 100, alpha 200
            50, 100, // gray 50, alpha 100
        ];
        let png = build_png(2, 1, 8, 4, &pixels);
        let info = parse_png(&png).expect("should parse gray+alpha");
        assert_eq!(info.colors, 1); // grayscale after alpha removal
        assert!(info.smask.is_some());

        let mut decoder = ZlibDecoder::new(info.idat_data.as_slice());
        let mut color = Vec::new();
        decoder.read_to_end(&mut color).unwrap();
        assert_eq!(color, vec![0, 100, 50]);

        let mut decoder = ZlibDecoder::new(info.smask.as_ref().unwrap().as_slice());
        let mut alpha = Vec::new();
        decoder.read_to_end(&mut alpha).unwrap();
        assert_eq!(alpha, vec![0, 200, 100]);
    }

    #[test]
    fn test_parse_png_indexed() {
        // 2x1 indexed image with 2-color palette
        let palette = vec![255, 0, 0, 0, 0, 255]; // red, blue
        let indices = vec![0, 1]; // pixel 0 = red, pixel 1 = blue
        let png = build_indexed_png(2, 1, &palette, &indices);
        let info = parse_png(&png).expect("should parse indexed");
        assert_eq!(info.colors, 3); // presented as RGB via palette
        assert!(info.palette.is_some());
        assert_eq!(info.palette.as_ref().unwrap(), &palette);
    }

    #[test]
    fn test_parse_png_invalid_signature() {
        assert!(parse_png(b"not a png").is_none());
        assert!(parse_png(&[]).is_none());
    }

    #[test]
    fn when_a_png_is_interlaced_it_is_not_embedded() {
        let pixels = vec![0, 128, 255];
        let mut png = build_png(3, 1, 8, 0, &pixels);
        assert!(parse_png(&png).is_some());
        png[28] = 1;
        assert!(parse_png(&png).is_none());
    }

    #[test]
    fn when_a_png_chunk_length_runs_past_the_end_the_chunk_is_ignored() {
        let mut png = build_png(3, 1, 8, 0, &[0, 128, 255]);
        let iend = png.len() - 12;
        png[iend..iend + 4].copy_from_slice(&u32::MAX.to_be_bytes());
        assert!(parse_png(&png).is_some());
    }

    #[test]
    fn test_parse_png_no_idat() {
        let mut png = Vec::new();
        png.extend_from_slice(&PNG_SIGNATURE);
        // IHDR only, no IDAT
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.extend_from_slice(&2u32.to_be_bytes());
        ihdr.push(8);
        ihdr.push(2); // RGB
        ihdr.extend_from_slice(&[0, 0, 0]);
        write_png_chunk(&mut png, b"IHDR", &ihdr);
        write_png_chunk(&mut png, b"IEND", &[]);
        assert!(parse_png(&png).is_none());
    }

    #[test]
    fn test_embedded_image_num_objects_jpeg() {
        let img = EmbeddedImage {
            width: 10,
            height: 10,
            format: ImageFormat::Jpeg {
                data: vec![],
                components: 3,
            },
        };
        assert_eq!(img.num_pdf_objects(), 1);
    }

    #[test]
    fn test_embedded_image_num_objects_png_no_alpha() {
        let img = EmbeddedImage {
            width: 10,
            height: 10,
            format: ImageFormat::Png {
                idat_data: vec![],
                bit_depth: 8,
                colors: 3,
                palette: None,
                smask: None,
                smask_bit_depth: 8,
                color_key: None,
            },
        };
        assert_eq!(img.num_pdf_objects(), 1);
    }

    #[test]
    fn test_embedded_image_num_objects_png_with_alpha() {
        let img = EmbeddedImage {
            width: 10,
            height: 10,
            format: ImageFormat::Png {
                idat_data: vec![],
                bit_depth: 8,
                colors: 3,
                palette: None,
                smask: Some(vec![1, 2, 3]),
                smask_bit_depth: 8,
                color_key: None,
            },
        };
        assert_eq!(img.num_pdf_objects(), 2);
    }

    #[test]
    fn test_paeth_predictor() {
        // Standard cases from the PNG specification.
        // Paeth(a, b, c): p = a + b - c
        assert_eq!(paeth_predictor(0, 0, 0), 0);
        // a=10, b=20, c=15: p=15, pa=5, pb=5, pc=0 → c (pc smallest)
        assert_eq!(paeth_predictor(10, 20, 15), 15);
        // a=10, b=10, c=10: p=10, pa=0, pb=0, pc=0 → a (pa<=pb and pa<=pc)
        assert_eq!(paeth_predictor(10, 10, 10), 10);
    }

    #[test]
    fn test_render_songs_with_warnings_empty_slice() {
        let songs: Vec<chordsketch_chordpro::ast::Song> = Vec::new();
        let result = render_songs_with_warnings(&songs, 0, &Config::defaults());
        // Should not panic and should return empty output.
        assert!(result.output.is_empty());
    }
}

#[cfg(test)]
mod info_title_tests {
    use super::*;

    #[test]
    fn pdf_title_hex_string_encodes_ascii_with_bom() {
        assert_eq!(pdf_title_hex_string("AB"), "<FEFF00410042>");
    }

    #[test]
    fn pdf_title_hex_string_encodes_bmp_codepoints() {
        // U+65E5 日 + U+672C 本 → UTF-16BE 65E5 672C
        assert_eq!(pdf_title_hex_string("日本"), "<FEFF65E5672C>");
    }

    #[test]
    fn pdf_title_hex_string_encodes_supplementary_plane_with_surrogate_pair() {
        // U+1F3B5 🎵 → high surrogate D83C, low surrogate DFB5
        assert_eq!(pdf_title_hex_string("🎵"), "<FEFFD83CDFB5>");
    }

    #[test]
    fn render_song_emits_info_title_for_titled_song() {
        let input = "{title: Hello}\n\nHello world\n";
        let song = chordsketch_chordpro::parse(input).expect("parse");
        let pdf = render_song(&song);
        let s = String::from_utf8_lossy(&pdf);
        // /Info reference in trailer.
        assert!(
            s.contains("/Info "),
            "trailer should reference /Info when {{title}} is set; got: {s}"
        );
        // /Title hex literal with UTF-16BE BOM + ASCII codepoints of "Hello".
        // The hex case is pinned uppercase by `pdf_title_hex_string`'s
        // `{cp:04X}` formatter; if that ever changes, this assertion will
        // fail loudly rather than drift silently.
        assert!(
            s.contains("<FEFF00480065006C006C006F>"),
            "PDF should contain UTF-16BE-encoded title bytes; got: {s}"
        );
    }

    #[test]
    fn set_doc_title_caps_oversized_input() {
        let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
        // Build a title 100x larger than the cap.
        let big = "A".repeat(PdfDocument::MAX_TITLE_CHARS * 100);
        doc.set_doc_title(Some(&big));
        let stored = doc.doc_title.expect("title should be stored");
        assert_eq!(
            stored.chars().count(),
            PdfDocument::MAX_TITLE_CHARS,
            "oversized title must be truncated to MAX_TITLE_CHARS"
        );
        // Hex output is bounded too: 5 (BOM literal) + 4*N + 1 (closing >).
        let hex = pdf_title_hex_string(&stored);
        let expected_max = 5 + 4 * PdfDocument::MAX_TITLE_CHARS + 1;
        assert!(
            hex.len() <= expected_max,
            "hex literal must be bounded; got {} bytes, max {expected_max}",
            hex.len()
        );
    }

    #[test]
    fn set_doc_title_passes_through_at_cap_and_truncates_one_over() {
        let mut at_cap = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
        at_cap.set_doc_title(Some(&"A".repeat(PdfDocument::MAX_TITLE_CHARS)));
        assert_eq!(
            at_cap.doc_title.as_deref().map(|s| s.chars().count()),
            Some(PdfDocument::MAX_TITLE_CHARS),
            "input exactly at cap must pass through unchanged"
        );

        let mut over_cap = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
        over_cap.set_doc_title(Some(&"A".repeat(PdfDocument::MAX_TITLE_CHARS + 1)));
        assert_eq!(
            over_cap.doc_title.as_deref().map(|s| s.chars().count()),
            Some(PdfDocument::MAX_TITLE_CHARS),
            "input one char over cap must truncate"
        );
    }

    #[test]
    fn set_doc_title_truncates_at_char_boundary_for_multibyte_input() {
        let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
        // Each '日' is 3 bytes in UTF-8 but counts as 1 char.
        let big: String = "日".repeat(PdfDocument::MAX_TITLE_CHARS + 50);
        doc.set_doc_title(Some(&big));
        let stored = doc.doc_title.expect("title should be stored");
        assert_eq!(stored.chars().count(), PdfDocument::MAX_TITLE_CHARS);
        // The truncation must not split a multi-byte codepoint.
        assert!(
            stored.is_char_boundary(stored.len()),
            "truncation produced an invalid UTF-8 boundary"
        );
    }

    #[test]
    fn set_doc_title_trims_leading_and_trailing_whitespace() {
        let mut doc = PdfDocument::with_margins(10.0, 10.0, 10.0, 10.0);
        doc.set_doc_title(Some("   Hello World   "));
        assert_eq!(doc.doc_title.as_deref(), Some("Hello World"));
    }

    #[test]
    fn render_song_omits_info_when_title_missing() {
        let input = "Just a lyric line\n";
        let song = chordsketch_chordpro::parse(input).expect("parse");
        let pdf = render_song(&song);
        let s = String::from_utf8_lossy(&pdf);
        assert!(
            !s.contains("/Info "),
            "no /Info should be emitted when {{title}} is absent"
        );
        assert!(
            !s.contains("/Title "),
            "no /Title should be emitted when {{title}} is absent"
        );
    }

    #[test]
    fn render_song_omits_info_for_whitespace_only_title() {
        let input = "{title:    }\n\nbody\n";
        let song = chordsketch_chordpro::parse(input).expect("parse");
        let pdf = render_song(&song);
        let s = String::from_utf8_lossy(&pdf);
        assert!(
            !s.contains("/Info "),
            "whitespace-only title must normalise to no /Info"
        );
    }

    #[test]
    fn render_songs_omits_info_for_multi_song_output() {
        // Two songs trigger the multi-song TOC path. There is no songbook
        // abstraction, so /Info must NOT default to the first song's title.
        let input = "{title: One}\n\nfirst body\n\n{new_song}\n{title: Two}\n\nsecond body\n";
        let songs = chordsketch_chordpro::parse_multi(input).expect("parse_multi");
        assert!(songs.len() >= 2, "expected multi-song parse");
        let pdf = render_songs(&songs);
        let s = String::from_utf8_lossy(&pdf);
        assert!(
            !s.contains("/Info "),
            "multi-song render must not emit /Info; got trailer fragment: {s}"
        );
    }
}

#[cfg(test)]
mod png_transparency_tests;

#[cfg(test)]
mod configured_transpose_tests {
    use super::*;

    #[test]
    fn configured_transpose_renders_like_the_same_transpose_argument() {
        let song = chordsketch_chordpro::parse("{key: C}\n[C]La").unwrap();
        let configured = Config::defaults()
            .with_define("settings.transpose=2")
            .unwrap();
        assert_eq!(
            render_song_with_transpose(&song, 0, &configured),
            render_song_with_transpose(&song, 2, &Config::defaults())
        );
    }

    #[test]
    fn configured_transpose_moves_the_diagram_titles_with_the_chords() {
        let song = chordsketch_chordpro::parse("{diagrams}\n[C]La [G]la").unwrap();
        let configured = Config::defaults()
            .with_define("settings.transpose=1")
            .unwrap();
        assert_eq!(
            render_song_with_transpose(&song, 0, &configured),
            render_song_with_transpose(&song, 1, &Config::defaults())
        );
    }
}
