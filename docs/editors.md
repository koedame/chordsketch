# Editor Integration

ChordSketch provides language support for ChordPro files in multiple editors.

## Installing chordsketch-lsp

The Zed, Neovim, Helix and generic LSP setups below need the `chordsketch-lsp`
binary on your `PATH`. It is not published to crates.io. Either:

- download the archive for your platform from
  [GitHub Releases](https://github.com/koedame/chordsketch/releases/latest) and
  put the `chordsketch-lsp` binary inside it on your `PATH`, or
- build it from source with Cargo (Rust 1.89 or later):

  ```bash
  cargo install --git https://github.com/koedame/chordsketch --locked chordsketch-lsp
  ```

## VS Code / Cursor / Windsurf / VSCodium

Install the **ChordSketch** extension from the
[VS Code Marketplace](https://marketplace.visualstudio.com/items?itemName=koedame.chordsketch)
or [Open VSX Registry](https://open-vsx.org/).

The extension provides syntax highlighting, live preview, chord transposition,
and LSP integration out of the box.

## Zed

The ChordSketch extension is not yet published to the Zed extension registry.
Install it from source as a dev extension (see
[Manual configuration](#manual-configuration-alternative) below).

The extension provides syntax highlighting via a tree-sitter grammar and LSP
integration via `chordsketch-lsp`.

### LSP setup

The Zed extension requires `chordsketch-lsp` to be installed and available in
your `PATH` (see [Installing chordsketch-lsp](#installing-chordsketch-lsp)).

### Manual configuration (alternative)

Install it as a dev extension:

1. Clone the repository:
   ```bash
   git clone https://github.com/koedame/chordsketch.git
   ```
2. In Zed, open the command palette and run **"zed: install dev extension"**
3. Select the `packages/zed-extension` directory

## Neovim

ChordPro support in Neovim requires manual configuration until the
tree-sitter grammar is published to nvim-treesitter and `chordsketch-lsp`
is added to nvim-lspconfig.

### Prerequisites

[Install `chordsketch-lsp`](#installing-chordsketch-lsp).

### File type recognition

Add to your `init.lua`:

```lua
vim.filetype.add({
  extension = {
    cho = "chordpro",
    chordpro = "chordpro",
    chopro = "chordpro",
  },
})
```

### Tree-sitter highlighting

If you use [nvim-treesitter](https://github.com/nvim-treesitter/nvim-treesitter),
register the ChordPro parser:

```lua
local parser_config = require("nvim-treesitter.parsers").get_parser_configs()
parser_config.chordpro = {
  install_info = {
    url = "https://github.com/koedame/chordsketch",
    files = { "src/parser.c", "src/scanner.c" },
    location = "packages/tree-sitter-chordpro",
    branch = "main",
  },
  filetype = "chordpro",
}
```

Then install the parser:

```vim
:TSInstall chordpro
```

Copy the queries to your Neovim runtime. All three files use the
nvim-treesitter capture vocabulary:

```bash
mkdir -p ~/.config/nvim/queries/chordpro
cp packages/tree-sitter-chordpro/queries/*.scm \
   ~/.config/nvim/queries/chordpro/
```

| Query | What it does |
|---|---|
| `highlights.scm` | Colours directives, chord names, comments, and delegate-block bodies |
| `folds.scm` | Makes each delegate block (`{start_of_abc}` … `{end_of_abc}`, …) foldable |
| `indents.scm` | Keeps ChordPro lines at column 0 and leaves delegate-block bodies to the editor's own indent logic |

### LSP setup

Since `chordsketch-lsp` is not yet in nvim-lspconfig, configure it
manually:

```lua
vim.api.nvim_create_autocmd("FileType", {
  pattern = "chordpro",
  callback = function()
    vim.lsp.start({
      name = "chordsketch-lsp",
      cmd = { "chordsketch-lsp", "--stdio" },
      root_dir = vim.fs.dirname(
        vim.fs.find({ ".git" }, { upward = true })[1]
      ),
    })
  end,
})
```

## JetBrains IDEs (IntelliJ IDEA, PyCharm, WebStorm, etc.)

The ChordSketch plugin is not yet published to the
[JetBrains Marketplace](https://plugins.jetbrains.com/). Build it from source
as described under [Manual installation](#manual-installation-alternative).

The plugin provides syntax highlighting for `.cho`, `.chordpro`, and `.chopro`
files via a TextMate grammar. It requires IntelliJ Platform 2024.1 or later.

### Manual installation (alternative)

Build the plugin from source:

```bash
cd packages/jetbrains-plugin
./gradlew buildPlugin
```

Then install the generated ZIP from **Settings** → **Plugins** →
**⚙** → **Install Plugin from Disk…** and select
`build/distributions/chordsketch-*.zip`.

## Helix

ChordPro support in Helix requires manual configuration until the
language entry proposed upstream
([helix-editor/helix#16232](https://github.com/helix-editor/helix/pull/16232))
is merged and ships in a Helix release.

### Prerequisites

[Install `chordsketch-lsp`](#installing-chordsketch-lsp).

### Configuration

Add to `~/.config/helix/languages.toml`:

```toml
[[language]]
name = "chordpro"
scope = "source.chordpro"
file-types = ["cho", "chordpro", "chopro"]
comment-tokens = "#"
injection-regex = "chordpro|chopro"
indent = { tab-width = 2, unit = "  " }
language-servers = ["chordsketch-lsp"]

[language-server.chordsketch-lsp]
command = "chordsketch-lsp"

[[grammar]]
name = "chordpro"
source = { git = "https://github.com/koedame/chordsketch", rev = "main", subpath = "packages/tree-sitter-chordpro" }
```

This is the entry proposed upstream — which pins `rev` to a commit
instead of tracking `main` — so the configuration keeps working unchanged
once Helix ships ChordPro as a built-in language.

`chordsketch-lsp` always speaks over stdio; the `--stdio` flag other
editors pass is accepted but does nothing, so no `args` are needed here.

> **Tip:** For reproducible builds, replace `rev = "main"` with a specific
> commit hash (e.g. `rev = "404b0a9"`). Using `"main"` always fetches the
> latest grammar on `hx --grammar fetch`.

### Building the grammar

Fetch and build the tree-sitter grammar:

```bash
hx --grammar fetch
hx --grammar build
```

Copy the Helix highlight queries to the Helix runtime:

```bash
mkdir -p ~/.config/helix/runtime/queries/chordpro
cp packages/tree-sitter-chordpro/queries/helix/highlights.scm \
   ~/.config/helix/runtime/queries/chordpro/highlights.scm
```

Take the queries from `queries/helix/`, not from `queries/` one level
up. The two directories cover the same grammar nodes but speak
different capture vocabularies: `queries/` is written for
nvim-treesitter (`@fold`, `@indent.zero`, `@markup.raw.block`), which Helix
does not read. Helix derives folds from the syntax tree itself, and
ChordPro is flat and line-oriented, so `queries/helix/` deliberately
ships only `highlights.scm` — there is no construct that opens an
indent level.

## Language Server (any editor)

`chordsketch-lsp` implements the Language Server Protocol and can be used with
any editor that supports LSP. See
[Installing chordsketch-lsp](#installing-chordsketch-lsp).

The server communicates over stdio and supports:

| Feature | Description |
|---------|-------------|
| Diagnostics | Parse error reporting |
| Completions | Directive names, chord names, metadata keys (triggered on `{` and `[`) |
| Hover | Chord diagrams and directive documentation |
| Formatting | Full document formatting |

### Generic LSP configuration

Point your editor's LSP client at the `chordsketch-lsp` binary with `--stdio`:

```json
{
  "command": "chordsketch-lsp",
  "args": ["--stdio"],
  "filetypes": ["chordpro"],
  "root_markers": [".git"]
}
```

Associate these file extensions with the ChordPro file type: `.cho`,
`.chordpro`, `.chopro`.
