<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# @chordsketch/node

[ChordSketch](https://github.com/koedame/chordsketch) native Node.js addon —
parse and render [ChordPro](https://www.chordpro.org/) and
[iReal Pro](https://www.irealpro.com/) chord charts with native
performance via [napi-rs](https://napi.rs/).

**Prebuilt binaries — no Rust toolchain required.**
Prefer this over `@chordsketch/wasm` when running in Node.js: no WASM overhead,
`Buffer` output for PDF, and better throughput for batch workloads. Use
`@chordsketch/wasm` for browser environments.

## Installation

```bash
npm install @chordsketch/node
```

Prebuilt binaries are published for five platforms and installed automatically
as optional dependencies:

| Platform | Package |
|----------|---------|
| Linux x86\_64 (glibc) | `@chordsketch/node-linux-x64-gnu` |
| Linux arm64 (glibc) | `@chordsketch/node-linux-arm64-gnu` |
| macOS x86\_64 | `@chordsketch/node-darwin-x64` |
| macOS arm64 (Apple Silicon) | `@chordsketch/node-darwin-arm64` |
| Windows x86\_64 | `@chordsketch/node-win32-x64-msvc` |

## Quick Start

The package is CommonJS, so use `require` (or, from an ES module,
`import pkg from '@chordsketch/node'; const { renderHtml } = pkg;` — Node
cannot detect named exports of a CommonJS module).

```js
const { renderHtml, renderText, renderPdf, version } = require('@chordsketch/node');

const source = `{title: Amazing Grace}
{key: G}

[G]Amazing [G7]grace, how [C]sweet the [G]sound`;

const html = renderHtml(source);   // string — full HTML document
const text = renderText(source);   // string — plain text with chord lines above lyrics
const pdf  = renderPdf(source);    // Buffer — raw PDF bytes

console.log(`ChordSketch ${version()}`);
```

## API

The tables below cover every `#[napi]`-exported `pub fn` in
[`crates/napi/src/lib.rs`](src/lib.rs).

### Basic rendering

| Function | Returns | Description |
|----------|---------|-------------|
| `renderText(source)` | `string` | Plain text: chord names above lyric lines |
| `renderHtml(source)` | `string` | Full HTML document |
| `renderPdf(source)` | `Buffer` | Raw PDF bytes |

### Rendering with options

| Function | Returns | Description |
|----------|---------|-------------|
| `renderTextWithOptions(source, options)` | `string` | Text with transposition / config |
| `renderHtmlWithOptions(source, options)` | `string` | HTML with transposition / config |
| `renderPdfWithOptions(source, options)` | `Buffer` | PDF with transposition / config |

### Body-only HTML and stylesheet

| Function | Returns | Description |
|----------|---------|-------------|
| `renderHtmlBody(source)` | `string` | Body-only `<article class="song">…</article>` HTML fragment with no `<!DOCTYPE>` / `<html>` / `<head>` / `<title>` / embedded `<style>` — pair with `renderHtmlCss` when the host supplies its own document envelope |
| `renderHtmlBodyWithOptions(source, options)` | `string` | Same as `renderHtmlBody`, with transposition / config |
| `renderHtmlCss()` | `string` | Canonical chord-over-lyrics CSS that `renderHtml` embeds inside `<style>` (byte-stable; safe to hash for cache-busting) |
| `renderHtmlCssWithOptions(options)` | `string` | Variant of `renderHtmlCss` that honours `settings.wraplines` from the supplied options (when `wraplines` is false, `.line` emits `flex-wrap: nowrap`) |

### Captured warnings

| Function | Returns | Description |
|----------|---------|-------------|
| `renderTextWithWarnings(source)` | `{ output: string, warnings: ChordSketchWarning[] }` | Text render that captures warnings as structured data |
| `renderHtmlWithWarnings(source)` | `{ output: string, warnings: ChordSketchWarning[] }` | HTML render with captured warnings |
| `renderPdfWithWarnings(source)` | `{ output: Buffer, warnings: ChordSketchWarning[] }` | PDF render with captured warnings |
| `renderHtmlBodyWithWarnings(source)` | `{ output: string, warnings: ChordSketchWarning[] }` | Body-only HTML fragment with captured warnings (body counterpart to `renderHtmlWithWarnings`) |
| `renderTextWithWarningsAndOptions(source, options)` | `{ output: string, warnings: ChordSketchWarning[] }` | `renderTextWithWarnings` + transposition / config |
| `renderHtmlWithWarningsAndOptions(source, options)` | `{ output: string, warnings: ChordSketchWarning[] }` | `renderHtmlWithWarnings` + transposition / config |
| `renderPdfWithWarningsAndOptions(source, options)` | `{ output: Buffer, warnings: ChordSketchWarning[] }` | `renderPdfWithWarnings` + transposition / config |
| `renderHtmlBodyWithWarningsAndOptions(source, options)` | `{ output: string, warnings: ChordSketchWarning[] }` | `renderHtmlBodyWithWarnings` + transposition / config |

### iReal Pro conversion

| Function | Returns | Description |
|----------|---------|-------------|
| `convertChordproToIrealb(source)` | `{ output: string, warnings: ChordSketchWarning[] }` | Convert ChordPro source to an `irealb://` URL (lossy — drops lyrics, fonts, capo) |
| `convertIrealbToChordproText(url)` | `{ output: string, warnings: ChordSketchWarning[] }` | Convert an `irealb://` URL to rendered ChordPro text |
| `renderIrealSvg(url)` | `string` (SVG document) | Render an `irealb://` URL as an iReal Pro-style SVG chart |
| `renderIrealPng(url)` | `Buffer` (PNG bytes) | Render an `irealb://` URL as a PNG image (300 DPI default, A4-equivalent canvas) |
| `renderIrealPdf(url)` | `Buffer` (PDF bytes) | Render an `irealb://` URL as a single-page A4 PDF document |
| `parseIrealb(url)` | `string` (JSON) | Parse an `irealb://` URL into AST-shaped JSON (mirrors `IrealSong`) |
| `serializeIrealb(json)` | `string` (URL) | Serialize an AST-shaped JSON string back into an `irealb://` URL (round-trips with `parseIrealb`) |

The `output` of `convertIrealbToChordproText` is the
`chordsketch-render-text` rendering of the converted song, not raw
ChordPro source. Each entry of the `warnings` array is a
`ChordSketchWarning` record: a `kind` name ([list](https://github.com/koedame/chordsketch/blob/main/crates/chordpro/README.md#warnings)), a `message`,
and a one-based `line` and `column` when the warning belongs to one place in
the source.

```js
const { convertChordproToIrealb, convertIrealbToChordproText } = require('@chordsketch/node');

const { output: url, warnings } = convertChordproToIrealb(`{title: Test}\n[C]Hello`);
console.log(url);       // "irealb://..."
console.log(warnings.map((w) => `${w.kind}: ${w.message}`));  // ["lossy-drop: lyrics are dropped", ...]

const { output: text } = convertIrealbToChordproText(url);
console.log(text);
```

> **Note:** `renderPdf` and `renderPdfWithWarnings` return a Node.js `Buffer`
> (not `Uint8Array`). This differs from `@chordsketch/wasm` where PDF output
> is `Uint8Array`.

> **When to use `*WithWarnings`:** the plain `render*` functions forward
> warnings to process stderr via `eprintln!`, which is invisible to most
> UI callers. The `*WithWarnings` variants return the warnings as an
> array of `ChordSketchWarning` records so they can be shown inline,
> aggregated, or suppressed. See #1827.

### Validation

| Function | Returns | Description |
|----------|---------|-------------|
| `validate(source)` | `ValidationError[]` (`{ line: number, column: number, message: string }`, line / column one-based) | Validate ChordPro input and return any parse errors as structured records (empty array if clean). Mirrors the WASM `validate` shape and the FFI `ValidationError` dictionary. |

```js
const { validate } = require('@chordsketch/node');

const errors = validate(source); // ValidationError[] — empty array if clean
for (const { line, column, message } of errors) {
  console.warn(`line ${line}, column ${column}: ${message}`);
}
```

### Chord diagrams

| Function | Returns | Description |
|----------|---------|-------------|
| `chordDiagramSvg(chord, instrument)` | `string \| null` (SVG markup) | Render a chord diagram as inline SVG. `instrument` is case-insensitive: `"guitar"`, `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`). Returns `null` when the chord is not in the built-in voicing database; throws on unknown instrument. |
| `chordDiagramSvgWithDefines(chord, instrument, defines)` | `string \| null` | Like `chordDiagramSvg` but consults song-level `{define}` voicings first. `defines` is an array of `[name, raw]` tuples (e.g. `[["Gsus4", "base-fret 1 frets 3 3 0 0 1 3"]]`). |
| `chordDiagramSvgWithOrientation(chord, instrument, orientation?)` | `string \| null` | Orientation-aware variant. `orientation`: `"vertical"` (default) or `"horizontal"` (nut on the left, Japanese tablature convention). Horizontal mode is reader-view only (high pitch on top, matches tablature stave order). Any other string is rejected with `InvalidArgument`. |
| `chordDiagramSvgWithDefinesOrientation(chord, instrument, defines, orientation?)` | `string \| null` | Combined surface — accepts both song-level `{define}` voicings and the orientation knob. |
| `chordPitches(chord)` | `Buffer \| null` | Constituent pitches of a chord as MIDI note numbers, for driving an audio synth. Returns a block voicing (root, third, fifth, plus any extension / altered / added tones, with a slash bass an octave below) as a byte `Buffer`; `null` when the chord is not parseable. |
| `diagramPitches(chord, instrument, defines)` | `Buffer \| null` | MIDI note numbers **sounded** by the chord diagram drawn for `(chord, instrument)` — for auditioning a diagram as exactly the shape it depicts, rather than the name-based block voicing `chordPitches` returns. Fretted instruments return one pitch per non-muted string in string order; keyboard instruments return the highlighted keys. `defines` is the same `[name, raw]` tuple list `chordDiagramSvgWithDefines` accepts. `null` when no diagram is available. Throws `UnknownInstrument` on unknown instrument and `InvalidArgument` when `defines` is malformed. |
| `keyScalePitches(key)` | `Buffer \| null` | Ascending one-octave scale of a musical key as MIDI note numbers — the movable-do "do re mi fa sol la ti do". Major keys yield the major scale; minor keys the natural-minor scale. Eight bytes; `null` when the key is not parseable. |
| `keyTonicTriad(key)` | `Buffer \| null` | Tonic triad of a musical key as MIDI note numbers (the "do mi sol" chord). Major / minor per the key; a chord such as `"Cmaj7"` is not a key. Three bytes; `null` when the key is not parseable. |

### Utility

| Function | Returns |
|----------|---------|
| `version()` | `string` — library version |

## Options

```ts
interface RenderOptions {
  /** Semitone transposition offset. Default: 0.
   *  Anything but a whole number in -128..=127 throws `InvalidArgument`;
   *  nothing is rounded or clamped. */
  transpose?: number;

  /** Preset name ("guitar", "ukulele") or inline RRJSON configuration string. */
  config?: string;
}
```

### Rendering with options

```js
const { renderHtmlWithOptions, renderTextWithOptions } = require('@chordsketch/node');

// Transpose up 2 semitones using the ukulele preset
const html = renderHtmlWithOptions(source, { transpose: 2, config: 'ukulele' });

// Inline RRJSON config
const text = renderTextWithOptions(source, {
  config: '{"settings": {"transpose": 2}}',
});
```

## Error handling

```js
const { renderHtml } = require('@chordsketch/node');

try {
  renderHtml(source, { config: '{ bad json' });
} catch (err) {
  console.error(err.code, err.message); // InvalidConfig invalid config: …
}
```

A rejected call throws a JavaScript `Error` with a `code` property. The codes
are the same in every ChordSketch binding; `message` is meant for people and
may change between releases.

| `code` | Thrown when |
|---|---|
| `InvalidArgument` | An argument or option has a value the call does not accept: a `transpose` that is not a whole number in `-128..=127`, an unknown option key, options that are not an object, a `config` that is not a string, an unknown diagram orientation, or a malformed `defines` entry |
| `InvalidConfig` | `config` is neither a preset name nor valid RRJSON |
| `UnknownInstrument` | A diagram function was given an unsupported instrument |
| `ConversionFailed` | An iReal Pro function could not convert, parse, or render its input |

For the options object and each of its properties, `undefined` and `null` select
the default.

Parse errors in the ChordPro input are **not** thrown — the renderer is
lenient and leaves a line it cannot read out of the output. The
`*WithWarnings` render functions return each such line as a `parse-error`
warning with its line and column; the other render functions write it to
stderr. Call `validate()` to get the errors without rendering.

## Links

- **Project**: https://github.com/koedame/chordsketch
- **Playground**: https://koedame.github.io/chordsketch/
- **Issues**: https://github.com/koedame/chordsketch/issues
- **WASM package** (browser): [`@chordsketch/wasm`](https://www.npmjs.com/package/@chordsketch/wasm)

## License

MIT
