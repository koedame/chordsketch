//! Native Node.js addon for ChordSketch via [napi-rs](https://napi.rs/).
//!
//! Provides the same API as `@chordsketch/wasm` but as a prebuilt native
//! addon, offering better performance and no WASM overhead.
//!
//! # Crate layout
//!
//! - **[`bindings`]** — every `#[napi]` entry point and `#[napi(object)]`
//!   struct. The proc-macro expansion emits `extern "C"` thunks against
//!   Node-API runtime symbols (`napi_reference_unref`,
//!   `napi_create_buffer`, …) that are only resolved by the host
//!   Node.js process at module load, so those lines are unreachable
//!   from `cargo test` and from `cargo llvm-cov`'s instrumented test
//!   binary. `codecov.yml` excludes `bindings.rs` from coverage
//!   measurement for exactly this reason (issue #2352).
//! - **`lib`** (this file) — pure-Rust helpers (`do_*`, `*_inner`
//!   for the parse + render + validate pipeline; `flush_warnings`
//!   for the support utilities) plus the unit-test suite that drives
//!   them. Every `#[napi]` function in `bindings.rs` is a 1–3 line
//!   wrapper around one of these helpers, so the tests here cover the
//!   binding's full business logic without needing the Node.js
//!   runtime.
//!
//! Sister-site rule: every helper / wrapper pair added here must have a
//! matching pair in `crates/wasm/src/{lib.rs, bindings.rs}` and
//! `crates/ffi/src/lib.rs`.

use chordsketch_chordpro::RenderResult;
use chordsketch_chordpro::binding_error::{self, BindingError};
use chordsketch_chordpro::internal::render_result::render_lenient;
use chordsketch_chordpro::warning::Warning;

pub mod bindings;

/// Forward each warning in a [`RenderResult`] to `eprintln!` and unwrap the
/// output.
///
/// In a Node.js addon, `eprintln!` writes to process stderr, which is visible
/// to callers (unlike WASM in a browser context where stderr is silently
/// dropped). This matches the WASM binding's `flush_warnings` pattern: both
/// bindings now explicitly capture warnings via `render_songs_with_warnings`
/// rather than relying on the renderer's internal eprintln paths. See #1541.
fn flush_warnings<T>(result: RenderResult<T>) -> T {
    result.forward_warnings(|w| eprintln!("{w}"))
}

/// Parse and render songs as a string, forwarding any render warnings to stderr.
///
/// Single source of truth for all string-output render calls. Accepts a
/// `render_fn` so it can be shared by text and HTML renderers. Pure
/// Rust — no `napi::Result` — so unit tests can exercise the full
/// parse → render → flush_warnings path natively. See
/// [`resolve_options_inner`] for the `napi::Error::Drop` linkage
/// rationale.
pub(crate) fn do_render_string(
    input: &str,
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> RenderResult<String>,
) -> String {
    flush_warnings(render_lenient(input, |songs| {
        render_fn(songs, transpose, config)
    }))
}

/// Parse and render songs as bytes, forwarding any render warnings to stderr.
///
/// See [`do_render_string`] — same pattern for PDF output.
pub(crate) fn do_render_bytes(
    input: &str,
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> RenderResult<Vec<u8>>,
) -> Vec<u8> {
    flush_warnings(render_lenient(input, |songs| {
        render_fn(songs, transpose, config)
    }))
}

/// String-returning render that captures warnings as structured data.
///
/// Shared by `render_text_with_warnings` and `render_html_with_warnings`
/// so both variants route through the same parse + render + capture
/// pipeline without the `flush_warnings` stderr side effect. Returns a
/// `(String, Vec<Warning>)` tuple so unit tests can drive it without
/// constructing the napi-coupled `TextRenderWithWarnings` struct (the
/// `#[napi(object)]` attribute is fine in native builds, but staying
/// in plain Rust types here keeps this helper symmetric with
/// `do_render_pdf_with_warnings`, which cannot return its struct
/// natively because of the `Buffer` field).
pub(crate) fn do_render_string_with_warnings(
    input: &str,
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
    render_fn: fn(
        &[chordsketch_chordpro::ast::Song],
        i8,
        &chordsketch_chordpro::config::Config,
    ) -> RenderResult<String>,
) -> (String, Vec<Warning>) {
    let result = render_lenient(input, |songs| render_fn(songs, transpose, config));
    (result.output, result.warnings)
}

/// Shared implementation for the PDF `*_with_warnings` variants. Extracted
/// so unit tests can drive [`bindings::render_pdf_with_warnings`] without constructing
/// `PdfRenderWithWarnings`, whose `Buffer` field is napi-coupled.
pub(crate) fn do_render_pdf_with_warnings(
    input: &str,
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
) -> (Vec<u8>, Vec<Warning>) {
    let result = render_lenient(input, |songs| {
        chordsketch_render_pdf::render_songs_with_warnings(songs, transpose, config)
    });
    (result.output, result.warnings)
}

/// Pure-Rust resolution of the `(config, transpose)` pair that every
/// `RenderOptions` object selects. `transpose` is the JS number as
/// passed, so a fraction or an out-of-range value is rejected rather than
/// converted.
///
/// Returns [`BindingError`] rather than `napi::Error` because the latter's
/// `Drop` impl references `napi_reference_unref` / `napi_delete_reference`,
/// symbols the Node.js host resolves at runtime, so a native test binary
/// that links them fails with `undefined symbol`. The `#[napi]` wrappers in
/// [`bindings`] convert at the boundary.
pub(crate) fn resolve_options_inner(
    config: Option<&str>,
    transpose: Option<f64>,
) -> std::result::Result<(chordsketch_chordpro::config::Config, i8), BindingError> {
    let transpose = transpose
        .map(binding_error::transpose_from_number)
        .transpose()?
        .unwrap_or(0);
    Ok((binding_error::resolve_config(config)?, transpose))
}

/// Pure-Rust implementation of [`bindings::render_html_css`].
pub(crate) fn render_html_css_inner(config: &chordsketch_chordpro::config::Config) -> String {
    chordsketch_render_html::render_html_css_with_config(config)
}

/// Parsed form of the `ChordDiagramOptions` JS object. `defines` holds
/// `(name, raw)` pairs; an absent `orientation` is the vertical layout.
#[derive(Debug, Clone, Default)]
pub(crate) struct ChordDiagramOptions {
    pub(crate) defines: Vec<(String, String)>,
    pub(crate) orientation: Option<String>,
    pub(crate) compact: bool,
}

/// Pure-Rust implementation of [`bindings::chord_diagram_svg`]. The built-in
/// voicing database is consulted only when no define matches the chord name.
pub(crate) fn chord_diagram_svg_inner(
    chord: &str,
    instrument: &str,
    options: &ChordDiagramOptions,
) -> std::result::Result<Option<String>, BindingError> {
    use chordsketch_chordpro::chord_diagram::DiagramSize;

    let size = if options.compact {
        DiagramSize::Compact
    } else {
        DiagramSize::Regular
    };
    chordsketch_chordpro::diagram_instrument::render_svg(
        chord,
        instrument,
        &options.defines,
        binding_error::check_orientation(options.orientation.as_deref())?,
        size,
    )
    .map_err(BindingError::from)
}

/// Pure-Rust core of [`bindings::parse_chordpro`].
pub(crate) fn do_parse_chordpro(
    input: &str,
    config: &chordsketch_chordpro::config::Config,
    transpose: i8,
) -> chordsketch_chordpro::json::ParsedJson {
    chordsketch_chordpro::json::parse_to_json(input, config, transpose)
}

/// Pure-Rust core of [`bindings::chord_typography`].
pub(crate) fn do_chord_typography(chord_json: &str) -> std::result::Result<String, BindingError> {
    chordsketch_render_ireal::chord_typography_json(chord_json)
        .map_err(|e| BindingError::invalid_argument(format!("invalid chord JSON: {e}")))
}

/// Pure-Rust core of [`bindings::chord_pitches`]. Returns the chord's
/// constituent MIDI note numbers, or `None` when `chord` is not parseable.
///
/// Thin pass-through to [`chordsketch_chordpro::chord_pitches`]; kept here
/// so the native test suite covers the binding's surface without the
/// Node-API runtime. Sister-site to the wasm `chord_pitches_inner` and the
/// FFI binding's `chord_pitches`.
#[must_use]
pub(crate) fn chord_pitches_inner(chord: &str) -> Option<Vec<u8>> {
    chordsketch_chordpro::chord_pitches(chord)
}

/// Pure-Rust core of [`bindings::diagram_pitches`]. Returns the MIDI note
/// numbers **sounded** by the chord diagram drawn for `(chord, instrument)`,
/// or `None` when no diagram is available.
///
/// Routes through [`chordsketch_chordpro::diagram_pitches`] with
/// `frets_shown = 5`, matching the SVG path so a diagram and its audio resolve
/// to the same voicing. Sister-site to the wasm `diagram_pitches_inner` and the
/// FFI binding's `diagram_pitches`.
///
/// The accepted instrument set is the core's
/// [`chordsketch_chordpro::diagram_instrument`], the same one the SVG surface
/// uses, so the audio surface never sounds an instrument that has no drawable
/// diagram on the same binding.
pub(crate) fn diagram_pitches_inner(
    chord: &str,
    instrument: &str,
    defines: &[(String, String)],
) -> std::result::Result<Option<Vec<u8>>, BindingError> {
    Ok(chordsketch_chordpro::diagram_instrument::pitches(
        chord, instrument, defines,
    )?)
}

/// Pure-Rust core of [`bindings::chord_staff_notes`]. Returns the chord's
/// constituent tones spelled for staff notation, or `None` when `chord` is
/// not parseable.
///
/// Thin pass-through to [`chordsketch_chordpro::chord_staff_notes`]; kept here
/// so the native test suite covers the binding's surface without the Node-API
/// runtime. Sister-site to the wasm `chord_staff_notes_inner` and the FFI
/// binding's `chord_staff_notes`.
#[must_use]
pub(crate) fn chord_staff_notes_inner(chord: &str) -> Option<Vec<chordsketch_chordpro::StaffNote>> {
    chordsketch_chordpro::chord_staff_notes(chord)
}

/// Pure-Rust core of [`bindings::key_scale_pitches`]. Returns the ascending
/// one-octave scale of `key` as MIDI note numbers, or `None` when `key` is
/// not parseable as a chord.
///
/// Sister-site to the wasm `key_scale_pitches_inner` and the FFI binding's
/// `key_scale_pitches`.
#[must_use]
pub(crate) fn key_scale_pitches_inner(key: &str) -> Option<Vec<u8>> {
    chordsketch_chordpro::key_scale_pitches(key)
}

/// Pure-Rust core of [`bindings::key_tonic_triad`]. Returns the tonic triad
/// of `key` as MIDI note numbers, or `None` when `key` is not parseable as a
/// chord.
///
/// Sister-site to the wasm `key_tonic_triad_inner` and the FFI binding's
/// `key_tonic_triad`.
#[must_use]
pub(crate) fn key_tonic_triad_inner(key: &str) -> Option<Vec<u8>> {
    chordsketch_chordpro::key_tonic_triad(key)
}

/// Run the ChordPro → iReal pipeline and return `(url, warnings)`.
///
/// Returns [`BindingError`] (not `napi::Error`) so the Rust unit
/// tests in this file can exercise the conversion logic without
/// pulling in `napi::Error`'s `Drop` impl, which references
/// `napi_reference_unref` / `napi_delete_reference`. Those symbols are
/// only resolved at runtime by the Node.js host, so a test binary
/// that links them fails with `undefined symbol` (this NAPI crate's
/// existing test pattern is to call the underlying chordpro logic
/// directly for the same reason). The `#[napi]` wrapper in [`bindings`]
/// maps it into `napi::Error` at the binding boundary.
pub(crate) fn do_convert_chordpro_to_irealb(
    input: &str,
) -> std::result::Result<(String, Vec<Warning>), BindingError> {
    chordsketch_convert::strings::chordpro_text_to_irealb(input)
        .map(|c| (c.output, c.warnings))
        .map_err(BindingError::conversion_failed)
}

/// Run the iReal → ChordPro pipeline and return `(rendered_text, warnings)`.
///
/// Same error contract as
/// [`do_convert_chordpro_to_irealb`] — see that function's note for
/// why the helper does not return `napi::Result`.
pub(crate) fn do_convert_irealb_to_chordpro_text(
    input: &str,
) -> std::result::Result<(String, Vec<Warning>), BindingError> {
    chordsketch_convert::strings::irealb_to_chordpro_text(input)
        .map(|c| (c.output, c.warnings))
        .map_err(BindingError::conversion_failed)
}

/// Run the iReal SVG-render pipeline; native helper so the Rust
/// unit tests can exercise the path without linking against
/// `napi::Error`'s `Drop` impl. See `do_convert_chordpro_to_irealb`
/// for the full rationale.
pub(crate) fn do_render_ireal_svg(input: &str) -> std::result::Result<String, BindingError> {
    let ireal = chordsketch_ireal::parse(input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_render_ireal::render_svg(
        &ireal,
        &chordsketch_render_ireal::RenderOptions::default(),
    ))
}

/// Run the iReal URL → AST JSON pipeline; native helper. See
/// [`do_convert_chordpro_to_irealb`] for the error type
/// rationale.
pub(crate) fn do_parse_irealb(input: &str) -> std::result::Result<String, BindingError> {
    let (songs, name) =
        chordsketch_ireal::parse_collection(input).map_err(BindingError::conversion_failed)?;
    Ok(chordsketch_ireal::json::collection_to_json(
        &songs,
        name.as_deref(),
    ))
}

/// Run the AST JSON → iReal URL pipeline; native helper.
pub(crate) fn do_serialize_irealb(input: &str) -> std::result::Result<String, BindingError> {
    use chordsketch_ireal::json::{DocumentError, collection_from_json};
    let (songs, name) = collection_from_json(input).map_err(|error| match error {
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

/// Run the iReal PNG-rasterise pipeline; native helper so the Rust
/// unit tests can exercise the path without linking against
/// `napi::Error`'s `Drop` impl. See `do_render_ireal_svg` for the
/// full rationale.
pub(crate) fn do_render_ireal_png(input: &str) -> std::result::Result<Vec<u8>, BindingError> {
    let ireal = chordsketch_ireal::parse(input).map_err(BindingError::conversion_failed)?;
    chordsketch_render_ireal::png::render_png(
        &ireal,
        &chordsketch_render_ireal::png::PngOptions::default(),
    )
    .map_err(|e| BindingError::render_failed("PNG", e))
}

/// A single validation issue reported by [`bindings::validate`].
///
/// Plain Rust struct (no `#[napi(object)]`) so unit tests can drive
/// [`validate_inner`] without pulling in `napi::Error`'s `Drop` impl.
/// The bindings wrapper maps each entry into the napi-coupled
/// `ValidationError` (line / column / message field-for-field) at the
/// boundary. Sister-site to `crates/wasm/src/lib.rs`'s
/// `ValidationErrorPayload` — same shape, same purpose.
pub(crate) struct ValidationErrorPayload {
    pub(crate) line: u32,
    pub(crate) column: u32,
    pub(crate) message: String,
}

/// Pure-Rust core of [`bindings::validate`]. Parses `input` with the
/// lenient ChordPro parser and projects every `ParseError` into a
/// structured `(line, column, message)` triple, clamping the usize
/// line / column at `u32::MAX` so the cross-binding `u32` field type
/// stays panic-free on astronomically-large inputs.
///
/// Returns `Vec<ValidationErrorPayload>` (not `Vec<ValidationError>`)
/// so the unit-test suite below can drive every assertion path
/// without linking `napi::Error`'s `Drop` impl. See
/// [`resolve_options_inner`] for the linkage rationale.
pub(crate) fn validate_inner(input: &str) -> Vec<ValidationErrorPayload> {
    let result = chordsketch_chordpro::parse_multi_lenient(input);
    result
        .results
        .into_iter()
        .flat_map(|r| r.errors.into_iter())
        .map(|e| ValidationErrorPayload {
            // `line()` / `column()` are `usize`; clamp the (astronomically
            // unlikely) overflow at `u32::MAX` so we never panic on
            // conversion.
            line: u32::try_from(e.line()).unwrap_or(u32::MAX),
            column: u32::try_from(e.column()).unwrap_or(u32::MAX),
            message: e.message,
        })
        .collect()
}

/// Run the iReal PDF-render pipeline; native helper.
pub(crate) fn do_render_ireal_pdf(input: &str) -> std::result::Result<Vec<u8>, BindingError> {
    let ireal = chordsketch_ireal::parse(input).map_err(BindingError::conversion_failed)?;
    chordsketch_render_ireal::pdf::render_pdf(
        &ireal,
        &chordsketch_render_ireal::pdf::PdfOptions::default(),
    )
    .map_err(|e| BindingError::render_failed("PDF", e))
}

// Unit tests exercise the pure-Rust helpers (`do_render_*`,
// `resolve_*_inner`, `chord_diagram_svg_inner`,
// `do_convert_*`, `do_render_ireal_*`, `do_parse_irealb`,
// `do_serialize_irealb`, …) that every `#[napi] pub fn` in
// [`bindings`] wraps. The `#[napi]` wrappers themselves cannot be
// called from `cargo test --lib` because their return types
// reference `napi::Error`, whose `Drop` impl links against
// `napi_reference_unref` / `napi_delete_reference` — symbols only
// resolved by the Node.js host at runtime. The wrappers' bodies are
// 1–3 line shims around the helpers, so exercising the helpers
// covers the binding's full business logic.
#[cfg(test)]
mod tests {
    use super::*;
    use chordsketch_chordpro::binding_error::ErrorCode;
    use chordsketch_chordpro::warning::WarningKind;

    const MINIMAL_INPUT: &str = "{title: Test}\n[C]Hello";

    /// JS names of the `#[napi]` functions in `bindings.rs`: the `js_name`
    /// when one is given, else the camelCase of the Rust name.
    fn exported_function_names(bindings: &str) -> Vec<String> {
        let mut names = Vec::new();
        let mut pending: Option<Option<String>> = None;
        for line in bindings.lines().map(str::trim) {
            if line.starts_with("#[napi") {
                let js_name = line
                    .split("js_name = \"")
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
                    .map(str::to_string);
                pending = Some(js_name);
            } else if let Some(rest) = line
                .strip_prefix("pub fn ")
                .or_else(|| line.strip_prefix("pub async fn "))
            {
                if let Some(js_name) = pending.take() {
                    let rust_name = rest.split(['(', '<']).next().unwrap_or(rest);
                    names.push(js_name.unwrap_or_else(|| {
                        let mut camel = String::new();
                        let mut upper_next = false;
                        for c in rust_name.chars() {
                            if c == '_' {
                                upper_next = true;
                            } else if upper_next {
                                camel.push(c.to_ascii_uppercase());
                                upper_next = false;
                            } else {
                                camel.push(c);
                            }
                        }
                        camel
                    }));
                }
            } else if line.starts_with("pub struct ") || line.starts_with("pub enum ") {
                pending = None;
            }
        }
        names
    }

    #[test]
    fn test_every_exported_function_is_declared_in_index_d_ts() {
        let declared = include_str!("../index.d.ts");
        let undeclared: Vec<String> = exported_function_names(include_str!("bindings.rs"))
            .into_iter()
            .filter(|name| !declared.contains(&format!("export function {name}(")))
            .collect();
        assert!(
            undeclared.is_empty(),
            "`#[napi]` functions missing from crates/napi/index.d.ts: {undeclared:?}"
        );
    }

    #[test]
    fn test_exported_function_names_reads_js_name_and_camel_cases_the_rest() {
        let source = "#[napi(js_name = \"chordPitches\")]\npub fn pitches(x: u8) {}\n\
                      #[must_use]\n#[napi]\npub fn render_html_css() {}\n\
                      #[napi(object)]\npub struct S {}\npub fn helper() {}\n";
        assert_eq!(
            exported_function_names(source),
            ["chordPitches", "renderHtmlCss"]
        );
    }

    #[test]
    fn test_render_text_returns_content() {
        // Drives the pure-Rust `do_render_string` helper that
        // `render_text` / `render_html_body` delegate to.
        let text = do_render_string(
            MINIMAL_INPUT,
            &chordsketch_chordpro::config::Config::defaults(),
            0,
            chordsketch_render_text::render_songs_with_warnings,
        );
        assert!(!text.is_empty());
        assert!(text.contains("Test"));
    }

    #[test]
    fn test_render_html_returns_content() {
        let html = do_render_string(
            MINIMAL_INPUT,
            &chordsketch_chordpro::config::Config::defaults(),
            0,
            chordsketch_render_html::render_songs_with_warnings,
        );
        assert!(!html.is_empty());
        assert!(html.contains("Test"));
    }

    #[test]
    fn test_render_pdf_returns_bytes() {
        let bytes = do_render_bytes(
            MINIMAL_INPUT,
            &chordsketch_chordpro::config::Config::defaults(),
            0,
            chordsketch_render_pdf::render_songs_with_warnings,
        );
        assert!(!bytes.is_empty());
        assert!(bytes.starts_with(b"%PDF"));
    }

    #[test]
    fn test_do_render_string_with_warnings_returns_tuple() {
        // `*_with_warnings` family routes through this. Empty warning
        // list on minimal input pins the contract: no spurious
        // diagnostics for valid documents.
        let (output, warnings) = do_render_string_with_warnings(
            MINIMAL_INPUT,
            &chordsketch_chordpro::config::Config::defaults(),
            0,
            chordsketch_render_text::render_songs_with_warnings,
        );
        assert!(output.contains("Test"));
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_do_render_string_with_warnings_captures_saturation() {
        // Out-of-range transpose produces a renderer warning, which the
        // helper must surface in the second tuple element so that the
        // `#[napi]` wrapper can wrap it into `TextRenderWithWarnings`.
        let (_, warnings) = do_render_string_with_warnings(
            "{title: T}\n{transpose: 100}\n[C]Hello",
            &chordsketch_chordpro::config::Config::defaults(),
            100,
            chordsketch_render_text::render_songs_with_warnings,
        );
        assert!(
            !warnings.is_empty(),
            "out-of-musical-range transpose must surface as a warning"
        );
    }

    #[test]
    fn test_do_render_pdf_with_warnings_returns_tuple() {
        let (bytes, warnings) = do_render_pdf_with_warnings(
            MINIMAL_INPUT,
            &chordsketch_chordpro::config::Config::defaults(),
            0,
        );
        assert!(bytes.starts_with(b"%PDF"));
        assert!(warnings.is_empty());
    }

    #[test]
    fn test_version_returns_nonempty_string() {
        let v = chordsketch_chordpro::version();
        assert!(!v.is_empty());
    }

    #[test]
    fn test_resolve_options_inner_transpose_in_range_passes_through() {
        for value in [0_i8, 7, -7, 12, -12, 127, -128] {
            let (_, transpose) = resolve_options_inner(None, Some(f64::from(value))).unwrap();
            assert_eq!(transpose, value);
        }
    }

    #[test]
    fn test_resolve_options_inner_transpose_out_of_range_rejected() {
        // Every value one step past the i8 boundary must error with a
        // message that carries the offending value, as must a fraction.
        let bad = [
            128.0,
            200.0,
            1_000_000.0,
            f64::from(i32::MAX),
            -129.0,
            -200.0,
            f64::from(i32::MIN),
            2.7,
        ];
        for value in bad {
            let err = resolve_options_inner(None, Some(value)).unwrap_err();
            assert_eq!(err.code, ErrorCode::InvalidArgument, "{value}");
            assert!(err.message.contains(&value.to_string()), "{err}");
        }
    }

    #[test]
    fn test_validate_returns_empty_for_valid_input() {
        let result = chordsketch_chordpro::parse_multi_lenient(MINIMAL_INPUT);
        let errors: Vec<_> = result.results.into_iter().flat_map(|r| r.errors).collect();
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_returns_errors_for_bad_input() {
        let result = chordsketch_chordpro::parse_multi_lenient("{title: Test}\n[G");
        let errors: Vec<_> = result.results.into_iter().flat_map(|r| r.errors).collect();
        assert!(!errors.is_empty());
    }

    #[test]
    fn test_preset_config_resolves() {
        assert!(chordsketch_chordpro::config::Config::preset("guitar").is_some());
        assert!(chordsketch_chordpro::config::Config::preset("nonexistent").is_none());
    }

    #[test]
    fn test_invalid_config_fails() {
        assert!(chordsketch_chordpro::config::Config::parse("{ invalid rrjson !!!").is_err());
    }

    #[test]
    fn test_valid_rrjson_config_parses() {
        assert!(
            chordsketch_chordpro::config::Config::parse(r#"{ "settings": { "transpose": 2 } }"#)
                .is_ok()
        );
    }

    /// Verifies that `render_songs_with_warnings` captures warnings rather than
    /// silently discarding them. The saturation input ({transpose: 100} in
    /// source + 100 CLI transpose = 200 > 127) reliably triggers a "transpose
    /// clamped" warning from the renderer. This is the regression test for
    /// #1541: previously `render_songs_with_transpose` was called instead,
    /// which routed warnings to internal eprintln and made them invisible
    /// to the napi binding.
    #[test]
    fn test_render_songs_with_warnings_captures_saturation_warning() {
        let input = "{title: T}\n{transpose: 100}\n[C]Hello";
        let result = chordsketch_chordpro::parse_multi_lenient(input);
        let songs: Vec<_> = result.results.into_iter().map(|r| r.song).collect();
        let render_result = chordsketch_render_text::render_songs_with_warnings(
            &songs,
            100,
            &chordsketch_chordpro::config::Config::defaults(),
        );
        assert!(
            !render_result.warnings.is_empty(),
            "expected at least one transpose saturation warning, got none"
        );
        assert!(
            !render_result.output.is_empty(),
            "render output must not be empty"
        );
    }

    // -- *_with_warnings exposes structured warnings (#1827) ---------------
    //
    // The `#[napi]` wrappers `render_*_with_warnings` return
    // `napi::Result<TextRenderWithWarnings>` / `napi::Result<PdfRenderWithWarnings>`,
    // whose error path references Node-API symbols via `Drop`. Tests
    // therefore bypass the wrapper and exercise the underlying
    // chordsketch-chordpro renderer directly, mirroring the pattern used by
    // `test_try_parse_transpose_*` for issue #1826.

    #[test]
    fn test_with_warnings_captures_core_output() {
        let result = chordsketch_chordpro::parse_multi_lenient(MINIMAL_INPUT);
        let songs: Vec<_> = result.results.into_iter().map(|r| r.song).collect();
        let text = chordsketch_render_text::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        );
        assert!(!text.output.is_empty());
        assert!(
            text.warnings.is_empty(),
            "minimal input should produce no warnings; got {:?}",
            text.warnings
        );
        let html = chordsketch_render_html::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        );
        assert!(html.output.contains("<html"));
        assert!(html.warnings.is_empty());
        let pdf = chordsketch_render_pdf::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        );
        assert!(pdf.output.starts_with(b"%PDF"));
        assert!(pdf.warnings.is_empty());
    }

    #[test]
    fn test_text_render_with_warnings_struct_fields_exist() {
        // Compile-time check that `TextRenderWithWarnings::output` is
        // a String and `.warnings` a Vec<ChordSketchWarning> — these field names
        // and types are part of the public #[napi(object)] API, so a
        // rename is a breaking change that should be deliberate.
        let v = crate::bindings::TextRenderWithWarnings {
            output: String::from("ok"),
            warnings: vec![Warning::new(WarningKind::InvalidCapo, "w").into()],
        };
        assert_eq!(v.output, "ok");
        assert_eq!(v.warnings[0].kind, "invalid-capo");
        assert_eq!(v.warnings[0].message, "w");
        assert_eq!(v.warnings[0].line, None);
    }

    #[test]
    fn the_type_declarations_list_every_warning_kind() {
        let declarations = include_str!("../index.d.ts");
        let union = declarations
            .split("export type WarningKind =")
            .nth(1)
            .and_then(|rest| rest.split(';').next())
            .expect("index.d.ts declares the WarningKind union");
        let listed: Vec<&str> = union.split('\'').skip(1).step_by(2).collect();
        let known: Vec<&str> = WarningKind::ALL.iter().map(|kind| kind.as_str()).collect();
        assert_eq!(listed, known);
    }

    // -- *_with_warnings (#1895) ------------------------------------------
    //
    // The `render_*_with_warnings` wrappers cannot be
    // called directly from `cargo test --lib` because their return types
    // (`Result<_, napi::Error>` and `Buffer`) reference Node-API symbols
    // via `Drop`. The same constraint applies to every other `#[napi]` in
    // this file, so the established pattern is to exercise the underlying
    // chordsketch-chordpro code paths that the wrapper delegates to.
    //
    // The wrapper body is a three-line delegation:
    //   1. `resolve_config(options.config)?`
    //   2. `parse_transpose(options.transpose.unwrap_or(0))?`
    //   3. `do_render_*_with_warnings(&input, &config, transpose, …)`
    //
    // Step 1 is exercised by `test_with_warnings_captures_core_output`
    // (via `Config::defaults`). Step 2 is exercised by
    // `test_try_parse_transpose_*`. Step 3 — the plumbing that carries
    // `transpose` through the renderer — is covered below.

    #[test]
    fn test_transpose_option_changes_text_render_output() {
        // Regression guard: a refactor of
        // `render_text_with_warnings` that forgot to thread
        // `opts.transpose` into the renderer would compile (`0` is the
        // default) but silently ignore the option. The pure renderer
        // call below proves the core renderer responds to `transpose`,
        // which pins down exactly the contract the wrapper promises.
        let result = chordsketch_chordpro::parse_multi_lenient(MINIMAL_INPUT);
        let songs: Vec<_> = result.results.into_iter().map(|r| r.song).collect();
        let zero = chordsketch_render_text::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        let shifted = chordsketch_render_text::render_songs_with_warnings(
            &songs,
            2,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        assert_ne!(
            zero, shifted,
            "transpose=2 must produce different output from transpose=0"
        );
    }

    #[test]
    fn test_transpose_option_changes_html_render_output() {
        // Same plumbing guard for the HTML variant.
        let result = chordsketch_chordpro::parse_multi_lenient(MINIMAL_INPUT);
        let songs: Vec<_> = result.results.into_iter().map(|r| r.song).collect();
        let zero = chordsketch_render_html::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        let shifted = chordsketch_render_html::render_songs_with_warnings(
            &songs,
            2,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        assert_ne!(
            zero, shifted,
            "transpose=2 must produce different output from transpose=0"
        );
    }

    #[test]
    fn test_transpose_option_changes_pdf_render_output() {
        // Same plumbing guard for the PDF variant.
        let result = chordsketch_chordpro::parse_multi_lenient(MINIMAL_INPUT);
        let songs: Vec<_> = result.results.into_iter().map(|r| r.song).collect();
        let zero = chordsketch_render_pdf::render_songs_with_warnings(
            &songs,
            0,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        let shifted = chordsketch_render_pdf::render_songs_with_warnings(
            &songs,
            2,
            &chordsketch_chordpro::config::Config::defaults(),
        )
        .output;
        assert_ne!(zero, shifted, "transpose=2 must alter the PDF byte stream");
        assert!(zero.starts_with(b"%PDF"));
    }

    #[test]
    fn test_config_option_preset_resolves() {
        // Minimal regression guard that the preset-name path of
        // `resolve_config` used by `*_with_warnings` still
        // returns a `Some(...)`. The preset's effect on rendered output
        // depends on which config option it sets and what the input
        // exercises, which is covered by the Config tests in
        // chordsketch-chordpro; this test just pins the name-lookup contract
        // so a future rename of the "guitar" preset would surface here.
        let preset = chordsketch_chordpro::config::Config::preset("guitar");
        assert!(preset.is_some(), "the 'guitar' preset must be available");
    }

    // ---- iReal Pro conversion bindings (#2067 Phase 1) ----

    /// Reused tiny `irealb://` fixture from
    /// `chordsketch-convert/tests/from_ireal.rs`.
    const TINY_IREAL_URL: &str = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";

    #[test]
    fn test_convert_chordpro_to_irealb_helper() {
        // Exercises the napi-free helper so a regression in the
        // pipeline surfaces in Rust unit tests, not only via Jest.
        let (url, _warnings) = super::do_convert_chordpro_to_irealb(MINIMAL_INPUT).unwrap();
        assert!(
            url.starts_with("irealb://"),
            "expected irealb:// URL, got: {url}"
        );
    }

    #[test]
    fn test_convert_chordpro_to_irealb_empty_input_succeeds() {
        // Edge case: empty input. The lenient parser always returns at
        // least one segment, so conversion must succeed without error.
        let (url, _warnings) = super::do_convert_chordpro_to_irealb("").unwrap();
        assert!(url.starts_with("irealb://"));
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_helper() {
        let (text, _warnings) = super::do_convert_irealb_to_chordpro_text(TINY_IREAL_URL).unwrap();
        assert!(!text.is_empty(), "rendered text must not be empty");
        assert!(
            text.contains('|'),
            "rendered text must preserve bar boundaries; got: {text}"
        );
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_when_text_render_warns_returns_warning() {
        let (url, _) = super::do_convert_chordpro_to_irealb("{title: T}\n[G13]Hello").unwrap();
        let (_text, warnings) = super::do_convert_irealb_to_chordpro_text(&url).unwrap();
        assert!(
            warnings.iter().any(|w| w.message.contains("ambiguous")),
            "text render warning must be returned; got: {warnings:?}"
        );
    }

    #[test]
    fn test_convert_irealb_to_chordpro_text_invalid_url_errors() {
        let result = super::do_convert_irealb_to_chordpro_text("not a url");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    // ---- iReal Pro SVG render (#2067 Phase 2a) ----

    #[test]
    fn test_render_ireal_svg_emits_svg_document() {
        let svg = super::do_render_ireal_svg(TINY_IREAL_URL).unwrap();
        assert!(
            svg.contains("<svg"),
            "expected SVG document, got: {}",
            &svg[..svg.len().min(200)]
        );
    }

    #[test]
    fn test_render_ireal_svg_invalid_url_errors() {
        let result = super::do_render_ireal_svg("not a url");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    // ---- iReal Pro AST round-trip (#2067 Phase 2b) ----

    #[test]
    fn test_parse_irealb_emits_ast_json() {
        let json = super::do_parse_irealb(TINY_IREAL_URL).unwrap();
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
        let result = super::do_parse_irealb("not a url");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    #[test]
    fn test_serialize_irealb_round_trip() {
        // parse → serialize → parse must yield byte-equal JSON.
        let json1 = super::do_parse_irealb(TINY_IREAL_URL).unwrap();
        let url2 = super::do_serialize_irealb(&json1).unwrap();
        assert!(
            url2.starts_with("irealb://"),
            "expected irealb:// URL, got: {url2}"
        );
        let json2 = super::do_parse_irealb(&url2).unwrap();
        assert_eq!(
            json1, json2,
            "AST JSON must be stable across a parse → serialize → parse round-trip"
        );
    }

    #[test]
    fn test_serialize_irealb_invalid_json_errors() {
        let result = super::do_serialize_irealb("{ not real json");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    #[test]
    fn test_serialize_irealb_missing_required_field_errors() {
        // `IrealSong::from_json_value` requires every documented field.
        // An empty object should be rejected, not silently filled with
        // defaults.
        let result = super::do_serialize_irealb("{}");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    // ---- iReal Pro PNG / PDF render (#2067 Phase 2c) ----

    #[test]
    fn test_render_ireal_png_emits_png_bytes() {
        let bytes = super::do_render_ireal_png(TINY_IREAL_URL).unwrap();
        assert!(
            bytes.len() >= 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n",
            "expected PNG signature, got first bytes: {:?}",
            &bytes[..bytes.len().min(8)]
        );
    }

    #[test]
    fn test_render_ireal_png_invalid_url_errors() {
        let result = super::do_render_ireal_png("not a url");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    #[test]
    fn test_render_ireal_pdf_emits_pdf_bytes() {
        let bytes = super::do_render_ireal_pdf(TINY_IREAL_URL).unwrap();
        assert!(
            bytes.starts_with(b"%PDF-"),
            "expected PDF signature, got first bytes: {:?}",
            &bytes[..bytes.len().min(8)]
        );
    }

    #[test]
    fn test_render_ireal_pdf_invalid_url_errors() {
        let result = super::do_render_ireal_pdf("not a url");
        assert!(result.is_err(), "expected error, got {result:?}");
    }

    // ---- pure-Rust helpers behind every napi wrapper that takes options ----

    #[test]
    fn test_resolve_config_inner_default_when_none() {
        let cfg = binding_error::resolve_config(None).unwrap();
        // Default config equals the workspace default; assert against
        // the public constructor to pin the equality contract.
        let expected = chordsketch_chordpro::config::Config::defaults();
        assert_eq!(format!("{cfg:?}"), format!("{expected:?}"));
    }

    #[test]
    fn test_resolve_config_inner_preset_resolves() {
        // Every supported preset must round-trip through the helper.
        for preset in ["guitar", "ukulele"] {
            assert!(
                binding_error::resolve_config(Some(preset)).is_ok(),
                "preset {preset:?} must resolve"
            );
        }
    }

    #[test]
    fn test_resolve_config_inner_inline_rrjson_parses() {
        let cfg = binding_error::resolve_config(Some(r#"{ "settings": { "transpose": 2 } }"#));
        assert!(cfg.is_ok(), "valid inline RRJSON must parse, got {cfg:?}");
    }

    #[test]
    fn test_resolve_config_inner_invalid_rrjson_errors() {
        let err = binding_error::resolve_config(Some("{ invalid rrjson !!!")).unwrap_err();
        assert!(
            err.message
                .contains("not a known preset and not valid RRJSON"),
            "error must point at both failure modes; got {err:?}"
        );
    }

    #[test]
    fn test_resolve_options_inner_pairs_config_and_transpose() {
        // Config came from the preset path; transpose is forwarded
        // unchanged because 5 fits in i8.
        let (cfg, transpose) = resolve_options_inner(Some("guitar"), Some(5.0)).unwrap();
        let preset = chordsketch_chordpro::config::Config::preset("guitar")
            .expect("guitar preset must exist");
        assert_eq!(format!("{cfg:?}"), format!("{preset:?}"));
        assert_eq!(transpose, 5);
    }

    #[test]
    fn test_resolve_options_inner_propagates_transpose_overflow() {
        let err = resolve_options_inner(None, Some(200.0)).unwrap_err();
        assert!(
            err.code == ErrorCode::InvalidArgument,
            "out-of-range transpose (200) must propagate as a validation error; got {err:?}"
        );
    }

    #[test]
    fn test_resolve_options_inner_propagates_config_error() {
        let err = resolve_options_inner(Some("not a preset and not valid"), None).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidConfig);
        assert!(
            err.message
                .contains("not a known preset and not valid RRJSON"),
            "config error must propagate; got {err:?}"
        );
    }

    #[test]
    fn test_render_html_css_inner_default() {
        let (config, _) = resolve_options_inner(None, None).unwrap();
        let css = render_html_css_inner(&config);
        // Same canonical chord-block CSS as `render_html_css()`.
        assert!(css.contains(".chord-block"));
        assert!(css.contains(".lyrics"));
    }

    #[test]
    fn test_chord_diagram_svg_inner_guitar_known_chord_returns_svg() {
        let svg = chord_diagram_svg_inner("C", "guitar", &ChordDiagramOptions::default()).unwrap();
        let svg = svg.expect("guitar C must have a built-in diagram");
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_chord_pitches_inner_known_chord_returns_midi_notes() {
        assert_eq!(chord_pitches_inner("C"), Some(vec![48, 52, 55]));
        assert_eq!(chord_pitches_inner("Am7"), Some(vec![57, 60, 64, 67]));
    }

    #[test]
    fn test_chord_pitches_inner_unparseable_returns_none() {
        assert_eq!(chord_pitches_inner("XYZ-not-a-chord"), None);
        assert_eq!(chord_pitches_inner(""), None);
    }

    #[test]
    fn test_diagram_pitches_inner_sounds_the_drawn_shape() {
        // Guitar open C (x32010): the per-string voicing, not the block voicing.
        assert_eq!(
            diagram_pitches_inner("C", "guitar", &[]),
            Ok(Some(vec![48, 52, 55, 60, 64])),
        );
        assert_eq!(
            diagram_pitches_inner("C", "piano", &[]),
            Ok(Some(vec![60, 64, 67]))
        );
        assert_eq!(
            diagram_pitches_inner("XYZ-not-a-chord", "guitar", &[]),
            Ok(None)
        );
        // The audio surface accepts exactly the instruments the SVG surface
        // draws: a charango chord sounds, a typo yields no pitches.
        assert!(matches!(
            diagram_pitches_inner("C", "charango", &[]),
            Ok(Some(_))
        ));
        assert_eq!(
            diagram_pitches_inner("C", "theremin", &[])
                .unwrap_err()
                .code,
            ErrorCode::UnknownInstrument
        );
    }

    #[test]
    fn test_chord_diagram_svg_inner_charango_returns_a_diagram() {
        let svg = chord_diagram_svg_inner("C", "Charango", &ChordDiagramOptions::default())
            .unwrap()
            .unwrap();
        assert!(svg.starts_with("<svg"), "{svg}");
    }

    #[test]
    fn test_chord_staff_notes_inner_spelling_and_none() {
        let notes = chord_staff_notes_inner("Cmaj9").expect("Cmaj9 is a chord");
        let spelled: Vec<(char, i8)> = notes.iter().map(|n| (n.letter, n.accidental)).collect();
        assert_eq!(
            spelled,
            vec![('C', 0), ('E', 0), ('G', 0), ('B', 0), ('D', 0)]
        );
        let ebm7 = chord_staff_notes_inner("Ebm7").expect("Ebm7 is a chord");
        assert!(ebm7.iter().all(|n| n.accidental == -1));
        assert!(chord_staff_notes_inner("XYZ-not-a-chord").is_none());
    }

    #[test]
    fn test_key_scale_pitches_inner_passthrough() {
        assert_eq!(
            key_scale_pitches_inner("C"),
            Some(vec![48, 50, 52, 53, 55, 57, 59, 60])
        );
        assert_eq!(
            key_scale_pitches_inner("Am"),
            Some(vec![57, 59, 60, 62, 64, 65, 67, 69])
        );
        assert_eq!(key_scale_pitches_inner("XYZ-not-a-chord"), None);
    }

    #[test]
    fn test_key_tonic_triad_inner_passthrough() {
        assert_eq!(key_tonic_triad_inner("C"), Some(vec![48, 52, 55]));
        assert_eq!(key_tonic_triad_inner("Am"), Some(vec![57, 60, 64]));
        // A key is a tonal centre, not a chord: the strict key grammar
        // (issue #2665) rejects an extension on a key rather than reducing it.
        assert_eq!(key_tonic_triad_inner("Cmaj7"), None);
        assert_eq!(key_tonic_triad_inner(""), None);
    }

    #[test]
    fn test_chord_diagram_svg_inner_ukulele_alias_resolves() {
        // "uke" is documented as an alias for "ukulele".
        let svg = chord_diagram_svg_inner("C", "uke", &ChordDiagramOptions::default()).unwrap();
        assert!(svg.is_some(), "ukulele C must resolve via the uke alias");
    }

    #[test]
    fn test_chord_diagram_svg_inner_piano_keyboard_aliases_resolve() {
        for alias in ["piano", "keyboard", "keys"] {
            let result = chord_diagram_svg_inner("C", alias, &ChordDiagramOptions::default());
            assert!(
                result.is_ok(),
                "{alias:?} must be accepted as a piano alias; got {result:?}"
            );
        }
    }

    #[test]
    fn test_chord_diagram_svg_inner_unknown_chord_returns_none() {
        // Unknown chord under a known instrument must yield Ok(None),
        // not Err — the docstring promises hosts can render their own
        // fallback for misses.
        let result =
            chord_diagram_svg_inner("XYZ-not-a-chord", "guitar", &ChordDiagramOptions::default())
                .unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_chord_diagram_svg_inner_unknown_instrument_errors() {
        let err =
            chord_diagram_svg_inner("C", "harmonica", &ChordDiagramOptions::default()).unwrap_err();
        assert!(
            err.message.contains("unknown instrument") && err.message.contains("harmonica"),
            "error must name the offending instrument; got {err:?}"
        );
    }

    fn oriented(orientation: &str) -> ChordDiagramOptions {
        ChordDiagramOptions {
            orientation: Some(orientation.to_string()),
            ..ChordDiagramOptions::default()
        }
    }

    #[test]
    fn chord_diagram_svg_inner_orientation_horizontal_marks_class() {
        let svg = chord_diagram_svg_inner("Am", "guitar", &oriented("horizontal"))
            .unwrap()
            .expect("Am voicing should resolve for guitar");
        assert!(svg.contains("chord-diagram-horizontal"));
    }

    #[test]
    fn chord_diagram_svg_inner_orientation_defaults_to_vertical() {
        let default = chord_diagram_svg_inner("Am", "guitar", &ChordDiagramOptions::default())
            .unwrap()
            .unwrap();
        let vertical = chord_diagram_svg_inner("Am", "guitar", &oriented("vertical"))
            .unwrap()
            .unwrap();
        assert_eq!(default, vertical);
    }

    #[test]
    fn chord_diagram_svg_inner_unknown_orientation_errors() {
        // Sister to the wasm + ffi tests of the same contract.
        let err = chord_diagram_svg_inner("Am", "guitar", &oriented("nonsense")).unwrap_err();
        assert_eq!(err.code, ErrorCode::InvalidArgument);
    }
    // Note: the `#[napi]`-decorated public thunk
    // `chord_diagram_svg` cannot be exercised
    // here because the napi-sys symbols (`napi_reference_unref`,
    // `napi_delete_reference`) are only resolved by Node.js — `cargo
    // test` fails to link. Public-ABI coverage lives in
    // `crates/napi/__tests__/public-api.test.js`, which runs through
    // the actual Node-API binding and pins the same `js_name`,
    // argument order, and options deserialisation contract
    // the internal-helper tests above cannot reach.

    #[test]
    fn test_chord_diagram_svg_inner_instrument_lookup_is_case_insensitive() {
        // The wrapper documents the instrument argument as case-
        // insensitive; the helper's `to_ascii_lowercase` must honour
        // that promise for every alias.
        for variant in ["GUITAR", "Guitar", "gUiTaR"] {
            let svg = chord_diagram_svg_inner("C", variant, &ChordDiagramOptions::default())
                .unwrap_or_else(|e| panic!("case variant {variant:?} must not error; got {e:?}"));
            assert!(
                svg.is_some(),
                "case variant {variant:?} must find a guitar-C diagram; got None"
            );
        }
    }

    #[test]
    fn test_validate_inner_returns_empty_for_clean_input() {
        // Sister-site to wasm's `test_validate_returns_empty_for_valid_input`
        // — both bindings must report zero diagnostics on the same minimal
        // ChordPro source.
        let errors = validate_inner(MINIMAL_INPUT);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_inner_surfaces_unclosed_chord() {
        // `[G` without a closing bracket triggers a recoverable parse
        // error. The bindings wrapper field-maps each payload into a
        // napi `ValidationError`, so pin the payload-shape contract
        // (line >= 1, column >= 1, message mentions the failure mode)
        // here in lib.rs where the unit tests can drive every assertion.
        let errors = validate_inner("{title: Test}\n[G");
        assert!(!errors.is_empty(), "unclosed chord must produce an error");
        assert!(
            errors[0].line >= 1,
            "line should be one-based, got {}",
            errors[0].line
        );
        assert!(
            errors[0].column >= 1,
            "column should be one-based, got {}",
            errors[0].column
        );
        assert!(
            errors[0].message.contains("unclosed"),
            "error message should mention `unclosed`, got: {}",
            errors[0].message
        );
    }

    #[test]
    fn test_validate_inner_empty_input_returns_empty() {
        // The lenient parser tolerates empty input (no error). Pin the
        // contract so a future regression that emits a phantom "empty
        // document" error fails loudly here.
        let errors = validate_inner("");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_inner_collects_errors_across_multi_song_input() {
        // Two `{new_song}`-separated segments, each with an unclosed
        // chord, MUST produce errors from BOTH segments via
        // `result.results.into_iter().flat_map(|r| r.errors)`. A refactor
        // that collapsed the flat_map into
        // `.next().unwrap_or_default().errors` would walk only the first
        // segment's errors, dropping the second song's parse failures —
        // catastrophic for hosts that validate multi-song .cho files.
        // This input has 2 ParseResults, each with >= 1 error, so any
        // surviving entries past `.next()` proves the flat_map is intact.
        let errors = validate_inner("[G\n{new_song}\n[D");
        assert!(
            errors.len() >= 2,
            "two-segment multi-error input should flat_map errors from both \
             ParseResults; got {} (regression would surface as 1, not 2+)",
            errors.len()
        );
    }

    #[test]
    fn test_chord_diagram_svg_inner_compact_differs_from_regular() {
        let regular =
            chord_diagram_svg_inner("C", "guitar", &ChordDiagramOptions::default()).unwrap();
        let compact = chord_diagram_svg_inner(
            "C",
            "guitar",
            &ChordDiagramOptions {
                compact: true,
                ..ChordDiagramOptions::default()
            },
        )
        .unwrap();
        assert!(regular.is_some() && compact.is_some());
        assert_ne!(regular, compact);
    }

    #[test]
    fn test_do_chord_typography_returns_spans_and_rejects_bad_json() {
        let chord = r#"{"root":{"note":"C","accidental":"natural"},"quality":{"kind":"minor7"},"bass":null}"#;
        assert!(
            do_chord_typography(chord)
                .unwrap()
                .starts_with("{\"formatVersion\":1,\"spans\":[")
        );
        let error = do_chord_typography("not json").unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidArgument);
    }

    #[test]
    fn test_with_warnings_helpers_report_syntax_errors_with_their_position() {
        let input = "{title: T}\n[C]kept\n[G]lost [Am line";
        let config = chordsketch_chordpro::config::Config::defaults();
        let (_, text) = do_render_string_with_warnings(
            input,
            &config,
            0,
            chordsketch_render_text::render_songs_with_warnings,
        );
        let (_, pdf) = do_render_pdf_with_warnings(input, &config, 0);
        for warnings in [text, pdf] {
            let position = warnings
                .iter()
                .find(|w| w.kind == chordsketch_chordpro::warning::WarningKind::ParseError)
                .and_then(|w| w.position)
                .expect("a parse-error warning with a position");
            assert_eq!((position.line, position.column), (3, 9));
        }
    }

    #[test]
    fn test_into_songs_always_returns_at_least_one() {
        // Lenient parser contract pinned at the binding boundary: the
        // rendering wrappers rely on this to skip an `is_empty`
        // guard. See #1083 for the prior dead-code removal.
        for input in ["", "no directives", MINIMAL_INPUT] {
            let songs = chordsketch_chordpro::parse_multi_lenient(input).into_songs();
            assert!(
                !songs.is_empty(),
                "into_songs({input:?}) returned an empty Vec"
            );
        }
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
        for (spec, expected) in [(None, AS_GUITAR), (Some(PIANO), AS_PIANO)] {
            let config = chordsketch_chordpro::config::Config::preset_or_inline(spec).unwrap();
            for render in [
                chordsketch_render_text::render_songs_with_warnings,
                chordsketch_render_html::render_songs_with_warnings,
            ] {
                assert_eq!(
                    do_render_string(WITH_SELECTORS, &config, 0, render),
                    do_render_string(expected, &config, 0, render)
                );
            }
            assert!(
                do_render_bytes(
                    WITH_SELECTORS,
                    &config,
                    0,
                    chordsketch_render_pdf::render_songs_with_warnings
                ) == do_render_bytes(
                    expected,
                    &config,
                    0,
                    chordsketch_render_pdf::render_songs_with_warnings
                )
            );
        }
    }
}

#[cfg(test)]
mod document_tests {
    use super::*;

    #[test]
    fn every_song_of_a_chordpro_source_is_in_the_document() {
        let json = do_parse_chordpro(
            "{title: One}\n{new_song}\n{title: Two}",
            &chordsketch_chordpro::config::Config::defaults(),
            0,
        )
        .json;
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
        let json = do_parse_irealb(&url).unwrap();
        assert!(
            json.starts_with(
                "{\"formatVersion\":1,\"name\":\"Set\",\"songs\":[{\"title\":\"One\","
            ),
            "{json}"
        );
        assert!(json.contains("{\"title\":\"Two\","), "{json}");
        let url = do_serialize_irealb(&json).unwrap();
        assert_eq!(do_parse_irealb(&url).unwrap(), json);
    }
}
