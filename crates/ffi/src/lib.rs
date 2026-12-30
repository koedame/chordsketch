//! UniFFI bindings for ChordSketch.
//!
//! Exposes ChordPro parsing and rendering (text, HTML, PDF) to Python,
//! Swift, Kotlin, and Ruby via [UniFFI](https://mozilla.github.io/uniffi-rs/).

use chordsketch_chordpro::RenderResult;
use chordsketch_chordpro::binding_error::{self, BindingError, ErrorCode};
use chordsketch_chordpro::internal::render_result::render_lenient;

// WORKAROUND: `uniffi::include_scaffolding!` expands the UDL-derived metadata
// buffer as a `const` rather than a `static`, which trips
// `clippy::large_const_arrays` under current stable Rust. This is generated
// code from the `uniffi_macros`/`uniffi_build` pipeline that we don't author;
// reproduces identically on both uniffi 0.31.2 and 0.32.0. Upstream tracking:
// mozilla/uniffi-rs#254 ("Fix clippy for generated code"), still open with no
// released fix. Re-evaluate on every future `uniffi` version bump.
// See koedame/chordsketch#2775.
#[allow(clippy::large_const_arrays)]
mod uniffi_scaffolding {
    use super::*;

    uniffi::include_scaffolding!("chordsketch");
}
use uniffi_scaffolding::*;

/// Errors returned by the FFI layer.
///
/// The variants are the error codes every ChordSketch binding reports (see
/// [`chordsketch_chordpro::binding_error`]). `reason` is the same
/// human-readable message the WebAssembly and Node.js bindings put on their
/// `Error`; its wording may change between releases.
#[derive(Debug, thiserror::Error)]
pub enum ChordSketchError {
    /// An argument has a value the call does not accept.
    #[error("{reason}")]
    InvalidArgument {
        /// Description of the rejected argument.
        reason: String,
    },
    /// The configuration is neither a preset name nor valid RRJSON.
    #[error("{reason}")]
    InvalidConfig {
        /// Human-readable description of why the config is invalid.
        reason: String,
    },
    /// The instrument name is not supported.
    #[error("{reason}")]
    UnknownInstrument {
        /// Description naming the rejected instrument.
        reason: String,
    },
    /// The input could not be parsed, converted, or rendered to the target
    /// format.
    #[error("{reason}")]
    ConversionFailed {
        /// Parser, converter, or renderer diagnostic.
        reason: String,
    },
}

impl From<BindingError> for ChordSketchError {
    fn from(error: BindingError) -> Self {
        let reason = error.message;
        match error.code {
            ErrorCode::InvalidArgument => Self::InvalidArgument { reason },
            ErrorCode::InvalidConfig => Self::InvalidConfig { reason },
            ErrorCode::UnknownInstrument => Self::UnknownInstrument { reason },
            ErrorCode::ConversionFailed => Self::ConversionFailed { reason },
        }
    }
}

/// Options of the render and parse functions. Every field left out selects the
/// default.
#[derive(Clone, Debug, Default)]
pub struct RenderOptions {
    /// Configuration preset name (e.g. `"guitar"`, `"ukulele"`) or an inline
    /// RRJSON configuration string.
    pub config: Option<String>,
    /// Semitone transposition offset applied on top of any in-file
    /// `{transpose}` directive. Defaults to 0.
    pub transpose: Option<i8>,
}

/// Options of [`chord_diagram_svg`].
#[derive(Clone, Debug, Default)]
pub struct ChordDiagramOptions {
    /// Song-level voicings, consulted before the built-in database.
    pub defines: Vec<ChordDefine>,
    /// `"vertical"` (default) or `"horizontal"`, case-insensitive.
    pub orientation: Option<String>,
    /// Render the smaller diagram.
    pub compact: bool,
}

/// Options of [`diagram_pitches`].
#[derive(Clone, Debug, Default)]
pub struct DiagramPitchesOptions {
    /// Song-level voicings, consulted before the built-in database.
    pub defines: Vec<ChordDefine>,
}

/// Resolve the configuration and transposition of a [`RenderOptions`].
fn resolve_options(
    options: Option<RenderOptions>,
) -> Result<(chordsketch_chordpro::config::Config, i8), ChordSketchError> {
    let options = options.unwrap_or_default();
    let config = binding_error::resolve_config(options.config.as_deref())?;
    Ok((config, options.transpose.unwrap_or(0)))
}

fn define_pairs(defines: Vec<ChordDefine>) -> Vec<(String, String)> {
    defines.into_iter().map(|d| (d.name, d.raw)).collect()
}

fn core_options(
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
) -> chordsketch_chordpro::RenderOptions {
    chordsketch_chordpro::RenderOptions::new()
        .with_transpose(transpose)
        .with_config(config.clone())
}

/// Forward each warning in a [`RenderResult`] to `eprintln!` and unwrap the output.
///
/// UniFFI-based consumers (Python, Swift, Kotlin, Ruby) receive output via their
/// language binding. Render warnings — such as transpose saturation or chorus
/// recall limits — are forwarded to the platform's standard error stream
/// (`sys.stderr` in Python, `NSLog`/`stderr` in Swift, `System.err` in Kotlin,
/// `$stderr` in Ruby). This matches the NAPI binding's pattern. See #1541.
fn flush_warnings<T>(result: RenderResult<T>) -> T {
    result.forward_warnings(|w| eprintln!("{w}"))
}

/// Parse ChordPro input and render as plain text.
///
/// The lenient parser produces a best-effort result even when the input
/// contains errors: a line it cannot read is left out of the output. Parse and
/// render warnings are forwarded to stderr; [`render_text_with_warnings`] returns them instead.
///
/// `options.transpose` accepts the full `i8` range. If the combined offset
/// (option plus in-file directive) saturates it, the offset is clamped and a
/// warning is emitted.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse and render errors"]
pub fn render_text(
    input: String,
    options: Option<RenderOptions>,
) -> Result<String, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    Ok(flush_warnings(render_lenient(&input, |songs| {
        chordsketch_render_text::render_songs(songs, &core_options(&config, transpose))
    })))
}

/// Parse ChordPro input and render as an HTML document.
///
/// The lenient parser produces a best-effort result even when the input
/// contains errors: a line it cannot read is left out of the output. Parse and
/// render warnings are forwarded to stderr; [`render_html_with_warnings`] returns them instead.
///
/// `options.transpose` accepts the full `i8` range. If the combined offset
/// (option plus in-file directive) saturates it, the offset is clamped and a
/// warning is emitted.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse and render errors"]
pub fn render_html(
    input: String,
    options: Option<RenderOptions>,
) -> Result<String, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    Ok(flush_warnings(render_lenient(&input, |songs| {
        chordsketch_render_html::render_songs(songs, &core_options(&config, transpose))
    })))
}

/// Parse ChordPro input and render as a PDF document.
///
/// The lenient parser produces a best-effort result even when the input
/// contains errors: a line it cannot read is left out of the output. Parse and
/// render warnings are forwarded to stderr; [`render_pdf_with_warnings`] returns them instead.
///
/// `options.transpose` accepts the full `i8` range. If the combined offset
/// (option plus in-file directive) saturates it, the offset is clamped and a
/// warning is emitted.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse and render errors"]
pub fn render_pdf(
    input: String,
    options: Option<RenderOptions>,
) -> Result<Vec<u8>, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    Ok(flush_warnings(render_lenient(&input, |songs| {
        chordsketch_render_pdf::render_songs(songs, &core_options(&config, transpose))
    })))
}

/// Parse ChordPro input and render as a body-only HTML fragment.
///
/// The returned string is just the `<article class="song">...</article>`
/// markup, for hosts that supply their own document envelope. Pair with
/// [`render_html_css`] to obtain the matching stylesheet.
///
/// The lenient parser produces a best-effort result even when the input
/// contains errors: a line it cannot read is left out of the output. Parse and
/// render warnings are forwarded to stderr; [`render_html_body_with_warnings`] returns them instead.
///
/// `options.transpose` accepts the full `i8` range. If the combined offset
/// (option plus in-file directive) saturates it, the offset is clamped and a
/// warning is emitted.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse and render errors"]
pub fn render_html_body(
    input: String,
    options: Option<RenderOptions>,
) -> Result<String, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    Ok(flush_warnings(render_lenient(&input, |songs| {
        chordsketch_render_html::render_songs_body(songs, &core_options(&config, transpose))
    })))
}

/// One warning raised while parsing, rendering or converting.
///
/// `kind` is the stable kind name shared by every binding; `line` and
/// `column` are one-based and present when the warning belongs to one
/// place in the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChordSketchWarning {
    pub kind: String,
    pub message: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

impl From<chordsketch_chordpro::warning::Warning> for ChordSketchWarning {
    fn from(warning: chordsketch_chordpro::warning::Warning) -> Self {
        Self {
            kind: warning.kind.as_str().to_string(),
            line: warning
                .position
                .map(|p| u32::try_from(p.line).unwrap_or(u32::MAX)),
            column: warning
                .position
                .map(|p| u32::try_from(p.column).unwrap_or(u32::MAX)),
            message: warning.message,
        }
    }
}

fn binding_warnings(
    warnings: Vec<chordsketch_chordpro::warning::Warning>,
) -> Vec<ChordSketchWarning> {
    warnings.into_iter().map(ChordSketchWarning::from).collect()
}

/// Structured render result for text / HTML output.
///
/// Returned by the `*_with_warnings` render functions; the plain render
/// functions forward warnings to stderr instead, which UniFFI-based consumers
/// (Python, Swift, Kotlin, Ruby) cannot capture structurally.
#[derive(Debug)]
pub struct TextRenderWithWarnings {
    /// Rendered text / HTML output.
    pub output: String,
    /// Warnings captured during the render pass.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Structured render result for PDF output.
///
/// See [`TextRenderWithWarnings`] for the warnings contract.
#[derive(Debug)]
pub struct PdfRenderWithWarnings {
    /// Rendered PDF byte stream.
    pub output: Vec<u8>,
    /// Warnings captured during the render pass.
    pub warnings: Vec<ChordSketchWarning>,
}

/// [`render_text`] together with the warnings, which are returned instead of
/// being forwarded to stderr.
#[must_use = "callers must handle parse and render errors"]
pub fn render_text_with_warnings(
    input: String,
    options: Option<RenderOptions>,
) -> Result<TextRenderWithWarnings, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    let result = render_lenient(&input, |songs| {
        chordsketch_render_text::render_songs(songs, &core_options(&config, transpose))
    });
    Ok(TextRenderWithWarnings {
        output: result.output,
        warnings: binding_warnings(result.warnings),
    })
}

/// [`render_html`] together with the warnings.
#[must_use = "callers must handle parse and render errors"]
pub fn render_html_with_warnings(
    input: String,
    options: Option<RenderOptions>,
) -> Result<TextRenderWithWarnings, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    let result = render_lenient(&input, |songs| {
        chordsketch_render_html::render_songs(songs, &core_options(&config, transpose))
    });
    Ok(TextRenderWithWarnings {
        output: result.output,
        warnings: binding_warnings(result.warnings),
    })
}

/// [`render_pdf`] together with the warnings.
#[must_use = "callers must handle parse and render errors"]
pub fn render_pdf_with_warnings(
    input: String,
    options: Option<RenderOptions>,
) -> Result<PdfRenderWithWarnings, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    let result = render_lenient(&input, |songs| {
        chordsketch_render_pdf::render_songs(songs, &core_options(&config, transpose))
    });
    Ok(PdfRenderWithWarnings {
        output: result.output,
        warnings: binding_warnings(result.warnings),
    })
}

/// [`render_html_body`] together with the warnings.
#[must_use = "callers must handle parse and render errors"]
pub fn render_html_body_with_warnings(
    input: String,
    options: Option<RenderOptions>,
) -> Result<TextRenderWithWarnings, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    let result = render_lenient(&input, |songs| {
        chordsketch_render_html::render_songs_body(songs, &core_options(&config, transpose))
    });
    Ok(TextRenderWithWarnings {
        output: result.output,
        warnings: binding_warnings(result.warnings),
    })
}

/// Returns the chord-over-lyrics CSS that [`render_html`] embeds inside
/// `<style>`. When `settings.wraplines` of the configuration is false, the
/// `.line` rule emits `flex-wrap: nowrap` so chord/lyric runs keep the source
/// line structure. `options.transpose` has no effect.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle render errors"]
pub fn render_html_css(options: Option<RenderOptions>) -> Result<String, ChordSketchError> {
    let (config, _) = resolve_options(options)?;
    Ok(chordsketch_render_html::css(&config))
}

/// Result of [`parse_chordpro_with_warnings`].
#[derive(Debug)]
pub struct ParseChordproResult {
    /// The AST document as a JSON string.
    pub ast: String,
    /// Warnings of the parse.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Parse ChordPro input into the AST document, as a JSON string:
/// `{"formatVersion":1,"songs":[...]}` with one song per `{new_song}`
/// section.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse errors"]
pub fn parse_chordpro(
    input: String,
    options: Option<RenderOptions>,
) -> Result<String, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    Ok(chordsketch_chordpro::json::parse_to_json(&input, &config, transpose).json)
}

/// [`parse_chordpro`] together with the warnings of the parse.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidConfig`] when `options.config` cannot be
/// resolved.
#[must_use = "callers must handle parse errors"]
pub fn parse_chordpro_with_warnings(
    input: String,
    options: Option<RenderOptions>,
) -> Result<ParseChordproResult, ChordSketchError> {
    let (config, transpose) = resolve_options(options)?;
    let parsed = chordsketch_chordpro::json::parse_to_json(&input, &config, transpose);
    Ok(ParseChordproResult {
        ast: parsed.json,
        warnings: binding_warnings(parsed.warnings),
    })
}

/// A single validation issue reported by [`validate`].
///
/// Mirrors the NAPI binding's `ValidationError` (#1990) and the UDL
/// dictionary of the same name in `chordsketch.udl`. Line and column are
/// one-based; `u32` matches the `u32` declaration in the UDL, which is
/// what every target language (Python / Kotlin / Swift / Ruby) sees.
#[derive(Debug)]
pub struct ValidationError {
    /// One-based line number where the issue was detected.
    pub line: u32,
    /// One-based column number where the issue was detected.
    pub column: u32,
    /// Human-readable description of the issue.
    pub message: String,
}

/// Validate ChordPro input and return any parse errors as structured
/// records. Returns an empty list if the input is valid.
#[must_use]
pub fn validate(input: String) -> Vec<ValidationError> {
    let result = chordsketch_chordpro::parse_multi_lenient(&input);
    result
        .results
        .into_iter()
        .flat_map(|r| r.errors.into_iter())
        .map(|e| ValidationError {
            // `line()` / `column()` are `usize`; clamp overflow at
            // `u32::MAX` so we never panic on conversion. A source long
            // enough to exceed `u32::MAX` lines is orders of magnitude
            // beyond any realistic song file.
            line: u32::try_from(e.line()).unwrap_or(u32::MAX),
            column: u32::try_from(e.column()).unwrap_or(u32::MAX),
            message: e.message,
        })
        .collect()
}

/// Return the ChordSketch library version.
#[must_use]
pub fn version() -> String {
    chordsketch_chordpro::version().to_string()
}

/// Constituent pitches of a chord as MIDI note numbers, for driving an
/// audio synth (#2650). Mirrors the wasm `chordPitches` and NAPI
/// `chordPitches` exports.
///
/// Returns ascending, de-duplicated MIDI note numbers describing a block
/// voicing (root, third, fifth, plus any extension / altered / added
/// tones, with a slash bass dropped one octave below the root), or `None`
/// when `chord` is not parseable as a chord.
#[must_use]
pub fn chord_pitches(chord: String) -> Option<Vec<u8>> {
    chordsketch_chordpro::chord_pitches(&chord)
}

/// MIDI note numbers **sounded** by the chord diagram drawn for
/// `(chord, instrument)` — for auditioning a diagram as exactly the shape it
/// depicts, rather than the instrument-agnostic block voicing
/// [`chord_pitches`] returns from the chord *name* (#2736). Mirrors the wasm
/// `diagramPitches` and NAPI `diagramPitches` exports.
///
/// Fretted instruments (`"guitar"`, `"ukulele"` / `"uke"`, `"charango"`) return one pitch
/// per non-muted string in string (strum) order, keeping octave doublings;
/// keyboard instruments (`"piano"`, `"keyboard"`, `"keys"`) return the
/// highlighted keys. `options.defines` is the same list [`chord_diagram_svg`]
/// consults (ignored for keyboard, matching the SVG path).
///
/// The accepted instrument set is the core's
/// [`chordsketch_chordpro::diagram_instrument`] set, shared with
/// [`chord_diagram_svg`], so the audio surface never
/// sounds an instrument that has no drawable diagram on the same binding.
/// Returns `Ok(None)` when no diagram is available for the chord.
///
/// # Errors
///
/// Returns [`ChordSketchError::UnknownInstrument`] when `instrument` is not
/// one of the supported values.
#[must_use = "callers must handle the unknown-instrument error"]
pub fn diagram_pitches(
    chord: String,
    instrument: String,
    options: Option<DiagramPitchesOptions>,
) -> Result<Option<Vec<u8>>, ChordSketchError> {
    let defines_pairs = define_pairs(options.unwrap_or_default().defines);
    Ok(
        chordsketch_chordpro::diagram_instrument::pitches(&chord, &instrument, &defines_pairs)
            .map_err(BindingError::from)?,
    )
}

/// One staff-placed chord tone returned by [`chord_staff_notes`].
///
/// Mirrors the wasm `StaffNote` interface and the NAPI `StaffNote` object,
/// and the `StaffNote` dictionary in `chordsketch.udl`. The `letter` field
/// carries a single `A`–`G` character as a string (the UDL has no `char`
/// type).
#[derive(Clone, Debug)]
pub struct StaffNote {
    /// Note letter the tone is spelled on, `"A"`–`"G"`.
    pub letter: String,
    /// Signed accidental semitone offset: `-1` flat … `2` double-sharp, and
    /// `±3` for an enharmonically-extreme root (e.g. `Cbdim7`); consumers must
    /// handle the full `-3..=3` range.
    pub accidental: i8,
    /// Scientific-pitch-notation octave (middle C = C4).
    pub octave: i8,
    /// Absolute MIDI note number, consistent with the spelling.
    pub midi: u8,
}

/// Constituent tones of a chord spelled for staff notation — note letter,
/// signed accidental, octave, and MIDI — for drawing the chord on a
/// five-line staff (#2695). Mirrors the wasm `chordStaffNotes` and NAPI
/// `chordStaffNotes` exports.
///
/// Returns the tones ascending by pitch (a slash bass sorts first), or
/// `None` when `chord` is not parseable as a chord. Each tone is spelled
/// diatonically from the chord's structure (e.g. `Ebm7` → E♭ G♭ B♭ D♭, not
/// D♯ F♯ A♯ C♯).
#[must_use]
pub fn chord_staff_notes(chord: String) -> Option<Vec<StaffNote>> {
    chordsketch_chordpro::chord_staff_notes(&chord).map(|notes| {
        notes
            .into_iter()
            .map(|n| StaffNote {
                letter: n.letter.to_string(),
                accidental: n.accidental,
                octave: n.octave,
                midi: n.midi,
            })
            .collect()
    })
}

/// Ascending one-octave scale of a musical key as MIDI note numbers, for
/// auditioning the key by ear — the movable-do "do re mi fa sol la ti do"
/// (#2658). Mirrors the wasm `keyScalePitches` and NAPI `keyScalePitches`
/// exports.
///
/// `key` is a ChordPro `{key}` value (`"C"`, `"Am"`, `"Bb"`, `"F#m"`, …).
/// Major keys yield the major scale; minor keys the natural-minor scale.
/// Returns eight ascending MIDI note numbers (the seven scale degrees plus
/// the octave), or `None` when `key` is not parseable as a chord.
#[must_use]
pub fn key_scale_pitches(key: String) -> Option<Vec<u8>> {
    chordsketch_chordpro::key_scale_pitches(&key)
}

/// Tonic triad of a musical key as MIDI note numbers — the "do mi sol"
/// chord strummed after the scale in a key audition (#2658). Mirrors the
/// wasm `keyTonicTriad` and NAPI `keyTonicTriad` exports.
///
/// Major keys yield a major triad, minor keys a minor triad. A key is a
/// tonal centre, not a chord: the strict key grammar (issue #2665) rejects
/// an extension on a key (`"Cmaj7"`) outright rather than reducing it.
/// Returns three ascending MIDI note numbers, or `None` when `key` is not a
/// well-formed key.
#[must_use]
pub fn key_tonic_triad(key: String) -> Option<Vec<u8>> {
    chordsketch_chordpro::key_tonic_triad(&key)
}

/// Look up an SVG chord diagram for the given chord name and instrument.
///
/// `instrument` accepts (case-insensitive): `"guitar"`, `"ukulele"` (alias
/// `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`).
/// Flat spellings are normalised to sharps by the voicing-database lookup.
/// `options.defines` are consulted before the built-in voicings,
/// `options.orientation` selects the layout (horizontal is reader view: high
/// pitch on top) and `options.compact` renders the smaller diagram.
///
/// Returns `Ok(None)` when there is no voicing for this `(chord, instrument)`
/// pair.
///
/// # Errors
///
/// Returns [`ChordSketchError::UnknownInstrument`] when `instrument` is not
/// one of the supported values and [`ChordSketchError::InvalidArgument`] for
/// an unknown `options.orientation`.
#[must_use = "callers must handle the unknown-instrument error"]
pub fn chord_diagram_svg(
    chord: String,
    instrument: String,
    options: Option<ChordDiagramOptions>,
) -> Result<Option<String>, ChordSketchError> {
    use chordsketch_chordpro::chord_diagram::DiagramSize;

    let options = options.unwrap_or_default();
    let orientation = binding_error::check_orientation(options.orientation.as_deref())?;
    let size = if options.compact {
        DiagramSize::Compact
    } else {
        DiagramSize::Regular
    };
    Ok(chordsketch_chordpro::diagram_instrument::render_svg(
        &chord,
        &instrument,
        &define_pairs(options.defines),
        orientation,
        size,
    )
    .map_err(BindingError::from)?)
}

/// A single `{define: <name> <raw>}` voicing entry, consulted before the
/// built-in voicing database. `raw` is the directive body (e.g.
/// `"base-fret 1 frets 3 3 0 0 1 3"`).
#[derive(Clone, Debug)]
pub struct ChordDefine {
    /// Chord name (e.g. `"Gsus4"`, `"C#m7"`).
    pub name: String,
    /// Raw directive body — what comes after `{define: <name> `.
    pub raw: String,
}

/// Structured result for ChordPro ↔ iReal Pro conversions
/// (#2067 Phase 1).
///
/// Mirrors the WASM and NAPI `ConversionWithWarnings` shape so
/// every binding presents the same surface — `output` plus a
/// `warnings` list of [`ChordSketchWarning`] records. The kind
/// names are the same in every language the binding is consumed
/// from.
#[derive(Debug)]
pub struct ConversionWithWarnings {
    /// Converted output string.
    pub output: String,
    /// Warnings captured during conversion.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Convert a ChordPro source string into an `irealb://` URL
/// (#2067 Phase 1).
///
/// Pipeline: `parse_multi_lenient` → first parsed song →
/// [`chordsketch_convert::chordpro_to_ireal`] →
/// [`chordsketch_ireal::irealb_serialize`].
///
/// Conversion is lossy: lyrics, fonts / colours, and capo are
/// dropped (iReal has no surface for them). Each drop appears in
/// the returned `warnings` list.
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the
/// converter rejects the source as unrepresentable in iReal.
#[must_use = "callers must handle conversion errors"]
pub fn convert_chordpro_to_irealb(
    input: String,
) -> Result<ConversionWithWarnings, ChordSketchError> {
    conversion_result(chordsketch_convert::strings::chordpro_text_to_irealb(
        &input,
    ))
}

/// Map a core conversion result onto the FFI surface.
fn conversion_result(
    result: Result<
        chordsketch_convert::strings::ConvertedText,
        chordsketch_convert::ConversionError,
    >,
) -> Result<ConversionWithWarnings, ChordSketchError> {
    let converted = result.map_err(BindingError::conversion_failed)?;
    Ok(ConversionWithWarnings {
        output: converted.output,
        warnings: binding_warnings(converted.warnings),
    })
}

/// Convert an `irealb://` URL into rendered ChordPro text
/// (#2067 Phase 1).
///
/// Pipeline: [`chordsketch_ireal::parse`] →
/// [`chordsketch_convert::ireal_to_chordpro`] →
/// [`chordsketch_render_text::render_songs`].
///
/// The output is the rendered text representation of the
/// converted song, not raw ChordPro source — there is no
/// ChordPro source emitter in the workspace yet (deferred to a
/// follow-up PR). Bar boundaries (`|`) survive the conversion
/// (asserted in the per-binding tests); other surface details
/// follow `chordsketch-render-text`'s own formatting contract.
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the URL
/// is not a valid `irealb://` payload.
#[must_use = "callers must handle conversion errors"]
pub fn convert_irealb_to_chordpro_text(
    input: String,
) -> Result<ConversionWithWarnings, ChordSketchError> {
    conversion_result(chordsketch_convert::strings::irealb_to_chordpro_text(
        &input,
    ))
}

/// Render an `irealb://` URL as an iReal Pro-style SVG chart
/// (#2067 Phase 2a).
///
/// Pipeline: [`chordsketch_ireal::parse`] →
/// [`chordsketch_render_ireal::render_svg`] with the default
/// [`chordsketch_render_ireal::RenderOptions`].
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the URL
/// is not a valid `irealb://` payload. Successful renders never
/// fail — the SVG renderer is total once it has a parsed
/// [`chordsketch_ireal::IrealSong`].
#[must_use = "callers must handle conversion errors"]
pub fn render_ireal_svg(input: String) -> Result<String, ChordSketchError> {
    let ireal = chordsketch_ireal::parse(&input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_render_ireal::render_svg(
        &ireal,
        &chordsketch_render_ireal::RenderOptions::default(),
    ))
}

/// Parse an `irealb://` or `irealbook://` URL into the iReal document, as a
/// JSON string: `{"formatVersion":1,"name":..,"songs":[...]}`. Every song of
/// a collection is kept, and `name` is the playlist name or `null`.
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the input is not a
/// valid URL of either kind.
#[must_use = "callers must handle parse errors"]
pub fn parse_irealb(input: String) -> Result<String, ChordSketchError> {
    let (songs, name) =
        chordsketch_ireal::parse_collection(&input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_ireal::json::collection_to_json(
        &songs,
        name.as_deref(),
    ))
}

/// Serialize a document of the shape [`parse_irealb`] returns into a URL:
/// `irealb://` for one unnamed song, `irealbook://` otherwise. Members the
/// format does not define are ignored.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidArgument`] when `formatVersion` is
/// missing or unsupported, and [`ChordSketchError::ConversionFailed`] when
/// the input is otherwise not such a document.
#[must_use = "callers must handle serialization errors"]
pub fn serialize_irealb(input: String) -> Result<String, ChordSketchError> {
    use chordsketch_ireal::json::{DocumentError, collection_from_json};
    let (songs, name) = collection_from_json(&input).map_err(|error| match error {
        DocumentError::UnsupportedVersion { .. } => {
            BindingError::invalid_argument(error.to_string())
        }
        _ => BindingError::invalid_ast_json(error),
    })?;
    Ok(chordsketch_ireal::serialize_collection(
        &songs,
        name.as_deref(),
    ))
}

/// Render an `irealb://` URL as an iReal Pro-style PNG image
/// (#2067 Phase 2c).
///
/// Pipeline: [`chordsketch_ireal::parse`] →
/// [`chordsketch_render_ireal::png::render_png`] with the default
/// [`chordsketch_render_ireal::png::PngOptions`] (300 DPI,
/// A4-equivalent canvas).
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the URL is
/// not a valid `irealb://` payload, or when the underlying
/// rasteriser fails.
#[must_use = "callers must handle render errors"]
pub fn render_ireal_png(input: String) -> Result<Vec<u8>, ChordSketchError> {
    let ireal = chordsketch_ireal::parse(&input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_render_ireal::png::render_png(
        &ireal,
        &chordsketch_render_ireal::png::PngOptions::default(),
    )
    .map_err(|e| BindingError::render_failed("PNG", e))?)
}

/// Render an `irealb://` URL as a single-page A4 PDF document
/// (#2067 Phase 2c).
///
/// Pipeline: [`chordsketch_ireal::parse`] →
/// [`chordsketch_render_ireal::pdf::render_pdf`] with the default
/// [`chordsketch_render_ireal::pdf::PdfOptions`].
///
/// # Errors
///
/// Returns [`ChordSketchError::ConversionFailed`] when the URL is
/// not a valid `irealb://` payload, or when the underlying
/// converter fails.
#[must_use = "callers must handle render errors"]
pub fn render_ireal_pdf(input: String) -> Result<Vec<u8>, ChordSketchError> {
    let ireal = chordsketch_ireal::parse(&input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_render_ireal::pdf::render_pdf(
        &ireal,
        &chordsketch_render_ireal::pdf::PdfOptions::default(),
    )
    .map_err(|e| BindingError::render_failed("PDF", e))?)
}

/// Return the typography spans of a chord given as AST JSON, as a JSON string.
///
/// # Errors
///
/// Returns [`ChordSketchError::InvalidArgument`] when `chord_json` is not
/// valid AST-shaped JSON.
#[must_use = "callers must handle JSON-shape errors"]
pub fn chord_typography(chord_json: String) -> Result<String, ChordSketchError> {
    Ok(chordsketch_render_ireal::chord_typography_json(&chord_json)
        .map_err(|e| BindingError::invalid_argument(format!("invalid chord JSON: {e}")))?)
}

/// A single directive-catalog entry returned by [`list_directives`].
#[derive(Clone, Debug)]
pub struct DirectiveInfo {
    /// Canonical directive name.
    pub name: String,
    /// Recognised aliases.
    pub aliases: Vec<String>,
    /// `"none"`, `"freeform"` or `"enum"`.
    pub value_kind: String,
    /// Allowed values when `value_kind` is `"enum"`; empty otherwise.
    pub values: Vec<String>,
    /// One-line summary of the directive.
    pub summary: String,
}

/// Return the ChordPro directive catalog.
#[must_use]
pub fn list_directives() -> Vec<DirectiveInfo> {
    chordsketch_chordpro::directive_catalog::directives()
        .iter()
        .map(|d| DirectiveInfo {
            name: d.name.to_string(),
            aliases: d.aliases.iter().map(|a| (*a).to_string()).collect(),
            value_kind: d.value.name().to_string(),
            values: d.value.values().iter().map(|v| (*v).to_string()).collect(),
            summary: d.summary.to_string(),
        })
        .collect()
}

/// Return the allowed values of an enum-valued directive (alias-aware), or
/// `None` for other directives and unknown names.
#[must_use]
pub fn directive_value_options(name: String) -> Option<Vec<String>> {
    chordsketch_chordpro::directive_catalog::directive_value_options(&name)
        .map(|values| values.iter().map(|v| (*v).to_string()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINIMAL_INPUT: &str = "{title: Test}\n[C]Hello";

    #[test]
    fn test_render_text() {
        let result = render_text(MINIMAL_INPUT.to_string(), None);
        assert!(result.is_ok());
        let text = result.unwrap();
        assert!(text.contains("Test"));
        assert!(text.contains("Hello"));
    }

    #[test]
    fn test_render_html() {
        let result = render_html(MINIMAL_INPUT.to_string(), None);
        assert!(result.is_ok());
        let html = result.unwrap();
        assert!(html.contains("Test"));
    }

    #[test]
    fn test_render_pdf() {
        let result = render_pdf(MINIMAL_INPUT.to_string(), None);
        assert!(result.is_ok());
        let bytes = result.unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn test_render_with_transpose() {
        let result = render_text(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                transpose: Some(2),
                ..RenderOptions::default()
            }),
        );
        assert!(result.is_ok());
    }

    #[test]
    fn test_render_with_preset_config() {
        let result = render_text(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                config: Some("guitar".to_string()),
                ..RenderOptions::default()
            }),
        );
        assert!(result.is_ok());
    }

    #[test]
    fn test_render_with_rrjson_config() {
        let result = render_text(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                config: Some(r#"{ "settings": { "transpose": 2 } }"#.to_string()),
                ..RenderOptions::default()
            }),
        );
        assert!(result.is_ok());
    }

    #[test]
    fn test_invalid_config() {
        let result = render_text(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                config: Some("{ invalid rrjson !!!".to_string()),
                ..RenderOptions::default()
            }),
        );
        assert!(result.is_err());
        match result.unwrap_err() {
            ChordSketchError::InvalidConfig { reason } => {
                assert!(!reason.is_empty());
            }
            other => panic!("expected InvalidConfig, got {other:?}"),
        }
    }

    #[test]
    fn test_validate_valid_input() {
        let errors = validate(MINIMAL_INPUT.to_string());
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_returns_errors_for_bad_input() {
        // An unclosed chord bracket is always a parse error, even in lenient mode.
        let errors = validate("{title: Test}\n[G".to_string());
        assert!(
            !errors.is_empty(),
            "unclosed chord should produce a parse error"
        );
        assert!(
            errors[0].message.contains("unclosed"),
            "error message should mention 'unclosed', got: {}",
            errors[0].message
        );
        assert!(errors[0].line >= 1, "line should be one-based");
        assert!(errors[0].column >= 1, "column should be one-based");
    }

    #[test]
    fn test_version() {
        let v = version();
        assert!(!v.is_empty());
    }

    #[test]
    fn test_chord_diagram_svg_known_guitar() {
        let svg = chord_diagram_svg("Am".to_string(), "guitar".to_string(), None).unwrap();
        let svg = svg.expect("Am should be in the built-in guitar voicing database");
        assert!(svg.contains("<svg"), "expected inline SVG, got: {svg}");
        assert!(svg.contains("Am"));
    }

    #[test]
    fn test_chord_diagram_svg_known_piano() {
        let svg = chord_diagram_svg("C".to_string(), "piano".to_string(), None).unwrap();
        let svg = svg.expect("C should be in the built-in piano voicing database");
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_chord_diagram_svg_unknown_chord_returns_none() {
        // A chord name the database has no voicing for must return
        // `Ok(None)` rather than an error — hosts pattern-match on
        // the optional to render a "chord not found" fallback.
        let svg = chord_diagram_svg("ZZZ7sus4".to_string(), "guitar".to_string(), None).unwrap();
        assert!(svg.is_none());
    }

    #[test]
    fn test_chord_diagram_svg_unknown_instrument_errors() {
        let err = chord_diagram_svg("C".to_string(), "theremin".to_string(), None)
            .expect_err("unsupported instrument should reject");
        match err {
            ChordSketchError::UnknownInstrument { reason } => {
                assert!(reason.contains("theremin"), "unexpected reason: {reason}");
            }
            _ => panic!("expected UnknownInstrument, got: {err:?}"),
        }
    }

    #[test]
    fn test_chord_diagram_svg_instrument_aliases() {
        // `"uke"` should route through the same path as `"ukulele"`.
        let svg = chord_diagram_svg("Am".to_string(), "uke".to_string(), None).unwrap();
        assert!(svg.is_some());
        // `"keyboard"` should route through the piano branch.
        let svg = chord_diagram_svg("C".to_string(), "keyboard".to_string(), None).unwrap();
        assert!(svg.is_some());
    }

    fn oriented(orientation: &str) -> ChordDiagramOptions {
        ChordDiagramOptions {
            orientation: Some(orientation.to_string()),
            ..ChordDiagramOptions::default()
        }
    }

    #[test]
    fn chord_diagram_svg_orientation_horizontal_emits_horizontal_class() {
        let svg = chord_diagram_svg(
            "Am".to_string(),
            "guitar".to_string(),
            Some(oriented("horizontal")),
        )
        .unwrap()
        .expect("Am voicing should exist for guitar");
        assert!(
            svg.contains("chord-diagram-horizontal"),
            "expected horizontal-mode class marker; got: {svg}"
        );
    }

    #[test]
    fn chord_diagram_svg_orientation_defaults_to_vertical() {
        let default = chord_diagram_svg("Am".to_string(), "guitar".to_string(), None)
            .unwrap()
            .unwrap();
        let vertical = chord_diagram_svg(
            "Am".to_string(),
            "guitar".to_string(),
            Some(oriented("vertical")),
        )
        .unwrap()
        .unwrap();
        assert_eq!(default, vertical);
    }

    #[test]
    fn chord_diagram_svg_unknown_orientation_errors() {
        let result = chord_diagram_svg(
            "Am".to_string(),
            "guitar".to_string(),
            Some(oriented("nonsense")),
        );
        assert!(
            matches!(result, Err(ChordSketchError::InvalidArgument { .. })),
            "expected InvalidArgument; got {result:?}"
        );
    }

    #[test]
    fn chord_diagram_svg_compact_differs_from_regular() {
        let regular = chord_diagram_svg("Am".to_string(), "guitar".to_string(), None).unwrap();
        let compact = chord_diagram_svg(
            "Am".to_string(),
            "guitar".to_string(),
            Some(ChordDiagramOptions {
                compact: true,
                ..ChordDiagramOptions::default()
            }),
        )
        .unwrap();
        assert!(compact.is_some());
        assert_ne!(regular, compact);
    }

    #[test]
    fn parse_chordpro_returns_the_ast_and_the_transposed_key() {
        let options = RenderOptions {
            transpose: Some(2),
            ..RenderOptions::default()
        };
        let result = parse_chordpro_with_warnings(
            "{key: C}\n{capo: 99}\n[C]Hi".to_string(),
            Some(options.clone()),
        )
        .unwrap();
        assert!(result.ast.contains("\"transposedKey\":\"D major\""));
        assert!(result.warnings.iter().any(|w| w.kind == "invalid-capo"));
        assert_eq!(
            parse_chordpro("{key: C}\n{capo: 99}\n[C]Hi".to_string(), Some(options)).unwrap(),
            result.ast
        );
    }

    #[test]
    fn chord_typography_returns_spans_and_rejects_bad_json() {
        let chord = r#"{"root":{"note":"C","accidental":"natural"},"quality":{"kind":"minor7"},"bass":null}"#;
        assert!(
            chord_typography(chord.to_string())
                .unwrap()
                .starts_with("{\"formatVersion\":1,\"spans\":[")
        );
        assert!(matches!(
            chord_typography("not json".to_string()),
            Err(ChordSketchError::InvalidArgument { .. })
        ));
    }

    #[test]
    fn directive_catalog_is_exposed() {
        let diagrams = list_directives()
            .into_iter()
            .find(|d| d.name == "diagrams")
            .expect("the catalog lists diagrams");
        assert_eq!(diagrams.value_kind, "enum");
        assert_eq!(
            directive_value_options("diagrams".to_string()),
            Some(diagrams.values)
        );
        assert_eq!(directive_value_options("title".to_string()), None);
    }

    #[test]
    fn chord_diagram_svg_defines_and_orientation_pass_both_through() {
        // Combined surface honours both the song-level define and the
        // orientation knob.
        let svg = chord_diagram_svg(
            "Bm".to_string(),
            "guitar".to_string(),
            Some(ChordDiagramOptions {
                defines: vec![ChordDefine {
                    name: "Bm".to_string(),
                    raw: "base-fret 2 frets 1 3 4 4 3 1".to_string(),
                }],
                orientation: Some("horizontal".to_string()),
                ..ChordDiagramOptions::default()
            }),
        )
        .unwrap()
        .expect("custom Bm define should be resolved");
        assert!(svg.contains("chord-diagram-horizontal"));
        // base_fret > 1 in horizontal mode shows a bare integer label "2".
        assert!(svg.contains(">2</text>"));
    }

    #[test]
    fn test_render_succeeds_despite_parse_warnings() {
        // Input with an unclosed chord produces parse warnings, but the
        // lenient parser still yields a song that can be rendered.
        // Callers who want diagnostics should call validate() separately.
        let input = "{title: Warn}\n[C]Hello [G\nWorld".to_string();
        let result = render_text(input.clone(), None);
        assert!(result.is_ok(), "render should succeed despite parse errors");
        let text = result.unwrap();
        assert!(text.contains("Warn"), "title should be rendered");

        // validate() surfaces the warnings that render silently discards.
        let warnings = validate(input);
        assert!(
            !warnings.is_empty(),
            "validate should report the unclosed chord"
        );
    }

    #[test]
    fn test_roundtrip_text() {
        let input = "{title: Roundtrip Test}\n{subtitle: FFI}\n\n[Am]First [G]line\n[C]Second line";
        let result = render_text(input.to_string(), None);
        assert!(result.is_ok());
        let text = result.unwrap();
        assert!(text.contains("Roundtrip Test"));
        assert!(text.contains("First"));
        assert!(text.contains("Second"));
    }

    #[test]
    fn test_roundtrip_html() {
        let input = "{title: Roundtrip Test}\n[Am]Hello [G]World";
        let result = render_html(input.to_string(), None);
        assert!(result.is_ok());
        let html = result.unwrap();
        assert!(html.contains("Roundtrip Test"));
        assert!(html.contains("Hello"));
    }

    #[test]
    fn test_roundtrip_pdf() {
        let input = "{title: PDF Roundtrip}\n[C]Test";
        let result = render_pdf(input.to_string(), None);
        assert!(result.is_ok());
        let bytes = result.unwrap();
        assert!(!bytes.is_empty());
        assert!(bytes.starts_with(b"%PDF"));
    }

    // -- *_with_warnings variants (#1827) ---------------------------------

    #[test]
    fn test_with_warnings_renders_report_syntax_errors_with_their_position() {
        let input = "{title: T}\n[C]kept\n[G]lost [Am line".to_string();
        let text = render_text_with_warnings(input.clone(), None).unwrap();
        let html = render_html_with_warnings(input.clone(), None).unwrap();
        let body = render_html_body_with_warnings(input.clone(), None).unwrap();
        let pdf = render_pdf_with_warnings(input, None).unwrap();
        for warnings in [text.warnings, html.warnings, body.warnings, pdf.warnings] {
            let warning = warnings
                .iter()
                .find(|w| w.kind == "parse-error")
                .expect("a parse-error warning");
            assert_eq!((warning.line, warning.column), (Some(3), Some(9)));
        }
    }

    #[test]
    fn test_render_text_with_warnings_returns_output() {
        let result = render_text_with_warnings(MINIMAL_INPUT.to_string(), None).unwrap();
        assert!(result.output.contains("Test"));
        assert!(
            result.warnings.is_empty(),
            "minimal input produces no warnings; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_render_html_with_warnings_returns_html() {
        let result = render_html_with_warnings(MINIMAL_INPUT.to_string(), None).unwrap();
        assert!(result.output.contains("<html") || result.output.contains("<!DOCTYPE"));
        assert!(result.warnings.is_empty());
    }

    #[test]
    fn test_render_pdf_with_warnings_returns_pdf_bytes() {
        let result = render_pdf_with_warnings(MINIMAL_INPUT.to_string(), None).unwrap();
        assert!(result.output.starts_with(b"%PDF"));
        assert!(result.warnings.is_empty());
    }

    #[test]
    fn test_render_text_with_warnings_captures_transpose_saturation() {
        // A `{transpose: 100}` directive combined with an API `transpose: 100`
        // exceeds the `i8` range (200 > 127); the renderer saturates and
        // emits a warning. Confirm the warning is captured as structured
        // data rather than silently vanishing to stderr.
        let input = "{title: T}\n{transpose: 100}\n[C]Hello";
        let result = render_text_with_warnings(
            input.to_string(),
            Some(RenderOptions {
                transpose: Some(100),
                ..RenderOptions::default()
            }),
        )
        .unwrap();
        assert!(
            !result.warnings.is_empty(),
            "expected at least one transpose-saturation warning; got {:?}",
            result.warnings
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.to_lowercase().contains("transpose")),
            "at least one warning should mention 'transpose'; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_render_text_with_warnings_honours_transpose() {
        // Plumbing regression guard: the wrapper must forward `transpose`
        // to the renderer. A refactor that dropped the parameter would
        // pass test_render_text_with_warnings_returns_output but fail here.
        let zero = render_text_with_warnings(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                transpose: Some(0),
                ..RenderOptions::default()
            }),
        )
        .unwrap();
        let shifted = render_text_with_warnings(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                transpose: Some(2),
                ..RenderOptions::default()
            }),
        )
        .unwrap();
        assert_ne!(
            zero.output, shifted.output,
            "transpose=2 must produce different output from transpose=0"
        );
    }

    #[test]
    fn test_render_text_with_warnings_honours_config_preset() {
        // Plumbing regression guard for `config` — asserts preset
        // resolution reaches the renderer.
        let result = render_text_with_warnings(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                config: Some("guitar".to_string()),
                ..RenderOptions::default()
            }),
        );
        assert!(result.is_ok(), "guitar preset must resolve: {result:?}");
    }

    #[test]
    fn test_render_text_with_warnings_invalid_config_errors() {
        // Invalid config surfaces through the same `InvalidConfig` error
        // variant as the plain `render_text`.
        let result = render_text_with_warnings(
            MINIMAL_INPUT.to_string(),
            Some(RenderOptions {
                config: Some("{ not valid rrjson".to_string()),
                ..RenderOptions::default()
            }),
        );
        assert!(
            matches!(result, Err(ChordSketchError::InvalidConfig { .. })),
            "expected InvalidConfig; got {result:?}"
        );
    }

    // ---- iReal Pro conversion bindings (#2067 Phase 1) ----

    /// Reused tiny `irealb://` fixture from `chordsketch-convert`'s
    /// `from_ireal.rs` integration tests — a deterministic source for
    /// the `irealb_to_chordpro_text` direction.
    const TINY_IREAL_URL: &str = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";

    #[test]
    fn test_convert_chordpro_to_irealb_returns_url() {
        // Smoke test: a minimal ChordPro source produces an
        // `irealb://`-prefixed URL. Asserts only the protocol scheme
        // because `irealb_serialize`'s exact body is the serializer's
        // own test surface (#2052).
        let result = convert_chordpro_to_irealb(MINIMAL_INPUT.to_string())
            .expect("conversion succeeds for valid ChordPro");
        assert!(
            result.output.starts_with("irealb://"),
            "expected irealb:// URL, got: {}",
            result.output
        );
    }

    #[test]
    fn test_convert_chordpro_to_irealb_empty_input_succeeds() {
        // Edge case: empty input. The lenient parser produces a
        // trailing empty `Song`, which converts to an empty
        // `IrealSong` with no warnings. Should not error.
        let result = convert_chordpro_to_irealb(String::new()).expect("empty input must not error");
        assert!(result.output.starts_with("irealb://"));
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_renders_barlines() {
        // Round-trip: parse the tiny URL, convert to a ChordPro AST,
        // render as text. The renderer's barline handling is the
        // structural integrity check (per `convert/tests/from_ireal.rs`).
        let result = convert_irealb_to_chordpro_text(TINY_IREAL_URL.to_string())
            .expect("conversion succeeds for known-good URL");
        assert!(!result.output.is_empty(), "rendered text must not be empty");
        assert!(
            result.output.contains('|'),
            "rendered text must preserve bar boundaries; got: {}",
            result.output
        );
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_when_text_render_warns_returns_warning() {
        // `G13` is ambiguous bare-stack notation: the text renderer
        // flags it, and that warning must reach the caller instead of
        // being printed to stderr only.
        let url = convert_chordpro_to_irealb("{title: T}\n[G13]Hello".to_string())
            .expect("conversion succeeds for valid ChordPro")
            .output;
        let result = convert_irealb_to_chordpro_text(url).expect("conversion succeeds");
        assert!(
            result.warnings.iter().any(|w| w.kind == "ambiguous-chord"),
            "text render warning must be returned; got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_invalid_url_errors() {
        // Invalid URL surfaces through `ConversionFailed` rather than
        // panicking. Distinct error variant so consumers can branch
        // on conversion vs config failures.
        let result = convert_irealb_to_chordpro_text("not a url".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    // ---- iReal Pro SVG render (#2067 Phase 2a) ----

    #[test]
    fn test_render_ireal_svg_emits_svg_document() {
        // Smoke test: a valid `irealb://` URL produces a string that
        // begins with `<svg`. Asserting only the prefix because the
        // exact SVG content is `chordsketch-render-ireal`'s test
        // surface, not this binding's.
        let svg = render_ireal_svg(TINY_IREAL_URL.to_string())
            .expect("render succeeds for known-good URL");
        assert!(
            svg.contains("<svg"),
            "expected SVG document, got: {}",
            &svg[..svg.len().min(200)]
        );
    }

    #[test]
    fn test_render_ireal_svg_invalid_url_errors() {
        // Sister-binding parity with
        // `test_convert_irealb_to_chordpro_text_invalid_url_errors`.
        let result = render_ireal_svg("not a url".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    // ---- iReal Pro AST round-trip (#2067 Phase 2b) ----

    #[test]
    fn test_parse_irealb_emits_ast_json() {
        let json = parse_irealb(TINY_IREAL_URL.to_string()).expect("parse succeeds");
        assert!(json.starts_with('{'), "expected JSON object, got: {json}");
        assert!(
            json.contains("\"sections\""),
            "JSON must include the sections array, got: {json}"
        );
        assert!(
            json.contains("\"key_signature\""),
            "JSON must include the key_signature field, got: {json}"
        );
    }

    #[test]
    fn test_parse_irealb_invalid_url_errors() {
        let result = parse_irealb("not a url".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    #[test]
    fn test_serialize_irealb_round_trip() {
        // parse → serialize → parse must yield byte-equal JSON. The
        // first → JSON edge is `chordsketch_ireal::json::ToJson`; the JSON
        // → URL → JSON loop pins the wire-format contract advertised
        // in the public docstring.
        let json1 = parse_irealb(TINY_IREAL_URL.to_string()).expect("parse succeeds");
        let url2 = serialize_irealb(json1.clone()).expect("serialize succeeds");
        assert!(
            url2.starts_with("irealb://"),
            "expected irealb:// URL, got: {url2}"
        );
        let json2 = parse_irealb(url2).expect("re-parse succeeds");
        assert_eq!(
            json1, json2,
            "AST JSON must be stable across a parse → serialize → parse round-trip"
        );
    }

    #[test]
    fn test_serialize_irealb_invalid_json_errors() {
        let result = serialize_irealb("{ not real json".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    #[test]
    fn test_serialize_irealb_missing_required_field_errors() {
        // Every documented member is required. A document without its songs
        // should be rejected, not silently filled with defaults.
        let result = serialize_irealb("{\"formatVersion\":1}".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    // ---- iReal Pro PNG / PDF render (#2067 Phase 2c) ----

    #[test]
    fn test_render_ireal_png_emits_png_bytes() {
        let bytes = render_ireal_png(TINY_IREAL_URL.to_string())
            .expect("render succeeds for known-good URL");
        assert!(
            bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n",
            "expected PNG signature, got first bytes: {:?}",
            &bytes[..bytes.len().min(8)]
        );
    }

    #[test]
    fn test_render_ireal_png_invalid_url_errors() {
        let result = render_ireal_png("not a url".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    #[test]
    fn test_render_ireal_pdf_emits_pdf_bytes() {
        let bytes = render_ireal_pdf(TINY_IREAL_URL.to_string())
            .expect("render succeeds for known-good URL");
        assert!(
            bytes.starts_with(b"%PDF-"),
            "expected PDF signature, got first bytes: {:?}",
            &bytes[..bytes.len().min(8)]
        );
    }

    #[test]
    fn test_render_ireal_pdf_invalid_url_errors() {
        let result = render_ireal_pdf("not a url".to_string());
        assert!(
            matches!(result, Err(ChordSketchError::ConversionFailed { .. })),
            "expected ConversionFailed; got {result:?}"
        );
    }

    #[test]
    fn test_chord_pitches_known_chord_returns_midi_notes() {
        assert_eq!(chord_pitches("C".to_string()), Some(vec![48, 52, 55]));
        assert_eq!(chord_pitches("Am7".to_string()), Some(vec![57, 60, 64, 67]));
    }

    #[test]
    fn test_chord_pitches_unparseable_returns_none() {
        assert_eq!(chord_pitches("XYZ-not-a-chord".to_string()), None);
        assert_eq!(chord_pitches(String::new()), None);
    }

    #[test]
    fn test_diagram_pitches_sounds_the_drawn_shape() {
        // Guitar open C (x32010): the per-string voicing, not the block voicing.
        assert_eq!(
            diagram_pitches("C".to_string(), "guitar".to_string(), None).unwrap(),
            Some(vec![48, 52, 55, 60, 64]),
        );
        assert_eq!(
            diagram_pitches("C".to_string(), "piano".to_string(), None).unwrap(),
            Some(vec![60, 64, 67]),
        );
        // A song {define} is honoured.
        let defines = vec![ChordDefine {
            name: "C".to_string(),
            raw: "base-fret 1 frets 0 3 2 0 1 0".to_string(),
        }];
        assert_eq!(
            diagram_pitches(
                "C".to_string(),
                "guitar".to_string(),
                Some(DiagramPitchesOptions { defines })
            )
            .unwrap(),
            Some(vec![40, 48, 52, 55, 60, 64]),
        );
        assert_eq!(
            diagram_pitches("XYZ-not-a-chord".to_string(), "guitar".to_string(), None).unwrap(),
            None,
        );
        // The audio surface accepts exactly the instruments the SVG surface
        // draws: a charango chord sounds, a typo is rejected.
        assert!(
            diagram_pitches("C".to_string(), "charango".to_string(), None)
                .unwrap()
                .is_some()
        );
        let result = diagram_pitches("C".to_string(), "theremin".to_string(), None);
        assert!(
            matches!(result, Err(ChordSketchError::UnknownInstrument { .. })),
            "expected UnknownInstrument; got {result:?}"
        );
    }

    #[test]
    fn test_chord_diagram_svg_charango_returns_a_diagram() {
        let svg = chord_diagram_svg("C".to_string(), "Charango".to_string(), None)
            .unwrap()
            .unwrap();
        assert!(svg.starts_with("<svg"), "{svg}");
    }

    #[test]
    fn test_chord_staff_notes_spelling_and_none() {
        let notes = chord_staff_notes("Cmaj9".to_string()).expect("Cmaj9 is a chord");
        let spelled: Vec<(&str, i8)> = notes
            .iter()
            .map(|n| (n.letter.as_str(), n.accidental))
            .collect();
        assert_eq!(
            spelled,
            vec![("C", 0), ("E", 0), ("G", 0), ("B", 0), ("D", 0)]
        );
        let ebm7 = chord_staff_notes("Ebm7".to_string()).expect("Ebm7 is a chord");
        assert!(ebm7.iter().all(|n| n.accidental == -1));
        assert!(chord_staff_notes("XYZ-not-a-chord".to_string()).is_none());
    }

    #[test]
    fn test_key_scale_pitches_passthrough() {
        assert_eq!(
            key_scale_pitches("C".to_string()),
            Some(vec![48, 50, 52, 53, 55, 57, 59, 60])
        );
        assert_eq!(
            key_scale_pitches("Am".to_string()),
            Some(vec![57, 59, 60, 62, 64, 65, 67, 69])
        );
        assert_eq!(key_scale_pitches("XYZ-not-a-chord".to_string()), None);
    }

    #[test]
    fn test_key_tonic_triad_passthrough() {
        assert_eq!(key_tonic_triad("C".to_string()), Some(vec![48, 52, 55]));
        assert_eq!(key_tonic_triad("Am".to_string()), Some(vec![57, 60, 64]));
        // A key is a tonal centre, not a chord: the strict key grammar
        // (issue #2665) rejects an extension on a key rather than reducing it.
        assert_eq!(key_tonic_triad("Cmaj7".to_string()), None);
        assert_eq!(key_tonic_triad(String::new()), None);
    }

    // ---- The error contract shared with the other bindings ----

    /// Make the FFI call a row of the shared table describes, keeping only
    /// its error.
    fn call_shared_case(call: &str, args: &[serde_json::Value]) -> Option<ChordSketchError> {
        let text = |i: usize| args[i].as_str().expect("string argument").to_string();
        let option = |i: usize, key: &str| args[i][key].as_str().map(str::to_string);
        let render_options = |i: usize| {
            Some(RenderOptions {
                config: option(i, "config"),
                ..RenderOptions::default()
            })
        };
        match call {
            "renderText" => render_text(text(0), render_options(1)).err(),
            "renderHtmlCss" => render_html_css(render_options(0)).err(),
            "parseChordpro" => parse_chordpro(text(0), render_options(1)).err(),
            "chordDiagramSvg" => chord_diagram_svg(
                text(0),
                text(1),
                args.get(2).map(|_| ChordDiagramOptions {
                    orientation: option(2, "orientation"),
                    ..ChordDiagramOptions::default()
                }),
            )
            .err(),
            "diagramPitches" => diagram_pitches(text(0), text(1), None).err(),
            "convertIrealbToChordproText" => convert_irealb_to_chordpro_text(text(0)).err(),
            "renderIrealSvg" => render_ireal_svg(text(0)).err(),
            "parseIrealb" => parse_irealb(text(0)).err(),
            "serializeIrealb" => serialize_irealb(text(0)).err(),
            other => panic!("no FFI call for {other}"),
        }
    }

    #[test]
    fn shared_error_cases_return_the_expected_variant() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../chordpro/tests/binding-error-cases.json"
        ))
        .expect("the shared table is JSON");
        let mut checked = 0;
        for case in &cases {
            // Rows marked `"ffi": false` pass values that the typed UniFFI
            // signatures cannot express.
            if case["ffi"].as_bool() == Some(false) {
                continue;
            }
            let name = &case["name"];
            let call = case["call"].as_str().expect("call");
            let args = case["args"].as_array().expect("args");
            let error = call_shared_case(call, args)
                .unwrap_or_else(|| panic!("{name}: the call succeeded"));
            let variant = match error {
                ChordSketchError::InvalidArgument { .. } => "InvalidArgument",
                ChordSketchError::InvalidConfig { .. } => "InvalidConfig",
                ChordSketchError::UnknownInstrument { .. } => "UnknownInstrument",
                ChordSketchError::ConversionFailed { .. } => "ConversionFailed",
            };
            assert_eq!(Some(variant), case["code"].as_str(), "{name}: {error}");
            checked += 1;
        }
        assert!(checked > 0, "the shared table has no rows for this binding");
    }

    const WITH_SELECTORS: &str = "{title: T}\n{title-piano: For piano}\n\
        {comment-piano: P}\n{ci-piano: I}\n{comment_box-piano: B}\n\
        {start_of_chorus-piano}\n[C]keys\n{end_of_chorus}\n\
        {comment-guitar: G}\nalways";
    const AS_GUITAR: &str = "{title: T}\n#\n#\n#\n#\n#\n#\n#\n{comment: G}\nalways";
    const AS_PIANO: &str = "{title: T}\n{title: For piano}\n\
        {comment: P}\n{ci: I}\n{comment_box: B}\n\
        {start_of_chorus}\n[C]keys\n{end_of_chorus}\n\
        #\nalways";
    const PIANO: &str = r#"{"instrument": {"type": "piano"}}"#;

    #[test]
    fn a_song_with_selectors_renders_what_applies() {
        for (config, expected) in [(None, AS_GUITAR), (Some(PIANO), AS_PIANO)] {
            let options = Some(RenderOptions {
                config: config.map(str::to_string),
                transpose: None,
            });
            for render in [render_text, render_html, parse_chordpro] {
                assert_eq!(
                    render(WITH_SELECTORS.to_string(), options.clone()).unwrap(),
                    render(expected.to_string(), options.clone()).unwrap()
                );
            }
            assert!(
                render_pdf(WITH_SELECTORS.to_string(), options.clone()).unwrap()
                    == render_pdf(expected.to_string(), options).unwrap()
            );
        }
    }
}

#[cfg(test)]
mod document_tests {
    use super::*;

    #[test]
    fn every_song_of_a_chordpro_source_is_in_the_document() {
        let json =
            parse_chordpro("{title: One}\n{new_song}\n{title: Two}".to_string(), None).unwrap();
        assert!(
            json.starts_with("{\"formatVersion\":1,\"songs\":[{\"firstLine\":1,"),
            "{json}"
        );
        assert!(json.contains("\"title\":\"One\""), "{json}");
        assert!(json.contains("{\"firstLine\":3,"), "{json}");
        assert!(json.contains("\"title\":\"Two\""), "{json}");
    }

    #[test]
    fn every_song_of_an_ireal_collection_survives_a_round_trip() {
        let mut one = chordsketch_ireal::IrealSong::new();
        one.title = "One".to_string();
        let mut two = chordsketch_ireal::IrealSong::new();
        two.title = "Two".to_string();
        let url = chordsketch_ireal::irealbook_serialize(&[one, two], Some("Set"));
        let json = parse_irealb(url.clone()).unwrap();
        assert!(
            json.starts_with(
                "{\"formatVersion\":1,\"name\":\"Set\",\"songs\":[{\"title\":\"One\","
            ),
            "{json}"
        );
        assert!(json.contains("{\"title\":\"Two\","), "{json}");
        let url = serialize_irealb(json.clone()).unwrap();
        assert_eq!(parse_irealb(url.clone()).unwrap(), json);
    }
}
