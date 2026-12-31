<div align="center">

<img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="100" height="100">

# ChordSketch

**Write chord charts in ChordPro or iReal Pro, and render them to text, HTML, PDF, SVG and PNG.**

<a href="https://koedame.github.io/chordsketch/chordpro/"><img src="docs/images/playground.png" alt="The ChordSketch Playground: a ChordPro source on the left and the rendered chord sheet on the right" width="880"></a>

**[Try it in your browser](https://koedame.github.io/chordsketch/)** — no installation required

[![CI](https://github.com/koedame/chordsketch/actions/workflows/ci.yml/badge.svg)](https://github.com/koedame/chordsketch/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/chordsketch?color=c8003c)](https://crates.io/crates/chordsketch)
[![npm](https://img.shields.io/npm/v/@chordsketch/wasm?color=c8003c)](https://www.npmjs.com/package/@chordsketch/wasm)
[![codecov](https://codecov.io/gh/koedame/chordsketch/branch/main/graph/badge.svg)](https://codecov.io/gh/koedame/chordsketch)
[![License: MIT and AGPL-3.0](https://img.shields.io/badge/license-MIT%20%2B%20AGPL--3.0-c8003c)](#license)

[Quick start](#quick-start) · [Installation](#installation) · [Usage](#usage) · [Editor integration](#editor-integration) · [Documentation](#documentation)

</div>

A Rust implementation of the [ChordPro](https://www.chordpro.org/) and
[iReal Pro](https://www.irealpro.com/) chord chart formats. It reads
ChordPro files (parse to a structured AST, render to plain text, HTML, and
PDF), parses `irealb://` URLs, renders iReal Pro charts to SVG / PNG / PDF,
and converts between ChordPro and iReal Pro.

ChordSketch is not a drop-in replacement for the Perl ChordPro
implementation. It parses every directive that ChordPro R6.111.1 does
except six obsolete ones, but its output is not identical to Perl's and it
offers fewer output formats. See
[Known Deviations](docs/known-deviations.md) for the list.

## Highlights

- **Two chart formats, one engine.** ChordPro and iReal Pro in, with conversion in both directions between them.
- **Five output formats.** Plain text, HTML and PDF for ChordPro; SVG, PNG and PDF for iReal Pro charts.
- **ChordPro R6.111.1 coverage.** Every directive is parsed except six obsolete ones.
- **Runs where you work.** A CLI, a desktop app, a browser Playground (WebAssembly), React / Vue / Svelte components, and bindings for Node.js, Python, Ruby, Swift and Kotlin.
- **In your editor.** VS Code, the JetBrains IDEs and Zed, plus an LSP server and an MCP server for AI assistants.
- **Nothing leaves your device.** No telemetry, no analytics, no account; see [Privacy](#privacy).

## Quick start

Install the CLI (more [install options](#installation) below):

```bash
brew install --formula koedame/tap/chordsketch   # macOS / Linux
cargo install chordsketch --locked               # any platform with Rust 1.89+
```

Save a chart as `song.cho`:

```
{title: Amazing Grace}

[G]Amazing [G7]grace, how [C]sweet the [G]sound
```

Render it:

```bash
chordsketch song.cho                  # plain text, to the terminal
chordsketch -f pdf song.cho -o song.pdf
```

The plain-text output puts each chord over the lyric it belongs to:

```
Amazing Grace

G       G7         C         G
Amazing grace, how sweet the sound
```

## Stability

ChordSketch is pre-1.0 and still in a validation phase. **Until `1.0.0`
ships, any release may break compatibility** — public API items, rendered
output, CLI flags, binding surfaces, and the minimum supported Rust
version can all change in a `0.x` bump, without a deprecation cycle.
Breaking changes are named in the [CHANGELOG](CHANGELOG.md), and larger
ones get a guide under [`docs/migration/`](docs/migration/). Pin an exact
version if you depend on this crate today.

What the `1.0.0` compatibility promise will cover, and what is still open, is
written down in [`docs/compatibility.md`](docs/compatibility.md).

## Try it Online

The [Playground](https://koedame.github.io/chordsketch/) runs the engine
in your browser. The format toggle in the header switches between the
ChordPro text editor and the iReal Pro bar-grid GUI editor at runtime.

The same engine embedded through each UI package, one editable page per
binding: [Vue](https://koedame.github.io/chordsketch/vue/) and
[Svelte](https://koedame.github.io/chordsketch/svelte/). The ChordPro
playground is the `@chordsketch/react` surface.

## Documentation

**[ChordSketch Docs](https://koedame.github.io/chordsketch/docs/)** —
embedding recipes for `@chordsketch/react`, per-component API
reference, and cross-binding render / transpose guides. The
canonical Markdown sources live under
[`docs/sdk/`](docs/sdk/README.md) and the docs site renders them
in-place.

## Editor Integration

ChordSketch provides syntax highlighting and Language Server Protocol (LSP)
support for multiple editors:

- **VS Code / Cursor / Windsurf / VSCodium** — install the [ChordSketch extension](https://marketplace.visualstudio.com/items?itemName=koedame.chordsketch)
- **JetBrains IDEs** (IntelliJ IDEA, PyCharm, WebStorm, etc.) — build the plugin from source (not yet on the JetBrains Marketplace)
- **Zed** — install the extension from source as a dev extension (not yet in the Zed extension registry)
- **Neovim** — manual tree-sitter + LSP configuration
- **Helix** — manual grammar + LSP configuration

See [docs/editors.md](docs/editors.md) for detailed setup instructions.

### Claude Code

Install the `/chordpro` skill, which drives the CLI from natural language:

```
/plugin marketplace add koedame/chordsketch
/plugin install koedame@chordsketch
```

See [packages/claude-code-plugin](packages/claude-code-plugin) for what it
covers.

### AI assistants (MCP)

The `chordsketch` binary is also a
[Model Context Protocol](https://modelcontextprotocol.io/) server, so an
assistant that speaks MCP can render, parse, validate and tidy charts by
calling tools instead of shelling out. Point the client at the `mcp`
subcommand:

```json
{
  "mcpServers": {
    "chordsketch": {
      "command": "chordsketch",
      "args": ["mcp"]
    }
  }
}
```

See [docs/sdk/tasks/mcp.md](docs/sdk/tasks/mcp.md) for the tool list and
what the server deliberately leaves to the CLI.

## Installation

### npm (WASM)

```bash
npm install @chordsketch/wasm
```

See the [@chordsketch/wasm README](packages/npm/README.md) for usage with
JavaScript/TypeScript.

### npm (framework components)

React, Vue and Svelte bindings that embed the ChordPro preview and
editor:

```bash
npm install @chordsketch/react react react-dom
npm install @chordsketch/vue vue
npm install @chordsketch/svelte svelte
```

The wasm-free design-system primitives (buttons, cards, badges, form
controls) ship on their own:

```bash
npm install @chordsketch/react-ui react react-dom
```

Usage lives in each package's README:
[@chordsketch/react](packages/react/README.md),
[@chordsketch/vue](packages/vue/README.md),
[@chordsketch/svelte](packages/svelte/README.md),
[@chordsketch/react-ui](packages/react-ui/README.md).

### Homebrew (macOS / Linux)

CLI (formula):

```bash
brew install --formula koedame/tap/chordsketch
```

[Desktop app](#desktop-application) (cask, macOS only):

```bash
brew install --cask koedame/tap/chordsketch
```

The cask installs `ChordSketch.app` into `/Applications/`. The app is
not yet signed or notarized, so macOS blocks its first launch; see
[Desktop application](#desktop-application) for how to open it.

Desktop app, built on your machine (formula, macOS only):

```bash
brew install --formula koedame/tap/chordsketch-desktop
cp -R "$(brew --prefix chordsketch-desktop)/ChordSketch.app" /Applications/
```

This compiles the app from the release source instead of downloading the
prebuilt `.dmg`, so it differs from the cask in four ways: the build takes
about 10 minutes, it needs the Xcode Command Line Tools
(`xcode-select --install`), `/Applications/` gets the app only when you
run the `cp` line yourself, and macOS does not block its first launch
because no quarantined download is involved.

Both commands name the tap in full so that Homebrew taps `koedame/tap`
on demand and trusts just that one formula or cask; Homebrew 6.0.0 and
later refuse to load anything from an untrusted third-party tap. The
tap ships the CLI and the desktop app under the same `chordsketch`
name, so `--formula` and `--cask` say which of the two to install;
without either flag Homebrew picks the formula and warns that the name
was ambiguous.

### MacPorts (macOS)

```bash
sudo port install chordsketch
```

The MacPorts port is updated after each release, so `port install` can install
an older release than the other channels. Run `port info chordsketch` to see
the version it will install.

### Scoop (Windows)

```bash
scoop bucket add koedame https://github.com/koedame/scoop-bucket
scoop install chordsketch
```

### winget (Windows)

```bash
winget install koedame.chordsketch
```

### Chocolatey (Windows)

```bash
choco install chordsketch
```

The Chocolatey community repository reviews each new version by hand, so
`choco install` can install an older release than the other channels. The
[package page](https://community.chocolatey.org/packages/chordsketch) shows
the current version.

### Snap (Linux)

```bash
sudo snap install chordsketch
```

### AUR (Arch Linux)

```bash
yay -S chordsketch
```

### Docker

```bash
docker run --rm ghcr.io/koedame/chordsketch --version
docker run --rm -v "$PWD:/data" ghcr.io/koedame/chordsketch /data/song.cho
```

### From crates.io

```bash
cargo install chordsketch --locked
```

`--locked` builds with the dependency versions the release was tested with.
Without it, Cargo may pick a newer dependency release that needs a newer Rust
than 1.89 and the build fails.

### From source

Requires Rust 1.89 or later.

```bash
git clone https://github.com/koedame/chordsketch.git
cd chordsketch
cargo install --path crates/cli
```

### Verifying a download

Every file attached to a release is listed in `checksums.txt` and carries a build-provenance attestation. After downloading a file and `checksums.txt` into the same directory, check it with `sha256sum --ignore-missing -c checksums.txt` (GNU coreutils; on macOS compare `shasum -a 256 <file>` with its line in `checksums.txt`), or check where it was built with `gh attestation verify <file> --repo koedame/chordsketch`.

## Desktop application

ChordSketch also ships a native desktop editor (Tauri v2) with
live ChordPro preview, syntax highlighting, transpose, file
open/save, and PDF / HTML export. Install via the Homebrew cask or
the build-it-yourself formula under `### Homebrew (macOS / Linux)` above.

On Windows the installer also registers a File Explorer preview
handler, so `.cho` / `.chopro` / `.crd` / `.chordpro` files render
in Explorer's preview pane.

The app checks for updates when it starts and every 24 hours while it
runs. The check is one ordinary HTTPS `GET` request for
`https://raw.githubusercontent.com/koedame/chordsketch/desktop-updater-manifest/latest.json`;
it carries no identifier, no document content, and not even your app or OS
version (the request header names only the updater library), but GitHub
sees your IP address like any web server does. If a newer version exists,
the app shows its release notes and installs it only after you accept. The
Flatpak build, which is not published to Flathub yet, never checks for updates (the store would deliver them). To stop the
automatic check, turn off **Help → Check for Updates Automatically**; the
choice is kept between launches. **Help → Check for Updates Now** still
checks when you ask for it. See [Privacy](#privacy).

The macOS app is not yet signed or notarized by Apple, so Gatekeeper
blocks its first launch whether you installed it with the Homebrew cask
or downloaded the `.dmg` from a GitHub Release. (The
`chordsketch-desktop` formula builds the app locally, so it is not
quarantined and needs none of the steps below.) Homebrew leaves the
quarantine flag on cask downloads so that Gatekeeper still makes its
own checks. Do one of the following once, after installing:

- Clear the quarantine flag:

  ```bash
  xattr -dr com.apple.quarantine /Applications/ChordSketch.app
  ```

- Or try to open the app once, then go to System Settings → Privacy &
  Security and choose "Open Anyway".

The app is not yet signed with an Apple Developer ID or notarized, so one
of the steps above is needed regardless of install path.

<details>
<summary>Linux requirements</summary>

All three bundles need **glibc 2.35 or newer**. Where they differ is
webkit2gtk 4.1.

The `.deb` and the `.rpm` take it from the distribution, so they
install only where the distribution packages it: Ubuntu 22.04 and later
and Debian 12 and later (`libwebkit2gtk-4.1-0`), Fedora
(`webkit2gtk4.1`), and RHEL 10 / Rocky 10 / AlmaLinux 10 with EPEL
enabled (`webkit2gtk4.1`). Debian 11 and RHEL 8 / 9 — Rocky and
AlmaLinux included, with or without EPEL — package webkit2gtk 4.0 only,
so neither bundle can be installed there at any glibc version. In
practice the `.rpm` is a Fedora channel that also serves RHEL 10.

The `.AppImage` carries its own webkit2gtk 4.1 and asks the
distribution for nothing, but the glibc floor still applies: it runs on
RHEL 10 (glibc 2.39) and not on RHEL 8 (2.28) or RHEL 9 (2.34). RHEL 8
and 9 therefore have no desktop bundle in any format. The CLI is the
option there — it has no such constraint, running on glibc 2.18+ with
no system dependencies.

The libraries the `.AppImage` carries (webkit2gtk, GTK, GLib and what
they need, mostly LGPL) are listed with their versions, source packages
and license texts in `usr/share/doc/chordsketch-desktop/bundled-libraries.txt`
inside the image; each desktop release publishes the same file as
`chordsketch-desktop-linux-bundled-libraries.txt`.

</details>

## Usage

```bash
# Render a ChordPro file to plain text (default)
chordsketch song.cho

# Render a ChordPro file to HTML
chordsketch -f html song.cho -o song.html

# Render a ChordPro file to PDF
chordsketch -f pdf song.cho -o song.pdf

# Transpose up 2 semitones
chordsketch --transpose 2 song.cho

# Use a custom config file
chordsketch -c myconfig.json song.cho

# Process multiple ChordPro files
chordsketch -f pdf song1.cho song2.cho -o songbook.pdf

# Render an iReal Pro chart from a URL (always emits SVG)
chordsketch 'irealb://%54=…'

# Render an iReal Pro chart from an .irealb file (single song)
chordsketch song.irealb

# Render an iReal Pro chart from an .irealbook file (multi-song collection)
chordsketch songs.irealbook
```

## Library Usage

The core parsers and renderers are available as separate library crates,
one set per format. ChordPro:

```rust
use chordsketch_chordpro::RenderOptions;
use chordsketch_render_text::render;

let input = "{title: Amazing Grace}\n{subtitle: Traditional}\n\n[G]Amazing [G7]grace, how [C]sweet the [G]sound";
let result = render(input, &RenderOptions::new()).expect("input within the size limit");
println!("{}", result.output);
```

iReal Pro:

```rust
use chordsketch_ireal::parse as parse_ireal;
use chordsketch_render_ireal::{render_svg, RenderOptions};

let url = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";
let song = parse_ireal(url).expect("valid irealb URL");
let svg = render_svg(&song, &RenderOptions::default());
println!("{svg}");
```

## GitHub Actions

Use the composite action to render ChordPro files in any GitHub Actions
workflow — no Rust toolchain required:

```yaml
- uses: actions/checkout@de0fac2e4500dabe0009e67214ff5f5447ce83dd # v6

- uses: koedame/chordsketch/packages/github-action@v0.12.0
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

See [docs/github-action.md](docs/github-action.md) for full input/output
reference and additional examples.

## Features

<details>
<summary>What ChordSketch supports, per format</summary>

### ChordPro

- [ChordPro](https://www.chordpro.org/chordpro/) format parser with
  zero external dependencies in the core crate. Parses the directives of
  ChordPro R6.111.1 except six obsolete ones
  ([details](docs/known-deviations.md#directive-coverage))
- Three output formats: plain text, HTML, and PDF
- Chord transposition
- Configuration file system (chordsketch.json)
- Inline markup (bold, italic, etc.)
- Chord diagrams (vertical or horizontal / left-nut orientation for
  Japanese tablature publishing) and extended `{define}` directives
- Section environments (verse, chorus, tab, grid, custom)
- Delegate environments (ABC, Lilypond, SVG, textblock)
- Conditional directive selectors (instrument, user)
- Multi-song files (`{new_song}`)
- Font, size, and color directives for lyrics, chords, titles, section labels
  and tab / grid / chorus sections (PDF applies size and color, not font names;
  see [known deviations](docs/known-deviations.md#font-size-and-colour-directives))
- Image directive
- Multi-page PDF with page control
- Audible preview in the React components: with chord audio switched on,
  click a chord diagram to hear the voicing it draws; click the `{key}`
  chip to hear the scale and tonic chord, or the `{tempo}` chip for a
  metronome

### iReal Pro

- `irealb://` URL parser (single-song and multi-song collections)
  with zero external dependencies in the core crate. Accepts both the
  canonical 7..=9-field `irealb://` shape and the iRealBook 6-field
  `irealbook://` shape (`Title=Composer=Style=Key=TimeSig=Music`).
- URL constructs handled: `(altchord)` substitutions, `n`
  no-chord, `Kcl` / `x` / `r` repeat-previous-measure, `<text>`
  free-form captions, `S` segno, `Q` coda, `<D.C.>` / `<D.S.>` /
  `<Fine>` macros, repeat / final / double / single barlines, and
  N-th endings — all attached to the bar in which the marker
  appears.
- Chart renderer producing SVG, PNG (via resvg), and PDF (via svg2pdf)
  — 4-bars-per-line grid layout that wraps continuously across
  section boundaries, repeat / final / double barlines, N-th-ending
  brackets, section-letter labels, and Bravura SMuFL music symbols
  (segno, coda). Chord-name typography translates URL-stored
  shorthand (`b`→♭, `^`→Δ, `h`→ø, `o`→°, `-`→−, `#`→♯) and stacks
  multi-alteration extensions (`7♭9♯5` → two-line `7♭9 / ♯5`).
  Available as a `chordTypography` wasm export so React / Svelte /
  external consumers can drive the same span layout.
- Bidirectional ChordPro ↔ iReal Pro conversion with structured
  warnings for lossy drops. The iReal → ChordPro bridge handles
  the new AST fields end-to-end (`no_chord` → `N.C.` segment,
  `staff_texts` → parenthesised inline text — plain captions
  verbatim, `<Nx>` repeat-count overrides as `(Nx)`, and `<*XY...>`
  vertical positions surfaced as `LossyDrop` warnings since
  ChordPro has no equivalent —, `chord.alternate` → parenthesised
  alternate after the primary).
- `.irealb` (single song) and `.irealbook` (multi-song collection) file
  extensions — picked up by the CLI sniff, the desktop OS file
  associations, and the editor integrations (VS Code, JetBrains, Zed)
- Bar-grid GUI editor (`@chordsketch/ui-irealb-editor`) with header
  metadata editing, per-bar popovers, and structural section / bar
  reordering

</details>

## Workspace Structure

<details>
<summary>Crates and packages in this repository</summary>

| Crate | Description |
|---|---|
| [`chordsketch-chordpro`](crates/chordpro) | ChordPro parser, AST, and transforms (zero external dependencies) |
| [`chordsketch-render-text`](crates/render-text) | ChordPro plain text renderer |
| [`chordsketch-render-html`](crates/render-html) | ChordPro HTML renderer |
| [`chordsketch-render-pdf`](crates/render-pdf) | ChordPro PDF renderer |
| [`chordsketch-ireal`](crates/ireal) | iReal Pro AST and `irealb://` URL parser / serializer (zero external dependencies) |
| [`chordsketch-render-ireal`](crates/render-ireal) | iReal Pro chart renderer (SVG / PNG / PDF) |
| [`chordsketch-convert`](crates/convert) | Converters between ChordPro, iReal Pro and MusicXML |
| [`chordsketch-wasm`](crates/wasm) | WebAssembly bindings via wasm-bindgen |
| [`chordsketch-ffi`](crates/ffi) | UniFFI bindings for Python, Ruby, Swift, and Kotlin |
| [`chordsketch-napi`](crates/napi) | Native Node.js addon via napi-rs |
| [`chordsketch`](crates/cli) | Command-line tool |
| [`chordsketch-lsp`](crates/lsp) | Language Server Protocol server |
| [`chordsketch-mcp`](crates/mcp) | Model Context Protocol server (served by `chordsketch mcp`) |

### Packages

| Package | Path | Description |
|---|---|---|
| [`@chordsketch/wasm`](packages/npm) | `packages/npm` | npm WASM package with TypeScript types |
| [`@chordsketch/node`](crates/napi) | `crates/napi` | Native Node.js addon (prebuilt binaries, no Rust required) |
| [`@chordsketch/ui-irealb-editor`](packages/ui-irealb-editor) | `packages/ui-irealb-editor` | **Internal.** Bar-grid GUI editor for iReal Pro charts; co-designed with the playground. External integrators should use `@chordsketch/react`'s `<IrealBarGrid>` / `<IrealProEditor>` instead. |
| [`@chordsketch/react`](packages/react) | `packages/react` | React component library — embeds ChordPro **and** iReal Pro editors + previews in a few lines of React. |
| [`@chordsketch/vue`](packages/vue) | `packages/vue` | Vue 3 component library — the same ChordPro preview, editor, chord diagrams, transpose control and PDF export, as Composition-API components. |
| [`@chordsketch/svelte`](packages/svelte) | `packages/svelte` | Svelte 5 component library — the same ChordPro preview, editor, chord diagrams, transpose control and PDF export, as runes-based components. |
| [`@chordsketch/react-ui`](packages/react-ui) | `packages/react-ui` | Wasm-free React design-system primitives (buttons, cards, badges, form controls) for building app chrome around the editor. |
| [`@chordsketch/chordpro-lite`](packages/chordpro-lite) | `packages/chordpro-lite` | Dependency-free ChordPro helpers — format detection, lyric extraction, preview sampling — for consumers that must sniff or index a chart before loading the engine. |
| [`@chordsketch/wasm-export`](packages/npm-export) | `packages/npm-export` | npm WASM package with the PDF / PNG export surface; loaded on demand by the export components. |
| [Python `chordsketch`](crates/ffi) | `crates/ffi` | Python package via UniFFI + maturin |
| [Swift `ChordSketch`](packages/swift) | `packages/swift` | Swift package with XCFramework |
| [Kotlin `chordsketch`](packages/kotlin) | `packages/kotlin` | Kotlin/JVM package via JNI |
| [Ruby `chordsketch`](packages/ruby) | `packages/ruby` | Ruby gem via UniFFI |
| [VS Code extension](packages/vscode-extension) | `packages/vscode-extension` | Syntax highlighting, live preview, and LSP integration |
| [JetBrains plugin](packages/jetbrains-plugin) | `packages/jetbrains-plugin` | TextMate syntax highlighting for JetBrains IDEs |
| [Zed extension](packages/zed-extension) | `packages/zed-extension` | Tree-sitter highlighting and LSP for Zed |
| [`tree-sitter-chordpro`](packages/tree-sitter-chordpro) | `packages/tree-sitter-chordpro` | Tree-sitter grammar for ChordPro |
| [GitHub Action](packages/github-action) | `packages/github-action` | Composite action for rendering ChordPro in CI |
| [Playground](packages/playground) | `packages/playground` | Browser-based ChordPro and iReal Pro editor and renderer |
| [Claude Code plugin](packages/claude-code-plugin) | `packages/claude-code-plugin` | `/chordpro` skill for Claude Code, installed from this repository as a plugin marketplace |

</details>

## Migration Guides

- [v0.12.0 — Rust API without internals, MusicXML minor-key `<fifths>` values, stacked `{transpose}`, parse-to-AST sounding keys](docs/migration/v0.12.md)
- [v0.10.0 — external notation tools off by default, exit codes](docs/migration/v0.10.md)
- [v0.3.0 — `chordsketch-core` → `chordsketch-chordpro` rename](docs/migration/v0.3.md)

## Links

- [ChordPro file format specification](https://www.chordpro.org/chordpro/)
- [Unified SDK guide (all bindings, task-oriented)](docs/sdk/README.md)
- [Editor integration guide](docs/editors.md)
- [Configuration guide](docs/configuration.md)
- [GitHub Action reference](docs/github-action.md)
- [SECURITY.md](SECURITY.md)
- [TRADEMARK.md](TRADEMARK.md)
- [CHANGELOG.md](CHANGELOG.md)

## Privacy

ChordSketch collects nothing: there is no telemetry, analytics, crash
reporting, or account, and the documents you edit never leave your device.
The playground parses and renders in your browser (WebAssembly); the
command-line tool, the libraries, and the editor integrations do their work
locally.

These are the only network connections ChordSketch itself makes, and what
the other side can see:

| When | Connects to | What is sent |
|---|---|---|
| You open the [playground or the docs site](https://koedame.github.io/chordsketch/) | GitHub Pages (`koedame.github.io`) | An ordinary page request. The fonts, scripts, and images are served from the same host: the site loads nothing from a font service or a CDN. GitHub sees your IP address, as for any page it hosts |
| The desktop app starts, then every 24 hours | `raw.githubusercontent.com` | An update check, described under [Desktop application](#desktop-application). Can be turned off in the Help menu. Not made by the Flatpak build |
| A ChordPro file you open names a remote image (`{image: src="https://..."}`) | The host in that URL | A request for that image. Only your own document can cause it; none of the playground samples does |

Installing ChordSketch through a package manager, `cargo`, or `npm` contacts
that registry, not ChordSketch.

When a change adds a connection, it updates this section in the same pull
request.

## Contributing

ChordSketch does not accept outside contributions: the source is public so
that you can read it, build it and fork it. Questions, ideas and charts you
made with it are welcome in
[Discussions](https://github.com/koedame/chordsketch/discussions), and bug
reports as [issues](https://github.com/koedame/chordsketch/issues). Neither
comes with a promise of an answer. See [CONTRIBUTING.md](CONTRIBUTING.md) for
the details and [SECURITY.md](SECURITY.md) for reporting a vulnerability.

## Trademark

The licences above cover the code, not the name. Describing, packaging, and
building on ChordSketch never needs permission; naming your own product
ChordSketch does. Forks are welcome and must rename — see
[TRADEMARK.md](TRADEMARK.md).

ChordPro is the name of a file format and of its reference program by The ChordPro Team; iReal Pro is a product of Technimo LLC; MusicXML is published by the W3C Music Notation Community Group; Bravura is a font by Steinberg Media Technologies GmbH. These names belong to their owners. ChordSketch is not affiliated with or endorsed by any of them. They appear here only to say which formats and fonts ChordSketch reads, writes or embeds.

## License

ChordSketch has two layers, split by directory. The licence text is in each
directory, so a package you download carries its own copy.

| Path | Licence |
|---|---|
| `apps/desktop/` (desktop app and its frontend) | [AGPL-3.0-only](apps/desktop/LICENSE) |
| `packages/playground/` (the web playground) | [AGPL-3.0-only](packages/playground/LICENSE) |
| `packages/ui-irealb-editor/` (the iReal Pro editor the playground and the desktop app embed) | [AGPL-3.0-only](packages/ui-irealb-editor/LICENSE) |
| `crates/`, the other `packages/`, `syntaxes/`, `design-system/`, `docs/`, `scripts/`, `packaging/` | [MIT](LICENSE) |
| The Bravura music font glyphs (`chordsketch-render-html`, `chordsketch-render-ireal`, `@chordsketch/react`), the Noto Sans CJK JP subset (`chordsketch-render-pdf`) and the Roboto and Source Serif 4 subsets (`chordsketch-render-ireal`) | [SIL OFL 1.1](NOTICE) — a crate or library package whose published files contain one of these fonts declares `MIT AND OFL-1.1`. One that only depends on such a crate or package declares `MIT` (the `chordsketch` CLI, the MCP server, `@chordsketch/vue` and `@chordsketch/svelte`, for example), and the fonts it pulls in keep their own licence |

`@chordsketch/react` and the other published libraries are MIT, so you can
embed them in a closed-source product. The desktop app, the playground and
the iReal Pro editor are AGPL-3.0-only: code copied from them into another
program has to follow that licence. GitHub shows the repository as MIT
because it reads only the root `LICENSE`.

Third-party dependency notices are in [NOTICE](NOTICE) and
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md). They ship with the CLI
archives, container images, the desktop app, the VS Code extension, the
wasm and napi npm packages, and the PyPI, RubyGems, Maven, and Swift
packages.
