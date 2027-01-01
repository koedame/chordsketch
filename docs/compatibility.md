# Compatibility

What the `1.0.0` compatibility promise is going to cover, what it will not
cover, and what counts as a breaking change.

ChordSketch is pre-1.0 (`0.x`) today, and the [README](../README.md#stability)
says any `0.x` release may break compatibility. Nothing below is a promise
until `1.0.0` ships. This page records what the repository already settles for
each area, so that you can see what the promise will be built on and which
parts are still open.

A point marked **Undecided** has no settled answer in the repository. It is
neither an implicit "yes" nor an implicit "no". The maintainers decide it when
`1.0.0` is cut, and this page is updated in the same change.

## What applies to every area

- **Semantic Versioning 2.0.0.** The [CHANGELOG](../CHANGELOG.md) declares that
  the project follows it. From `1.0.0`, a breaking change to anything the
  promise covers ships only in a new major version.
- **Breaking changes are named.** The CHANGELOG entry for a breaking change
  starts with **Breaking**, and a change large enough to need steps gets a
  guide under [`docs/migration/`](migration/). `0.x` releases already work this
  way.
- **One version number for the packages and apps.** The Rust crates, the CLI,
  the npm, PyPI, RubyGems, Maven and Swift packages, the VS Code extension,
  the desktop app and the Claude Code plugin carry the same version.
  `scripts/check-version-consistency.py` checks it in CI; any exception it
  allows is listed, with its reason, in `ci/version-skew-allowlist.toml`. The
  Zed extension and the JetBrains plugin have version numbers of their own.

The five areas the README lists as free to change in `0.x` are the five
covered here:

| Area | What is settled today | What is open |
|---|---|---|
| [Public API](#1-public-api) | Nine crates are published; types that can grow are `#[non_exhaustive]`; CI compares the API of each library crate with its last release | Which crates the promise covers |
| [Rendered output](#2-rendered-output) | Golden tests compare output with recorded files; it is not meant to match Perl ChordPro | Whether a change to output is breaking |
| [CLI](#3-cli) | Each kind of failure has a documented, tested exit code | Whether options, exit codes and configuration keys are covered |
| [Language bindings](#4-language-bindings) | One version across packages; each JSON document has a version policy; one package is private | Which packages are covered, and what about them |
| [Minimum Rust version](#5-minimum-supported-rust-version) | 1.89, tested in CI | Whether raising it is breaking |

Users can depend on more than these five; see
[surfaces the five areas do not name](#surfaces-the-five-areas-do-not-name).
Every open point is collected in the [list at the end](#undecided-points).

## 1. Public API

The Rust API of the published crates.

**Today.** Nine crates are published on crates.io:
`chordsketch-chordpro` (parser and AST), `chordsketch-ireal`,
`chordsketch-render-text`, `chordsketch-render-html`, `chordsketch-render-pdf`,
`chordsketch-render-ireal`, `chordsketch-convert`, `chordsketch-mcp` and the CLI crate
`chordsketch`. Since 0.12.0 the public enums and structs that can gain variants
or fields are marked `#[non_exhaustive]`: code outside the crate cannot match
them exhaustively or write them out as struct literals, so adding to one of them
is not a breaking change. Types left unmarked include `Note`, `Accidental` and
the key modes, which are complete sets, and `ErrorCode`, which is unmarked so
that every binding has to handle a new code before it compiles. CI compares the
public API of the eight library crates with their last release on crates.io,
using `cargo semver-checks`: a breaking change is reported
while the version is `0.x`, and from `1.0.0` it fails the check unless the
version is a new major one. The comparison does not see every kind of break; a
change in behaviour behind an unchanged signature is one it misses.

**Covered.** Which of the nine crates the promise covers is **Undecided**.

**Not covered.** `chordsketch-wasm`, `chordsketch-napi`, `chordsketch-ffi` and
`chordsketch-lsp` are not published to crates.io, so there is no Rust API of
theirs to depend on; the surface of the first three is described under
[language bindings](#4-language-bindings). Items under a `#[doc(hidden)]`
`internal` module of a published crate are not public API either: the crates of
this repository share helpers through them, and they can change in any release.

**Counts as breaking.** The CHANGELOG has recorded these as breaking so far:
renaming a crate (`chordsketch-core` to `chordsketch-chordpro` in 0.3.0) and
removing or renaming public components and properties (0.6.0). Adding a variant
or a public field to a type that is not marked `#[non_exhaustive]` breaks code
outside the crate too. For a covered item, a change of those kinds needs a major
version from `1.0.0`. Whether the
Cargo book's
[SemVer compatibility list](https://doc.rust-lang.org/cargo/reference/semver.html)
is the reference for every other case is **Undecided**.

**Deprecation.** There is no stated period between deprecating an item and
removing it. The length of the period is **Undecided**.

## 2. Rendered output

What the renderers write for a given input: plain text, HTML, PDF, and the
iReal Pro chart (SVG, PNG, PDF).

**Today.** The golden tests under `crates/render-*/tests/` compare what the
renderers write with recorded files. Text and HTML are compared line by line, so
a difference only in line endings or in a final newline is not seen. SVG, and a
PDF with only ASCII text, are compared byte for byte; a PDF that embeds a CJK,
Greek or Cyrillic font is compared by the text extracted from it. A test checks
that rendering the same ASCII input twice gives the same PDF bytes. The
CHANGELOG lists output changes under
**Changed**, for example the `♭` and `♯` that replaced `b` and `#` in text and
PDF chord lines in 0.11.0. Some output changes have been labelled **Breaking**
(the meaning of `{capo}` in 0.6.0) and others have not (that 0.11.0 change), so
the labelling is not consistent yet.

**Covered.** Whether a change to rendered output is a breaking change is
**Undecided**, and so is the granularity: a promise could be made about the
structure of the output, about its exact bytes, or about neither.

**Not covered.** Matching Perl ChordPro. ChordSketch is not a drop-in
replacement for it and does not reproduce its output byte for byte, and the
HTML and PDF output are not intended to match Perl's markup or page layout
([known deviations](known-deviations.md)).

**Counts as breaking.** **Undecided**, until the point above is decided. A
change that fixes wrong output, such as the 0.11.0 fix to CJK text in PDFs
that was drawn with the wrong glyphs, is listed under **Fixed**, not under
**Breaking**.

## 3. CLI

The `chordsketch` command: its options, subcommands, exit codes and the
configuration keys it reads.

**Today.** The options are listed in the [CLI README](../crates/cli/README.md)
and printed by `chordsketch --help`. The subcommands are `fmt`, `convert` and
`mcp`. Each kind of failure has its own exit code; the table is in the CLI
README under "Exit codes", and a test compares the table with what the binary
returns. Configuration keys and their precedence are in the
[configuration guide](configuration.md).

**Covered.** Whether the options, the subcommands, the documented exit codes
and the configuration keys (with the values they accept) are covered is
**Undecided**.

**Not covered.** The language server is a separate binary, `chordsketch-lsp`,
and is not part of the CLI; whether its protocol surface is covered is
**Undecided**, as is the text of messages on stderr.

**Counts as breaking.** The CHANGELOG has recorded as breaking: changing the
exit codes (0.10.0), changing a configuration key's default so that existing
input behaves differently (the external notation tools, `delegates.*`, off by
default, 0.10.0) and changing the meaning of a directive (`{capo}`, 0.6.0). The
README lists CLI flags among the things that may change in `0.x`. For a
covered item, a change of those kinds needs a major version from `1.0.0`.
Whether adding a new exit code for a failure that used to share another code
counts is **Undecided**.

## 4. Language bindings

The WebAssembly, Node.js, Python, Ruby, Swift and Kotlin bindings, and the
packages built on them.

**Today.** The published packages are:

| Ecosystem | Packages |
|---|---|
| npm | `@chordsketch/wasm`, `@chordsketch/wasm-export`, `@chordsketch/node` (and its per-platform packages), `@chordsketch/react`, `@chordsketch/react-ui`, `@chordsketch/vue`, `@chordsketch/svelte`, `@chordsketch/chordpro-lite`, `tree-sitter-chordpro` |
| PyPI | `chordsketch` |
| RubyGems | `chordsketch` |
| Maven Central | `me.koeda:chordsketch` (Kotlin) |
| Swift Package Manager | this repository, `Package.swift` |

They carry the workspace version. The Rust side is `chordsketch-wasm`,
`chordsketch-napi` and `chordsketch-ffi`; the last one generates the Python,
Ruby, Swift and Kotlin bindings. The package `@chordsketch/ui-irealb-editor` is
private and not published; its README says it stays private so that its design
is not fixed by SemVer.

The WebAssembly, Node.js and UniFFI bindings report a rejected call with the
same codes: `InvalidArgument`, `InvalidConfig`, `UnknownInstrument` and
`ConversionFailed`. One table of inputs,
`crates/chordpro/tests/binding-error-cases.json`, is run against all three. The
wording of an error message is not part of any promise.

The ChordPro, iReal Pro and chord typography JSON documents that the bindings
return each carry a `formatVersion`. The
[version policy](json-format.md#version-policy) of the JSON format says which
changes keep that number and which raise it. Whether raising it after `1.0.0`
needs a new major version of the packages is **Undecided**.

**Covered.** Which packages the promise covers is **Undecided**, and so is what
it covers about them: the function and type signatures, the shape of the data
that crosses the language boundary, or both. The editor extensions, the GitHub
Action, the desktop app and the Docker images are not libraries; whether they
are covered is **Undecided**.

**Not covered.** `@chordsketch/ui-irealb-editor`, the Playground, and anything
else that is private and not published.

**Counts as breaking.** The CHANGELOG has recorded as breaking the renaming of
components and the removal of properties in `@chordsketch/react` (0.6.0) and
the removal of a VS Code setting (0.6.0). The README also lists a change to
the binding surfaces among the things that may change in `0.x`. For a covered
package, changes of those kinds need a major version from `1.0.0`.

## 5. Minimum supported Rust version

The oldest Rust that can build the workspace.

**Today.** The minimum is Rust 1.89, declared once as `rust-version` in the
workspace `Cargo.toml` and inherited by every crate in the workspace except the
desktop app (`apps/desktop/src-tauri`), which declares 1.90 and is not one of
the workspace's default members. CI builds and tests with
1.89.0 and with the current stable on Linux, macOS and Windows, and
`scripts/check-msrv-consistency.py` fails when the README names a different
number or a Dockerfile builds with an older Rust. It was raised from 1.88 in
0.11.0, in a `0.x` release,
with a CHANGELOG entry that tells people on the older Rust which release to
install (with `--locked`). A plain `cargo install` without `--locked` can pick
a newer dependency that needs a newer Rust than the declared minimum, which is
why the README recommends `--locked`.

**Covered.** Whether raising the minimum is a breaking change, so that it
waits for a major version, is **Undecided**.

**Not covered.** The desktop app in `apps/desktop` is not a library and
declares its own, higher minimum (1.90). A Dockerfile that builds from source
may use a newer Rust toolchain. Neither is the number above.

**Counts as breaking.** **Undecided**, until the point above is decided. Any
raise is recorded in the CHANGELOG with the new number.

## Surfaces the five areas do not name

The repository states no `1.0.0` answer for the following, so whether the
promise covers each of them is **Undecided**.

- **What goes in.** How ChordPro text, and the imported formats (iReal Pro URLs,
  MusicXML, ABC and plain chord-and-lyrics sheets), are read, beyond the changes
  to directives recorded under [CLI](#3-cli).
- **What scripts and programs read.** The lines and warning kinds of
  `--warnings-json`, and the tools of `chordsketch mcp` with their arguments and
  results.
- **Configuration.** The syntax of configuration files, where they are looked
  for, the built-in presets and the environment variables that are read.
- **What pages and editors match on.** The HTML class names and CSS custom
  properties, and the node names of `tree-sitter-chordpro`.
- **Building and installing.** Cargo features, the names and target platforms of
  the release binaries, and the minimum versions of other runtimes and
  frameworks that the packages declare.

## Undecided points

The open decisions, in the order they appear above. Each is decided when
`1.0.0` is cut, and this page then states the answer.

1. Which published crates the public API promise covers.
2. Whether the Cargo book's SemVer list is the reference for every Rust API
   case not named above.
3. The length of the notice between deprecating and removing an item.
4. Whether a change to rendered output is a breaking change, and at what
   granularity (structure or exact bytes).
5. Whether the CLI options, subcommands, documented exit codes and
   configuration keys are covered.
6. Whether adding a new exit code for a failure that shared another code is
   breaking.
7. Whether the `chordsketch-lsp` protocol surface, and the text of messages on
   stderr, are covered.
8. Which language-binding packages are covered, and whether the promise is the
   function and type signatures, the data shape across the boundary, or both.
9. Whether raising the `formatVersion` of a JSON document needs a new major
   version.
10. Whether the editor extensions, the GitHub Action, the desktop app and the
    Docker images are covered.
11. Whether raising the minimum supported Rust version is a breaking change.
12. Which of the [surfaces the five areas do not
    name](#surfaces-the-five-areas-do-not-name) are covered.
