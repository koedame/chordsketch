<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-render-html

HTML renderer for [ChordPro](https://www.chordpro.org/) documents.
Produces self-contained HTML5 documents with chords positioned above
lyrics.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Usage

```rust
use chordsketch_chordpro::RenderOptions;
use chordsketch_render_html::render;

let input = "{title: Amazing Grace}\n[G]Amazing [G7]grace";
let result = render(input, &RenderOptions::new()).expect("input within the size limit");
let html = result.output;
```

`render` draws every song of the source and returns the output with the
warnings. A line that cannot be parsed is left out and reported as a warning;
`result.has_parse_errors()` tells you whether that happened.

`render_songs` takes songs that are already parsed. To put the sheet into a
page of your own, `render_body` / `render_songs_body` return the
`<article class="song">` fragment and `css` returns the stylesheet.

## Features

- Self-contained HTML5 output
- Chord positioning above lyrics
- Song header: title, subtitle, artist, composer, lyricist, arranger, capo,
  duration, album, year and copyright
- Section styling
- HTML escaping for user-provided text content (note: delegate
  environments such as `{start_of_svg}` embed SVG markup, which is rewritten
  through an allowlist of SVG elements and attributes; use a Content Security
  Policy when rendering untrusted input)
- ABC, Lilypond and MusicXML sections can be drawn by external tools
  (abc2svg, Lilypond, MuseScore). They are off by default and run only when the
  configuration sets `delegates.abc2svg`, `delegates.lilypond` or
  `delegates.musescore` to `true`. These tools execute code embedded in the
  notation, so enable them only for song files you trust; otherwise the
  sections render as text

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch-render-html>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

The crate sources are licensed under [MIT](LICENSE).

The treble clef (U+E050), sharp (U+E262), and flat (U+E260) glyph
outlines baked into `src/bravura.rs` — used to draw the inline `{key}`
key-signature icon — are derived from the [Bravura SMuFL font][bravura]
and are redistributed under the [SIL Open Font License 1.1][ofl]: the
OFL text is at `LICENSE-OFL.txt` and the attribution required by §4 of
the license is in the project-level `NOTICE`. The renderer bakes path
data instead of bundling the font binary because the few glyphs it needs
are a couple of kilobytes as outlines, against a font file of several hundred kilobytes.

[bravura]: https://github.com/steinbergmedia/bravura
[ofl]: https://openfontlicense.org
