<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-render-pdf

PDF renderer for [ChordPro](https://www.chordpro.org/) documents.
Generates PDF files with chord diagrams, multi-page layout, and
configurable formatting.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Usage

```rust
use chordsketch_chordpro::RenderOptions;
use chordsketch_render_pdf::render;

let input = "{title: Amazing Grace}\n[G]Amazing [G7]grace";
let result = render(input, &RenderOptions::new()).expect("input within the size limit");

std::fs::write("output.pdf", &result.output).unwrap();
```

`render` draws every song of the source and returns the output with the
warnings. A line that cannot be parsed is left out and reported as a warning;
`result.has_parse_errors()` tells you whether that happened.

`render_songs` takes songs that are already parsed.

## Features

- A4 page layout with Helvetica font
- Multi-page support with page breaks
- Chord diagram rendering
- Multi-column layout
- Song information under the title: artist, composer, lyricist, arranger,
  capo, duration, album, year and copyright
- Image embedding (JPEG and PNG)
- Long lines wrap between words, with each chord kept above its syllable
- Size and color directives (`{textsize}`, `{chordcolour}`, …). Font names are
  not applied: the text is drawn in Helvetica and Courier

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch-render-pdf>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

[MIT](LICENSE) for the Rust source. The crate embeds a subset of
Noto Sans CJK JP (`assets/NotoSansCJK-subset.otf`) and the accidentals `♭`
`♮` `♯` of Noto Sans JP (`assets/NotoSansJP-Accidentals-*.otf`), which are
under the [SIL Open Font License 1.1](assets/OFL.txt).
