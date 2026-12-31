<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-render-text

Plain text renderer for [ChordPro](https://www.chordpro.org/) documents.
Renders songs with chords positioned above lyrics using Unicode-aware
column alignment.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Usage

```rust
use chordsketch_chordpro::RenderOptions;
use chordsketch_render_text::render;

let input = "{title: Amazing Grace}\n[G]Amazing [G7]grace";
let result = render(input, &RenderOptions::new()).expect("input within the size limit");

println!("{}", result.output);
```

`render` draws every song of the source and returns the output with the
warnings. A line that cannot be parsed is left out and reported as a warning;
`result.has_parse_errors()` tells you whether that happened.

`render_songs` takes songs that are already parsed.

## Features

- Chords above lyrics with Unicode-aware alignment
- Section labels (verse, chorus, etc.)
- Song information under the title: artist, composer, lyricist, arranger,
  capo, duration, album, year and copyright

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch-render-text>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

[MIT](LICENSE)
