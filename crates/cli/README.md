<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# chordsketch

Command-line tool for rendering [ChordPro](https://www.chordpro.org/)
and [iReal Pro](https://www.irealpro.com/) chord charts. ChordPro
renders to plain text, HTML, and PDF; iReal Pro `irealb://` URLs and
`.irealb` / `.irealbook` files render to SVG. Includes importers and
exporters for plain chord+lyrics sheets, ABC notation, and MusicXML,
plus bidirectional ChordPro ↔ iReal Pro conversion.

Part of the [ChordSketch](https://github.com/koedame/chordsketch) project.

## Installation

[![crates.io](https://img.shields.io/crates/v/chordsketch)](https://crates.io/crates/chordsketch)

```bash
cargo install chordsketch
```

Pre-built binaries are also distributed via Homebrew, MacPorts, Scoop,
winget, Snap, Chocolatey, the GitHub Container Registry, and Docker
Hub — see
the [top-level README](https://github.com/koedame/chordsketch#installation)
for the registry-specific commands.

### Platform compatibility

Official release binaries (produced by `.github/workflows/release.yml`)
are available for the following targets:

| Target triple | OS | Arch | Notes |
|---|---|---|---|
| `x86_64-unknown-linux-gnu` | Linux | x86_64 | glibc 2.18+ |
| `aarch64-unknown-linux-gnu` | Linux | ARM64 | glibc 2.18+ |
| `x86_64-unknown-linux-musl` | Linux | x86_64 | static (musl) |
| `aarch64-unknown-linux-musl` | Linux | ARM64 | static (musl) |
| `x86_64-apple-darwin` | macOS | Intel (x86_64) | — |
| `aarch64-apple-darwin` | macOS | Apple Silicon (ARM64) | — |
| `x86_64-pc-windows-msvc` | Windows | x86_64 | MSVC runtime |

Every Linux archive is cross-compiled against an old sysroot so the gnu
builds run on any distribution shipping glibc 2.18 or newer;
the musl builds are statically linked and need no system glibc at all.

For any other target, use `cargo install chordsketch`; the crate has no
external build-time dependencies beyond a stable Rust toolchain.

## Quick Start

```bash
# Render to plain text (default)
chordsketch song.cho

# Render to HTML
chordsketch -f html song.cho -o song.html

# Render to PDF
chordsketch -f pdf song.cho -o song.pdf

# Transpose up 2 semitones (combines with any {transpose} in the file)
chordsketch --transpose 2 song.cho

# Format ChordPro source files in place
chordsketch fmt song.cho

# Convert plain chord+lyrics, ABC, or MusicXML to ChordPro
chordsketch convert song.txt > song.cho

# Export ChordPro to MusicXML
chordsketch convert --to musicxml song.cho -o song.xml

# Render an iReal Pro export — pass the URL directly or a file containing it
chordsketch 'irealb://%54=…'
chordsketch song.irealb            # `.irealb` (single song) routes through the iReal pipeline
chordsketch songs.irealbook        # `.irealbook` (multi-song collection) renders one chart per song
chordsketch chart.txt              # auto-detected if the body starts with irealb://
chordsketch chart.txt --from ireal # force the iReal pipeline
```

## Commands

| Command | Description |
|---|---|
| `chordsketch [FILES]...` | Render one or more ChordPro files with the options below. |
| `chordsketch fmt [FILES]...` | Normalize directive names, spacing, and blank lines. Supports `-` for stdin. `--check` returns non-zero when any file would be modified. A file with a parse error, or iReal Pro input, is an error and is left as it is. |
| `chordsketch convert [FILES]...` | Import from plain-text / ABC / MusicXML, or export to MusicXML via `--to musicxml`. When importing, the format is auto-detected from extension and content unless `--from <F>` is given. `--from` is for importing and cannot be combined with `--to`. `--to musicxml` writes one song from one file. |
| `chordsketch mcp` | Serve the Model Context Protocol over stdin/stdout so an AI assistant can call ChordPro operations as tools. Launched by an MCP client, not run by hand — see [docs/sdk/tasks/mcp.md](../../docs/sdk/tasks/mcp.md). |
| `chordsketch help [COMMAND]` | Print detailed help for any subcommand. |

A subcommand comes before its options. `chordsketch -o out.cho convert song.txt`
is an error; to render a file that is named like a subcommand, write
`./convert`.

## Options

| Flag | Value | Description |
|---|---|---|
| `-f`, `--format` | `text` \| `html` \| `pdf` | Output format of ChordPro input. Defaults to `text`. iReal Pro input is always SVG, and `-f` with it is an error. |
| `--from` | `auto` \| `chordpro` \| `ireal` | Input format. `auto` (the default) sniffs each argument: inline `irealb://` / `irealbook://` URLs, files whose path ends in `.irealb` / `.irealbook` (case-insensitive), or files whose first non-whitespace bytes match the same prefix all route through the iReal renderer. `chordpro` and `ireal` force detection. |
| `-o`, `--output` | *path* | Write output to a file instead of stdout; `-` is stdout. For `-f pdf` this writes the binary PDF stream. An extension that names another kind of output is an error: `.txt`, `.html` / `.htm`, `.pdf`, `.svg`, `.cho` / `.chopro` / `.chordpro`, `.xml` / `.musicxml`, `.mxl` (`.txt` is also accepted for ChordPro). Any other extension is written as asked. Applies to `convert` too. |
| `-t`, `--transpose` | *i8* | Transpose every chord by N semitones. Combines additively with any `{transpose: N}` directive in the file. The config key `settings.transpose` must be a whole number. |
| `-c`, `--config` | *path* or *preset* | Load a custom config file or one of the built-in presets (`guitar`, `ukulele`, `charango`). A name that is not a preset is used as a file path. May be repeated — later values override earlier ones. Paths are trusted; do not pass attacker-supplied values. |
| `-D`, `--define` | `key=value` | Override a single config value at runtime. Highest precedence — wins over every `--config`. |
| `--no-default-configs` | | Skip system, user, and project config files. Only built-in defaults plus any explicit `--config` / `--define`. |
| `--instrument` | `guitar` \| `ukulele` \| `uke` \| `charango` \| `piano` \| `keyboard` \| `keys` | Select the active instrument: what `{diagrams}` draws when it names none, and which selector directives apply (`{textfont-piano: Courier}` is kept only when the selector matches). Case does not matter. Equivalent to `--define instrument.type=<NAME>`; use `--define` for a selector name that is not listed. |
| `--warnings-json` | | Emit render / config warnings as JSONL on stderr instead of the default `warning: …` lines. Each warning becomes a single-line JSON object `{"source": "render\|config\|transpose", "message": "…", "kind": "…", "line": 1, "column": 1}` (`line` and `column` only when the warning belongs to one place; [list of kinds](https://github.com/koedame/chordsketch/blob/main/crates/chordpro/README.md#warnings)) so programmatic consumers can aggregate or suppress warnings without scraping. Also accepted by the `convert` subcommand (source `convert`); clap rejects the flag when combined with `fmt`. |
| `--completions` | *shell* | Print shell completions (`bash`, `elvish`, `fish`, `powershell`, `zsh`) to stdout and exit. Cannot be combined with other arguments. |
| `-h`, `--help` | | Print help. Use on a subcommand (e.g. `chordsketch fmt --help`) for subcommand-specific detail. |
| `-V`, `--version` | | Print the version and exit. |

Run `chordsketch --help` for the authoritative list; the table above is
regenerated by hand and may lag by one patch release.

## iReal Pro input

An argument is iReal Pro input when it is an `irealb://` / `irealbook://` URL,
a file whose name ends in `.irealb` / `.irealbook`, or a file or stream
(`/dev/stdin`) that starts with one of those URLs. It is rendered as SVG.

One chart is written as one `<svg>` element, 595 × 842. Several charts, from a
collection or from several inputs, are written as one SVG document: an outer
`<svg>` with one `<svg>` per chart inside it, stacked top to bottom in
argument order.

Only `--from` and `--output` apply to iReal Pro input. `--format`,
`--transpose`, `--config`, `--define`, `--no-default-configs`, `--instrument`
and `--warnings-json` are errors with it, and so is a run that has both
iReal Pro and ChordPro inputs.

## Configuration

ChordSketch loads config from four precedence levels, lowest to highest:

1. Built-in defaults (compiled into the binary).
2. System, user, and project config files discovered on startup (skip with `--no-default-configs`).
3. Each `--config <path-or-preset>` in the order given on the command line.
4. Each `--define key=value` on the command line.

Configs are written in **RRJSON** — a relaxed JSON dialect with unquoted
keys, trailing commas, and comments. See the
[ChordPro configuration reference](https://www.chordpro.org/chordpro/chordpro-configuration-pp/)
for the upstream schema. ChordSketch looks for `chordsketch.json` (see the
[configuration guide](https://github.com/koedame/chordsketch/blob/main/docs/configuration.md)),
so an existing upstream `chordpro.json` is not picked up as is, and not every
upstream key is implemented. It is not a drop-in replacement for the
upstream Perl implementation.

## Exit codes

Each kind of failure has its own exit code, so a script can tell a bad
song from a missing file without reading stderr. The values above `2`
are the BSD [`sysexits.h`](https://man.freebsd.org/cgi/man.cgi?query=sysexits&sektion=3)
ones.

| Exit | `sysexits.h` | Meaning |
|---|---|---|
| `0` | `EX_OK` | Render, format, or conversion completed successfully. Warnings on stderr do not change this, and neither does a reader that closes stdout early (`\| head`). |
| `1` | | `fmt --check` found a file that needs formatting, and nothing else went wrong. |
| `2` | | Invalid command line: an unknown option or bad option value, no input file, a malformed `--define`, options or inputs that cannot be combined (such as `--format` with iReal Pro input), an `-o` extension that names another kind of output, a subcommand placed after options, or more than one input for `convert --to musicxml`. |
| `65` | `EX_DATAERR` | The input was read but is not valid: a ChordPro parse error, an iReal Pro URL or MusicXML document that cannot be parsed, an input over the size limit, bytes that are not UTF-8, a format `convert` cannot detect, iReal Pro input given to `fmt` or `convert`, or more than one song given to `convert --to musicxml`. |
| `66` | `EX_NOINPUT` | An input file does not exist or cannot be read. |
| `70` | `EX_SOFTWARE` | `mcp`: the server could not start, or stopped abnormally. |
| `73` | `EX_CANTCREAT` | The file named by `-o`, or a file `fmt` rewrites in place, could not be written. |
| `74` | `EX_IOERR` | Reading stdin or writing stdout failed. |
| `76` | `EX_PROTOCOL` | `mcp`: the client closed the connection or sent something unusable before the handshake completed. |
| `78` | `EX_CONFIG` | A `--config` file is missing, unreadable, or malformed, or a config file sets `settings.transpose` to something other than a whole number. |

Every failure also prints an `error:` line to stderr.

When several things fail in one run — two of the input files, say — every
failure is printed and the exit code is that of the **first** one printed.
A run with a failed input still writes the output of the inputs that
succeeded. `fmt --check` is the one exception to the ordering: a read
error takes precedence over `1`, so `1` always means every file was
checked.

Warnings from the renderer are written to stderr and do not change the
exit code. Use the Rust library API (`chordsketch-render-*`) if you
need programmatic access to the warning list.

## Links

- Project repository: <https://github.com/koedame/chordsketch>
- Live playground: <https://koedame.github.io/chordsketch/>
- API docs: <https://docs.rs/chordsketch>
- Issue tracker: <https://github.com/koedame/chordsketch/issues>

## License

[MIT](LICENSE)
