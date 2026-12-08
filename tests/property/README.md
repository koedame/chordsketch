# Property tests for fixed bugs

Every bug fixed in the parser, the renderers and the converters was fixed with
one example input. The tests here state the *kind* of bug as a property and let
[proptest](https://docs.rs/proptest) draw hundreds of inputs per run, so a
regression of the same shape — not just the one input — fails the build.

```sh
cargo test -p property-tests
PROPTEST_CASES=5000 cargo test -p property-tests   # a longer run
```

The crate lives outside `crates/` and is not published. It is the only place
`proptest` is allowed: `chordsketch-chordpro` and `chordsketch-ireal` have no
dependencies at all, even for tests (`scripts/check-zero-deps.py`), so their
property tests sit here and use only each crate's public API. `proptest` is
pinned to an exact version so a new release cannot change the generated inputs.

When a property fails, proptest writes the input to
`tests/property/tests/<file>.proptest-regressions`. Commit that file with the
fix: it replays the failing input before drawing new ones.

## Which fix each property generalises

| Test file | Property | Fix |
|---|---|---|
| `chordpro_parser` | Lenient parsing returns for any text | 3bdf1c12, 3b147e7b, c3de38b7, 7dc437c7 |
| `chordpro_parser` | Strict and lenient parsing agree on success | — |
| `chordpro_parser` | Error positions are 1-based, including the size-limit error | c653f73b |
| `chordpro_parser` | The song count does not depend on LF, CRLF or CR; `{new_song: value}` still splits | 4493b6ba |
| `chordpro_parser` | A `#` line changes nothing else in the song | e1db361d, 240392ee |
| `chordpro_parser` | An unknown directive is kept as custom metadata | d9f2b273 |
| `chordpro_parser` | Formatting is idempotent; bracketed chords keep their names | — |
| `chordpro_music` | A minor key is never spelled `Dbm`, `Gbm` or `Abm`; spelling keeps the pitch class | fd4fa408 |
| `chordpro_music` | Transposing a `{key}` up and back returns the same key | cd4d91f7, fd4fa408 |
| `chordpro_music` | Transposing a chord keeps its quality, extension and bass; an octave keeps the pitch | — |
| `chordpro_music` | Combined and capo transpose offsets saturate exactly when out of the `i8` range | f6aa85ed, 43fe1e3d |
| `chordpro_music` | Canonical chord names are idempotent and agree across enharmonic spellings | 963095d8, a2c1b1db, 74214961 |
| `chordpro_music` | Keyboard key normalisation keeps the intervals and accepts an empty slice | 3e0c029d |
| `chordpro_music` | Slash chords with extra slashes parse without panicking | 7e4d174a |
| `chordpro_music` | Grid rows and nested inline markup always terminate | 7dc437c7, 3a015681 |
| `chordpro_music` | RRJSON values survive `Display` and parse, including `i64` extremes | d82791dd, c6e1b75e |
| `chordpro_music` | Imported plain text cannot inject directives | 5699e0a3, c632b54f, 73223d7d, 606a238d |
| `renderers` | All three renderers return for any input and any transpose value | f6aa85ed, 61507f0b, cd4d91f7 |
| `renderers` | The renderers agree on when a `{transpose}` value warrants a warning | 61507f0b |
| `renderers` | Hostile SVG in an SVG section never becomes script, a handler or a script URL | 81e6926f, 949856e4, 9a61067c, 29e100a6, 144a943e |
| `renderers` | Chords sit at the display column of their lyric (full-width kana count as two) | 0c6b604d |
| `renderers` | Text output never stacks three blank lines between songs | 68ae10c1 |
| `renderers` | Every PDF `/Length` equals the size of its stream | 1763f0eb |
| `converters` | MusicXML import returns for any text and any nesting depth | 744688a7, eb5dc641 |
| `converters` | Character references never yield a code point XML 1.0 forbids | 744688a7, eb5dc641 |
| `converters` | A document over the size limit is refused | c3b631e6 |
| `converters` | Exported MusicXML imports with the same chords and section order | eb5dc641 |
| `converters` | iReal URLs never panic when damaged; a converted chart is a fixed point of serialise and parse | a908d7fd, 3097312d, 56c0608c |

## Not covered, and why

- Fixes in the editors, the web UI, the desktop app, packaging and CI have no
  Rust function to state a property on.
- The sanitisers for ABC and LilyPond content (`sanitize_abc_content`,
  `sanitize_lilypond_content`) and the language-server position helpers are
  private to their crates, or live in a binary crate. They need either a public
  seam or an in-crate property test, which would break the zero-dependency
  rule for the first two.
