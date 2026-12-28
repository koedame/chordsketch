//! `#[wasm_bindgen]` entry points for the `@chordsketch/wasm` /
//! `@chordsketch/wasm-export` packages.
//!
//! Every wasm-bindgen ABI thunk lives in this file. The proc-macro
//! expansion of `#[wasm_bindgen]` and `#[wasm_bindgen(start)]` emits
//! `extern "C"` glue against the `__wbindgen_*` runtime that the host
//! JS resolves at module load — those lines are unreachable from
//! `cargo test` (which links the lib as an rlib without the wasm
//! runtime) and from `cargo llvm-cov` (which instruments the same
//! native test binary). `codecov.yml` excludes this file from coverage
//! measurement for that reason; integration coverage of the actual ABI
//! thunks runs under `wasm-pack test --node` against the
//! `#[cfg(all(test, target_arch = "wasm32"))] mod wasm_tests` block in `lib.rs`
//! (issue #2352).
//!
//! Every function here is a thin wrapper around a `crate::*_inner` /
//! `crate::do_*` / `crate::*_core` helper in `lib.rs`. Business logic —
//! parsing, transposition, render-pipeline dispatch, JSON
//! serialisation — belongs in `lib.rs`. This file holds:
//!
//! - The `console_warn` JS import that backs `flush_warnings`.
//! - `JsValue`-returning helpers (`parse_options`, `resolve_config`,
//!   `render_string_inner`, …) that the `#[wasm_bindgen]` entry points
//!   compose into the public API.
//! - The `#[wasm_bindgen]` public entry points themselves.
//! - The `#[wasm_bindgen(typescript_custom_section)]` blocks that
//!   shape the emitted `.d.ts`.
//!
//! If you find yourself adding non-trivial logic here, move it down to
//! `lib.rs` and call it from a new wrapper — the unit-testable surface
//! lives there. The three bindings expose the same surface, so any new public API
//! added here must also land in `crates/napi/src/bindings.rs` and
//! `crates/ffi/src/lib.rs` in the same PR.

use chordsketch_chordpro::binding_error::{self, BindingError};
use serde::Serialize;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;

use crate::WarningPayload;
use crate::{
    ChordDiagramOptions, RenderOptions, chord_diagram_svg_inner, do_chord_typography,
    do_convert_chordpro_to_irealb, do_convert_irealb_to_chordpro_text, do_directive_value_options,
    do_list_directives, do_parse_chordpro, do_parse_irealb, do_render_ireal_svg, do_render_string,
    do_serialize_irealb, render_string_with_warnings_core, resolve_config_inner, validate_inner,
    warning_payloads,
};

// `do_render_bytes` / `render_bytes_with_warnings_core` /
// `do_render_ireal_png` / `do_render_ireal_pdf` only compile when the
// `png-pdf` Cargo feature is on (gated to keep the lean
// `@chordsketch/wasm` bundle free of the resvg / svg2pdf transitive
// surface — see crate-level docstring + #2466). Import them
// conditionally so the lean bundle builds clean.
#[cfg(feature = "png-pdf")]
use crate::{
    do_render_bytes, do_render_ireal_pdf, do_render_ireal_png, render_bytes_with_warnings_core,
};

/// Set up the panic hook on module instantiation so any unexpected panic
/// in the renderer surfaces in the JavaScript console with a Rust
/// backtrace instead of an opaque `unreachable executed`. See #1052.
#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// Serialize `value` to a `JsValue`, encoding Rust maps
/// (`BTreeMap` / `HashMap`) as **plain JS objects** (`{ k: v }`)
/// rather than `serde_wasm_bindgen`'s default ES `Map`.
///
/// Every React / TS consumer of this surface reads payloads with
/// `obj[key]`, which returns `undefined` on an ES `Map`. Every
/// JS-object-returning entry point routes through this helper so a
/// map field added to any payload cannot arrive as an ES `Map`.
fn to_js_value<T>(value: &T) -> Result<JsValue, JsValue>
where
    T: Serialize + ?Sized,
{
    value
        .serialize(
            &serde_wasm_bindgen::Serializer::new()
                .serialize_maps_as_objects(true)
                // "No value" is `null` on every export, as in the Node.js addon.
                .serialize_missing_as_null(true),
        )
        .map_err(|e| JsValue::from_str(&e.to_string()))
}

/// JS `console.warn` binding, used by [`crate::flush_warnings`] to
/// surface render warnings (transpose saturation, chorus recall
/// limits, deny-listed metadata overrides) to developers in the
/// browser console.
///
/// On wasm32 this resolves to the global `console.warn`. On native test
/// targets it's a no-op so the unit tests in `lib.rs` (which run with
/// `cargo test`, not `wasm-pack test`) still compile and run.
///
/// See #1051 — the previous code path called `render_songs_with_transpose`,
/// which forwards warnings to `eprintln!`. In a browser WASM context
/// stderr is dropped; in Node.js it goes to a console nobody reads.
/// Routing warnings through `console.warn` makes them observable in dev
/// tools without changing the public API surface.
#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = warn)]
    pub(crate) fn console_warn(s: &str);
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn console_warn(_s: &str) {}

/// Turn a [`BindingError`] into the thrown value: a JS `Error` whose `code`
/// property names the kind of failure.
fn js_error(error: BindingError) -> JsValue {
    let thrown = js_sys::Error::new(&error.message);
    // `Reflect::set` on a freshly constructed `Error` cannot fail.
    let _ = js_sys::Reflect::set(
        &thrown,
        &JsValue::from_str("code"),
        &JsValue::from_str(error.code.as_str()),
    );
    thrown.into()
}

fn invalid_argument(message: &str) -> JsValue {
    js_error(BindingError::invalid_argument(message))
}

fn is_missing(value: &JsValue) -> bool {
    value.is_undefined() || value.is_null()
}

/// The first key of the object `value` that is not one of `keys`.
fn unexpected_key(value: &JsValue, keys: &[&str]) -> Option<String> {
    js_sys::Object::keys(value.unchecked_ref::<js_sys::Object>())
        .iter()
        .map(|key| key.as_string().unwrap_or_default())
        .find(|key| !keys.contains(&key.as_str()))
}

fn is_plain_object(value: &JsValue) -> bool {
    value.is_object() && !js_sys::Array::is_array(value)
}

/// Check that `options` is an object carrying only `keys`. `false` for
/// `undefined` / `null`, which select every default.
fn check_options(options: &JsValue, keys: &[&str]) -> Result<bool, JsValue> {
    if is_missing(options) {
        return Ok(false);
    }
    if !is_plain_object(options) {
        return Err(invalid_argument("options must be an object"));
    }
    match unexpected_key(options, keys) {
        Some(key) => Err(js_error(BindingError::unknown_option(&key, keys))),
        None => Ok(true),
    }
}

/// The property `name` of `object`; `None` when it is `undefined` / `null`.
fn property(object: &JsValue, name: &str) -> Result<Option<JsValue>, JsValue> {
    let value = js_sys::Reflect::get(object, &JsValue::from_str(name))?;
    Ok((!is_missing(&value)).then_some(value))
}

/// The string property `name` of an options object.
fn string_option(options: &JsValue, name: &str) -> Result<Option<String>, JsValue> {
    property(options, name)?
        .map(|value| {
            value.as_string().ok_or_else(|| {
                invalid_argument(&format!("invalid {name} option: expected a string"))
            })
        })
        .transpose()
}

/// Read a `RenderOptions` object. `undefined` / `null`, for the object or for
/// a property, selects the default.
fn parse_options(options: JsValue) -> Result<RenderOptions, JsValue> {
    if !check_options(&options, &binding_error::RENDER_OPTION_KEYS)? {
        return Ok(RenderOptions::default());
    }
    let transpose = match property(&options, "transpose")? {
        None => 0,
        Some(value) => {
            let number = value
                .as_f64()
                .ok_or_else(|| invalid_argument("invalid transpose: expected a number"))?;
            binding_error::transpose_from_number(number).map_err(js_error)?
        }
    };
    Ok(RenderOptions {
        transpose,
        config: string_option(&options, "config")?,
    })
}

/// Read a `ChordDiagramOptions` object.
fn parse_chord_diagram_options(options: JsValue) -> Result<ChordDiagramOptions, JsValue> {
    if !check_options(&options, &binding_error::CHORD_DIAGRAM_OPTION_KEYS)? {
        return Ok(ChordDiagramOptions::default());
    }
    let compact = property(&options, "compact")?
        .map(|value| {
            value
                .as_bool()
                .ok_or_else(|| invalid_argument("invalid compact option: expected a boolean"))
        })
        .transpose()?
        .unwrap_or(false);
    Ok(ChordDiagramOptions {
        defines: parse_defines(property(&options, "defines")?)?,
        orientation: string_option(&options, "orientation")?,
        compact,
    })
}

/// Read a `DiagramPitchesOptions` object.
fn parse_diagram_pitches_options(options: JsValue) -> Result<Vec<(String, String)>, JsValue> {
    if !check_options(&options, &binding_error::DIAGRAM_PITCHES_OPTION_KEYS)? {
        return Ok(Vec::new());
    }
    parse_defines(property(&options, "defines")?)
}

/// Read the `defines` option: an array of `{ name, raw }` objects.
fn parse_defines(defines: Option<JsValue>) -> Result<Vec<(String, String)>, JsValue> {
    let Some(defines) = defines else {
        return Ok(Vec::new());
    };
    let entries = defines
        .dyn_into::<js_sys::Array>()
        .map_err(|_| js_error(BindingError::invalid_defines()))?;
    entries
        .iter()
        .enumerate()
        .map(|(index, entry)| {
            let malformed = || js_error(BindingError::invalid_define(index));
            if !is_plain_object(&entry)
                || unexpected_key(&entry, &binding_error::CHORD_DEFINE_KEYS).is_some()
            {
                return Err(malformed());
            }
            let string = |name: &str| {
                property(&entry, name)?
                    .and_then(|value| value.as_string())
                    .ok_or_else(malformed)
            };
            Ok((string("name")?, string("raw")?))
        })
        .collect()
}

/// `null` for "no value", as in the Node.js addon.
fn string_or_null(value: Option<String>) -> JsValue {
    value.map_or(JsValue::NULL, JsValue::from)
}

fn bytes_or_null(value: Option<Vec<u8>>) -> JsValue {
    value.map_or(JsValue::NULL, |bytes| {
        js_sys::Uint8Array::from(bytes.as_slice()).into()
    })
}

fn resolve_config(opts: &RenderOptions) -> Result<chordsketch_chordpro::config::Config, JsValue> {
    resolve_config_inner(opts).map_err(js_error)
}

/// Resolve config and dispatch a string-returning render call.
fn render_string_inner(
    input: &str,
    opts: RenderOptions,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> chordsketch_chordpro::RenderResult<String>,
) -> Result<String, JsValue> {
    let config = resolve_config(&opts)?;
    Ok(do_render_string(input, &config, opts.transpose, render_fn))
}

/// Resolve config and dispatch a bytes-returning render call.
///
/// See [`render_string_inner`]. Gated by `png-pdf` — only the PDF
/// renderer surface uses this helper (#2466).
#[cfg(feature = "png-pdf")]
fn render_bytes_inner(
    input: &str,
    opts: RenderOptions,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> chordsketch_chordpro::RenderResult<Vec<u8>>,
) -> Result<Vec<u8>, JsValue> {
    let config = resolve_config(&opts)?;
    Ok(do_render_bytes(input, &config, opts.transpose, render_fn))
}

/// Render ChordPro input as a complete HTML document.
///
/// `options` is a `RenderOptions` object:
/// - `transpose`: semitone offset (integer in `i8` range; the renderer
///   reduces modulo 12 internally)
/// - `config`: preset name ("guitar", "ukulele") or inline RRJSON string
///
/// Leaving it out, or passing `null`, selects the defaults.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderHtml)]
pub fn render_html(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<String, JsValue> {
    render_string_inner(
        input,
        parse_options(options)?,
        chordsketch_render_html::render_songs_with_warnings,
    )
}

/// Render ChordPro input as plain text.
///
/// See [`render_html`] for `options`.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderText)]
pub fn render_text(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<String, JsValue> {
    render_string_inner(
        input,
        parse_options(options)?,
        chordsketch_render_text::render_songs_with_warnings,
    )
}

/// Render ChordPro input as a PDF document, returned as a `Uint8Array`.
///
/// See [`render_html`] for `options`.
///
/// Only available when the `png-pdf` feature is enabled — i.e. in
/// the `@chordsketch/wasm-export` bundle (#2466). The lean
/// `@chordsketch/wasm` bundle omits this entry to keep the heavy
/// `chordsketch-render-pdf` transitive deps out of the playground
/// load path.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[cfg(feature = "png-pdf")]
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderPdf)]
pub fn render_pdf(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<Vec<u8>, JsValue> {
    render_bytes_inner(
        input,
        parse_options(options)?,
        chordsketch_render_pdf::render_songs_with_warnings,
    )
}

/// Render ChordPro input as a body-only HTML fragment.
///
/// Unlike [`render_html`], the returned string is just the
/// `<article class="song">...</article>` markup — no `<!DOCTYPE>`, `<html>`,
/// `<head>`, `<title>`, or embedded `<style>` block. Use this from
/// hosts that supply their own document envelope (the playground's
/// `<iframe srcdoc>`, the desktop Tauri shell, the VS Code WebView
/// preview) so the rendered chord-over-lyrics layout does not depend
/// on HTML5's nested-document recovery rules — see #2279.
///
/// Pair with [`render_html_css`] to obtain the matching stylesheet.
///
/// See [`render_html`] for `options`.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderHtmlBody)]
pub fn render_html_body(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<String, JsValue> {
    render_string_inner(
        input,
        parse_options(options)?,
        chordsketch_render_html::render_songs_body_with_warnings,
    )
}

/// Return the canonical chord-over-lyrics CSS that [`render_html`] embeds
/// inside `<style>`.
///
/// Pair with [`render_html_body`] when the consumer is supplying its own
/// document envelope. The result depends only on the options, so consumers
/// can hash it for cache-busting filenames or compare it against an expected
/// hash to detect renderer-CSS drift across versions. `settings.wraplines`
/// of the config is honoured: when false, the `.line` rule emits
/// `flex-wrap: nowrap`.
///
/// See [`render_html`] for `options`.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderHtmlCss)]
pub fn render_html_css(
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<String, JsValue> {
    let opts = parse_options(options)?;
    let config = resolve_config(&opts)?;
    Ok(chordsketch_render_html::render_html_css_with_config(
        &config,
    ))
}

/// Structured render result returned by the `*_with_warnings` family.
///
/// Serialized to a plain JS object `{ output, warnings }` where
/// `warnings` is an array of strings captured from the renderer's
/// internal `RenderResult::warnings` instead of being forwarded to
/// `console.warn`. See issue #1827 — callers embedding the WASM
/// package in a UI need structured access to show warnings inline
/// or suppress them programmatically.
#[derive(Serialize)]
struct StringWithWarnings {
    output: String,
    warnings: Vec<WarningPayload>,
}

/// String-returning render that captures warnings instead of
/// forwarding them to `console.warn`.
///
/// Config resolution is shared with
/// `render_string_inner` via [`resolve_config`]. Wasm-bindgen wrapper
/// over [`crate::render_string_with_warnings_core`] — the wrapper
/// exists solely to pack `(output, warnings)` into a `JsValue` via
/// `serde_wasm_bindgen::to_value`, which can only be called on a
/// wasm32 target / under `wasm-pack test --node`.
fn render_string_with_warnings_inner(
    input: &str,
    opts: RenderOptions,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> chordsketch_chordpro::RenderResult<String>,
) -> Result<JsValue, JsValue> {
    let (output, warnings) =
        render_string_with_warnings_core(input, &opts, render_fn).map_err(js_error)?;
    let payload = StringWithWarnings {
        output,
        warnings: warning_payloads(warnings),
    };
    to_js_value(&payload)
}

/// Bytes-returning render that captures warnings and returns a JS
/// object `{ output: Uint8Array, warnings: ChordSketchWarning[] }`.
///
/// Built manually via `js_sys::Object` so the PDF bytes reach JS as a
/// proper `Uint8Array` rather than the plain array `serde_wasm_bindgen`
/// would produce from a `Vec<u8>` field.
///
/// Accepts `RenderOptions` to match [`render_string_with_warnings_inner`].
/// The wasm32 path constructs a `js_sys::Object` with a `Uint8Array`
/// output; on native tests we fall back to the serde serialization
/// (which is dead-code unless a test deliberately exercises this
/// shell — `wasm-pack test --node` covers the `Uint8Array` path).
#[cfg(all(feature = "png-pdf", target_arch = "wasm32"))]
fn render_bytes_with_warnings_inner(
    input: &str,
    opts: RenderOptions,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> chordsketch_chordpro::RenderResult<Vec<u8>>,
) -> Result<JsValue, JsValue> {
    let (bytes, warnings) =
        render_bytes_with_warnings_core(input, &opts, render_fn).map_err(js_error)?;
    let obj = js_sys::Object::new();
    let arr = js_sys::Uint8Array::from(bytes.as_slice());
    js_sys::Reflect::set(&obj, &JsValue::from_str("output"), &arr.into())?;
    let warnings_js = to_js_value(&warning_payloads(warnings))?;
    js_sys::Reflect::set(&obj, &JsValue::from_str("warnings"), &warnings_js)?;
    Ok(obj.into())
}

#[cfg(all(feature = "png-pdf", not(target_arch = "wasm32")))]
fn render_bytes_with_warnings_inner(
    input: &str,
    opts: RenderOptions,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> chordsketch_chordpro::RenderResult<Vec<u8>>,
) -> Result<JsValue, JsValue> {
    // On native test targets, js_sys types are unavailable. Fall back to
    // a serde serialization so the unit tests can at least round-trip
    // the *structure* of the return value (the byte payload lands as a
    // plain array, which is fine for shape-only tests).
    let (bytes, warnings) =
        render_bytes_with_warnings_core(input, &opts, render_fn).map_err(js_error)?;
    #[derive(Serialize)]
    struct BytesWithWarnings {
        output: Vec<u8>,
        warnings: Vec<WarningPayload>,
    }
    to_js_value(&BytesWithWarnings {
        output: bytes,
        warnings: warning_payloads(warnings),
    })
}

/// Render ChordPro input as HTML and return `{ output, warnings }`.
///
/// Unlike [`render_html`], this captures renderer warnings as structured
/// data instead of forwarding them to `console.warn`, for callers that need
/// warning-driven UI (inline banners, telemetry, selective suppression).
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderHtmlWithWarnings, unchecked_return_type = "TextRenderWithWarnings")]
pub fn render_html_with_warnings(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    render_string_with_warnings_inner(
        input,
        parse_options(options)?,
        chordsketch_render_html::render_songs_with_warnings,
    )
}

/// Render ChordPro input as plain text and return `{ output, warnings }`.
///
/// See [`render_html_with_warnings`] for the warnings contract.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderTextWithWarnings, unchecked_return_type = "TextRenderWithWarnings")]
pub fn render_text_with_warnings(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    render_string_with_warnings_inner(
        input,
        parse_options(options)?,
        chordsketch_render_text::render_songs_with_warnings,
    )
}

/// Render ChordPro input as a PDF byte stream and return
/// `{ output: Uint8Array, warnings: ChordSketchWarning[] }`.
///
/// See [`render_html_with_warnings`] for the warnings contract. Only in the
/// `@chordsketch/wasm-export` build (#2466).
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[cfg(feature = "png-pdf")]
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderPdfWithWarnings, unchecked_return_type = "PdfRenderWithWarnings")]
pub fn render_pdf_with_warnings(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    render_bytes_with_warnings_inner(
        input,
        parse_options(options)?,
        chordsketch_render_pdf::render_songs_with_warnings,
    )
}

/// Render ChordPro input as a body-only HTML fragment and return
/// `{ output, warnings }`.
///
/// See [`render_html_body`] for the fragment contract and
/// [`render_html_with_warnings`] for the warnings contract.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderHtmlBodyWithWarnings, unchecked_return_type = "TextRenderWithWarnings")]
pub fn render_html_body_with_warnings(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    render_string_with_warnings_inner(
        input,
        parse_options(options)?,
        chordsketch_render_html::render_songs_body_with_warnings,
    )
}

/// Returns the ChordSketch library version.
#[must_use]
#[wasm_bindgen]
pub fn version() -> String {
    chordsketch_chordpro::version().to_string()
}

/// Render a chord diagram to SVG for the given chord name and
/// instrument.
///
/// `instrument` accepts (case-insensitive): `"guitar"`, `"ukulele"`
/// (alias `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`).
/// `chord` is a standard ChordPro chord name (e.g. `"Am"`, `"C#m7"`,
/// `"Bb"`). Flat spellings are normalised to sharps via the same
/// path the core crate uses for its built-in voicing database
/// lookup.
///
/// Returns `None` (JavaScript `null`) when the chord or instrument
/// is not known to the built-in voicing database. Hosts typically
/// render a plain-text fallback (`"Chord not found"`) for that
/// case; see the `<ChordDiagram>` component in `@chordsketch/react`
/// for the reference UI.
///
/// Output is inline SVG (`<svg>…</svg>`), suitable for injection
/// into the DOM via `innerHTML` or React's
/// `dangerouslySetInnerHTML`. Viewers that can rasterise SVG
/// (every modern browser) display the diagram directly; consumers
/// that need raster output can pipe the SVG through a library like
/// `resvg` or `canvg`.
///
/// `options` is a `ChordDiagramOptions` object:
/// - `defines`: `{ name, raw }` voicings from the song's `{define}`
///   directives, consulted before the built-in database (`raw` is the
///   directive body, e.g. `"base-fret 1 frets 3 3 0 0 1 3"`).
/// - `orientation`: `"vertical"` (default) or `"horizontal"`
///   (case-insensitive; reader view, high pitch on top).
/// - `compact`: the smaller above-a-lyric layout of the
///   `{diagrams: inline}` / `{diagrams: hover}` modes. The SVG root carries
///   an extra `chord-diagram-compact` / `keyboard-diagram-compact` class.
///
/// # Errors
///
/// Throws a `ChordSketchError` on unknown instrument or invalid options.
/// Unknown chords are signalled by returning `null`, not an error.
#[must_use = "callers must handle the unknown-instrument error"]
#[wasm_bindgen(js_name = chordDiagramSvg, unchecked_return_type = "string | null")]
pub fn chord_diagram_svg(
    chord: &str,
    instrument: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "ChordDiagramOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    chord_diagram_svg_inner(chord, instrument, &parse_chord_diagram_options(options)?)
        .map(string_or_null)
        .map_err(js_error)
}

/// Constituent pitches of a chord as MIDI note numbers, for driving an
/// audio synth (the React `useChordAudio` chord-playback surface, #2650).
///
/// Returns `null` when `chord` is not parseable as a chord; otherwise
/// a `Uint8Array` of ascending, de-duplicated MIDI note numbers describing
/// a block voicing (root, third, fifth, plus any extension / altered /
/// added tones, with a slash bass dropped one octave below the root).
///
/// Thin wrapper over [`chordsketch_chordpro::chord_pitches`] via the
/// pure-Rust `chord_pitches_inner`. Sister-site to the NAPI
/// `chordPitches` export and the FFI `chord_pitches` function.
#[wasm_bindgen(js_name = chordPitches, unchecked_return_type = "Uint8Array | null")]
#[must_use]
pub fn chord_pitches(chord: &str) -> JsValue {
    bytes_or_null(crate::chord_pitches_inner(chord))
}

/// MIDI note numbers **sounded** by the chord diagram drawn for
/// `(chord, instrument)` — for auditioning a diagram as exactly the shape it
/// depicts, rather than the instrument-agnostic block voicing
/// [`chord_pitches`] returns from the chord *name*.
///
/// Fretted instruments (`"guitar"`, `"ukulele"` / `"uke"`, `"charango"`) return one pitch
/// per non-muted string in string (strum) order, keeping octave doublings;
/// keyboard instruments (`"piano"`, `"keyboard"`, `"keys"`) return the
/// highlighted keys. `options.defines` is the same `{ name, raw }` list
/// [`chord_diagram_svg`] accepts (ignored for keyboard, matching the SVG
/// path). The accepted instrument set is the same as [`chord_diagram_svg`]'s;
/// any other instrument is an `UnknownInstrument` error. Returns `null` when
/// no diagram is available.
///
/// Thin wrapper over the pure-Rust `diagram_pitches_inner`. Sister-site to the
/// NAPI `diagramPitches` export and the FFI `diagram_pitches` function.
///
/// # Errors
///
/// Throws a `ChordSketchError` when `instrument` is unsupported or `options`
/// is invalid.
#[must_use = "callers must handle input errors"]
#[wasm_bindgen(js_name = diagramPitches, unchecked_return_type = "Uint8Array | null")]
pub fn diagram_pitches(
    chord: &str,
    instrument: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "DiagramPitchesOptions | null")]
    options: JsValue,
) -> Result<JsValue, JsValue> {
    let defines = parse_diagram_pitches_options(options)?;
    crate::diagram_pitches_inner(chord, instrument, &defines)
        .map(bytes_or_null)
        .map_err(js_error)
}

/// Constituent tones of a chord spelled for staff notation — note letter,
/// signed accidental, octave, and MIDI — for drawing the chord on a
/// five-line staff (the React `<ChordStaff>` surface, #2695).
///
/// Returns `null` when `chord` is not parseable as a chord; otherwise a
/// JS array of `{letter, accidental, octave, midi}` objects, ascending by
/// pitch (a slash bass sorts first). Each tone is spelled diatonically from
/// the chord's structure so it lands on its conventional staff line (e.g.
/// `Ebm7` → E♭ G♭ B♭ D♭, not D♯ F♯ A♯ C♯).
///
/// Thin wrapper over [`chordsketch_chordpro::chord_staff_notes`] via the
/// pure-Rust `chord_staff_notes_inner`. Sister-site to the NAPI
/// `chordStaffNotes` export and the FFI `chord_staff_notes` function.
///
/// # Errors
///
/// Throws a `ChordSketchError` only if serialisation fails — a
/// defensive path callers can treat as infallible in normal use.
// No `#[must_use]`: like the sibling `validate` / `listDirectives` JsValue
// exports, the return is a `Result` (already `#[must_use]`), so a bare
// attribute would be redundant (clippy::double_must_use). The NAPI / FFI
// `chord_staff_notes` return a plain `Option` value and DO mark `#[must_use]`,
// matching their own `chord_pitches` siblings.
#[wasm_bindgen(js_name = chordStaffNotes, skip_typescript)]
pub fn chord_staff_notes(chord: &str) -> Result<JsValue, JsValue> {
    to_js_value(&crate::chord_staff_notes_inner(chord))
}

/// Ascending one-octave scale of a musical key as MIDI note numbers, for
/// auditioning the key by ear — the movable-do "do re mi fa sol la ti do"
/// (the React `useKeyAudio` key-audition surface).
///
/// `key` is a ChordPro `{key}` value (`"C"`, `"Am"`, `"Bb"`, `"F#m"`, …).
/// Major keys yield the major scale; minor keys the natural-minor scale.
/// Returns `null` when `key` is not parseable as a chord; otherwise a
/// `Uint8Array` of eight ascending MIDI note numbers (the seven scale
/// degrees plus the octave).
///
/// Thin wrapper over [`chordsketch_chordpro::key_scale_pitches`] via the
/// pure-Rust `key_scale_pitches_inner`. Sister-site to the NAPI
/// `keyScalePitches` export and the FFI `key_scale_pitches` function.
#[wasm_bindgen(js_name = keyScalePitches, unchecked_return_type = "Uint8Array | null")]
#[must_use]
pub fn key_scale_pitches(key: &str) -> JsValue {
    bytes_or_null(crate::key_scale_pitches_inner(key))
}

/// Tonic triad of a musical key as MIDI note numbers — the "do mi sol"
/// chord strummed after the scale in a key audition.
///
/// Major keys yield a major triad, minor keys a minor triad. A key is a
/// tonal centre, not a chord: the strict key grammar (issue #2665) rejects
/// an extension on a key (`"Cmaj7"`) outright rather than reducing it.
/// Returns `null` when `key` is not a well-formed key; otherwise a
/// `Uint8Array` of three ascending MIDI note numbers.
///
/// Thin wrapper over [`chordsketch_chordpro::key_tonic_triad`] via the
/// pure-Rust `key_tonic_triad_inner`. Sister-site to the NAPI
/// `keyTonicTriad` export and the FFI `key_tonic_triad` function.
#[wasm_bindgen(js_name = keyTonicTriad, unchecked_return_type = "Uint8Array | null")]
#[must_use]
pub fn key_tonic_triad(key: &str) -> JsValue {
    bytes_or_null(crate::key_tonic_triad_inner(key))
}

/// Validate ChordPro input and return any parse errors as structured
/// records.
///
/// Returns a JS array of `{line, column, message}` objects — empty if the
/// input is valid. Matches the NAPI binding's `ValidationError[]` shape
/// (#1990) and the FFI binding's `ValidationError` dictionary (#2009).
///
/// # Errors
///
/// Throws a `ChordSketchError` if serialisation fails. In practice,
/// `serde_wasm_bindgen::to_value` only fails on programmer error, so
/// this is a defensive return path — callers can treat it as infallible
/// in normal use.
// Tell wasm-bindgen to skip its auto-generated TypeScript declaration for
// `validate` (which would emit `validate(input: string): any` because the
// Rust signature returns `JsValue`) and inject our own precise one via the
// `typescript_custom_section` block below. See #2018 for the rationale —
// downstream TypeScript consumers of `@chordsketch/wasm` should see the
// same `ValidationError[]` shape the NAPI binding already provides.
#[must_use = "callers must handle validation errors"]
#[wasm_bindgen(js_name = validate, skip_typescript)]
pub fn validate(input: &str) -> Result<JsValue, JsValue> {
    to_js_value(&validate_inner(input))
}

#[wasm_bindgen(typescript_custom_section)]
const ERRORS_AND_OPTIONS_TS: &'static str = r#"
/** The kind of failure carried by a {@link ChordSketchError}. */
export type ChordSketchErrorCode =
  | "InvalidArgument"
  | "InvalidConfig"
  | "UnknownInstrument"
  | "ConversionFailed";

/**
 * What every export throws when it rejects its input. Branch on `code`; the
 * wording of `message` may change between releases.
 */
export interface ChordSketchError extends Error {
  code: ChordSketchErrorCode;
}

/**
 * Options of the rendering and parsing exports. A `null` or `undefined`
 * property selects the default. Any other key throws `InvalidArgument`.
 */
export interface RenderOptions {
  /** Semitone offset, an integer in -128..=127. Defaults to 0. */
  transpose?: number | null;
  /** A preset name (e.g. "guitar", "ukulele") or inline RRJSON. */
  config?: string | null;
}

/** Result of the text / HTML `*WithWarnings` exports. */
export interface TextRenderWithWarnings {
  output: string;
  warnings: ChordSketchWarning[];
}

/** Result of the PDF `*WithWarnings` exports. */
export interface PdfRenderWithWarnings {
  output: Uint8Array;
  warnings: ChordSketchWarning[];
}

/** A chord voicing from a `{define}` directive. */
export interface ChordDefine {
  /** Chord name, e.g. "Gsus4". */
  name: string;
  /** Directive body, e.g. "base-fret 1 frets 3 3 0 0 1 3". */
  raw: string;
}

/** Options of {@link chordDiagramSvg}. Any other key throws `InvalidArgument`. */
export interface ChordDiagramOptions {
  /** Song-level voicings, consulted before the built-in database. */
  defines?: ChordDefine[] | null;
  /** Defaults to "vertical". */
  orientation?: ChordDiagramOrientation | null;
  /** The smaller above-a-lyric layout. Defaults to false. */
  compact?: boolean | null;
}

/** Options of {@link diagramPitches}. Any other key throws `InvalidArgument`. */
export interface DiagramPitchesOptions {
  /** Song-level voicings, consulted before the built-in database. */
  defines?: ChordDefine[] | null;
}

/** Result of `parseChordproWithWarnings`. */
export interface ParseChordproResult {
  /** The song AST as a JSON string. */
  ast: string;
  warnings: ChordSketchWarning[];
  /** The song's `{key}` after transposition; absent when unchanged. */
  transposedKey?: string;
}
"#;

#[wasm_bindgen(typescript_custom_section)]
const VALIDATION_ERROR_TS: &'static str = r#"
/**
 * A single validation issue reported by {@link validate}.
 *
 * Matches the NAPI (`@chordsketch/node`) `ValidationError` interface and the
 * UDL `ValidationError` dictionary exposed by the FFI bindings.
 */
export interface ValidationError {
  /** One-based line number where the issue was detected. */
  line: number;
  /** One-based column number where the issue was detected. */
  column: number;
  /** Human-readable description of the issue. */
  message: string;
}

/**
 * Validate ChordPro input and return any parse errors as structured records.
 *
 * Returns an empty array if the input is valid.
 */
export function validate(input: string): ValidationError[];

/**
 * Chord-diagram layout. `"horizontal"` is the Japanese tablature layout (nut
 * on the left, reader view with high pitch on top). `null` / `undefined`
 * select `"vertical"`; any other string throws `InvalidArgument`.
 */
export type ChordDiagramOrientation = "vertical" | "horizontal";

/**
 * One staff-placed chord tone returned by {@link chordStaffNotes}.
 *
 * Matches the NAPI (`@chordsketch/node`) `StaffNote` interface and the UDL
 * `StaffNote` dictionary exposed by the FFI bindings.
 */
export interface StaffNote {
  /** Note letter the tone is spelled on, `"A"`–`"G"`. */
  letter: string;
  /**
   * Signed accidental as a semitone offset on {@link letter}: `-1` flat,
   * `0` natural, `1` sharp, `±2` double. For enharmonically-extreme roots
   * (e.g. `Cbdim7`'s triple-flat seventh) the value reaches `±3` — renderers
   * must handle the full `-3..=3` range, not assume `±2` is the maximum.
   */
  accidental: number;
  /** Scientific-pitch-notation octave (middle C = C4). */
  octave: number;
  /** Absolute MIDI note number, consistent with the spelling. */
  midi: number;
}

/**
 * Constituent tones of a chord spelled for staff notation, ascending by
 * pitch (a slash bass sorts first).
 *
 * Returns `null` when `chord` is not parseable as a chord. Each tone is
 * spelled diatonically from the chord's structure (e.g. `Ebm7` → E♭ G♭ B♭ D♭,
 * not D♯ F♯ A♯ C♯) so a renderer can place it on its conventional staff line.
 */
export function chordStaffNotes(chord: string): StaffNote[] | null;
"#;

/// Return the ChordPro directive catalog as a JS array of `DirectiveInfo`
/// objects.
///
/// Each entry carries the directive's canonical `name`, its `aliases`, the
/// `valueKind` (`"none"` / `"freeform"` / `"enum"`), the allowed `values`
/// (non-empty only for `"enum"`), and a one-line `summary`. The web
/// editor's completion source and the playground's directive picker both
/// consume this so they offer the same directive set the LSP does, sourced
/// from the single catalog in `chordsketch_chordpro::directive_catalog`.
///
/// # Errors
///
/// Throws a `ChordSketchError` only if serialisation fails — a
/// defensive path callers can treat as infallible in normal use.
#[must_use = "callers must handle serialisation errors"]
#[wasm_bindgen(js_name = listDirectives, skip_typescript)]
pub fn list_directives() -> Result<JsValue, JsValue> {
    to_js_value(&do_list_directives())
}

/// Return the allowed value set for an enum-valued directive (alias-aware),
/// or `null` for free-form / value-less directives and unknown names.
///
/// # Errors
///
/// Throws a `ChordSketchError` only if serialisation fails.
#[must_use = "callers must handle serialisation errors"]
#[wasm_bindgen(js_name = directiveValueOptions, skip_typescript)]
pub fn directive_value_options(name: &str) -> Result<JsValue, JsValue> {
    to_js_value(&do_directive_value_options(name))
}

#[wasm_bindgen(typescript_custom_section)]
const DIRECTIVE_CATALOG_TS: &'static str = r#"
/**
 * A single directive-catalog entry returned by {@link listDirectives}.
 * The web editor's completion source and the playground's
 * directive picker drive their directive lists off this shared catalog so
 * they offer the same set the LSP / VS Code completion does.
 */
export interface DirectiveInfo {
  /** Canonical directive name (e.g. `"diagrams"`, `"title"`). */
  name: string;
  /** Recognised aliases for the directive (e.g. `["t"]` for `title`). */
  aliases: string[];
  /**
   * Shape of the directive's value:
   * - `"none"`     — value-less (`{new_song}`);
   * - `"freeform"` — free text (`{title: ...}`);
   * - `"enum"`     — a fixed set, surfaced in `values`.
   */
  valueKind: "none" | "freeform" | "enum";
  /** Allowed values when `valueKind === "enum"`; empty otherwise. */
  values: string[];
  /** One-line human-readable summary of the directive. */
  summary: string;
}

/**
 * Return the ChordPro directive catalog as an array of {@link DirectiveInfo}.
 */
export function listDirectives(): DirectiveInfo[];

/**
 * Return the allowed value set for an enum-valued directive (alias-aware),
 * or `null` for free-form / value-less directives and unknown names.
 */
export function directiveValueOptions(name: string): string[] | null;
"#;

/// Serializable shape returned by [`parse_chordpro_with_warnings`].
///
/// Mirrors the `ConversionWithWarnings` shape used by the
/// `convertChordpro*` exports so the React surface can plumb
/// warnings through a uniform `{ ast, warnings }` channel
/// regardless of which wasm function it called. `ast` carries the
/// JSON document produced by [`crate::do_parse_chordpro`];
/// `warnings` lists the recoverable parser and validator findings,
/// each with its kind, message and source position.
#[derive(Debug, Serialize)]
struct ParseChordproResult {
    ast: String,
    warnings: Vec<WarningPayload>,
    /// The song-primary `{key}` as it sounds where it is declared,
    /// present only when that differs from the authored value.
    /// Absent otherwise. Every other `{key}` carries its own
    /// `soundingKey` inside `ast`.
    #[serde(rename = "transposedKey", skip_serializing_if = "Option::is_none")]
    transposed_key: Option<String>,
}

/// Parse a ChordPro source string into an AST JSON document.
///
/// Returns the parsed [`chordsketch_chordpro::ast::Song`] as a
/// JSON object matching the shape declared in
/// `packages/react/src/chordpro-ast.ts`. Recoverable parse issues
/// are surfaced through the lenient parser's warnings channel and
/// drop on the floor at this entry point; a structured
/// `withWarnings` variant is tracked as a follow-up and not part
/// of this PR.
///
/// # Errors
///
/// Throws a `ChordSketchError` when the parser cannot start
/// (e.g., input exceeds the lenient parser's hard preconditions).
/// Parse ChordPro input into the AST, as a JSON string.
///
/// See [`render_html`] for `options`.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle parse errors"]
#[wasm_bindgen(js_name = parseChordpro)]
pub fn parse_chordpro(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<String, JsValue> {
    let opts = parse_options(options)?;
    do_parse_chordpro(input, Some(&opts))
        .map(|(json, _, _)| json)
        .map_err(js_error)
}

/// [`parse_chordpro`] together with the warnings of the parse and the sounding
/// key.
///
/// # Errors
///
/// Throws a `ChordSketchError` on invalid options.
#[must_use = "callers must handle parse errors"]
#[wasm_bindgen(js_name = parseChordproWithWarnings, unchecked_return_type = "ParseChordproResult")]
pub fn parse_chordpro_with_warnings(
    input: &str,
    #[wasm_bindgen(unchecked_optional_param_type = "RenderOptions | null")] options: JsValue,
) -> Result<JsValue, JsValue> {
    let opts = parse_options(options)?;
    let (ast, warnings, transposed_key) =
        do_parse_chordpro(input, Some(&opts)).map_err(js_error)?;
    to_js_value(&ParseChordproResult {
        ast,
        warnings: warning_payloads(warnings),
        transposed_key,
    })
}

#[must_use = "callers must handle conversion errors"]
#[wasm_bindgen(js_name = convertChordproToIrealb, skip_typescript)]
pub fn convert_chordpro_to_irealb(input: &str) -> Result<JsValue, JsValue> {
    let payload = do_convert_chordpro_to_irealb(input).map_err(js_error)?;
    to_js_value(&payload)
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
/// Throws a `ChordSketchError` when the URL is not a valid
/// `irealb://` payload.
#[must_use = "callers must handle conversion errors"]
#[wasm_bindgen(js_name = convertIrealbToChordproText, skip_typescript)]
pub fn convert_irealb_to_chordpro_text(input: &str) -> Result<JsValue, JsValue> {
    let payload = do_convert_irealb_to_chordpro_text(input).map_err(js_error)?;
    to_js_value(&payload)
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
/// Throws a `ChordSketchError` when the URL is not a valid
/// `irealb://` payload.
#[must_use = "callers must handle conversion errors"]
#[wasm_bindgen(js_name = renderIrealSvg, skip_typescript)]
pub fn render_ireal_svg(input: &str) -> Result<String, JsValue> {
    do_render_ireal_svg(input).map_err(js_error)
}

/// Parse an `irealb://` URL into an AST-shaped JSON string
/// (#2067 Phase 2b).
///
/// Returns the song as a JSON object whose shape mirrors
/// [`chordsketch_ireal::IrealSong`]. The format is the
/// AST wire format and follows the AST's stability promise:
/// new optional fields may appear in minor releases; renames or
/// removals require a major bump. Pair with [`serialize_irealb`]
/// for the inverse direction.
///
/// # Errors
///
/// Throws a `ChordSketchError` when the URL is not a valid
/// `irealb://` payload.
#[must_use = "callers must handle parse errors"]
#[wasm_bindgen(js_name = parseIrealb, skip_typescript)]
pub fn parse_irealb(input: &str) -> Result<String, JsValue> {
    do_parse_irealb(input).map_err(js_error)
}

/// Serialize an AST-shaped JSON string into an `irealb://` URL
/// (#2067 Phase 2b).
///
/// The input must match the JSON shape produced by [`parse_irealb`].
/// Round-trip identity is guaranteed for any JSON that came out of
/// `parse_irealb` on the same library version.
///
/// # Errors
///
/// Throws a `ChordSketchError` when the input is not valid JSON
/// or does not match the AST shape (e.g. missing required fields,
/// out-of-range values).
#[must_use = "callers must handle serialization errors"]
#[wasm_bindgen(js_name = serializeIrealb, skip_typescript)]
pub fn serialize_irealb(input: &str) -> Result<String, JsValue> {
    do_serialize_irealb(input).map_err(js_error)
}

/// Wasm-exposed wrapper around the pure-Rust `do_chord_typography`
/// helper in `lib.rs`. See [`renderIrealSvg`](render_ireal_svg)'s
/// span-layout surface for the typography-span vocabulary the JSON
/// output uses.
///
/// # Errors
///
/// Throws a `ChordSketchError` when `chord_json` is not valid
/// AST-shaped JSON.
#[must_use = "callers must handle JSON-shape errors"]
#[wasm_bindgen(js_name = chordTypography)]
pub fn chord_typography(chord_json: &str) -> Result<String, JsValue> {
    do_chord_typography(chord_json).map_err(js_error)
}

/// Render an `irealb://` URL as an iReal Pro-style PNG image
/// (#2067 Phase 2c).
///
/// Pipeline: `chordsketch_ireal::parse` →
/// `chordsketch_render_ireal::png::render_png` with default
/// `PngOptions` (300 DPI, A4-equivalent canvas). Returned as a
/// `Uint8Array` of the encoded PNG bytes.
///
/// Only available with the `png-pdf` feature
/// (`@chordsketch/wasm-export`, #2466).
///
/// # Errors
///
/// Throws a `ChordSketchError` when the URL is not a valid
/// `irealb://` payload, or when the underlying rasteriser fails
/// (e.g. internal SVG parse error).
#[cfg(feature = "png-pdf")]
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderIrealPng, skip_typescript)]
pub fn render_ireal_png(input: &str) -> Result<Vec<u8>, JsValue> {
    do_render_ireal_png(input).map_err(js_error)
}

/// Render an `irealb://` URL as a single-page A4 PDF document
/// (#2067 Phase 2c).
///
/// Pipeline: `chordsketch_ireal::parse` →
/// `chordsketch_render_ireal::pdf::render_pdf` with default
/// `PdfOptions`. Returned as a `Uint8Array` of the PDF byte stream.
///
/// Only available with the `png-pdf` feature
/// (`@chordsketch/wasm-export`, #2466).
///
/// # Errors
///
/// Throws a `ChordSketchError` when the URL is not a valid
/// `irealb://` payload, or when the underlying converter fails.
#[cfg(feature = "png-pdf")]
#[must_use = "callers must handle render errors"]
#[wasm_bindgen(js_name = renderIrealPdf, skip_typescript)]
pub fn render_ireal_pdf(input: &str) -> Result<Vec<u8>, JsValue> {
    do_render_ireal_pdf(input).map_err(js_error)
}

#[wasm_bindgen(typescript_custom_section)]
const RENDER_IREAL_SVG_TS: &'static str = r#"
/**
 * Render an `irealb://` URL as an iReal Pro-style SVG chart
 * (#2067 Phase 2a).
 *
 * Output is a complete, self-contained `<svg>` document.
 *
 * @throws when the input is not a valid `irealb://` payload.
 */
export function renderIrealSvg(input: string): string;
"#;

// The `renderIrealPng` / `renderIrealPdf` TypeScript declarations
// only appear in the heavy bundle (`@chordsketch/wasm-export`)
// per #2466 — they reference exports that are themselves gated
// by `cfg(feature = "png-pdf")` above, so emitting the TS shape
// from the lean build would publish a typed API that does not
// exist at runtime.
#[cfg(feature = "png-pdf")]
#[wasm_bindgen(typescript_custom_section)]
const RENDER_IREAL_PNG_PDF_TS: &'static str = r#"
/**
 * Render an `irealb://` URL as a PNG image (#2067 Phase 2c).
 *
 * Pipeline: parse → SVG render → resvg rasterise. Output is the
 * encoded PNG byte stream at the renderer's default 300 DPI.
 *
 * @throws when the input is not a valid `irealb://` payload, or when
 *         the underlying rasteriser fails.
 */
export function renderIrealPng(input: string): Uint8Array;

/**
 * Render an `irealb://` URL as a single-page A4 PDF document
 * (#2067 Phase 2c).
 *
 * Pipeline: parse → SVG render → svg2pdf conversion. Output is the
 * PDF byte stream; vector content scales without resolution loss.
 *
 * @throws when the input is not a valid `irealb://` payload, or when
 *         the underlying converter fails.
 */
export function renderIrealPdf(input: string): Uint8Array;
"#;

#[wasm_bindgen(typescript_custom_section)]
const PARSE_SERIALIZE_IREALB_TS: &'static str = r#"
/**
 * Parse an `irealb://` URL into an AST-shaped JSON string
 * (#2067 Phase 2b).
 *
 * The returned JSON mirrors the `IrealSong` AST in
 * `chordsketch-ireal`. Pair with {@link serializeIrealb} for the
 * inverse direction. Field additions are non-breaking; field
 * removals or renames require a major version bump.
 *
 * @throws when the input is not a valid `irealb://` payload.
 */
export function parseIrealb(input: string): string;

/**
 * Serialize an AST-shaped JSON string into an `irealb://` URL
 * (#2067 Phase 2b).
 *
 * The input must match the JSON shape produced by
 * {@link parseIrealb}. Round-trips are stable for any JSON
 * `parseIrealb` produced on the same library version.
 *
 * @throws when the input is not valid JSON or does not match the
 *         AST shape.
 */
export function serializeIrealb(input: string): string;
"#;

#[wasm_bindgen(typescript_custom_section)]
const WARNING_TS: &'static str = r#"
export type WarningKind =
  | 'parse-error'
  | 'invalid-capo'
  | 'multiple-capo'
  | 'invalid-key'
  | 'missing-key'
  | 'unsupported-key-signature'
  | 'ambiguous-chord'
  | 'invalid-transpose'
  | 'transpose-clamped'
  | 'chorus-recall-limit'
  | 'unsupported-notation'
  | 'undrawable-diagram'
  | 'delegate-failed'
  | 'rejected-image'
  | 'unreadable-image'
  | 'missing-glyph'
  | 'unclosed-section'
  | 'invalid-setting'
  | 'config-unreadable'
  | 'config-invalid'
  | 'ignored-override'
  | 'untrusted-setting'
  | 'unsupported-include'
  | 'lossy-drop'
  | 'approximated'
  | 'unsupported'
  | 'unknown-format'
  | 'warnings-truncated';

export interface ChordSketchWarning {
  kind: WarningKind;
  message: string;
  line?: number;
  column?: number;
}
"#;

#[wasm_bindgen(typescript_custom_section)]
const CONVERSION_WITH_WARNINGS_TS: &'static str = r#"
/**
 * Result returned by {@link convertChordproToIrealb} and
 * {@link convertIrealbToChordproText} (#2067 Phase 1).
 *
 * `output` is the converted string (an `irealb://` URL or rendered
 * ChordPro text, depending on direction). `warnings` is a list of
 * records describing information that was dropped or approximated
 * during the conversion.
 *
 * Matches the NAPI `ConversionWithWarnings` interface and the FFI
 * `ConversionWithWarnings` dictionary.
 */
export interface ConversionWithWarnings {
  /** Converted output string. */
  output: string;
  /** Conversion warnings (lossy drops, approximations, unsupported). */
  warnings: ChordSketchWarning[];
}

/**
 * Convert a ChordPro source string into an `irealb://` URL.
 *
 * Lossy: lyrics, fonts / colours, capo are dropped because iReal
 * has no surface for them. Every drop surfaces in
 * {@link ConversionWithWarnings.warnings}.
 *
 * @throws when the converter rejects the source as unrepresentable
 *         in iReal.
 */
export function convertChordproToIrealb(input: string): ConversionWithWarnings;

/**
 * Convert an `irealb://` URL into rendered ChordPro text.
 *
 * The output is the `chordsketch-render-text` rendering of the
 * converted song, not raw ChordPro source.
 *
 * @throws when the input is not a valid `irealb://` payload.
 */
export function convertIrealbToChordproText(input: string): ConversionWithWarnings;
"#;
