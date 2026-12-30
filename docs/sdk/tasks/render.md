# Render to HTML, plain text, or PDF

Rendering is the universal SDK operation. Every binding accepts a
ChordPro string and returns rendered output in one of three formats:
plain text (chords above lyrics), self-contained HTML5, or A4 PDF.

The output is **byte-identical across every binding** for a given
input — language choice does not change rendering semantics.

## Input

```chordpro
{title: Amazing Grace}
{key: G}
[G]Amazing [G7]grace, how [C]sweet the [G]sound
```

## Rust

The three renderer crates have the same two functions. `render` takes the
ChordPro source, and `render_songs` takes songs already parsed by
`chordsketch-chordpro`. Both take a `RenderOptions` (transpose, `Config`,
image folders) and return the output together with the warnings.

```rust
use chordsketch_chordpro::RenderOptions;

let options = RenderOptions::new();
let html: String  = chordsketch_render_html::render(input, &options)?.output;
let text: String  = chordsketch_render_text::render(input, &options)?.output;
let pdf:  Vec<u8> = chordsketch_render_pdf::render(input, &options)?.output;
```

`render` draws every song of a multi-song source (`{new_song}` separator).
It fails only when the source is over the input size limit; a line that
cannot be parsed is left out and reported as a `parse-error` warning.

API reference: [docs.rs/chordsketch-render-html](https://docs.rs/chordsketch-render-html),
[`-text`](https://docs.rs/chordsketch-render-text),
[`-pdf`](https://docs.rs/chordsketch-render-pdf).

## `@chordsketch/wasm` (browser / Node ESM)

```ts
import init, {
  renderHtml,
  renderText,
} from '@chordsketch/wasm';

await init(); // browser only — Node auto-loads via wasm-pack --target nodejs

const html: string      = renderHtml(input);
const text: string      = renderText(input);

// PDF lives in the sister package — see below
const { default: initExport, renderPdf } = await import('@chordsketch/wasm-export');
await initExport(); // browser only — Node auto-loads via wasm-pack --target nodejs
const pdf:  Uint8Array  = renderPdf(input);
```

The browser build requires `await init()` once before the first
call; the Node.js build auto-loads synchronously via `require`.
See [`packages/npm/README.md`](../../../packages/npm/README.md) for
the runtime-detection details and the dual-package layout.

`@chordsketch/wasm` is the lean bundle: parse, transpose, and text /
HTML / SVG rendering. `renderPdf` / `renderPdfWithWarnings` and the
iReal Pro `renderIrealPng` / `renderIrealPdf` ship in
`@chordsketch/wasm-export`, which carries the rasteriser and PDF-writer
dependency tree and is ~25x larger. Install it alongside and
dynamic-import it only when an export is actually triggered.

## `@chordsketch/node` (Node.js native addon)

```ts
import { renderHtml, renderText, renderPdf } from '@chordsketch/node';

const html: string  = renderHtml(input);
const text: string  = renderText(input);
const pdf:  Buffer  = renderPdf(input);
```

The function names and options objects are the same as in the WASM
packages. `renderPdf` returns a Node.js `Buffer` (vs. `Uint8Array` for the
WASM build). No `init()` step — the native addon is loaded
synchronously by `require`. Prebuilt binaries are shipped for the
five supported platforms (linux-x64-gnu, linux-arm64-gnu,
darwin-x64, darwin-arm64, win32-x64-msvc); no Rust toolchain
required to install.

## CLI

The default subcommand reads ChordPro and renders to stdout (or
`--output FILE`):

```bash
# Plain text — chords above lyrics — is the default format
chordsketch song.cho

# HTML
chordsketch song.cho --format html

# PDF
chordsketch song.cho --format pdf --output song.pdf
```

`-` reads from stdin. `--help` lists every option.

## Python

```python
import chordsketch

html = chordsketch.render_html(input)
text = chordsketch.render_text(input)
pdf  = chordsketch.render_pdf(input)   # bytes
```

The UniFFI-backed bindings (Python / Swift / Kotlin / Ruby) use the
same names in the language's own convention, and take the same
`config` / `transpose` options as an optional `RenderOptions` value.

## Swift

```swift
import ChordSketch

let html = try renderHtml(input: input)
let text = try renderText(input: input)
let pdf  = try renderPdf(input: input)  // Data
```

UniFFI converts the snake_case Rust function names to camelCase
Swift names automatically. PDF output is `Data` (the Swift type
UniFFI generates for the `bytes` UDL type).

## Kotlin

```kotlin
import me.koeda.chordsketch.*

val html: String     = renderHtml(input)
val text: String     = renderText(input)
val pdf:  ByteArray  = renderPdf(input)
```

The Maven coordinate is `me.koeda:chordsketch`, and the package to
import is `me.koeda.chordsketch`.

## Ruby

```ruby
require 'chordsketch'

html = Chordsketch.render_html(input)
text = Chordsketch.render_text(input)
pdf  = Chordsketch.render_pdf(input)  # binary string
```

## Errors

| Binding | Error type | Notes |
|---|---|---|
| Rust | `ParseError` (parse) / renderer infallible after parse | Carries `Span` (line + column) |
| WASM / npm | thrown `Error` with `code` | See the codes below |
| NAPI / Node native | thrown `Error` with `code` | Same codes as WASM |
| CLI | non-zero exit + stderr | One exit code per kind of failure: `2` invalid command line, `65` invalid input (parse error), `66` input file missing or unreadable, `73` output file cannot be written, `74` stdin / stdout I/O error, `78` bad `--config` file. Full table: [CLI README, "Exit codes"](https://github.com/koedame/chordsketch/blob/main/crates/cli/README.md#exit-codes). |
| Python | subclass of `chordsketch.ChordSketchError` | `.reason` |
| Swift | `ChordSketchError` enum | `reason:` on each case |
| Kotlin | subtype of `ChordSketchException` | `.reason` |
| Ruby | class under `Chordsketch::ChordSketchError` (`rescue Chordsketch::ChordSketchError` catches all) | `.message` |

The WebAssembly, Node.js and UniFFI bindings report a rejected call with the
same codes (a variant of the error type in UniFFI languages):
`InvalidArgument`, `InvalidConfig`, `UnknownInstrument` and
`ConversionFailed`.

To validate input without rendering, use the `validate(input)`
function exposed by the WASM, NAPI, and UniFFI bindings (returns
an array of `{line, column, message}` records).

## Next step

[Transpose chords by N semitones](transpose.md) — same input,
shifted by a configurable number of semitones.
