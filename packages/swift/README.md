<p align="center">
  <img src="https://raw.githubusercontent.com/koedame/chordsketch/main/assets/logo.svg" alt="ChordSketch" width="80" height="80">
</p>

# ChordSketch for Swift

[ChordSketch](https://github.com/koedame/chordsketch) Swift package —
parse and render [ChordPro](https://www.chordpro.org/) and
[iReal Pro](https://www.irealpro.com/) chord charts on Apple platforms
via a prebuilt XCFramework backed by Rust.

**Prebuilt XCFramework — no Rust build step required.**
Supports macOS 12+ and iOS 15+.

## Installation

[![GitHub Release](https://img.shields.io/github/v/release/koedame/chordsketch)](https://github.com/koedame/chordsketch/releases/latest)

Replace the version string in the snippet below with the
[latest release tag](https://github.com/koedame/chordsketch/releases/latest)
shown in the badge above.

Add the package to your `Package.swift`:

```swift
// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    // ...
    dependencies: [
        .package(
            url: "https://github.com/koedame/chordsketch",
            from: "0.8.0"  // replace with the latest release tag; releases up to 0.7.0 cannot be resolved by SwiftPM
        ),
    ],
    targets: [
        .target(
            name: "YourTarget",
            dependencies: [
                .product(name: "ChordSketch", package: "chordsketch")
            ]
        ),
    ]
)
```

Or add via Xcode: **File → Add Package Dependencies**, enter
`https://github.com/koedame/chordsketch`.

## Quick Start

```swift
import ChordSketch

let source = """
{title: Amazing Grace}
{key: G}

[G]Amazing [G7]grace, how [C]sweet the [G]sound
"""

let html = try renderHtml(input: source)
let text = try renderText(input: source)
let pdf  = try renderPdf(input: source)  // Data

print(version())
```

## Platform Support

| Platform | Minimum Version |
|----------|----------------|
| macOS | 12.0 |
| iOS | 15.0 |

## API

The JSON these functions exchange is versioned (`formatVersion`); its shape and version policy are described in [`docs/json-format.md`](https://github.com/koedame/chordsketch/blob/main/docs/json-format.md).

### Rendering

The render and parse functions take an optional
`RenderOptions(config:transpose:)` as their last argument:

| Field | Type | Description |
|-------|------|-------------|
| `config` | `String?` | Preset name (`"guitar"`, `"ukulele"`) or inline RRJSON; `nil` for defaults |
| `transpose` | `Int8?` | Semitone offset (-128..127); `nil` defaults to 0 |

| Function | Returns | Throws | Description |
|----------|---------|--------|-------------|
| `renderText(input:options:)` | `String` | `ChordSketchError` | Plain text output |
| `renderHtml(input:options:)` | `String` | `ChordSketchError` | Full HTML document |
| `renderPdf(input:options:)` | `Data` | `ChordSketchError` | Raw PDF bytes |
| `renderHtmlBody(input:options:)` | `String` | `ChordSketchError` | Body-only `<article class="song">…</article>` fragment |
| `renderHtmlCss(options:)` | `String` | `ChordSketchError` | The stylesheet `renderHtml` embeds |
| `renderTextWithWarnings(input:options:)` | `TextRenderWithWarnings` | `ChordSketchError` | Plain text + captured warnings |
| `renderHtmlWithWarnings(input:options:)` | `TextRenderWithWarnings` | `ChordSketchError` | HTML + captured warnings |
| `renderHtmlBodyWithWarnings(input:options:)` | `TextRenderWithWarnings` | `ChordSketchError` | Body-only HTML + captured warnings |
| `renderPdfWithWarnings(input:options:)` | `PdfRenderWithWarnings` | `ChordSketchError` | PDF + captured warnings |

### Parsing and catalogs

| Function | Returns | Throws | Description |
|----------|---------|--------|-------------|
| `parseChordpro(input:options:)` | `String` (JSON) | `ChordSketchError` | Parse ChordPro into a [ChordPro document](https://github.com/koedame/chordsketch/blob/main/docs/json-format.md#chordpro-document) holding every song |
| `parseChordproWithWarnings(input:options:)` | `ParseChordproResult` | `ChordSketchError` | `ast` and `warnings` |
| `chordTypography(chordJson:)` | `String` (JSON) | `ChordSketchError` | Typeset spans for one chord of the `parseIrealb` JSON |
| `listDirectives()` | `[DirectiveInfo]` | — | The ChordPro directive catalog |
| `directiveValueOptions(name:)` | `[String]?` | — | Allowed values of an enum-valued directive |

### iReal Pro conversion

| Function | Returns | Throws | Description |
|----------|---------|--------|-------------|
| `convertChordproToIrealb(input:)` | `ConversionWithWarnings` | `ChordSketchError` | ChordPro → `irealb://` URL (lossy: drops lyrics, fonts, capo) |
| `convertIrealbToChordproText(input:)` | `ConversionWithWarnings` | `ChordSketchError` | `irealb://` URL → rendered ChordPro text |
| `renderIrealSvg(input:)` | `String` (SVG document) | `ChordSketchError` | `irealb://` URL → iReal Pro-style SVG chart |
| `renderIrealPng(input:)` | `Data` (PNG bytes) | `ChordSketchError` | `irealb://` URL → PNG image (300 DPI default, A4-equivalent canvas) |
| `renderIrealPdf(input:)` | `Data` (PDF bytes) | `ChordSketchError` | `irealb://` URL → single-page A4 PDF document |
| `parseIrealb(input:)` | `String` (JSON) | `ChordSketchError` | `irealb://` or `irealbook://` URL → iReal Pro document |
| `serializeIrealb(input:)` | `String` (URL) | `ChordSketchError` | iReal Pro document → `irealb://` or `irealbook://` URL (round-trips with `parseIrealb`) |

`ConversionWithWarnings` exposes `output: String` and
`warnings: [ChordSketchWarning]`. Each warning is a
`ChordSketchWarning` record: a `kind` name ([list](https://github.com/koedame/chordsketch/blob/main/crates/chordpro/README.md#warnings)), a `message`,
and a one-based `line` and `column` when the warning belongs to one place in
the source. The `output` of `convertIrealbToChordproText`
is the rendered text representation of the converted song,
not raw ChordPro source.

```swift
let result = try convertChordproToIrealb(input: "{title: Test}\n[C]Hello")
print(result.output)    // "irealb://..."
print(result.warnings.map { "\($0.kind): \($0.message)" })  // ["lossy-drop: lyrics are dropped", ...]
```

> **API naming:** functions use camelCase as generated by UniFFI from the Rust
> source. The Swift package name is `ChordSketch` (PascalCase for the import).

### Chord diagrams

| Function | Returns | Throws | Description |
|----------|---------|--------|-------------|
| `chordDiagramSvg(chord:instrument:options:)` | `String?` (SVG markup) | `ChordSketchError` | Render a chord diagram as inline SVG. `instrument` is case-insensitive: `"guitar"`, `"ukulele"` (alias `"uke"`), `"charango"`, or `"piano"` (aliases `"keyboard"`, `"keys"`). `options` is an optional `ChordDiagramOptions(defines:orientation:compact:)`: `defines` are song-level `{define}` voicings consulted first; `orientation` is `"vertical"` (default) or `"horizontal"` (nut on the left, high pitch on top); `compact` selects the small layout. Returns `nil` when no voicing is known; throws `.UnknownInstrument` on unknown instrument and `.InvalidArgument` on a rejected option. |
| `chordPitches(chord:)` | `[UInt8]?` | — | Constituent pitches of a chord as MIDI note numbers, for driving an audio synth. Returns a block voicing (root, third, fifth, plus any extension / altered / added tones, with a slash bass dropped one octave below the root); `nil` when the chord is not parseable as a chord. |
| `diagramPitches(chord:instrument:options:)` | `[UInt8]?` | `ChordSketchError` | MIDI note numbers **sounded** by the chord diagram drawn for `(chord, instrument)` — for auditioning a diagram as exactly the shape it depicts, rather than the instrument-agnostic block voicing `chordPitches` returns from the chord name. Fretted instruments return one pitch per non-muted string in string (strum) order; keyboard instruments return the highlighted keys. `options` is an optional `DiagramPitchesOptions(defines:)` with the same `ChordDefine` list `chordDiagramSvg` accepts (ignored for keyboard). Unlike the SVG functions, an instrument outside `"guitar"` / `"ukulele"` / `"uke"` / `"charango"` / `"piano"` / `"keyboard"` / `"keys"` throws `.UnknownInstrument`. Returns `nil` when no diagram is available for the chord. |
| `chordStaffNotes(chord:)` | `[StaffNote]?` | — | Constituent tones of a chord spelled for staff notation, ascending by pitch (a slash bass sorts first). Each tone is spelled diatonically from the chord's structure so it lands on its conventional staff line (e.g. `Ebm7` → E♭ G♭ B♭ D♭, not D♯ F♯ A♯ C♯). `nil` when the chord is not parseable as a chord. |
| `keyScalePitches(key:)` | `[UInt8]?` | — | Ascending one-octave scale of a musical key as MIDI note numbers — the movable-do "do re mi fa sol la ti do". Major keys yield the major scale; minor keys the natural-minor scale. Eight values; `nil` when the key is not parseable as a chord. |
| `keyTonicTriad(key:)` | `[UInt8]?` | — | Tonic triad of a musical key as MIDI note numbers (the "do mi sol" chord). Major / minor per the key; a chord such as `"Cmaj7"` is not a key. Three values; `nil` when the key is not a well-formed key. |

`ChordDefine` exposes `name: String` and `raw: String` — a single
`{define: <name> <raw>}` voicing entry, e.g.
`ChordDefine(name: "Gsus4", raw: "base-fret 1 frets 3 3 0 0 1 3")`.

`StaffNote` exposes `letter: String` (`"A"`–`"G"`), `accidental: Int8`
(signed semitone offset from the letter), `octave: Int8`
(scientific-pitch-notation octave, middle C = C4), and `midi: UInt8`
(absolute MIDI note number).

### Validation

```swift
let errors: [ValidationError] = validate(input: source)  // empty if clean
for e in errors {
    print("line \(e.line), column \(e.column): \(e.message)")
}
```

### Utility

```swift
let v: String = version()  // e.g. "0.2.0"
```

## Options

```swift
// Transpose up 2 semitones with the ukulele preset
let transposed = try renderHtml(input: source, options: RenderOptions(config: "ukulele", transpose: 2))

// Inline RRJSON configuration
let configured = try renderHtml(
    input: source,
    options: RenderOptions(config: #"{"settings": {"transpose": 2}}"#)
)
```

## Error Handling

Functions throw `ChordSketchError`; each case carries a `reason: String`. They match the error codes of the WebAssembly and Node.js bindings. The message is meant for people and may change between releases.

```swift
do {
    let html = try renderHtml(input: source, options: RenderOptions(config: "{ bad json !!!"))
} catch ChordSketchError.InvalidConfig(let reason) {
    print("Bad config: \(reason)")
}
```

| Case | When |
|---|---|
| `.InvalidArgument` | An argument has a value the call does not accept, such as an unknown diagram orientation |
| `.InvalidConfig` | The `config` option is neither a preset name nor valid RRJSON |
| `.UnknownInstrument` | A diagram function was given an unsupported instrument |
| `.ConversionFailed` | An iReal Pro function could not convert, parse, or render its input |

Parse errors in the ChordPro input are **not** thrown — the renderer is
lenient and leaves a line it cannot read out of the output. The
`…WithWarnings` render functions return each such line as a `parse-error`
warning with its line and column; the other render functions write it to
stderr. Call `validate()` to get the errors without rendering.

## Links

- **Project**: https://github.com/koedame/chordsketch
- **Playground**: https://koedame.github.io/chordsketch/
- **Issues**: https://github.com/koedame/chordsketch/issues

## License

MIT
