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

The JSON these functions exchange is versioned (`formatVersion`); its shape and version policy are described in [`docs/json-format.md`](https://github.com/koedame/chordsketch/blob/main/docs/json-format.md).

The tables below cover every `#[napi]`-exported `pub fn` in
[`crates/napi/src/lib.rs`](src/lib.rs).

Every function that takes `options` accepts it as an optional last argument
(see [Options](#options)).

### Rendering

| Function | Returns | Description |
|----------|---------|-------------|
| `renderText(source, options?)` | `string` | Plain text: chord names above lyric lines |
| `renderHtml(source, options?)` | `string` | Full HTML document |
| `renderPdf(source, options?)` | `Buffer` | Raw PDF bytes |

### Body-only HTML and stylesheet

| Function | Returns | Description |
|----------|---------|-------------|
| `renderHtmlBody(source, options?)` | `string` | Body-only `<article class="song">…</article>` HTML fragment with no `<!DOCTYPE>` / `<html>` / `<head>` / `<title>` / embedded `<style>` — pair with `renderHtmlCss` when the host supplies its own document envelope |
| `renderHtmlCss(options?)` | `string` | Chord-over-lyrics CSS that `renderHtml` embeds inside `<style>` (byte-stable; safe to hash for cache-busting). Honours `settings.wraplines` (when false, `.line` emits `flex-wrap: nowrap`) |

### Captured warnings

| Function | Returns | Description |
|----------|---------|-------------|
| `renderTextWithWarnings(source, options?)` | `{ output: string, warnings: ChordSketchWarning[] }` | Text render that captures warnings as structured data |
| `renderHtmlWithWarnings(source, options?)` | `{ output: string, warnings: ChordSketchWarning[] }` | HTML render with captured warnings |
| `renderPdfWithWarnings(source, options?)` | `{ output: Buffer, warnings: ChordSketchWarning[] }` | PDF render with captured warnings |
| `renderHtmlBodyWithWarnings(source, options?)` | `{ output: string, warnings: ChordSketchWarning[] }` | Body-only HTML fragment with captured warnings |

### Parsing

| Function | Returns | Description |
|----------|---------|-------------|
| `parseChordpro(source, options?)` | `string` (JSON) | Parse ChordPro into a [ChordPro document](https://github.com/koedame/chordsketch/blob/main/docs/json-format.md#chordpro-document) holding every song |
| `parseChordproWithWarnings(source, options?)` | `{ ast: string, warnings: ChordSketchWarning[] }` | Parse and return the warnings with the AST |

### Directive catalog

| Function | Returns | Description |
|----------|---------|-------------|
| `listDirectives()` | `DirectiveInfo[]` (`{ name, aliases, valueKind, values, summary }`) | The ChordPro directives with their aliases, value kind, allowed values and a one-line summary |
| `directiveValueOptions(name)` | `string[] \| null` | Allowed values of an enum-valued directive (alias-aware). `null` for other directives and unknown names |

### iReal Pro conversion

| Function | Returns | Description |
|----------|---------|-------------|
| `convertChordproToIrealb(source)` | `{ output: string, warnings: ChordSketchWarning[] }` | Convert ChordPro source to an `irealb://` URL (lossy — drops lyrics, fonts, capo) |
| `convertIrealbToChordproText(url)` | `{ output: string, warnings: ChordSketchWarning[] }` | Convert an `irealb://` URL to rendered ChordPro text |
| `renderIrealSvg(url)` | `string` (SVG document) | Render an `irealb://` URL as an iReal Pro-style SVG chart |
| `renderIrealPng(url)` | `Buffer` (PNG bytes) | Render an `irealb://` URL as a PNG image (300 DPI default, A4-equivalent canvas) |
| `renderIrealPdf(url)` | `Buffer` (PDF bytes) | Render an `irealb://` URL as a single-page A4 PDF document |
| `parseIrealb(url)` | `string` (JSON) | Parse an `irealb://` or `irealbook://` URL into an iReal Pro document |
| `serializeIrealb(json)` | `string` (URL) | Serialize an iReal Pro document into an `irealb://` or `irealbook://` URL (round-trips with `parseIrealb`) |
| `chordTypography(chordJson)` | `string` (JSON, `{ formatVersion, spans: [{ kind, text }] }`) | Lay out one chord of the `parseIrealb` JSON as typeset spans |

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
| `chordDiagramSvg(chord, instrument, options?)` | `string \| null` (SVG markup) | Render a chord diagram as inline SVG. `instrument` is case-insensitive: `"guitar"`, `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`). `options` is `{ defines?, orientation?, compact? }`: `defines` is an array of `{ name, raw }` `{define}` voicings consulted first (e.g. `[{ name: "Gsus4", raw: "base-fret 1 frets 3 3 0 0 1 3" }]`); `orientation` is `"vertical"` (default) or `"horizontal"` (nut on the left, high pitch on top); `compact` selects the small layout. Returns `null` when no voicing is known; throws on unknown instrument or a rejected option. |
| `chordPitches(chord)` | `Buffer \| null` | Constituent pitches of a chord as MIDI note numbers, for driving an audio synth. Returns a block voicing (root, third, fifth, plus any extension / altered / added tones, with a slash bass an octave below) as a byte `Buffer`; `null` when the chord is not parseable. |
| `diagramPitches(chord, instrument, options?)` | `Buffer \| null` | MIDI note numbers **sounded** by the chord diagram drawn for `(chord, instrument)` — for auditioning a diagram as exactly the shape it depicts, rather than the name-based block voicing `chordPitches` returns. Fretted instruments return one pitch per non-muted string in string order; keyboard instruments return the highlighted keys. `options.defines` is the same `{ name, raw }` list `chordDiagramSvg` accepts. `null` when no diagram is available. Throws `UnknownInstrument` on unknown instrument and `InvalidArgument` on a rejected option. |
| `chordStaffNotes(chord)` | `StaffNote[] \| null` (`{ letter, accidental, octave, midi }`) | Constituent tones of a chord spelled for staff notation, ascending by pitch (a slash bass sorts first). `null` when the chord is not parseable. |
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
const { renderHtml, renderText } = require('@chordsketch/node');

// Transpose up 2 semitones using the ukulele preset
const html = renderHtml(source, { transpose: 2, config: 'ukulele' });

// Inline RRJSON config
const text = renderText(source, {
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
