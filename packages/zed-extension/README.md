<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# ChordSketch for Zed

[ChordPro](https://www.chordpro.org/) language support for the
[Zed](https://zed.dev/) editor, powered by
[ChordSketch](https://github.com/koedame/chordsketch).

This extension provides syntax highlighting and LSP integration for `.cho`,
`.chordpro`, and `.chopro` files.

## Installation

### From Zed Extensions

Not published yet. Use the development install below.

### Development install

```bash
git clone https://github.com/koedame/chordsketch.git
cd chordsketch/packages/zed-extension
# In Zed: command palette → "zed: install dev extension" → select this directory
```

## Quick Start

1. Install the extension (see above)
2. Install the language server, from a
   [release archive](https://github.com/koedame/chordsketch/blob/main/docs/editors.md#installing-chordsketch-lsp)
   or from source:
   ```bash
   cargo install --git https://github.com/koedame/chordsketch --locked chordsketch-lsp
   ```
3. Open any `.cho` file in Zed — syntax highlighting and LSP features activate
   automatically

Example ChordPro file:

```chordpro
{title: Amazing Grace}
{subtitle: Traditional}

{start_of_verse: Verse 1}
[G]Amazing [G7]grace, how [C]sweet the [G]sound
That [G]saved a [Em]wretch like [D]me
{end_of_verse}
```

## Features

| Feature | Source | Description |
|---------|--------|-------------|
| Syntax highlighting | tree-sitter grammar | Comments, directives, chords, lyrics, delegate blocks |
| Diagnostics | `chordsketch-lsp` | Parse error reporting |
| Completions | `chordsketch-lsp` | Directive names, chord names, metadata keys (on `{` and `[`) |
| Hover | `chordsketch-lsp` | Chord diagrams and directive documentation |
| Formatting | `chordsketch-lsp` | Full document formatting |

## Configuration

The extension looks for `chordsketch-lsp` in your `PATH`. If the binary is
installed in a non-standard location, add its directory to your `PATH`
environment variable before launching Zed.

No additional Zed settings are required.

## Links

- [ChordSketch](https://github.com/koedame/chordsketch) — main project
- [Playground](https://koedame.github.io/chordsketch/) — browser-based demo
- [Editor setup guide](https://github.com/koedame/chordsketch/blob/main/docs/editors.md) — all editors
- [Issues](https://github.com/koedame/chordsketch/issues) — bug reports

## Other people's names

ChordPro is the name of a file format and of its reference program by The ChordPro Team; iReal Pro is a product of Technimo LLC; MusicXML is published by the W3C Music Notation Community Group; Bravura is a font by Steinberg Media Technologies GmbH. These names belong to their owners. ChordSketch is not affiliated with or endorsed by any of them.

## License

MIT
