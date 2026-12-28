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
 * JavaScript type in a position that is not `options` throws the addon
 * runtime's own error, with a different `code`.
 */
export interface ChordSketchError extends Error {
  code: ChordSketchErrorCode;
}

/**
 * Options of the render and parse functions. A `null` or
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

/** A `{define}` voicing, consulted before the built-in voicing database. */
export interface ChordDefine {
  /** Chord name the voicing is for. */
  name: string;
  /** Body of the directive, e.g. `"base-fret 1 frets 3 3 0 0 1 3"`. */
  raw: string;
}

/**
 * Layout of a chord diagram. `"horizontal"` renders the Japanese tablature
 * layout (nut on the left, reader view: high pitch on top). Matched
 * case-insensitively.
 */
export type ChordDiagramOrientation = "vertical" | "horizontal";

/**
 * Options of {@link chordDiagramSvg}. A `null` or `undefined` property selects
 * the default. Any other key throws `InvalidArgument`.
 */
export interface ChordDiagramOptions {
  /** Song-level voicings. */
  defines?: ChordDefine[] | null;
  /** Defaults to `"vertical"`. */
  orientation?: ChordDiagramOrientation | null;
  /** Render the smaller diagram. Defaults to `false`. */
  compact?: boolean | null;
}

/**
 * Options of {@link diagramPitches}. A `null` or `undefined` property selects
 * the default. Any other key throws `InvalidArgument`.
 */
export interface DiagramPitchesOptions {
  /** Song-level voicings. */
  defines?: ChordDefine[] | null;
}

/** Result of {@link parseChordproWithWarnings}. */
export interface ParseChordproResult {
  /** The song AST as a JSON string. */
  ast: string;
  /** Warnings of the parse. */
  warnings: ChordSketchWarning[];
  /** The song's `{key}` after transposition; absent when unchanged. */
  transposedKey?: string;
}

/** A directive-catalog entry returned by {@link listDirectives}. */
export interface DirectiveInfo {
  /** Canonical directive name (e.g. `"diagrams"`, `"title"`). */
  name: string;
  /** Recognised aliases (e.g. `["t"]` for `title`). */
  aliases: string[];
  /** Shape of the value: none, free text, or one of `values`. */
  valueKind: "none" | "freeform" | "enum";
  /** Allowed values when `valueKind === "enum"`; empty otherwise. */
  values: string[];
  /** One-line summary of the directive. */
  summary: string;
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
 * Structured render result returned by the `*WithWarnings` family (string
 * outputs).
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
export function renderText(input: string, options?: RenderOptions | null): string;

/** Renders the ChordPro source to HTML. */
export function renderHtml(input: string, options?: RenderOptions | null): string;

/** Renders the ChordPro source to a PDF document, returned as a Buffer. */
export function renderPdf(input: string, options?: RenderOptions | null): Buffer;

/**
 * Renders to plain text, returning structured warnings alongside the
 * output. Use this when you need warning-driven UI; the plain
 * `renderText` forwards warnings to `process.stderr` instead.
 */
export function renderTextWithWarnings(
  input: string,
  options?: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Renders to HTML, returning structured warnings alongside the
 * output. See {@link renderTextWithWarnings} for the contract.
 */
export function renderHtmlWithWarnings(
  input: string,
  options?: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Renders to PDF, returning structured warnings alongside the
 * Buffer output. See {@link renderTextWithWarnings} for the contract.
 */
export function renderPdfWithWarnings(
  input: string,
  options?: RenderOptions | null,
): PdfRenderWithWarnings;

/**
 * Renders the ChordPro source to a body-only HTML fragment — just
 * the `<article class="song">...</article>` markup, with no `<!DOCTYPE>`,
 * `<html>`, `<head>`, `<title>`, or embedded `<style>`. Use this
 * from hosts that supply their own document envelope. Pair with
 * {@link renderHtmlCss} for the matching stylesheet.
 */
export function renderHtmlBody(input: string, options?: RenderOptions | null): string;

/**
 * Body-only counterpart to {@link renderHtmlWithWarnings}; returns
 * the fragment alongside structured warnings.
 */
export function renderHtmlBodyWithWarnings(
  input: string,
  options?: RenderOptions | null,
): TextRenderWithWarnings;

/**
 * Returns the chord-over-lyrics CSS that {@link renderHtml} embeds inside
 * `<style>`. When `settings.wraplines` of `options.config` is false, `.line`
 * emits `flex-wrap: nowrap` so chord/lyric runs keep the source line
 * structure.
 */
export function renderHtmlCss(options?: RenderOptions | null): string;

/**
 * Parses ChordPro source into an AST JSON document.
 */
export function parseChordpro(input: string, options?: RenderOptions | null): string;

/**
 * {@link parseChordpro} together with the warnings of the parse and the
 * sounding key.
 */
export function parseChordproWithWarnings(
  input: string,
  options?: RenderOptions | null,
): ParseChordproResult;

/**
 * Returns the typography spans of a chord given as AST JSON, as a JSON
 * string. Throws `InvalidArgument` when `chordJson` is not AST-shaped JSON.
 */
export function chordTypography(chordJson: string): string;

/** Returns the ChordPro directive catalog. */
export function listDirectives(): DirectiveInfo[];

/**
 * Returns the allowed values of an enum-valued directive (alias-aware), or
 * `null` for other directives and unknown names.
 */
export function directiveValueOptions(name: string): string[] | null;

/**
 * Validates a ChordPro source document and returns a list of issues. An
 * empty array indicates the document parses cleanly.
 */
export function validate(source: string): ValidationError[];

/**
 * Looks up an SVG chord diagram for the chord name and instrument.
 *
 * `instrument` accepts (case-insensitive): `"guitar"`, `"ukulele"` (alias
 * `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`).
 *
 * Returns the inline SVG string, or `null` when neither `options.defines` nor
 * the built-in voicing database has an entry for this `(chord, instrument)`
 * pair. Throws `UnknownInstrument` for any other instrument and
 * `InvalidArgument` for malformed `options`.
 */
export function chordDiagramSvg(
  chord: string,
  instrument: string,
  options?: ChordDiagramOptions | null,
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
 * {@link chordPitches} returns from the chord *name*.
 *
 * Fretted instruments return one pitch per non-muted string in string (strum)
 * order, keeping octave doublings; keyboard instruments return the
 * highlighted keys. The accepted instrument set is the same as
 * {@link chordDiagramSvg}'s; `null` when no diagram is available.
 *
 * Throws `UnknownInstrument` for any other instrument and `InvalidArgument`
 * for malformed `options`.
 */
export function diagramPitches(
  chord: string,
  instrument: string,
  options?: DiagramPitchesOptions | null,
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
