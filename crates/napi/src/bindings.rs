//! `#[napi]` entry points for the `@chordsketch/node` Node.js addon.
//!
//! Every Node-API ABI thunk lives in this file. The proc-macro expansion
//! of `#[napi]` / `#[napi(object)]` emits `extern "C"` glue against Node-
//! API runtime symbols (`napi_reference_unref`, `napi_create_buffer`, …)
//! that are only resolved by the host Node.js process at module load
//! time, not by `cargo test` and not by `cargo llvm-cov`'s instrumented
//! binary. Keeping those declarations in one place lets `codecov.yml`
//! exclude exactly the file whose lines llvm-cov cannot reach, leaving
//! `lib.rs` to report coverage of the pure-Rust helpers each wrapper
//! delegates to (see issue #2352 and the §Bindings note in
//! `codecov.yml`).
//!
//! Every function here is a thin wrapper around a `crate::do_*` /
//! `crate::*_inner` helper in `lib.rs`. Business logic — argument
//! validation, config resolution, render pipeline assembly, format
//! translation — belongs in `lib.rs`. This file holds:
//!
//! - `#[napi(object)]` structs whose `FromNapiValue` / `ToNapiValue`
//!   derives reference Node-API symbols.
//! - The readers for `RenderOptions` and `defines`, which inspect raw JS
//!   values, and the conversion of the helpers' `BindingError` into a thrown
//!   `Error` whose `code` names the kind of failure.
//! - `#[napi]` public entry points that call the helpers and assemble
//!   the napi-coupled return types (`Buffer`, `TextRenderWithWarnings`,
//!   etc.).
//!
//! If you find yourself adding non-trivial logic here, move it down to
//! `lib.rs` and call it from a new wrapper — the unit-testable surface
//! lives there. The three bindings expose the same surface, so any new public API
//! added here must also land in `crates/wasm/src/bindings.rs` and
//! `crates/ffi/src/lib.rs` in the same PR.

use chordsketch_chordpro::binding_error::{self, BindingError, ErrorCode};
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::warning::Warning;
use napi::ValueType;
use napi::bindgen_prelude::*;
use napi_derive::napi;

use crate::{
    chord_diagram_svg_inner, chord_diagram_svg_inner_with_orientation, chord_pitches_inner,
    chord_staff_notes_inner, diagram_pitches_inner, do_convert_chordpro_to_irealb,
    do_convert_irealb_to_chordpro_text, do_parse_irealb, do_render_bytes, do_render_ireal_pdf,
    do_render_ireal_png, do_render_ireal_svg, do_render_pdf_with_warnings, do_render_string,
    do_render_string_with_warnings, do_serialize_irealb, key_scale_pitches_inner,
    key_tonic_triad_inner, render_html_css_with_options_inner, resolve_options_inner,
    validate_inner,
};

/// The thrown `Error` carries the [`ErrorCode`] name as `code`.
fn js_error(error: BindingError) -> Error<ErrorCode> {
    Error::new(error.code, error.message)
}

fn invalid_argument(message: impl Into<String>) -> Error<ErrorCode> {
    js_error(BindingError::invalid_argument(message))
}

/// A Node-API call failed while reading an argument (a throwing getter, for
/// instance).
fn unreadable(error: Error) -> Error<ErrorCode> {
    invalid_argument(error.reason.clone())
}

/// `null` counts as absent, like `undefined`.
fn present(value: Option<Unknown<'_>>) -> Result<Option<Unknown<'_>>, ErrorCode> {
    match value {
        Some(value) => {
            let kind = value.get_type().map_err(unreadable)?;
            Ok((!matches!(kind, ValueType::Null | ValueType::Undefined)).then_some(value))
        }
        None => Ok(None),
    }
}

fn as_string(value: Unknown<'_>, message: &str) -> Result<String, ErrorCode> {
    if value.get_type().map_err(unreadable)? != ValueType::String {
        return Err(invalid_argument(message));
    }
    let string = value.coerce_to_string().map_err(unreadable)?;
    let utf8 = string.into_utf8().map_err(unreadable)?;
    utf8.into_owned().map_err(unreadable)
}

/// Read a `RenderOptions` object. `undefined` / `null`, for the object or for
/// a property, selects the default.
fn parse_options(options: Option<Unknown<'_>>) -> Result<(Config, i8), ErrorCode> {
    let Some(options) = present(options)? else {
        return resolve_options_inner(None, None).map_err(js_error);
    };
    let not_an_object = || invalid_argument("options must be an object");
    if options.get_type().map_err(unreadable)? != ValueType::Object {
        return Err(not_an_object());
    }
    let object = options.coerce_to_object().map_err(unreadable)?;
    if object.is_array().map_err(unreadable)? {
        return Err(not_an_object());
    }
    for key in Object::keys(&object).map_err(unreadable)? {
        if !binding_error::RENDER_OPTION_KEYS.contains(&key.as_str()) {
            return Err(js_error(BindingError::unknown_option(&key)));
        }
    }
    let property = |name: &str| present(object.get::<Unknown>(name).map_err(unreadable)?);

    let transpose = match property("transpose")? {
        Some(value) => {
            if value.get_type().map_err(unreadable)? != ValueType::Number {
                return Err(invalid_argument("invalid transpose: expected a number"));
            }
            let number = value.coerce_to_number().map_err(unreadable)?;
            Some(number.get_double().map_err(unreadable)?)
        }
        None => None,
    };
    let config = match property("config")? {
        Some(value) => Some(as_string(
            value,
            "invalid config option: expected a string",
        )?),
        None => None,
    };
    resolve_options_inner(config.as_deref(), transpose).map_err(js_error)
}

/// Read the `defines` argument: an array of `[name, raw]` string pairs, or
/// `undefined` / `null` for none.
fn parse_defines(defines: Option<Unknown<'_>>) -> Result<Vec<(String, String)>, ErrorCode> {
    const SHAPE: &str = "invalid defines argument: expected an array of [name, raw] string pairs";
    fn elements(value: Unknown<'_>) -> Result<Vec<Unknown<'_>>, ErrorCode> {
        if value.get_type().map_err(unreadable)? != ValueType::Object {
            return Err(invalid_argument(SHAPE));
        }
        let object = value.coerce_to_object().map_err(unreadable)?;
        if !object.is_array().map_err(unreadable)? {
            return Err(invalid_argument(SHAPE));
        }
        let length = object.get_array_length().map_err(unreadable)?;
        (0..length)
            .map(|index| object.get_element::<Unknown>(index).map_err(unreadable))
            .collect()
    }

    let Some(defines) = present(defines)? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    for entry in elements(defines)? {
        let strings = elements(entry)?
            .into_iter()
            .map(|item| as_string(item, SHAPE))
            .collect::<Result<Vec<_>, ErrorCode>>()?;
        entries.push(strings);
    }
    binding_error::define_pairs(entries).map_err(js_error)
}

/// Render ChordPro input as plain text using default configuration.
///
/// Use [`render_text_with_options`] to pass a config preset, inline RRJSON,
/// or transposition.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_text(input: String) -> Result<String> {
    Ok(do_render_string(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_text::render_songs_with_warnings,
    ))
}

/// Render ChordPro input as an HTML document using default configuration.
///
/// Use [`render_html_with_options`] to pass a config preset, inline RRJSON,
/// or transposition.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html(input: String) -> Result<String> {
    Ok(do_render_string(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_html::render_songs_with_warnings,
    ))
}

/// Render ChordPro input as a PDF document using default configuration
/// (returned as a Buffer).
///
/// Use [`render_pdf_with_options`] to pass a config preset, inline RRJSON,
/// or transposition.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_pdf(input: String) -> Result<Buffer> {
    let bytes = do_render_bytes(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_pdf::render_songs_with_warnings,
    );
    Ok(bytes.into())
}

#[napi(object)]
pub struct ChordSketchWarning {
    pub kind: String,
    pub message: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

impl From<Warning> for ChordSketchWarning {
    fn from(warning: Warning) -> Self {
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

fn binding_warnings(warnings: Vec<Warning>) -> Vec<ChordSketchWarning> {
    warnings.into_iter().map(ChordSketchWarning::from).collect()
}

/// Structured render result returned by the `*_with_warnings` family
/// (string outputs).
///
/// Callers that need warning-driven UI (inline banners, telemetry
/// aggregation, selective suppression) should use the `*_with_warnings`
/// entry points. The plain variants (`renderText`, `renderHtml`,
/// `renderPdf`) forward warnings to `eprintln!`, which lands on process
/// stderr — fine for CLI scripts but invisible to a React component
/// embedding the addon. See issue #1827.
#[napi(object)]
pub struct TextRenderWithWarnings {
    /// Rendered text or HTML output.
    pub output: String,
    /// Renderer warnings captured during the render pass.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Structured render result for PDF output. See
/// [`TextRenderWithWarnings`] for the warnings contract.
#[napi(object)]
pub struct PdfRenderWithWarnings {
    /// PDF byte stream.
    pub output: Buffer,
    /// Renderer warnings captured during the render pass.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Render ChordPro input as plain text, returning both output and
/// captured warnings.
///
/// This is the structured variant of [`render_text`]. Warnings are
/// returned as structured records instead of being forwarded to
/// process stderr via `eprintln!`. Callers that do not need warnings
/// should keep using the plain `render_text`.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_text_with_warnings(input: String) -> Result<TextRenderWithWarnings> {
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_text::render_songs_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as HTML, returning both output and captured
/// warnings.
///
/// See [`render_text_with_warnings`] for the warnings contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_with_warnings(input: String) -> Result<TextRenderWithWarnings> {
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_html::render_songs_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as a PDF document, returning the byte stream
/// alongside captured warnings.
///
/// See [`render_text_with_warnings`] for the warnings contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_pdf_with_warnings(input: String) -> Result<PdfRenderWithWarnings> {
    let (bytes, warnings) =
        do_render_pdf_with_warnings(&input, &chordsketch_chordpro::config::Config::defaults(), 0);
    Ok(PdfRenderWithWarnings {
        output: bytes.into(),
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as plain text with options.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_text_with_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<String, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    Ok(do_render_string(
        &input,
        &config,
        transpose,
        chordsketch_render_text::render_songs_with_warnings,
    ))
}

/// Render ChordPro input as an HTML document with options.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_with_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<String, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    Ok(do_render_string(
        &input,
        &config,
        transpose,
        chordsketch_render_html::render_songs_with_warnings,
    ))
}

/// Render ChordPro input as a PDF document with options (returned as a Buffer).
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_pdf_with_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<Buffer, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    let bytes = do_render_bytes(
        &input,
        &config,
        transpose,
        chordsketch_render_pdf::render_songs_with_warnings,
    );
    Ok(bytes.into())
}

/// Render ChordPro input as plain text with options, returning both output
/// and captured warnings.
///
/// Combines the `options` payload of [`render_text_with_options`] with the
/// structured-warning capture of [`render_text_with_warnings`] (#1895).
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_text_with_warnings_and_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<TextRenderWithWarnings, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &config,
        transpose,
        chordsketch_render_text::render_songs_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as HTML with options, returning both output and
/// captured warnings.
///
/// See [`render_text_with_warnings_and_options`] for the contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_with_warnings_and_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<TextRenderWithWarnings, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &config,
        transpose,
        chordsketch_render_html::render_songs_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as a PDF document with options, returning the byte
/// stream alongside captured warnings.
///
/// See [`render_text_with_warnings_and_options`] for the contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_pdf_with_warnings_and_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<PdfRenderWithWarnings, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    let (bytes, warnings) = do_render_pdf_with_warnings(&input, &config, transpose);
    Ok(PdfRenderWithWarnings {
        output: bytes.into(),
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as a body-only HTML fragment using default
/// configuration.
///
/// Emits just the chord-over-lyrics `<article class="song">…</article>`
/// fragment without an enclosing `<html>` / `<head>` / `<body>` envelope.
/// Use this when the caller wants to embed the rendered chart inside an
/// existing page (React component, CMS shortcode, email template) and
/// supply its own document chrome. Pair with [`render_html_css`] to
/// obtain the matching stylesheet.
///
/// In contrast, [`render_html`] returns a full HTML5 document with the
/// canonical stylesheet inlined into a `<style>` block. Both share the
/// same renderer pipeline; the difference is only the outermost
/// wrapping (#2280). Body-only output is intentionally chosen for
/// hosts that supply their own document envelope so the rendered
/// chord-over-lyrics layout does not depend on HTML5's nested-document
/// recovery rules — see #2279.
///
/// Pair with [`render_html_css`] to obtain the matching stylesheet.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_body(input: String) -> Result<String> {
    Ok(do_render_string(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_html::render_songs_body_with_warnings,
    ))
}

/// Render ChordPro input as a body-only HTML fragment with options.
///
/// See [`render_html_body`] for the body-only contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_body_with_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<String, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    Ok(do_render_string(
        &input,
        &config,
        transpose,
        chordsketch_render_html::render_songs_body_with_warnings,
    ))
}

/// Render ChordPro input as a body-only HTML fragment, returning both
/// output and captured warnings.
///
/// See [`render_html_body`] for the body-only contract and
/// [`render_text_with_warnings`] for the warnings contract.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_body_with_warnings(input: String) -> Result<TextRenderWithWarnings> {
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &chordsketch_chordpro::config::Config::defaults(),
        0,
        chordsketch_render_html::render_songs_body_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render ChordPro input as a body-only HTML fragment with options,
/// returning both output and captured warnings.
///
/// Combines the options payload of [`render_html_body_with_options`]
/// with the structured-warning capture of
/// [`render_html_body_with_warnings`].
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_body_with_warnings_and_options(
    input: String,
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<TextRenderWithWarnings, ErrorCode> {
    let (config, transpose) = parse_options(options)?;
    let (output, warnings) = do_render_string_with_warnings(
        &input,
        &config,
        transpose,
        chordsketch_render_html::render_songs_body_with_warnings,
    );
    Ok(TextRenderWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Returns the canonical chord-over-lyrics CSS that
/// [`render_html`] / [`render_html_with_options`] embed inside
/// `<style>`.
///
/// Pair with [`render_html_body`] / [`render_html_body_with_options`]
/// when the consumer is supplying its own document envelope.
#[must_use]
#[napi]
pub fn render_html_css() -> String {
    chordsketch_render_html::render_html_css()
}

/// Variant of [`render_html_css`] that honours `settings.wraplines` from
/// the supplied options (R6.100.0). When `wraplines` is false, the `.line`
/// rule emits `flex-wrap: nowrap` so chord/lyric runs preserve the source
/// line structure instead of reflowing onto subsequent rows.
///
/// See [`render_html_with_options`] for the `options` format.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_html_css_with_options(
    #[napi(ts_arg_type = "RenderOptions | null")] options: Option<Unknown>,
) -> Result<String, ErrorCode> {
    let (config, _) = parse_options(options)?;
    Ok(render_html_css_with_options_inner(&config))
}

/// A single validation issue reported by [`validate`]. Mirrors the
/// `ValidationError` interface in `crates/napi/index.d.ts`; the
/// `#[napi(object)]` attribute marshals this into a plain JS
/// `{line, column, message}` record.
///
/// Line and column are one-based, matching the rest of the public API and
/// the numbers a typical editor diagnostic expects. They are `u32` so
/// napi-rs can marshal them as plain JS `number`s; overflow is impossible
/// in practice — a ChordPro source long enough to exceed `u32::MAX` lines
/// is orders of magnitude above any realistic song file.
#[napi(object)]
pub struct ValidationError {
    /// One-based line number where the issue was detected.
    pub line: u32,
    /// One-based column number where the issue was detected.
    pub column: u32,
    /// Human-readable description of the issue.
    pub message: String,
}

/// Validate ChordPro input and return any parse errors as structured
/// records. Returns an empty array if the input is valid.
///
/// The shape matches the TypeScript `ValidationError[]` declaration in
/// `index.d.ts`. Prior to #1990 this function returned `Vec<String>`; the
/// previous spelling is gone in this version rather than kept as a
/// compatibility shim — the structured form is strictly richer and the
/// package has no pinned consumers that depend on the string form.
#[must_use]
#[napi]
pub fn validate(input: String) -> Vec<ValidationError> {
    validate_inner(&input)
        .into_iter()
        .map(|p| ValidationError {
            line: p.line,
            column: p.column,
            message: p.message,
        })
        .collect()
}

/// Return the ChordSketch library version.
#[must_use]
#[napi]
pub fn version() -> String {
    chordsketch_chordpro::version().to_string()
}

/// Look up an SVG chord diagram for the given chord name and
/// instrument, mirroring the WASM `chord_diagram_svg` export
/// added in #2164.
///
/// `instrument` accepts (case-insensitive): `"guitar"`,
/// `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases
/// `"keyboard"`, `"keys"`). `chord` is a standard ChordPro
/// chord name. Flat spellings are normalised to sharps via the
/// same path the core voicing-database lookup uses.
///
/// Returns the inline SVG string, or `null` (JavaScript `null`)
/// when the built-in voicing database has no entry for this
/// `(chord, instrument)` pair. Hosts typically render a
/// "chord not found" fallback for that case.
///
/// # Errors
///
/// Throws `UnknownInstrument` when `instrument` is not one of the supported
/// values and `InvalidArgument` for a malformed `defines`.
#[must_use = "callers must handle the unknown-instrument error"]
#[napi]
pub fn chord_diagram_svg(chord: String, instrument: String) -> Result<Option<String>, ErrorCode> {
    chord_diagram_svg_inner(&chord, &instrument, &[]).map_err(js_error)
}

/// Like [`chord_diagram_svg`], but consults song-level
/// `{define}` voicings before falling back to the built-in
/// voicing database. `defines` is a list of `[name, raw]`
/// tuples — `raw` is the directive body (e.g.
/// `"base-fret 1 frets 3 3 0 0 1 3"`). Mirrors
/// `chordsketch_chordpro::lookup_diagram`'s
/// "song-level defines take priority" rule so user-defined
/// chords show up here exactly like the Rust HTML renderer's
/// `<section class="chord-diagrams">` block. Sister-site to
/// the wasm `chordDiagramSvgWithDefines` and FFI
/// `chord_diagram_svg_with_defines` exports.
///
/// # Errors
///
/// Throws `UnknownInstrument` when `instrument` is not one of the supported
/// values and `InvalidArgument` for a malformed `defines`.
#[must_use = "callers must handle the unknown-instrument error"]
#[napi(js_name = "chordDiagramSvgWithDefines")]
pub fn chord_diagram_svg_with_defines(
    chord: String,
    instrument: String,
    #[napi(ts_arg_type = "Array<[string, string]> | null")] defines: Option<Unknown>,
) -> Result<Option<String>, ErrorCode> {
    let pairs = parse_defines(defines)?;
    chord_diagram_svg_inner(&chord, &instrument, &pairs).map_err(js_error)
}

/// Constituent pitches of a chord as MIDI note numbers, for driving an
/// audio synth (#2650).
///
/// Returns a `Buffer` of ascending, de-duplicated MIDI note numbers
/// describing a block voicing (root, third, fifth, plus any extension /
/// altered / added tones, with a slash bass dropped one octave below the
/// root), or `null` when `chord` is not parseable as a chord.
///
/// Thin wrapper over the pure-Rust `chord_pitches_inner`. Sister-site to
/// the wasm `chordPitches` export and the FFI `chord_pitches` function.
#[must_use]
#[napi(js_name = "chordPitches")]
pub fn chord_pitches(chord: String) -> Option<Buffer> {
    chord_pitches_inner(&chord).map(Buffer::from)
}

/// MIDI note numbers **sounded** by the chord diagram drawn for
/// `(chord, instrument)` — for auditioning a diagram as exactly the shape it
/// depicts, rather than the instrument-agnostic block voicing
/// [`chord_pitches`] returns from the chord *name* (#2736).
///
/// Fretted instruments (`"guitar"`, `"ukulele"` / `"uke"`, `"charango"`) return one pitch
/// per non-muted string in string (strum) order, keeping octave doublings;
/// keyboard instruments (`"piano"`, `"keyboard"`, `"keys"`) return the
/// highlighted keys. `defines` is the same `[name, raw]` tuple list
/// [`chord_diagram_svg_with_defines`] accepts (ignored for keyboard, matching
/// the SVG path). The accepted instrument set is the same as
/// [`chord_diagram_svg_with_defines`]'s; any other instrument is an
/// `UnknownInstrument` error. Returns `null` when no diagram is available.
///
/// Thin wrapper over the pure-Rust `diagram_pitches_inner`. Sister-site to the
/// wasm `diagramPitches` export and the FFI `diagram_pitches` function.
///
/// # Errors
///
/// Throws `UnknownInstrument` for an unsupported instrument and
/// `InvalidArgument` when `defines` is not a list of `[name, raw]` pairs.
#[must_use = "callers must handle the invalid-defines error"]
#[napi(js_name = "diagramPitches")]
pub fn diagram_pitches(
    chord: String,
    instrument: String,
    #[napi(ts_arg_type = "Array<[string, string]> | null")] defines: Option<Unknown>,
) -> Result<Option<Buffer>, ErrorCode> {
    let pairs = parse_defines(defines)?;
    let pitches = diagram_pitches_inner(&chord, &instrument, &pairs).map_err(js_error)?;
    Ok(pitches.map(Buffer::from))
}

/// One staff-placed chord tone. Mirrors the `StaffNote` interface in
/// `crates/napi/index.d.ts`; the `#[napi(object)]` attribute marshals this
/// into a plain JS `{letter, accidental, octave, midi}` record.
///
/// `accidental` / `octave` are `i32` (not the core's `i8`) because napi-rs
/// marshals only the wider integer types as plain JS `number`s; the value
/// ranges (accidental ≈ -3..=3, octave ≈ 2..=6) are unchanged.
#[napi(object)]
pub struct StaffNote {
    /// Note letter the tone is spelled on, `"A"`–`"G"`.
    pub letter: String,
    /// Signed accidental semitone offset: `-1` flat … `2` double-sharp, and
    /// `±3` for an enharmonically-extreme root (e.g. `Cbdim7`); consumers must
    /// handle the full `-3..=3` range.
    pub accidental: i32,
    /// Scientific-pitch-notation octave (middle C = C4).
    pub octave: i32,
    /// Absolute MIDI note number, consistent with the spelling.
    pub midi: u8,
}

/// Constituent tones of a chord spelled for staff notation — note letter,
/// signed accidental, octave, and MIDI — for drawing the chord on a
/// five-line staff (#2695).
///
/// Returns the tones ascending by pitch (a slash bass sorts first), or
/// `null` when `chord` is not parseable as a chord. Each tone is spelled
/// diatonically from the chord's structure (e.g. `Ebm7` → E♭ G♭ B♭ D♭, not
/// D♯ F♯ A♯ C♯).
///
/// Thin wrapper over the pure-Rust `chord_staff_notes_inner`. Sister-site to
/// the wasm `chordStaffNotes` export and the FFI `chord_staff_notes` function.
#[must_use]
#[napi(js_name = "chordStaffNotes")]
pub fn chord_staff_notes(chord: String) -> Option<Vec<StaffNote>> {
    chord_staff_notes_inner(&chord).map(|notes| {
        notes
            .into_iter()
            .map(|n| StaffNote {
                letter: n.letter.to_string(),
                accidental: i32::from(n.accidental),
                octave: i32::from(n.octave),
                midi: n.midi,
            })
            .collect()
    })
}

/// Ascending one-octave scale of a musical key as MIDI note numbers, for
/// auditioning the key by ear — the movable-do "do re mi fa sol la ti do"
/// (#2658).
///
/// `key` is a ChordPro `{key}` value (`"C"`, `"Am"`, `"Bb"`, `"F#m"`, …).
/// Major keys yield the major scale; minor keys the natural-minor scale.
/// Returns a `Buffer` of eight ascending MIDI note numbers, or `null` when
/// `key` is not parseable as a chord.
///
/// Thin wrapper over the pure-Rust `key_scale_pitches_inner`. Sister-site
/// to the wasm `keyScalePitches` export and the FFI `key_scale_pitches`
/// function.
#[must_use]
#[napi(js_name = "keyScalePitches")]
pub fn key_scale_pitches(key: String) -> Option<Buffer> {
    key_scale_pitches_inner(&key).map(Buffer::from)
}

/// Tonic triad of a musical key as MIDI note numbers — the "do mi sol"
/// chord strummed after the scale in a key audition (#2658).
///
/// Major keys yield a major triad, minor keys a minor triad. A key is a
/// tonal centre, not a chord: the strict key grammar (issue #2665) rejects
/// an extension on a key (`"Cmaj7"`) outright rather than reducing it.
/// Returns a `Buffer` of three ascending MIDI note numbers, or `null` when
/// `key` is not a well-formed key.
///
/// Thin wrapper over the pure-Rust `key_tonic_triad_inner`. Sister-site to
/// the wasm `keyTonicTriad` export and the FFI `key_tonic_triad` function.
#[must_use]
#[napi(js_name = "keyTonicTriad")]
pub fn key_tonic_triad(key: String) -> Option<Buffer> {
    key_tonic_triad_inner(&key).map(Buffer::from)
}

/// Variant of [`chord_diagram_svg`] that takes a diagram orientation as
/// an optional string (#2572).
///
/// `orientation` accepts `"vertical"` (default) or `"horizontal"`
/// (case-insensitive). Horizontal mode is reader-view only
/// (high pitch on top). `None` selects the default; any other string is
/// rejected.
///
/// # Errors
///
/// Throws `UnknownInstrument` when `instrument` is not one of the supported
/// values and `InvalidArgument` for an unknown `orientation`.
#[must_use = "callers must handle the unknown-instrument error"]
#[napi(js_name = "chordDiagramSvgWithOrientation")]
pub fn chord_diagram_svg_with_orientation(
    chord: String,
    instrument: String,
    orientation: Option<String>,
) -> Result<Option<String>, ErrorCode> {
    chord_diagram_svg_inner_with_orientation(&chord, &instrument, &[], orientation.as_deref())
        .map_err(js_error)
}

/// Combination of [`chord_diagram_svg_with_defines`] and
/// [`chord_diagram_svg_with_orientation`] (#2572).
///
/// # Errors
///
/// Same as [`chord_diagram_svg_with_defines`].
#[must_use = "callers must handle the unknown-instrument error"]
#[napi(js_name = "chordDiagramSvgWithDefinesOrientation")]
pub fn chord_diagram_svg_with_defines_orientation(
    chord: String,
    instrument: String,
    #[napi(ts_arg_type = "Array<[string, string]> | null")] defines: Option<Unknown>,
    orientation: Option<String>,
) -> Result<Option<String>, ErrorCode> {
    let pairs = parse_defines(defines)?;
    chord_diagram_svg_inner_with_orientation(&chord, &instrument, &pairs, orientation.as_deref())
        .map_err(js_error)
}

/// Structured result for ChordPro ↔ iReal Pro conversions
/// (#2067 Phase 1).
///
/// Mirrors the FFI / WASM `ConversionWithWarnings` shape so every
/// binding exposes the same surface: `output` is the converted
/// string, `warnings` is a list of [`ChordSketchWarning`] records.
#[napi(object)]
pub struct ConversionWithWarnings {
    /// Converted output string.
    pub output: String,
    /// Warnings captured during conversion.
    pub warnings: Vec<ChordSketchWarning>,
}

/// Convert a ChordPro source string into an `irealb://` URL
/// (#2067 Phase 1).
///
/// Lossy: lyrics, fonts / colours, capo are dropped (iReal has no
/// surface for them). Each drop appears in the returned `warnings`.
///
/// # Errors
///
/// Throws `ConversionFailed` when the converter
/// surfaces a [`chordsketch_convert::ConversionError`].
#[must_use = "callers must handle conversion errors"]
#[napi]
pub fn convert_chordpro_to_irealb(input: String) -> Result<ConversionWithWarnings, ErrorCode> {
    let (output, warnings) = do_convert_chordpro_to_irealb(&input).map_err(js_error)?;
    Ok(ConversionWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Convert an `irealb://` URL into rendered ChordPro text
/// (#2067 Phase 1).
///
/// Output is the `chordsketch-render-text` rendering of the
/// converted song, not raw ChordPro source — there is no source
/// emitter in the workspace yet (deferred to a follow-up PR).
///
/// # Errors
///
/// Throws `ConversionFailed` when the URL is not a
/// valid `irealb://` payload.
#[must_use = "callers must handle conversion errors"]
#[napi]
pub fn convert_irealb_to_chordpro_text(input: String) -> Result<ConversionWithWarnings, ErrorCode> {
    let (output, warnings) = do_convert_irealb_to_chordpro_text(&input).map_err(js_error)?;
    Ok(ConversionWithWarnings {
        output,
        warnings: binding_warnings(warnings),
    })
}

/// Render an `irealb://` URL as an iReal Pro-style SVG chart
/// (#2067 Phase 2a).
///
/// Pipeline: `chordsketch_ireal::parse` →
/// `chordsketch_render_ireal::render_svg` with default
/// `RenderOptions`.
///
/// # Errors
///
/// Throws `ConversionFailed` when the URL is not a
/// valid `irealb://` payload.
#[must_use = "callers must handle conversion errors"]
#[napi]
pub fn render_ireal_svg(input: String) -> Result<String, ErrorCode> {
    do_render_ireal_svg(&input).map_err(js_error)
}

/// Parse an `irealb://` URL into an AST-shaped JSON string
/// (#2067 Phase 2b).
///
/// The returned JSON object mirrors the `IrealSong` AST in
/// `chordsketch-ireal`. Pair with [`serialize_irealb`] for the
/// inverse direction. Field additions are non-breaking; field
/// removals or renames require a major version bump.
///
/// # Errors
///
/// Throws `ConversionFailed` when the URL is not a
/// valid `irealb://` payload.
#[must_use = "callers must handle parse errors"]
#[napi]
pub fn parse_irealb(input: String) -> Result<String, ErrorCode> {
    do_parse_irealb(&input).map_err(js_error)
}

/// Serialize an AST-shaped JSON string into an `irealb://` URL
/// (#2067 Phase 2b).
///
/// The input must match the JSON shape produced by
/// [`parse_irealb`]. Round-trip identity is guaranteed for any
/// JSON `parse_irealb` produced on the same library version.
///
/// # Errors
///
/// Throws `ConversionFailed` when the input is not
/// valid JSON or does not match the AST shape (missing required
/// fields, out-of-range values).
#[must_use = "callers must handle serialization errors"]
#[napi]
pub fn serialize_irealb(input: String) -> Result<String, ErrorCode> {
    do_serialize_irealb(&input).map_err(js_error)
}

/// Render an `irealb://` URL as an iReal Pro-style PNG image
/// (#2067 Phase 2c).
///
/// Pipeline: `chordsketch_ireal::parse` →
/// `chordsketch_render_ireal::png::render_png` with default
/// `PngOptions` (300 DPI). Returned as a `Buffer` so Node.js
/// callers can write it directly to a file or stream.
///
/// # Errors
///
/// Throws `ConversionFailed` when the URL is not a
/// valid `irealb://` payload, or when the underlying rasteriser
/// fails.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_ireal_png(input: String) -> Result<Buffer, ErrorCode> {
    let bytes = do_render_ireal_png(&input).map_err(js_error)?;
    Ok(bytes.into())
}

/// Render an `irealb://` URL as a single-page A4 PDF document
/// (#2067 Phase 2c).
///
/// Pipeline: `chordsketch_ireal::parse` →
/// `chordsketch_render_ireal::pdf::render_pdf` with default
/// `PdfOptions`. Returned as a `Buffer` of the PDF byte stream.
///
/// # Errors
///
/// Throws `ConversionFailed` when the URL is not a
/// valid `irealb://` payload, or when the underlying converter
/// fails.
#[must_use = "callers must handle render errors"]
#[napi]
pub fn render_ireal_pdf(input: String) -> Result<Buffer, ErrorCode> {
    let bytes = do_render_ireal_pdf(&input).map_err(js_error)?;
    Ok(bytes.into())
}
