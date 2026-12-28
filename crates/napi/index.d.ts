// @chordsketch/node — TypeScript declarations.
//
// Mirrors the public API defined by `crates/napi/src/lib.rs` #[napi] items.
// Keep in sync with the Rust source: every exported function and object
// over there must have a matching declaration here.

/** The kind of failure carried by a {@link ChordSketchError}. */
export type ChordSketchErrorCode =
  | "InvalidArgument"
  | "InvalidConfig"
  | "UnknownInstrument"
  | "ConversionFailed";

/**
 * What a function throws when it rejects its input. Branch on `code`; the
 * wording of `message` may change between releases. An argument of the wrong
 * JavaScript type in a position that is not `options` or `defines` throws the
 * addon runtime's own error, with a different `code`.
 */
export interface ChordSketchError extends Error {
  code: ChordSketchErrorCode;
}

/**
 * Rendering options accepted by the `*WithOptions` functions. A `null` or
 * `undefined` property selects the default. Any other key throws
 * `InvalidArgument`.
 */
export interface RenderOptions {
  /**
   * Semitone transposition offset, an integer in -128..=127. Defaults to 0.
   * Any other value throws `InvalidArgument`. The renderer reduces the
   * accepted value modulo 12.
   */
  transpose?: number | null;

  /**
   * Configuration preset name (e.g. "guitar", "ukulele") or an inline
   * RRJSON configuration string. Anything else throws `InvalidConfig`.
   */
  config?: string | null;
}

/**
 * A single validation issue reported by `validate`.
 */
export interface ValidationError {
  /** One-based line number of the issue within the input. */
  line: number;
  /** Column offset (byte) within the line, one-based. */
  column: number;
  /** Human-readable description of the issue. */
  message: string;
}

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

/**
 * Structured render result returned by the `*WithWarnings` and
 * `*WithWarningsAndOptions` families (string outputs).
 *
 * Mirrors the `TextRenderWithWarnings` struct in
 * `crates/napi/src/lib.rs`. Used by both the text and HTML render
 * variants — the field name is historical (the struct backed text
 * output first).
 *
 * Use these variants when you need warning-driven UI (inline
 * banners, telemetry aggregation, selective suppression). The plain
 * `renderText` / `renderHtml` entry points forward warnings to
 * `process.stderr` instead, which is fine for CLI scripts but
 * invisible to embedded use.
 */
export interface TextRenderWithWarnings {
  /** Rendered text or HTML output. */
  output: string;
  /** Renderer warnings captured during the render pass. */
  warnings: ChordSketchWarning[];
}

/**
 * Structured render result for the PDF `*WithWarnings` family.
 *
 * Mirrors the `PdfRenderWithWarnings` struct in
 * `crates/napi/src/lib.rs`. See {@link TextRenderWithWarnings} for
 * the warnings contract.
 */
export interface PdfRenderWithWarnings {
  /** PDF byte stream. */
  output: Buffer;
  /** Renderer warnings captured during the render pass. */
  warnings: ChordSketchWarning[];
}

/** Returns the version string baked into the compiled Rust crate. */
export function version(): string;

/** Renders the ChordPro source to plain text. */
export function renderText(source: string): string;

/**
 * Renders the ChordPro source to plain text with rendering options applied.
 */
export function renderTextWithOptions(source: string, options: RenderOptions | null): string;

/** Renders the ChordPro source to HTML. */
export function renderHtml(source: string): string;

/**
 * Renders the ChordPro source to HTML with rendering options applied.
 */
export function renderHtmlWithOptions(source: string, options: RenderOptions | null): string;

/** Renders the ChordPro source to a PDF document, returned as a Buffer. */
export function renderPdf(source: string): Buffer;

/**
 * Renders the ChordPro source to a PDF document with rendering options
 * applied.
 */
export function renderPdfWithOptions(source: string, options: RenderOptions | null): Buffer;

/**
 * Renders to plain text, returning structured warnings alongside the
 * output. Use this when you need warning-driven UI; the plain
 * `renderText` forwards warnings to `process.stderr` instead.
 */
export function renderTextWithWarnings(source: string): TextRenderWithWarnings;

/**
 * Renders to HTML, returning structured warnings alongside the
 * output. See {@link renderTextWithWarnings} for the contract.
 */
export function renderHtmlWithWarnings(source: string): TextRenderWithWarnings;

/**
 * Renders to PDF, returning structured warnings alongside the
 * Buffer output. See {@link renderTextWithWarnings} for the contract.
 */
export function renderPdfWithWarnings(source: string): PdfRenderWithWarnings;

/**
 * Renders to plain text with rendering options applied, returning
 * structured warnings alongside the output.
 */
export function renderTextWithWarningsAndOptions(
  source: string,
  options: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Renders to HTML with rendering options applied, returning
 * structured warnings alongside the output.
 */
export function renderHtmlWithWarningsAndOptions(
  source: string,
  options: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Renders to PDF with rendering options applied, returning
 * structured warnings alongside the Buffer output.
 */
export function renderPdfWithWarningsAndOptions(
  source: string,
  options: RenderOptions | null,
): PdfRenderWithWarnings;

/**
 * Renders the ChordPro source to a body-only HTML fragment — just
 * the `<article class="song">...</article>` markup, with no `<!DOCTYPE>`,
 * `<html>`, `<head>`, `<title>`, or embedded `<style>`. Use this
 * from hosts that supply their own document envelope so the
 * chord-over-lyrics layout does not rely on HTML5's nested-document
 * recovery rules. Pair with {@link renderHtmlCss} for the matching
 * stylesheet (#2279).
 */
export function renderHtmlBody(source: string): string;

/**
 * Body-only counterpart to {@link renderHtmlWithOptions}.
 */
export function renderHtmlBodyWithOptions(
  source: string,
  options: RenderOptions | null,
): string;

/**
 * Body-only counterpart to {@link renderHtmlWithWarnings}; returns
 * the fragment alongside structured warnings.
 */
export function renderHtmlBodyWithWarnings(source: string): TextRenderWithWarnings;

/**
 * Body-only counterpart to {@link renderHtmlWithWarningsAndOptions}.
 */
export function renderHtmlBodyWithWarningsAndOptions(
  source: string,
  options: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Returns the canonical chord-over-lyrics CSS that
 * {@link renderHtml} / {@link renderHtmlWithOptions} embed inside
 * `<style>`. Pair with {@link renderHtmlBody} when supplying your
 * own document envelope (#2279).
 */
export function renderHtmlCss(): string;

/**
 * Variant of {@link renderHtmlCss} that honours `settings.wraplines` from
 * `options.config`: when `wraplines` is false, `.line` emits
 * `flex-wrap: nowrap` so chord/lyric runs keep the source line structure.
 * Throws `InvalidConfig` when `options.config` cannot be resolved, and
 * `InvalidArgument` for the same option values the `*WithOptions` renderers
 * reject.
 */
export function renderHtmlCssWithOptions(options: RenderOptions | null): string;

/**
 * Validates a ChordPro source document and returns a list of issues. An
 * empty array indicates the document parses cleanly.
 */
export function validate(source: string): ValidationError[];

/**
 * Look up an SVG chord diagram for the given chord name and
 * instrument. Mirrors the WASM `chord_diagram_svg` export
 * (#2164).
 *
 * `instrument` accepts (case-insensitive): `"guitar"`,
 * `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases
 * `"keyboard"`, `"keys"`). `chord` is a standard ChordPro
 * chord name.
 *
 * Returns the inline SVG string, or `null` when the built-in
 * voicing database has no entry for this `(chord, instrument)`
 * pair. Throws `UnknownInstrument` when `instrument` is not one of the
 * supported values.
 */
export function chordDiagramSvg(chord: string, instrument: string): string | null;

/**
 * Variant of {@link chordDiagramSvg} that consults song-level
 * `{define}` voicings before falling back to the built-in voicing
 * database. `defines` is an array of `[name, raw]` tuples, where
 * `name` is the chord identifier and `raw` is the space-separated
 * property body of the directive (e.g. `"base-fret 1 frets 3 3 0 0
 * 1 3"`). Mirrors the WASM `chordDiagramSvgWithDefines` export and
 * the FFI `chord_diagram_svg_with_defines` UDL function.
 *
 * Returns the inline SVG string, or `null` when neither the
 * supplied defines nor the built-in voicing database has an entry
 * for this `(chord, instrument)` pair.
 *
 * Throws `UnknownInstrument` when `instrument` is not one of the
 * supported values, and `InvalidArgument` when `defines` is not a list of
 * two-string arrays.
 */
export function chordDiagramSvgWithDefines(
  chord: string,
  instrument: string,
  defines: Array<[string, string]> | null,
): string | null;

/**
 * Layout orientation for the orientation-aware chord-diagram exports.
 *
 * `"horizontal"` renders the Japanese tablature layout (nut on the left,
 * reader-view — high pitch on top). The value is matched
 * case-insensitively; `null` / `undefined` select `"vertical"` and any other
 * string throws `InvalidArgument`. Mirrors the WASM `ChordDiagramOrientation`
 * type.
 */
export type ChordDiagramOrientation = "vertical" | "horizontal";

/**
 * Variant of {@link chordDiagramSvg} that renders the diagram in the
 * requested `orientation`. Mirrors the WASM `chordDiagramSvgWithOrientation`
 * export.
 *
 * Returns the inline SVG string, or `null` when the built-in voicing
 * database has no entry for this `(chord, instrument)` pair. Throws
 * `UnknownInstrument` when `instrument` is not one of the supported values
 * and `InvalidArgument` for an unknown `orientation`.
 */
export function chordDiagramSvgWithOrientation(
  chord: string,
  instrument: string,
  orientation?: ChordDiagramOrientation | null,
): string | null;

/**
 * Combination of {@link chordDiagramSvgWithDefines} and
 * {@link chordDiagramSvgWithOrientation}: consults song-level `{define}`
 * voicings first, then renders in the requested `orientation`. Mirrors the
 * WASM `chordDiagramSvgWithDefinesOrientation` export.
 *
 * Throws under the same conditions as {@link chordDiagramSvgWithDefines} and
 * {@link chordDiagramSvgWithOrientation}.
 */
export function chordDiagramSvgWithDefinesOrientation(
  chord: string,
  instrument: string,
  defines: Array<[string, string]> | null,
  orientation?: ChordDiagramOrientation | null,
): string | null;

/**
 * Constituent pitches of a chord as MIDI note numbers, for driving an
 * audio synth (#2650). Mirrors the WASM `chordPitches` and FFI
 * `chord_pitches` exports.
 *
 * Returns ascending, de-duplicated MIDI note numbers describing a block
 * voicing (root, third, fifth, plus any extension / altered / added tones,
 * with a slash bass dropped one octave below the root), as a `Buffer`, or
 * `null` when `chord` is not parseable as a chord.
 */
export function chordPitches(chord: string): Buffer | null;

/**
 * MIDI note numbers **sounded** by the chord diagram drawn for
 * `(chord, instrument)` — for auditioning a diagram as exactly the shape it
 * depicts, rather than the instrument-agnostic block voicing
 * {@link chordPitches} returns from the chord *name* (#2736). Mirrors the
 * WASM `diagramPitches` and FFI `diagram_pitches` exports.
 *
 * Fretted instruments (`"guitar"`, `"ukulele"` / `"uke"`, `"charango"`) return one pitch
 * per non-muted string in string (strum) order, keeping octave doublings;
 * keyboard instruments (`"piano"`, `"keyboard"`, `"keys"`) return the
 * highlighted keys. `defines` is the same `[name, raw]` tuple list
 * {@link chordDiagramSvgWithDefines} accepts (ignored for keyboard, matching
 * the SVG path). The accepted instrument set is the same as
 * {@link chordDiagramSvgWithDefines}'s; `null` when no diagram is available
 * for the chord.
 *
 * Throws `UnknownInstrument` for any other instrument and `InvalidArgument`
 * when `defines` is not a list of two-string arrays.
 */
export function diagramPitches(
  chord: string,
  instrument: string,
  defines: Array<[string, string]> | null,
): Buffer | null;

/**
 * One staff-placed chord tone returned by `chordStaffNotes`. Mirrors the
 * WASM `StaffNote` interface and the FFI `StaffNote` dictionary.
 */
export interface StaffNote {
  /** Note letter the tone is spelled on, `"A"`–`"G"`. */
  letter: string;
  /**
   * Signed accidental as a semitone offset on `letter`: `-1` flat, `0`
   * natural, `1` sharp, `±2` double. For enharmonically-extreme roots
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
 * Constituent tones of a chord spelled for staff notation (#2695). Mirrors
 * the WASM `chordStaffNotes` and FFI `chord_staff_notes` exports.
 *
 * Returns the tones ascending by pitch (a slash bass sorts first), or `null`
 * when `chord` is not parseable as a chord. Each tone is spelled diatonically
 * from the chord's structure (e.g. `Ebm7` → E♭ G♭ B♭ D♭, not D♯ F♯ A♯ C♯).
 */
export function chordStaffNotes(chord: string): Array<StaffNote> | null;

/**
 * Ascending one-octave scale of a musical key as MIDI note numbers, for
 * auditioning the key by ear — the movable-do "do re mi fa sol la ti do"
 * (#2658). Mirrors the WASM `keyScalePitches` and FFI `key_scale_pitches`
 * exports.
 *
 * `key` is a ChordPro `{key}` value (`"C"`, `"Am"`, `"Bb"`, `"F#m"`, …).
 * Major keys yield the major scale; minor keys the natural-minor scale.
 * Returns eight ascending MIDI note numbers as a `Buffer`, or `null` when
 * `key` is not parseable as a chord.
 */
export function keyScalePitches(key: string): Buffer | null;

/**
 * Tonic triad of a musical key as MIDI note numbers — the "do mi sol"
 * chord strummed after the scale in a key audition (#2658). Mirrors the
 * WASM `keyTonicTriad` and FFI `key_tonic_triad` exports.
 *
 * Major keys yield a major triad, minor keys a minor triad. A chord such as
 * `"Cmaj7"` is not a key. Returns three ascending MIDI note numbers as a
 * `Buffer`, or `null` when `key` is not a well-formed key.
 */
export function keyTonicTriad(key: string): Buffer | null;

/**
 * Result returned by {@link convertChordproToIrealb} and
 * {@link convertIrealbToChordproText} (#2067 Phase 1).
 *
 * Mirrors the WASM `ConversionWithWarnings` interface and the
 * UDL `ConversionWithWarnings` dictionary so every binding
 * presents the same surface. Each warning names its kind in
 * {@link ChordSketchWarning.kind}.
 */
export interface ConversionWithWarnings {
  /** Converted output string. */
  output: string;
  /** Conversion warnings (lossy drops, approximations, unsupported features). */
  warnings: ChordSketchWarning[];
}

/**
 * Convert a ChordPro source string into an `irealb://` URL
 * (#2067 Phase 1).
 *
 * Lossy: lyrics, fonts / colours, capo are dropped because iReal
 * has no surface for them. Each drop appears in the returned
 * {@link ConversionWithWarnings.warnings}.
 *
 * @throws `ConversionFailed` when the converter rejects the source as
 *         unrepresentable in iReal.
 */
export function convertChordproToIrealb(input: string): ConversionWithWarnings;

/**
 * Convert an `irealb://` URL into rendered ChordPro text
 * (#2067 Phase 1).
 *
 * The output is the `chordsketch-render-text` rendering of the
 * converted song, not raw ChordPro source — there is no source
 * emitter in the workspace yet (deferred to a follow-up PR).
 *
 * @throws `ConversionFailed` when the input is not a valid `irealb://` payload.
 */
export function convertIrealbToChordproText(input: string): ConversionWithWarnings;

/**
 * Render an `irealb://` URL as an iReal Pro-style SVG chart
 * (#2067 Phase 2a).
 *
 * Wraps `chordsketch-render-ireal::render_svg` with default
 * `RenderOptions`. The output is a complete, self-contained
 * `<svg>` document.
 *
 * @throws `ConversionFailed` when the input is not a valid `irealb://` payload.
 */
export function renderIrealSvg(input: string): string;

/**
 * Parse an `irealb://` URL into an AST-shaped JSON string
 * (#2067 Phase 2b).
 *
 * The returned JSON object mirrors the `IrealSong` AST in
 * `chordsketch-ireal`. Pair with {@link serializeIrealb} for the
 * inverse direction. Field additions are non-breaking; field
 * removals or renames require a major version bump.
 *
 * @throws `ConversionFailed` when the input is not a valid `irealb://` payload.
 */
export function parseIrealb(input: string): string;

/**
 * Serialize an AST-shaped JSON string into an `irealb://` URL
 * (#2067 Phase 2b).
 *
 * The input must match the JSON shape produced by
 * {@link parseIrealb}. Round-trip identity is guaranteed for any
 * JSON `parseIrealb` produced on the same library version.
 *
 * @throws `ConversionFailed` when the input is not valid JSON or does not
 *         match the AST shape (missing required fields, out-of-range values).
 */
export function serializeIrealb(input: string): string;

/**
 * Render an `irealb://` URL as an iReal Pro-style PNG image
 * (#2067 Phase 2c).
 *
 * Wraps `chordsketch-render-ireal::png::render_png` with the
 * default `PngOptions` (300 DPI, A4-equivalent canvas). Returned
 * as a `Buffer` of the encoded PNG bytes.
 *
 * @throws `ConversionFailed` when the input is not a valid `irealb://`
 *         payload, or when the underlying rasteriser fails.
 */
export function renderIrealPng(input: string): Buffer;

/**
 * Render an `irealb://` URL as a single-page A4 PDF document
 * (#2067 Phase 2c).
 *
 * Wraps `chordsketch-render-ireal::pdf::render_pdf` with the
 * default `PdfOptions`. Returned as a `Buffer` of the PDF byte
 * stream; the chart is embedded as vector content, so the PDF is
 * resolution-independent.
 *
 * @throws `ConversionFailed` when the input is not a valid `irealb://`
 *         payload, or when the underlying converter fails.
 */
export function renderIrealPdf(input: string): Buffer;
