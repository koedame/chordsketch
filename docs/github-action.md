# ChordSketch GitHub Action

The ChordSketch composite action installs the CLI binary and renders one
ChordPro (`.cho`) file per step. It is a zero-setup way to produce HTML,
PDF, or plain-text songbooks from a Git repository as part of any GitHub
Actions workflow.

## Usage

```yaml
- uses: koedame/chordsketch/packages/github-action@v0.11.0
  with:
    input: songs/amazing-grace.cho
    output: dist/amazing-grace.html
    format: html
```

### Inputs

| Name        | Required | Default  | Description |
|-------------|----------|----------|-------------|
| `input`     | yes      | —        | Path to the `.cho` source file (relative to the repository root or absolute) |
| `output`    | yes      | —        | Path for the rendered output file (parent directories are created automatically) |
| `format`    | no       | `text`   | Output format: `text`, `html`, or `pdf` |
| `transpose` | no       | `0`      | Semitones to transpose (positive = up, negative = down). Integer in range `-128..=127` with no leading zeros (e.g., `2` or `-2`, not `02`). Values outside this range are rejected by the CLI. |
| `version`   | no       | `v0`     | Which CLI release to install. See [Which CLI version is installed](#which-cli-version-is-installed). |

### Which CLI version is installed

The default is the newest release of the action's own major version (`v0`
today). A workflow that pins the action by tag therefore keeps getting CLI
releases of that major and does not move to the next one.

| `version` | Installs |
|-----------|----------|
| not set, or `v0` | the newest `v0.x.y` release, resolved at runtime |
| `vX.Y.Z` | exactly that release |
| `latest` | the most recent release, whatever its major |

Before 1.0, two things follow from how releases are published. Minor releases
can break compatibility, and `v0` moves across them. Only the newest release
stays downloadable, so an exact `vX.Y.Z` stops working after a later release
is published.

Action tags up to `v0.11.0` default to `latest`.

### Outputs

| Name          | Description |
|---------------|-------------|
| `output-path` | Absolute path to the rendered output file (useful for subsequent upload steps) |

## Platform support

Pre-built binaries are downloaded for the runner OS:

| Runner OS  | Architecture | Binary target |
|------------|-------------|---------------|
| Linux      | x86\_64     | `x86_64-unknown-linux-musl` |
| Linux      | arm64       | `aarch64-unknown-linux-musl` |
| macOS      | x86\_64     | `x86_64-apple-darwin` |
| macOS      | arm64       | `aarch64-apple-darwin` |
| Windows    | x86\_64     | `x86_64-pc-windows-msvc` |

No Rust toolchain is required on the runner.

## Examples

### Render to HTML and upload as artifact

```yaml
jobs:
  render:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@de0fac2e4500dabe0009e67214ff5f5447ce83dd # v6

      - uses: koedame/chordsketch/packages/github-action@v0.11.0
        id: render
        with:
          input: songs/setlist.cho
          output: dist/setlist.html
          format: html

      - uses: actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02 # v4
        with:
          name: setlist-html
          path: ${{ steps.render.outputs.output-path }}
```

### Transpose before rendering

```yaml
      - uses: koedame/chordsketch/packages/github-action@v0.11.0
        with:
          input: songs/song.cho
          output: dist/song-capo2.html
          format: html
          transpose: '-2'
```

### Pin to a specific version

```yaml
      - uses: koedame/chordsketch/packages/github-action@v0.11.0
        with:
          input: songs/song.cho
          output: dist/song.txt
          version: v0.11.0
```

## How it works

1. Resolves the requested version to a release tag (a major series and `latest`
   are looked up with the GitHub API).
2. Downloads the pre-built binary tarball/zip for the current runner platform
   from the GitHub Release.
3. Adds the binary directory to `$PATH`.
4. Runs `chordsketch -f <format> -o <output> <input>`, creating output
   directories as needed.
5. Sets `outputs.output-path` to the absolute path of the generated file.

## Tagging convention

The action has no tags of its own. It lives in this repository, so pin it to a
ChordSketch release tag. The CLI it installs is chosen by the `version` input,
which defaults to the newest release of the action's major version.

## Links

- [ChordSketch repository](https://github.com/koedame/chordsketch)
- [ChordPro format reference](https://www.chordpro.org/chordpro/)
- [ChordSketch Playground](https://koedame.github.io/chordsketch/)
- [Issue tracker](https://github.com/koedame/chordsketch/issues)
