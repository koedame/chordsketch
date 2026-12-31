# Transpose chords by N semitones

Every binding accepts a transposition offset (`-128..=127`
semitones) and shifts every chord in the song by that amount before
rendering. Internally the offset is reduced modulo 12, so
`+12 == 0` and `+13 == +1` produce identical output.

The same transposition produces the same rendered output across
every binding for any given input.

## Input + offset

We will transpose this fragment **up by 2 semitones** (G → A) in
every snippet:

```chordpro
{title: Amazing Grace}
{key: G}
[G]Amazing [G7]grace, how [C]sweet the [G]sound
```

Expected: chords become `[A] [A7] [D] [A]`.

## Rust

```rust
use chordsketch_chordpro::RenderOptions;

let options = RenderOptions::new().with_transpose(2);
let html: String = chordsketch_render_html::render(input, &options)?.output;
```

The `_text` and `_pdf` renderer crates take the same `RenderOptions` and
return `String` / `Vec<u8>` output. For songs already parsed, pass them to
`render_songs(&songs, &options)`.

## `@chordsketch/wasm`

```ts
import init, { renderHtml } from '@chordsketch/wasm';

await init();

const html = renderHtml(input, { transpose: 2 });
```

`{transpose: number}` accepts integers; values outside
the `i8` range (`-128..=127`) reject with an error to match the
other bindings (#1826). Every render function takes the same options
object (`renderPdf` ships in `@chordsketch/wasm-export`).

## `@chordsketch/node`

```ts
import { renderHtml } from '@chordsketch/node';

const html = renderHtml(input, { transpose: 2 });
```

The function names and the options object are the same as in the
WASM build. A value that is not a whole number in `-128..=127` is
rejected with `err.code === 'InvalidArgument'` in both.

## CLI

```bash
chordsketch song.cho --transpose 2 --format html
```

`--transpose` accepts any signed 8-bit integer.

## Python

```python
import chordsketch

html = chordsketch.render_html(input, chordsketch.RenderOptions(transpose=2))
```

## Swift

```swift
import ChordSketch

let html = try renderHtml(input: input, options: RenderOptions(transpose: 2))
```

## Kotlin

```kotlin
import me.koeda.chordsketch.RenderOptions
import me.koeda.chordsketch.renderHtml

val html = renderHtml(input, RenderOptions(transpose = 2))
```

## Ruby

```ruby
require 'chordsketch'

html = Chordsketch.render_html(input, Chordsketch::RenderOptions.new(transpose: 2))
```

The capital-C `Chordsketch` module
namespace is required (lowercase rest).

## Range and edge cases

- **Range**: `-128..=127` (`i8`), reduced modulo 12 internally.
  Out-of-range values reject with an error (Rust: `ParseError`;
  bindings: their respective error type) — they are not silently
  clamped. Since #1826 every binding agrees on this contract.
- **Zero offset**: `transpose = 0` is a no-op and is the default
  when omitted (`null` / `None` / `nil`).
- **Saturated transpositions**: A few rendering paths emit a
  warning when transposition produces a chord that the renderer
  cannot place faithfully (e.g. extreme accidental spelling).
  In Rust every render call returns them in the `warnings` field of its
  result. Structured warning capture in the bindings is available
  through the `_with_warnings` variants: WASM and NAPI
  (`render*WithWarnings`), and Python / Swift / Kotlin / Ruby
  (`render_*_with_warnings` in the language's naming), which return
  the rendered output together with a list of warnings. Their other
  entry points forward warnings to stderr (`console.warn` in WASM).

## Next step

[Render to HTML, plain text, or PDF](render.md) — the underlying
operation that transposition feeds into.
