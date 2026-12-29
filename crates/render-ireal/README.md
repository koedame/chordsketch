<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-render-ireal

[![crates.io](https://img.shields.io/crates/v/chordsketch-render-ireal)](https://crates.io/crates/chordsketch-render-ireal)

iReal Pro chart renderer — SVG with chord-name typography,
repeat barlines, ending brackets, section labels, and music
symbols (Bravura SMuFL outlines for segno / coda).

This crate renders an `IrealSong` AST as a fixed-size SVG document.
The current scope covers the page frame, the metadata header
(title / composer / style / key), the 4-bars-per-line grid with
section line breaks, superscript chord-name typography (root +
accidental at base size, quality / extensions raised as
superscript at a smaller size, slash + bass back at base size),
repeat / final / double barline glyphs, N-th-ending brackets
with `1.` / `2.` labels, section-letter labels above each
section start, and music-symbol glyphs (segno / coda baked from
the Bravura SMuFL font; `D.C.` / `D.S.` / `Fine` rendered as
italic text directives, matching iReal Pro's data model) above
the bar that carries them.

Tracked under [#2050](https://github.com/koedame/chordsketch/issues/2050).

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Installation

Add via `cargo add` (resolves to the latest published version automatically):

```bash
cargo add chordsketch-render-ireal
```

Or pin manually — replace `VERSION` with the value shown on the badge above:

```toml
[dependencies]
chordsketch-render-ireal = "VERSION"
```

## Quick start

```rust
use chordsketch_ireal::IrealSong;
use chordsketch_render_ireal::{RenderOptions, render_svg};

let song = IrealSong::new();
let svg = render_svg(&song, &RenderOptions::default());
assert!(svg.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>"));
assert!(svg.contains("<svg "));
```

## Input format

The renderer takes a single in-memory `IrealSong`; for multi-song
collections callers invoke the renderer once per song. Upstream
parsing from the on-disk
`.irealb` (single song) / `.irealbook` (multi-song collection)
file extensions is the responsibility of `chordsketch-ireal`'s
`parse` / `parse_collection`. See the "File extension convention"
section of the [`chordsketch-ireal` README](../ireal/README.md) for the
project-local convention these extensions encode.

## API

| Item | Signature | Notes |
|---|---|---|
| `render_svg` | `fn render_svg(song: &IrealSong, options: &RenderOptions) -> String` | Returns a fixed-size SVG document. Output is byte-stable for a given input. |
| `RenderOptions` | `#[non_exhaustive]` struct, `Default` | Caller-supplied configuration; the scaffold accepts only defaults. |
| `version()` | `fn version() -> &'static str` | Library version baked in at compile time. |
| `chord_to_typography` | `fn chord_to_typography(chord: &Chord) -> ChordTypography` | Splits a chord into root/extension/slash/bass `<tspan>`-ready spans. Also exposed through the WASM binding, so a UI can typeset a chord the way the chart does. |
| `png::render_png` | `fn render_png(song: &IrealSong, options: &PngOptions) -> Result<Vec<u8>, PngError>` | PNG rasteriser; gated behind the `png` cargo feature. Internally draws the chart as SVG and rasterises it via `resvg` at the supplied DPI (default 300). |
| `png::PngOptions` | `#[non_exhaustive]` struct, `Default`, `with_dpi(u32)` | DPI configuration for `render_png`. |
| `png::PngError` | enum, `Debug + Display + Error` | `DpiOutOfRange`, `SvgParse`, `PixmapAlloc`, `PngEncode`. |
| `pdf::render_pdf` | `fn render_pdf(song: &IrealSong, options: &PdfOptions) -> Result<Vec<u8>, PdfError>` | PDF converter; gated behind the `pdf` cargo feature. Internally draws the chart as SVG and converts it via `svg2pdf` to a single-page A4 PDF. |
| `pdf::PdfOptions` | `#[non_exhaustive]` struct, `Default` | Configuration carrier for `render_pdf` (currently empty; struct kept for forward-compatibility). |
| `pdf::PdfError` | enum, `Debug + Display + Error` | `SvgParse`, `Conversion`. |

## Cargo features

| Feature | Default? | Notes |
|---|---|---|
| `png` | off | Enables `png::render_png` + `PngOptions` + `PngError`. Pulls in `resvg`, `tiny-skia` and `chordsketch-render-pdf` (for its fallback fonts). Off by default to keep the SVG-only consumer's transitive-dep surface small. |
| `pdf` | off | Enables `pdf::render_pdf` + `PdfOptions` + `PdfError`. Pulls in `svg2pdf` (and its transitive `usvg` / `pdf-writer` / `subsetter` stack) and `chordsketch-render-pdf`. Off by default for the same reason as `png`. |

## Fonts in PNG and PDF

The SVG names `Roboto`, `serif` and `sans-serif` and leaves the glyphs to
whatever displays it. Each chord and note in the SVG states its width
(`textLength`), so a font with other metrics is fitted into the room the
chart left for it. PNG and PDF export draw text only with fonts built into
the crates, never with installed fonts: the subsets of Roboto and Source Serif 4
in `assets/` for Latin text, then the Noto fonts of `chordsketch-render-pdf` for
music accidentals and Japanese. See
[known deviations](https://github.com/koedame/chordsketch/blob/main/docs/known-deviations.md#fonts-of-ireal-chart-png-and-pdf-export)
for the characters none of them has.

## PNG rasterisation

```rust,ignore
// Cargo.toml: chordsketch-render-ireal = { version = "VERSION", features = ["png"] }
use chordsketch_ireal::IrealSong;
use chordsketch_render_ireal::png::{render_png, PngOptions};

let song = IrealSong::new();
let png = render_png(&song, &PngOptions::default())?;            // 300 DPI
let lo  = render_png(&song, &PngOptions::with_dpi(150))?;        // half resolution
# Ok::<(), chordsketch_render_ireal::png::PngError>(())
```

DPI scaling assumes the SVG viewBox is in CSS px (1 px = 1/96 inch),
matching the [CSS Values 4](https://www.w3.org/TR/css-values-4/#absolute-lengths)
absolute-length definition. The supported DPI range is `1..=1200`;
out-of-range values return `PngError::DpiOutOfRange`.

## PDF conversion

```rust,ignore
// Cargo.toml: chordsketch-render-ireal = { version = "VERSION", features = ["pdf"] }
use chordsketch_ireal::IrealSong;
use chordsketch_render_ireal::pdf::{render_pdf, PdfOptions};

let song = IrealSong::new();
let pdf = render_pdf(&song, &PdfOptions::default())?;
assert_eq!(&pdf[..5], b"%PDF-");
# Ok::<(), chordsketch_render_ireal::pdf::PdfError>(())
```

Emits a single-page A4 PDF (595 × 842 pt) with the chart as
embedded vector content. Letter-sized output and multi-page
overflow handling are deferred — the SVG renderer is itself
single-page, so multi-page PDF would need SVG-side pagination
first.

## Layout

Output is a fixed-size SVG `(595 × 842)` with deterministic integer
coordinates so golden snapshots remain byte-stable. The page is
divided into:

- **Header band** — title (top), composer (right, omitted if
  absent), style + key (left, beneath the title; falls back to
  iReal Pro's "Medium Swing" default when style is unset).
- **Bar grid** — bars laid out 4-per-row. Each
  cell carries its chord names as `<text>` runs placed by beat, whose `<tspan>`s
  apply iReal Pro's typography convention: root + accidental at
  base size, quality / extensions raised as superscript at a
  smaller size, slash + bass returning to base size on the original
  baseline. Trailing cells in a section's last row are filled with
  empty placeholders so the visible grid stays a clean rectangle.
  Music-symbol glyphs sit in the same band as the section label
  and ending bracket.

Nothing on the grid is drawn over anything else. Each row is given the room
its section labels, ending brackets, symbols and staff text need; chords and
notes that do not fit side by side are narrowed; and a chart taller than the
page is scaled down as a whole, to 60% at the least.

## Roadmap

| Feature | Tracking issue |
|---|---|
| Letter page size + multi-page PDF overflow | follow-up of [#2063](https://github.com/koedame/chordsketch/issues/2063) (current PDF emits single-page A4) |

## Regenerating the golden fixtures

When the renderer changes intentionally:

```bash
UPDATE_GOLDEN=1 cargo test -p chordsketch-render-ireal
cargo test -p chordsketch-render-ireal   # re-run without the env var to confirm
```

The expected SVGs live under `tests/fixtures/<name>/expected.svg`
(currently `basic`, `twelve_bar_blues`, `aaba_32bar`,
`sixteen_bar_loop`, `section_break_irregular`, `multi_chord_bar`,
`repeats_demo`, `endings_demo`, `section_markers_demo`,
`final_barline_demo`, `segno_demo`, `coda_demo`, `dc_demo`,
`ds_demo`, `fine_demo`, `fermata_demo`).

## Links

- [Project repository](https://github.com/koedame/chordsketch)
- [Playground](https://koedame.github.io/chordsketch/)
- [API docs (docs.rs)](https://docs.rs/chordsketch-render-ireal)
- [Issue tracker](https://github.com/koedame/chordsketch/issues)

## License

The crate sources are licensed under MIT.

The segno (U+E047), coda (U+E048), and fermataAbove (U+E4C0)
glyph outlines baked into `src/bravura.rs` are derived from the
[Bravura SMuFL font][bravura] and are redistributed under the
[SIL Open Font License 1.1][ofl] —
the OFL text is at `LICENSE-OFL.txt` and the attribution required by
§4 of the license is in the project-level `NOTICE`. The renderer bakes
path data instead of bundling the font binary because the few glyphs it
needs are a couple of kilobytes as outlines, against a megabyte-scale
font file.

The fonts in `assets/`, used by PNG and PDF export, are also under the SIL Open
Font License 1.1: static subsets of Roboto (`assets/OFL-Roboto.txt`) and of
Source Serif 4 (`assets/OFL-SourceSerif4.txt`). The Source Serif 4 subsets are
modified versions and are named `ChordSketch Chart Serif`, because `Source` is
a Reserved Font Name. `scripts/build-ireal-fonts.py` in the repository builds
all of them.

[bravura]: https://github.com/steinbergmedia/bravura
[ofl]: https://openfontlicense.org
