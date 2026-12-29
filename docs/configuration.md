# Configuration Guide

ChordSketch uses a layered configuration system that merges settings from
multiple sources. Later sources override earlier ones.

## Configuration Hierarchy

Settings are loaded and deep-merged in this order (highest precedence last):

| Priority | Source | Location |
|----------|--------|----------|
| 1 (lowest) | Built-in defaults | Hardcoded in the binary |
| 2 | System config | `/etc/chordsketch.json` |
| 3 | User config | `~/.config/chordsketch/chordsketch.json` (or `$XDG_CONFIG_HOME/chordsketch/chordsketch.json`) |
| 4 | Project config | `chordsketch.json` in the song file's directory |
| 5 | CLI `--config` files | Specified via `-c` / `--config` (may be repeated) |
| 6 | CLI `--define` values | Specified via `-D` / `--define` |
| 7 (highest) | Song-level overrides | `{+config.KEY: VALUE}` directives inside the song file |

For map (object) values, keys are recursively deep-merged. Array values are
replaced entirely, not concatenated.

## RRJSON Format

Configuration files use RRJSON (Really Relaxed JSON), a superset of JSON that
allows:

- **Comments**: `//` line comments and `/* */` block comments
- **Trailing commas**: in arrays and objects
- **Unquoted keys**: `settings: {}` instead of `"settings": {}`
- **Single-quoted strings**: `'value'` in addition to `"value"`
- **Dot-separated keys**: `pdf.margins.top = 36` as a shorthand for nested
  objects
- **Optional outer braces**: the top-level `{ }` may be omitted

Example:

```json
// My custom config
{
  settings: {
    transpose: 2,
    strict: true,
  },
  pdf: {
    margins: {
      top: 36,
    },
  },
}
```

Or using the flat dot-key shorthand:

```
pdf.margins.top = 36
settings.transpose = 2
```

## CLI Flags

### `--config` / `-c`

Load one or more configuration files. May be specified multiple times; files are
merged in order.

```bash
chordsketch -c custom.json song.cho
chordsketch -c base.json -c overrides.json song.cho
```

You can also pass a preset name instead of a file path:

```bash
chordsketch -c guitar song.cho
chordsketch -c ukulele song.cho
chordsketch -c charango song.cho
```

Available presets: `guitar`, `ukulele`, `charango`.

### `--define` / `-D`

Set a configuration value at runtime. Takes the highest precedence among CLI
options. Format: `key=value`.

```bash
chordsketch -D settings.transpose=2 song.cho
chordsketch -D pdf.margins.left=72 -f pdf song.cho -o song.pdf
```

### `--no-default-configs`

Skip loading system, user, and project config files. Only built-in defaults are
used as the base. `--config` and `--define` still apply on top.

```bash
chordsketch --no-default-configs -c myconfig.json song.cho
```

### `--instrument`

Set the active instrument. It decides which directives with an instrument
selector apply, and which instrument `{diagrams}` draws when the directive
names none. Equivalent to `--define instrument.type=<INSTRUMENT>`.

```bash
chordsketch --instrument ukulele -f html song.cho -o song.html
```

The option accepts `guitar`, `ukulele`, `uke`, `charango`, `piano`,
`keyboard` and `keys`. For a selector with another name, use
`--define instrument.type=<NAME>`.

## Configuration Sections

These are all the keys ChordSketch reads. A key that is not listed here
changes nothing.

### `settings`

General rendering settings.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `settings.transpose` | integer | `0` | Transpose all chords by N semitones. Added to `--transpose` (or the `transpose` argument of a library call) and to `{transpose}`. A value outside -128 to 127 is clamped with a warning |
| `settings.strict` | boolean | `false` | Warn about a song that has no `{key}` directive |
| `settings.wraplines` | boolean | `true` | HTML output: wrap a long line. `false` keeps each line on one line |

### `pdf`

PDF renderer settings.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `pdf.margins.top` | number | `56` | Top page margin in points (0 to 297) |
| `pdf.margins.bottom` | number | `56` | Bottom page margin in points (0 to 297) |
| `pdf.margins.left` | number | `56` | Left page margin in points (0 to 297) |
| `pdf.margins.right` | number | `56` | Right page margin in points (0 to 297) |

### `diagrams`

Chord diagrams, drawn for songs that use `{diagrams}`.

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `diagrams.frets` | integer | `5` | Number of frets a fretted diagram shows (HTML and PDF) |
| `diagrams.orientation` | string | `"vertical"` | `"vertical"` or `"horizontal"` (HTML and PDF) |

### `instrument`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `instrument.type` | string | unset | The active instrument. `{diagrams}` draws it unless the directive names one: `guitar`, `ukulele` (`uke`), `charango` or `piano` (`keyboard`, `keys`). Unset or any other value draws guitar. [Selectors](#selector-filtering) are matched against it, and take an unset or blank value as `guitar` |

The `guitar`, `ukulele` and `charango` presets set `instrument.type` and
`diagrams.frets`.

### `user`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `user.name` | string | unset | The active user, matched against [selectors](#selector-filtering) such as `{comment-john: ...}`. It is not taken from the operating system account |

### `delegates`

| Key | Type | Default | Description |
|-----|------|---------|-------------|
| `delegates.abc2svg` | boolean | `false` | Render `{start_of_abc}` sections with abc2svg |
| `delegates.lilypond` | boolean | `false` | Render `{start_of_ly}` sections with Lilypond |
| `delegates.musescore` | boolean | `false` | Render `{start_of_musicxml}` sections with MuseScore |

A delegate runs only when its key is `true`; any other value leaves it off,
and an installed tool is never picked up on its own. Only trusted sources can
turn a delegate on: `--define`, a `--config` file you pass, the system or user
config file, or the configuration a library caller supplies. A project config
next to the song, a song-specific config, or a `{+config.delegates...}`
directive in the song cannot — the value is reset to `false` with a warning.

abc2svg and Lilypond execute code that can be embedded in the notation
(JavaScript and Scheme respectively), and Lilypond no longer has a sandbox
mode. **Enable a delegate only when rendering song files you trust.** The file
previews and the MCP server never run delegates, whatever the configuration.

## Song-Level Configuration Overrides

Songs can override configuration values using the `{+config.KEY: VALUE}`
directive syntax:

```
{title: My Song}
{+config.settings.transpose: 2}
{+config.pdf.margins.top: 36}
```

Allowed key prefixes: `settings.`, `pdf.`, `instrument.`, `diagrams.`.
These apply to the whole song, wherever in it they are written.
`instrument.type` set this way changes what `{diagrams}` draws and which
[selectors](#selector-filtering) apply.

Keys outside the allowlist are silently ignored (a warning is emitted). A
maximum of 1000 overrides per song is enforced.

## Selector Filtering

A selector suffix limits a directive to an instrument, a user, or songs that
carry a metadata item:

```
{textfont-piano: Courier}
{comment-guitar: Capo on 2}
{comment-john: John takes the solo}
{start_of_chorus-ukulele}
{comment-live: Extended ending}
```

The selector is the portion after the last hyphen in the directive name, and
case does not matter. A directive with a selector applies when the selector is

- the active instrument (`instrument.type`, `guitar` when unset),
- the active user (`user.name`), or
- the name of a metadata item of the song with a true value, set above the
  directive. Empty, `0`, `false`, `null`, `no`, `none` and `off` are not true.

A `!` after the selector reverses it: `{comment-piano!: ...}` applies unless
the instrument or user is `piano`.

A directive that does not apply is ignored. A section whose start directive
does not apply is ignored together with everything in it, up to its end.
Directives without a selector always apply.

The text, HTML and PDF output of the command line and of every library do this
in the same way, and so does the syntax tree that the WebAssembly parse
functions return. Converting to iReal Pro or MusicXML uses the default
configuration with the song's own `{+config.instrument.type}`.
`chordsketch fmt`, the language server and conversions that produce ChordPro
keep every directive.

Because a hyphen starts a selector, `{start_of_pre-chorus}` is a section
named `pre` for `chorus`, and is ignored unless `chorus` is selected. Write
such a section name with an underscore: `{start_of_pre_chorus}`.
