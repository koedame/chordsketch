<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch-chordpro

Parser, AST, and transforms for the [ChordPro](https://www.chordpro.org/)
file format. This crate has **zero external dependencies**.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Usage

```rust
use chordsketch_chordpro::parse;

let input = "{title: Amazing Grace}\n[G]Amazing [G7]grace";
let song = parse(input).unwrap();

assert_eq!(song.metadata.title.as_deref(), Some("Amazing Grace"));
```

## Features

- ChordPro format parser covering the directives of ChordPro R6.111.1
  except six obsolete ones ([details](https://github.com/koedame/chordsketch/blob/main/docs/known-deviations.md#directive-coverage))
- Structured AST representation
- Chord transposition
- Configuration system with RRJSON support
- Multi-song file parsing (`{new_song}`)
- Inline markup, delegate environments, conditional selectors

## Warnings

Problems that do not stop parsing or rendering are reported as
`chordsketch_chordpro::warning::Warning` values:

| Field | Type | Meaning |
|---|---|---|
| `kind` | `WarningKind` | What happened. `as_str()` gives the name in the table below |
| `message` | `String` | Human-readable description. Its wording can change in any release; match on `kind` |
| `position` | `Option<Position>` | One-based line and column in the source, when the warning belongs to one place |

The bindings (`ChordSketchWarning`), the CLI's `--warnings-json` and the MCP
server use the same kind names.

| Kind | `WarningKind` | Reported when |
|---|---|---|
| `parse-error` | `ParseError` | The lenient parser recovered from a syntax error |
| `invalid-capo` | `InvalidCapo` | A `{capo}` value is not a valid fret number |
| `multiple-capo` | `MultipleCapo` | A song sets `{capo}` more than once |
| `invalid-key` | `InvalidKey` | A `{key}` value is not a key |
| `missing-key` | `MissingKey` | Strict mode is on and the song has no `{key}` |
| `unsupported-key-signature` | `UnsupportedKeySignature` | No key signature can be drawn for a key |
| `ambiguous-chord` | `AmbiguousChord` | A chord is written in an ambiguous notation |
| `invalid-transpose` | `InvalidTranspose` | A `{transpose}` value cannot be read |
| `transpose-clamped` | `TransposeClamped` | The combined transposition is out of range |
| `chorus-recall-limit` | `ChorusRecallLimit` | A song recalls the chorus too many times |
| `undrawable-diagram` | `UndrawableDiagram` | A chord gets no diagram, or its definition is ignored |
| `unsupported-notation` | `UnsupportedNotation` | The renderer cannot draw a notation block and omits it |
| `delegate-failed` | `DelegateFailed` | An external notation tool failed |
| `rejected-image` | `RejectedImage` | An `{image}` source is refused |
| `unreadable-image` | `UnreadableImage` | An `{image}` file cannot be read or is not a supported image |
| `missing-glyph` | `MissingGlyph` | No font of the PDF renderer can draw a character |
| `unclosed-section` | `UnclosedSection` | A section has no end directive |
| `invalid-setting` | `InvalidSetting` | A setting has an unusable value and the default applies |
| `config-unreadable` | `ConfigUnreadable` | A configuration file cannot be read |
| `config-invalid` | `ConfigInvalid` | A configuration file or value cannot be parsed or applied |
| `ignored-override` | `IgnoredOverride` | A song's `{+config.*}` override is not applied |
| `untrusted-setting` | `UntrustedSetting` | An untrusted configuration enabled a setting that runs external tools |
| `unsupported-include` | `UnsupportedInclude` | A configuration uses an include that is not supported |
| `lossy-drop` | `LossyDrop` | A conversion drops information |
| `approximated` | `Approximated` | A conversion replaces information with a close equivalent |
| `unsupported` | `Unsupported` | A conversion meets a feature it does not handle |
| `unknown-format` | `UnknownFormat` | The CLI cannot detect the format of a file to convert |
| `warnings-truncated` | `Truncated` | Further warnings were dropped because the list is full |

`WarningKind` is `#[non_exhaustive]`: later releases can add kinds.

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch-chordpro>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

[MIT](LICENSE).
