<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-convert

[![crates.io](https://img.shields.io/crates/v/chordsketch-convert)](https://crates.io/crates/chordsketch-convert)

Converters between ChordPro, iReal Pro and MusicXML.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Installation

Add via `cargo add` (resolves to the latest published version automatically):

```bash
cargo add chordsketch-convert
```

Or pin manually — replace `VERSION` with the value shown on the badge above:

```toml
[dependencies]
chordsketch-convert = "VERSION"
```

## ChordPro ↔ iReal Pro

```rust
use chordsketch_chordpro::ast::Song;
use chordsketch_convert::chordpro_to_ireal;

let song = Song::new();
match chordpro_to_ireal(&song) {
    Ok(output) => {
        let _ireal = output.output;
        for warning in output.warnings {
            eprintln!("warning: {} ({:?})", warning.message, warning.kind);
        }
    }
    Err(e) => eprintln!("conversion failed: {e}"),
}
```

| Item | Signature | Notes |
|---|---|---|
| `chordpro_to_ireal`, `ireal_to_chordpro` | `fn(&Song) / fn(&IrealSong) -> Result<ConversionOutput<_>, ConversionError>` | The two conversion directions. |
| `ConversionOutput<T>` | struct with `output: T` and `warnings: Vec<chordsketch_chordpro::warning::Warning>` | Successful (possibly lossy) result. `lossless(t)` and `with_warnings(t, ws)` constructors. |
| `ConversionError` | enum (`InvalidSource`, `UnrepresentableTarget`) | Failure modes; new variants are appended only. |

The lossy and approximated cases are listed in
[`known-deviations.md`](https://github.com/koedame/chordsketch/blob/main/crates/convert/known-deviations.md).

## ChordPro ↔ MusicXML

```rust
use chordsketch_chordpro::ast::{Chord, Line, LyricsLine, LyricsSegment, Song};
use chordsketch_convert::musicxml::{from_musicxml, to_musicxml};

let mut song = Song::new();
song.metadata.title = Some("My Song".to_string());
let mut ll = LyricsLine::new();
ll.segments = vec![
    LyricsSegment::new(Some(Chord::new("C")), "Hello "),
    LyricsSegment::new(Some(Chord::new("G")), "world"),
];
song.lines.push(Line::Lyrics(ll));

let xml = to_musicxml(&song).output;
let reimported = from_musicxml(&xml).unwrap().output;
assert_eq!(reimported.metadata.title.as_deref(), Some("My Song"));
```

| Function | Input | Output |
|----------|-------|--------|
| `musicxml::from_musicxml(xml)` | MusicXML 4.0 string | `Result<ConversionOutput<Song>, musicxml::ImportError>` |
| `musicxml::to_musicxml(song)` | `&Song` | `ConversionOutput<String>` |

A round trip preserves the title, composer, artist, lyricist, arranger and
copyright, the key and time signature, tempo and capo, chord symbols (root,
accidental, quality, extension, bass note), lyrics text and section structure
(verse/chorus/bridge). What a direction drops or approximates is listed in the
`warnings` of its result.

Limitations:

- Only the first `<part>` of a multi-part MusicXML file is imported
- A MusicXML document holds one song; `chordsketch convert --to musicxml`
  rejects a file with several
- Rhythmic values are not preserved: all exported notes are whole notes
- Staff notation (pitches, durations, articulations) is discarded on import
- Chord diagrams, PDF layout settings, and inline markup are not exported

`from_musicxml` rejects a document with an error, rather than truncating it, when it exceeds any of:

| Limit | Value | Why |
|-------|-------|-----|
| Input size | 50 MiB (`musicxml::MAX_INPUT_BYTES`) | Bounds the work done on adversarial input |
| Element count | 2,000,000 | Every element becomes an in-memory node (about 150 bytes), so a 50 MiB file of `<a/>` would otherwise need about 2 GB. Real scores average 15–25 bytes per element, so the limit covers scores of 30–40 MiB, and caps the tree at roughly 300 MB |
| Nesting depth | 200 | Prevents stack overflow; real files are under 20 levels deep |

## Links

- [Project repository](https://github.com/koedame/chordsketch)
- [Playground](https://koedame.github.io/chordsketch/)
- [API docs (docs.rs)](https://docs.rs/chordsketch-convert)
- [Issue tracker](https://github.com/koedame/chordsketch/issues)

## License

MIT.
