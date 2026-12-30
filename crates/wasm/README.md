<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-wasm

The Rust-side WebAssembly bindings crate for [ChordSketch](https://github.com/koedame/chordsketch).
It wraps `chordsketch-chordpro` (with text / HTML / PDF renderers) plus
the iReal Pro parser, chart renderer, and ChordPro ↔ iReal Pro converter
(`chordsketch-ireal`, `chordsketch-render-ireal`, `chordsketch-convert`)
with `wasm-bindgen` entry points consumed from JavaScript/TypeScript.

**If you want to use ChordSketch from Node.js or a browser, install
[`@chordsketch/wasm`](https://www.npmjs.com/package/@chordsketch/wasm)
from npm instead.** That package is built from this crate and ships the
dual-package (ESM + CommonJS) layout, type definitions, and pre-compiled
`.wasm` binary. This crate is the source this README lives next to; it
is published to crates.io primarily so that `docs.rs` can render the
Rust-side API and so that other Rust crates can compile the same bindings
with different `wasm-pack` targets if needed.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## JavaScript/TypeScript usage (npm)

```bash
npm install @chordsketch/wasm
```

```js
import { renderHtml, renderText, version } from '@chordsketch/wasm';

const chordpro = `{title: Amazing Grace}
{key: G}

[G]Amazing [G7]grace, how [C]sweet the [G]sound`;

const html = renderHtml(chordpro);
const text = renderText(chordpro);
console.log(version());
```

PDF (`renderPdf`) and iReal Pro PNG / PDF
(`renderIrealPng` / `renderIrealPdf`) are gated behind this crate's
default-on `png-pdf` Cargo feature, and `@chordsketch/wasm` is built with
`--no-default-features`. From npm they ship in the sister package
[`@chordsketch/wasm-export`](https://www.npmjs.com/package/@chordsketch/wasm-export),
which is ~25x larger — dynamic-import it only when the user actually
triggers an export:

```js
const { default: initExport, renderPdf } = await import('@chordsketch/wasm-export');
await initExport(); // browser only — Node auto-loads via wasm-pack --target nodejs
const pdfBytes = renderPdf(chordpro); // Uint8Array
```

See [`packages/npm/README.md`](https://github.com/koedame/chordsketch/blob/main/packages/npm/README.md)
for browser-vs-Node specifics, options (`transpose`, `config`), and the
dual-package resolution rules.

## Building the crate locally (Rust developers only)

```bash
wasm-pack build crates/wasm --target web
```

The canonical build script used by the playground and npm publishing is
`packages/npm/scripts/build.mjs` (runs `wasm-pack` twice — once for the
browser target and once for the Node target — and merges the output into
a dual-package layout).

## API

The tables below cover every `#[wasm_bindgen]`-exported `pub fn`
in [`crates/wasm/src/lib.rs`](src/lib.rs) (the `start` lifecycle
hook and the `console` `extern "C"` shim are intentionally
omitted). The `### iReal Pro` subsection mirrors the structure of
the
[`### iReal Pro conversion` table in `packages/npm/README.md`](https://github.com/koedame/chordsketch/blob/main/packages/npm/README.md#ireal-pro-conversion).

The tables describe the crate built with its default features. The
`renderPdf` / `renderPdfWithWarnings` / `renderIrealPng` /
`renderIrealPdf` entries are gated behind `png-pdf`, so on npm they are
exports of `@chordsketch/wasm-export`, not of `@chordsketch/wasm`.

### Rendering

`opts` is an optional `{ transpose?, config? }` object.

| Function | Description | Return type |
|---|---|---|
| `renderText(input, opts?)` | Render ChordPro to plain text | `string` |
| `renderHtml(input, opts?)` | Render ChordPro to HTML5 | `string` |
| `renderPdf(input, opts?)` | Render ChordPro to a PDF byte array | `Uint8Array` |

### Body-only HTML and stylesheet

| Function | Description | Return type |
|---|---|---|
| `renderHtmlBody(input, opts?)` | Render ChordPro to a body-only `<article class="song">…</article>` HTML fragment with no `<!DOCTYPE>` / `<html>` / `<head>` / `<title>` / embedded `<style>` — pair with `renderHtmlCss` when the host supplies its own document envelope | `string` |
| `renderHtmlCss(opts?)` | Return the chord-over-lyrics CSS that `renderHtml` embeds inside `<style>` (byte-stable; safe to hash for cache-busting). Honours `settings.wraplines` (when false, `.line` emits `flex-wrap: nowrap`) | `string` |

### Captured warnings

| Function | Description | Return type |
|---|---|---|
| `renderTextWithWarnings(input, opts?)` | Plain-text render that captures warnings instead of forwarding to `console.warn` | `{ output: string, warnings: ChordSketchWarning[] }` |
| `renderHtmlWithWarnings(input, opts?)` | HTML render with captured warnings | `{ output: string, warnings: ChordSketchWarning[] }` |
| `renderPdfWithWarnings(input, opts?)` | PDF render with captured warnings | `{ output: Uint8Array, warnings: ChordSketchWarning[] }` |
| `renderHtmlBodyWithWarnings(input, opts?)` | Body-only HTML fragment with captured warnings | `{ output: string, warnings: ChordSketchWarning[] }` |

### Parsing

| Function | Description | Return type |
|---|---|---|
| `parseChordpro(input, opts?)` | Parse ChordPro into the song AST | `string` (JSON) |
| `parseChordproWithWarnings(input, opts?)` | Parse and return the warnings with the AST | `{ ast, warnings, … }` |

### Validation

| Function | Description | Return type |
|---|---|---|
| `validate(input)` | Validate ChordPro input and return any parse errors as structured records (empty array if valid). Matches the NAPI `ValidationError[]` shape and the FFI `ValidationError` dictionary | `ValidationError[]` (`{ line: number, column: number, message: string }`, line / column one-based) |

### Chord diagrams

| Function | Description | Return type |
|---|---|---|
| `chordDiagramSvg(chord, instrument, options?)` | Render a chord diagram as inline SVG. `instrument` is case-insensitive: `"guitar"`, `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`). `options` is `{ defines?, orientation?, compact? }`: `defines` is an array of `{ name, raw }` `{define}` voicings consulted first; `orientation` is `"vertical"` (default) or `"horizontal"` (nut on the left, high pitch on top); `compact` selects the small layout. Returns `null` when no voicing is known; throws on unknown instrument or a rejected option. | `string \| null` (SVG markup) |
| `chordPitches(chord)` | Constituent pitches of a chord as MIDI note numbers, for driving an audio synth. Returns a block voicing (root, third, fifth, plus any extension / altered / added tones, with a slash bass an octave below). `null` when the chord is not parseable. | `Uint8Array \| null` |
| `diagramPitches(chord, instrument, options?)` | MIDI note numbers **sounded** by the chord diagram drawn for `(chord, instrument)` — for auditioning a diagram as exactly the shape it depicts, rather than the name-based block voicing `chordPitches` returns. Fretted instruments return one pitch per non-muted string in string order; keyboard instruments return the highlighted keys. `options.defines` is the same `{ name, raw }` list `chordDiagramSvg` accepts. `null` when no diagram is available. Throws `UnknownInstrument` on unknown instrument and `InvalidArgument` on a rejected option. | `Uint8Array \| null` |
| `chordStaffNotes(chord)` | Constituent tones of a chord spelled for staff notation, ascending by pitch. `null` when the chord is not parseable | `StaffNote[] \| null` (`{ letter, accidental, octave, midi }`) |
| `keyScalePitches(key)` | Ascending one-octave scale of a musical key as MIDI note numbers — the movable-do "do re mi fa sol la ti do". Major keys yield the major scale; minor keys the natural-minor scale. `null` when the key is not parseable. | `Uint8Array \| null` |
| `keyTonicTriad(key)` | Tonic triad of a musical key as MIDI note numbers (the "do mi sol" chord). Major / minor per the key; a chord such as `"Cmaj7"` is not a key. `null` when the key is not parseable. | `Uint8Array \| null` |

### Directive catalog

| Function | Description | Return type |
|---|---|---|
| `listDirectives()` | List the ChordPro directives with their aliases, value kind, allowed values and a one-line summary | `DirectiveInfo[]` (`{ name, aliases, valueKind, values, summary }`) |
| `directiveValueOptions(name)` | Allowed values of an enum-valued directive (alias-aware). `null` for other directives and unknown names | `string[] \| null` |

### iReal Pro

| Function | Description | Return type |
|---|---|---|
| `convertChordproToIrealb(input)` | Convert ChordPro source to an `irealb://` URL (lossy — drops lyrics, fonts, capo) | `{ output: string, warnings: ChordSketchWarning[] }` |
| `convertIrealbToChordproText(input)` | Convert an `irealb://` URL to rendered ChordPro text | `{ output: string, warnings: ChordSketchWarning[] }` |
| `renderIrealSvg(input)` | Render an `irealb://` URL as an iReal Pro-style SVG chart | `string` (SVG document) |
| `renderIrealPng(input)` | Render an `irealb://` URL as a PNG image (300 DPI default, A4-equivalent canvas) | `Uint8Array` (PNG bytes) |
| `renderIrealPdf(input)` | Render an `irealb://` URL as a single-page A4 PDF | `Uint8Array` (PDF bytes) |
| `parseIrealb(input)` | Parse an `irealb://` or `irealbook://` URL into an [iReal Pro document](https://github.com/koedame/chordsketch/blob/main/docs/json-format.md#ireal-pro-document) | `string` (JSON) |
| `serializeIrealb(input)` | Serialize an iReal Pro document into an `irealb://` or `irealbook://` URL (round-trip with `parseIrealb`) | `string` (URL) |
| `chordTypography(chordJson)` | Lay out one chord of the `parseIrealb` JSON as typeset spans | `string` (JSON, `{ formatVersion, spans: [{ kind, text }] }`) |

`convertChordproToIrealb` is lossy: lyrics, fonts / colours, and capo
are dropped because iReal has no surface for them. Each drop appears in
`warnings` as a `ChordSketchWarning` record: a `kind` name ([list](https://github.com/koedame/chordsketch/blob/main/crates/chordpro/README.md#warnings)), a `message`,
and a one-based `line` and `column` when the warning belongs to one place in
the source.

`convertIrealbToChordproText` returns the `chordsketch-render-text`
rendering of the converted song, not raw ChordPro source — there is no
source emitter yet.

### Utility

| Function | Description | Return type |
|---|---|---|
| `version()` | Library version string | `string` |

Each element of `warnings` is a `ChordSketchWarning` record: a `kind` name ([list](https://github.com/koedame/chordsketch/blob/main/crates/chordpro/README.md#warnings)), a `message`,
and a one-based `line` and `column` when the warning belongs to one place in
the source.
Use the `*WithWarnings` variants when embedding the WASM package in a
UI that needs to show warnings inline or aggregate them across renders;
the plain `render*` functions forward warnings to `console.warn`
instead.

## Errors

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
`console.warn`. Call `validate()` to get the errors without rendering.

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- npm package: <https://www.npmjs.com/package/@chordsketch/wasm>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch-wasm>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

[MIT](../../LICENSE)
