# `chordsketch` CLI reference

Read this when the command in `SKILL.md` is not enough — an unusual flag, a
config file, the `fmt` / `convert` subcommands, or iReal Pro input.

```
chordsketch [OPTIONS] [FILES]...
chordsketch fmt [--check] <FILES>...
chordsketch convert [--from FMT | --to musicxml] [-o FILE] <FILES>...
```

## Render options

| Flag | Meaning |
|---|---|
| `-f, --format <text\|html\|pdf>` | Output format of ChordPro input. Default `text`. An error with iReal Pro input, which is always SVG. |
| `-o, --output <FILE>` | Write to a file instead of stdout (`-` is stdout). **Required in practice for `-f pdf`.** An extension that names another format (`out.pdf` without `-f pdf`) is an error. |
| `-t, --transpose <N>` | Shift chords by N semitones for this render. Negative goes down. |
| `-c, --config <FILE\|PRESET>` | Load a config file, or the preset `guitar` / `ukulele` / `charango`. Repeatable; merged in order. |
| `-D, --define <key=value>` | Set one config value. Highest precedence below the song's own `{+config.…}` directives. |
| `--no-default-configs` | Ignore the system / user / project config files. `-c` and `-D` still apply. |
| `--warnings-json` | Emit warnings to stderr as one JSON object per line (`source`, `message`, `kind`, and `line` / `column` when known) instead of `warning: …` text. |
| `--instrument <NAME>` | Set the instrument: what `{diagrams}` draws when it names none, and which selector suffixes such as `{textfont-piano: Courier}` apply. `guitar`, `ukulele`, `uke`, `charango`, `piano`, `keyboard` or `keys`; use `-D instrument.type=<NAME>` for any other name. |
| `--from <auto\|chordpro\|ireal>` | Force input detection instead of sniffing. |
| `--completions <SHELL>` | Print a shell completion script (`bash`, `zsh`, `fish`, `elvish`, `powershell`). |
| `-V, --version` / `-h, --help` | — |

Several files may be given at once; they render into a single document, one
after another.

ChordPro input is capped at 10 MiB, from a file or from stdin (`convert` reads up to
50 MiB, the MusicXML converter's own limit).

## Exit codes and streams

| | |
|---|---|
| stdout | the rendered document (text, HTML, PDF bytes, or SVG) unless `-o` is given |
| stderr | parse errors and warnings |
| exit 0 | rendered; there may still be warnings on stderr |
| exit 2 | the command line is wrong — an unknown option, no input file, a malformed `--define`, options or inputs that cannot be combined, an `-o` extension that contradicts the output |
| exit 65 | the input is not valid — a parse error, an oversized input, bytes that are not UTF-8, or iReal Pro input given to `fmt` / `convert` |
| exit 66 | an input file is missing or unreadable |
| exit 73 | the `-o` file could not be written |
| exit 74 | reading stdin or writing stdout failed |
| exit 78 | a `--config` file is missing, unreadable, or malformed |

With several input files, every failure is printed and the exit code is that of
the first one. Exit 1 is only ever `fmt --check` (below).

## `fmt`

Normalises directive names, spacing, chord spelling and blank lines. It does
**not** transpose and does not change what the song means.

```bash
chordsketch fmt song.cho              # rewrite in place
chordsketch fmt --check song.cho      # exit 1 if it would change; do not write
cat song.cho | chordsketch fmt -      # stdin to stdout
```

A file with a parse error is reported and left as it is (exit 65), with or
without `--check`.

## `convert`

Import into ChordPro, or export out of it.

```bash
chordsketch convert sheet.txt -o song.cho          # detect the input format
chordsketch convert --from abc tune.abc -o song.cho
chordsketch convert --from musicxml score.xml -o song.cho
chordsketch convert --to musicxml song.cho -o score.xml
```

`--from` is `auto` (default), `plaintext`, `abc`, or `musicxml`. `plaintext`
means a chords-over-lyrics sheet — chord lines interleaved with lyric lines,
the way chord sites publish them. `--to` currently accepts only `musicxml`;
without it the output is ChordPro. `--from` and `--warnings-json` belong to
importing and cannot be combined with `--to`. `--to musicxml` writes one song
from one file.

Use `-` as a file name to read stdin.

## iReal Pro

An `irealb://` or `irealbook://` URL passed as an argument, a file ending in
`.irealb` / `.irealbook`, or a file whose first bytes are one of those URLs, is
routed to the iReal Pro renderer and produces **SVG**. Only `--from` and `-o`
apply to it: `-f`, `-t`, `-c`, `-D`, `--no-default-configs`, `--instrument`
and `--warnings-json` are errors, and so is mixing it with ChordPro input.
Several charts are stacked top to bottom inside one SVG document.

```bash
chordsketch 'irealb://...' -o chart.svg
chordsketch tunes.irealbook -o chart.svg          # a collection renders every song
chordsketch --from chordpro odd.cho               # force ChordPro when the sniff guesses wrong
```

The reverse direction — ChordPro to an `irealb://` URL — is not in the CLI; it
is in the wasm package as `convertChordproToIrealb`.

## Configuration

Config is merged from built-in defaults, `/etc/chordsketch.json`,
`~/.config/chordsketch/chordsketch.json`, a `chordsketch.json` next to the song,
then `-c`, then `-D`, and finally `{+config.KEY: VALUE}` directives inside the
song itself. Files are RRJSON — JSON plus comments, trailing commas, unquoted
keys and dot-separated key paths.

```bash
chordsketch -c charango song.cho -f pdf -o song.pdf   # charango-specific chord diagrams
chordsketch -c guitar song.cho
chordsketch -D pdf.margins.left=72 -f pdf song.cho -o song.pdf
chordsketch --no-default-configs song.cho          # reproducible output, ignoring the machine
```

Pass `--no-default-configs` when the output has to be identical on another
machine — otherwise a user or project config file silently participates.

Full list of settings:
<https://github.com/koedame/chordsketch/blob/main/docs/configuration.md>

## Related surfaces

- **Editors** — a Language Server (`chordsketch-lsp`) and extensions for VS
  Code, Zed, JetBrains, Neovim and Helix:
  <https://github.com/koedame/chordsketch/blob/main/docs/editors.md>
- **CI** — a composite GitHub Action renders ChordPro without a Rust toolchain:
  <https://github.com/koedame/chordsketch/blob/main/docs/github-action.md>
- **Libraries** — Rust, JavaScript, Python, Ruby, Swift and Kotlin bindings:
  <https://github.com/koedame/chordsketch#readme>
