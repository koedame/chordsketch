# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Configuration files are opened with the right `O_NOFOLLOW` value on Linux for
  Arm, PowerPC and m68k, on Android and on iOS. Those builds opened a symlink
  that replaced a configuration file between the symlink check and the read.

## [0.12.0] - 2027-01-01

### Changed

- **Breaking: the Rust text, HTML and PDF renderers have one API.** Each crate
  offers `render(input, &RenderOptions)` for ChordPro source and
  `render_songs(&[Song], &RenderOptions)` for parsed songs, and both return the
  output with its warnings. `RenderOptions` holds the transposition, the
  configuration and the image folders. The HTML crate keeps `render_body`,
  `render_songs_body` and `css` for pages of your own. The `render_song*`,
  `*_with_transpose`, `*_with_warnings`, `try_render` and
  `render_songs_with_image_dirs` functions and the `MAX_WARNINGS` re-exports
  are removed. `render` now draws every song of the source, leaves out a line
  it cannot parse and reports it as a warning instead of returning a parse
  error, and prints nothing to standard error. The CLI and the bindings behave
  as before. See the
  [v0.12 migration guide](docs/migration/v0.12.md#one-api-for-the-renderers).
- **Breaking: `{define}` follows the ChordPro specification for `keys`,
  `display`, `format` and `diagram`.** `keys` values are semitones above the
  root of the chord (`{define: Am keys 0 3 7}` shows A, C and E), not numbers
  counted from C. `display` and `format` are written without `=`
  (`{define: Am display "A minor"}`). `{define: … diagram off}` hides the
  diagram of that chord. The React renderer looks up and plays a chord by its
  name, not by its `display` text. In Rust, `Song::keyboard_defines` returns
  MIDI note numbers, `ChordDefinition` has a `diagram` field, and
  `diagram_pitches` honours `keys` and `diagram off`; JSON documents carry
  `diagram` on chord definitions and `diagramsOff` on the song. See the
  [v0.12 migration guide](docs/migration/v0.12.md#chord-definitions).
- **Breaking: Rust types that can grow are `#[non_exhaustive]`.** The public
  enums and structs of the Rust crates that can gain variants or fields are
  now `#[non_exhaustive]`, so that adding one after 1.0.0 is not a breaking
  change: a `match` needs a `_` arm, a struct pattern needs `..`, and structs
  are built with constructors and then assigned to instead of being written
  as struct literals. Sets that are complete by definition, such as `Note`,
  `Accidental` and the key modes, can still be matched exhaustively. `KeyboardVoicing::new`,
  `DirectiveValueKind::name` / `values` and `SpanKind::name` are new.
- **Breaking: fields that could contradict each other or hold invalid values
  are private.** `chordsketch_chordpro::ast::Chord` (`name`, `detail`) and
  `LyricsSegment` (`text`, `spans`) are read through methods;
  `LyricsSegment::with_spans` takes the chord and the spans and derives the
  text. `chordsketch_ireal::ChordRoot` and `TimeSignature` are read through
  methods, and `ChordRoot::natural` returns `Option`.
  `chordsketch_chordpro::config::Delegate::ALL` is a slice. The bindings and
  the CLI behave as before. The
  [v0.12 migration guide](docs/migration/v0.12.md#types-that-can-grow-are-non_exhaustive)
  lists what to change.
- **Breaking: `#` comments are no longer printed.** A line starting with `#`
  is a note in the source. It parses to the new `ast::Line::SourceComment`
  (`{"kind":"sourceComment","text":…}` in the JSON AST) instead of
  `Line::Comment`, and text, HTML, PDF and the React preview leave it out.
  Formatting and editing keep it. Use `{comment}` for a line that should
  appear. See
  [the v0.12 migration guide](docs/migration/v0.12.md#source-comments).
- **Breaking: only chord names are read as chords.** `parse_chord` returns
  `None` when part of the text is not chord notation, so `[Coda]`, `[Fine]`
  or `[D.C. al Coda]` are no longer transposed to `[Doda]` or `[Gine]`, and
  get no chord diagram. `C-7` and `Cminor` read as minor, `C^7` as a major
  seventh, and `ConE` and `C on E` as a chord over a bass note. See
  [the migration guide](docs/migration/v0.12.md#what-counts-as-a-chord).
- **Breaking: `format_chordpro` changes less.** It capitalizes only the root
  and bass letters of a chord (`[cminor]` becomes `[Cminor]`, not `[Cm]`),
  rewrites only the name of a directive, keeps unknown directive names as
  written, and leaves the content of tab, grid, textblock and the other
  verbatim sections untouched.
- **Breaking: the MusicXML functions report what they drop.**
  `musicxml::to_musicxml` returns `ConversionOutput<String>` and
  `musicxml::from_musicxml` returns `ConversionOutput<Song>`. `chordsketch
  convert` prints the warnings, and `--to musicxml` rejects a file that holds
  several songs instead of merging them. A MusicXML `composer` creator is now
  read as `{composer}` instead of the artist, and `{artist}` is written as an
  `artist` creator. See the
  [v0.12 migration guide](docs/migration/v0.12.md#musicxml-results-carry-warnings).
- **Breaking: an iReal bar can change the time signature.**
  `chordsketch_ireal::Bar` has a `time_signature` field, and `IrealSong`'s
  `time_signature` is now the one the chart opens with instead of the last one
  in it. The chart SVG, `<IrealBarGrid>`, the iReal editor grid and the
  playground chart now draw each change at the bar where it happens. See the
  [v0.12 migration guide](docs/migration/v0.12.md#time-changes-in-ireal-charts).
- **Breaking: chord diagram data changed with the diagram fixes below.**
  `DiagramData::from_raw*` returns `None` for a shape past fret 24 instead of
  clamping it, `DiagramData::fingers` holds a letter finger as its ASCII code
  (`chord_diagram::finger_label` gives the text), and the `raw` of a definition
  that copies a chord it cannot resolve starts with `copy <source>`.
- **Breaking: warnings have a kind and a position.** Every warning list that
  held plain strings now holds records with a `kind` name, a `message` and,
  when the warning belongs to one place in the source, a `line` and a
  `column`. This covers `RenderResult::warnings`, the config and RRJSON
  parsers, the converters, the `*_with_warnings` functions and the
  conversion results of the npm, Python, Swift, Kotlin and Ruby packages,
  and `ConversionWithWarnings`, whose entries are no longer
  `"<kind>: <message>"` strings. `chordsketch_convert::ConversionWarning`
  and `chordsketch_convert::WarningKind` are replaced by
  `chordsketch_chordpro::warning::{Warning, WarningKind}`. To carry the
  position, `ast::Directive` and `ast::LyricsSegment` have a `position`
  field, and `DirectiveKind::Image` now holds a `Box<ImageAttributes>`. The kind names are
  the same everywhere. `--warnings-json` adds `kind`, `line` and `column`, and
  the warnings of the MCP server's `validate_chordpro` are objects. The
  [v0.12 migration guide](docs/migration/v0.12.md#warnings) shows the change
  for each surface.
- **Breaking: configuration keys that changed nothing are removed.** The
  built-in defaults and the configuration guide listed keys that no renderer
  read: `settings.columns`, `settings.suppress_empty_chords`,
  `settings.lyrics_only`, `keys.force-common`, `keys.flats`, `pdf.papersize`,
  `pdf.theme`, `pdf.fonts`, `pdf.spacing`, `pdf.chorus`, `pdf.columns.gap`,
  `html.styles`, `chords.show`, `chords.capo.show`, `metadata.separator`,
  `instrument.description`, `tuning` and `diagrams.strings`. Setting one still
  does nothing, so output does not change. A song that overrides an `html.`,
  `chords.`, `metadata.` or `tuning` key with `{+config.…}` now gets a warning.
- **Breaking: selectors are applied by every renderer and by the React
  preview.** Only the CLI applied them, and only when an instrument or user
  was configured. Text, HTML and PDF output from the CLI and from every
  package, the AST that `@chordsketch/wasm` and `useChordproAst` return, and
  the iReal Pro and MusicXML conversions now follow ChordPro: the instrument
  is `guitar` unless configured, so `{comment-piano: …}` or a
  `{start_of_chorus-piano}` section no longer appears by default; `!`
  reverses a selector; a selector may name a metadata item of the song; and
  `{+config.instrument.type: …}` in a song selects its directives. A section
  name with a hyphen, such as `{start_of_pre-chorus}`, reads as a selector and
  is now left out; write it with an underscore. See
  [the v0.12 migration guide](docs/migration/v0.12.md#selectors).
  The capo control reads and rewrites `{capo-guitar}` as well, and chords are
  not edited in place when a selector can bring a capo into effect.
- **Breaking: `SelectorContext` takes the song's metadata.**
  `SelectorContext::matches` and `matches_directive` have a `&Metadata`
  argument, `from_config` gives `guitar` when no instrument is set, and
  `filter_song` returns a song with the same number of lines, in which ignored
  lines are empty source comments, kept directives have no selector, and the
  metadata is that of the kept directives only.
  `selector::apply_selectors` filters a song the way the renderers do.
- **Breaking: functions that returned a `String` error return a type.**
  `Config::preset_or_inline` returns `ConfigError` (new `Inline` variant),
  `PlainTextImporter::with_thresholds` returns the new `ThresholdError`, and
  `chordsketch_convert::strings::chordpro_text_to_irealb` and
  `irealb_to_chordpro_text` return `ConversionError` (new `IrealParse`
  variant). The messages are unchanged, also in the bindings. See
  [the migration guide](docs/migration/v0.12.md#errors-are-types).
- **Breaking: `diagrams.instrument` is now `instrument.type`.** One key sets
  the instrument, for chord diagrams as well as for selectors. The old name is
  no longer read. See
  [the v0.12 migration guide](docs/migration/v0.12.md#configuration).
- **Breaking: `--instrument` and the instrument presets change the chord
  diagrams.** `{diagrams}` without an instrument now draws `instrument.type`,
  so `--instrument ukulele` and `-c ukulele` draw ukulele diagrams (they drew
  guitar diagrams before). `{diagrams: guitar}` and other named instruments
  are unaffected.
- **Breaking: text and PDF output show the song information.** `{artist}`,
  `{composer}`, `{lyricist}`, `{arranger}`, `{capo}`, `{duration}`, `{album}`,
  `{year}` and `{copyright}` appeared only in the HTML header; text and PDF
  output now print them under the subtitles, one line each (`[Capo: 2]` in
  text, `Capo: 2` in PDF). The output of a song that sets any of them has new
  lines, also through the bindings. With `{capo}`, the `Key:` line stays the
  key of the chord shapes shown, as before. See
  [the migration note](docs/migration/v0.12.md#song-information-in-text-and-pdf-output).
- **Breaking: the Rust crates no longer publish their internals, and every
  item has one path.** `chordsketch-chordpro`, `chordsketch-ireal`,
  `chordsketch-render-ireal`, `chordsketch-convert` and `chordsketch-mcp`
  make implementation modules private: among them the lexer and `Parser`, the
  helpers only the renderers use, the page layout of the iReal chart, the
  `Converter` trait, and everything in `chordsketch-mcp` except `serve_stdio`
  and `ServeError`. Items that stay public but were reachable by two paths now
  have only one (for example `chordsketch_chordpro::parse`, not
  `chordsketch_chordpro::parser::parse`). `ToJson` and `FromJson` can no
  longer be implemented outside their crate. The `#[doc(hidden)]` `internal`
  modules are not public API. This change does not affect the bindings or the
  CLI. The
  [v0.12 migration guide](docs/migration/v0.12.md#rust-api) lists every name
  that moved or was removed.
- **Breaking: the CLI rejects what it used to ignore.** Each of these exited 0,
  or did something other than what was asked, and is now an error; see
  [the migration guide](docs/migration/v0.12.md#command-line) for what to
  change.
  - With iReal Pro input: `--format`, `--transpose`, `--config`, `--define`,
    `--no-default-configs`, `--instrument` and `--warnings-json` (exit 2), and
    iReal Pro and ChordPro inputs in one run (exit 2). `fmt` and `convert`
    reject iReal Pro input (exit 65).
  - `fmt` and `convert --to musicxml` reject a file with a parse error (exit
    65), and `convert --to musicxml` rejects a file with more than one song.
  - `--from` cannot be combined with `convert --to`.
  - `-o` with an extension that names another kind of output, such as
    `-o song.pdf` without `--format pdf`, is an error (exit 2). `-o -` is
    stdout; it used to write a file named `-`.
  - `--instrument` accepts `guitar`, `ukulele`, `uke`, `charango`, `piano`,
    `keyboard` and `keys`.
  - `settings.transpose` must be a whole number (exit 2 from `--define`, 78
    from a config file).
  - A subcommand given after options (`-o out.cho convert song.txt`) and
    `--completions` combined with other arguments are errors (exit 2).
- **Breaking: several iReal Pro charts are one SVG document.** A collection,
  or several inputs, used to be written as several `<svg>` roots one after
  another, which is not XML. The charts are now nested inside one outer
  `<svg>`, stacked top to bottom. A single chart is unchanged.
- **Breaking: the MCP tools reject arguments they do not have.** A misspelt
  argument such as `tranpose` was dropped and the call succeeded without it.
- **Breaking: `chordsketch-lsp` exits 2 on an unknown argument** (previously
  1), as the CLI does.
- **The parse-to-AST result carries sounding keys and chorus recalls on the
  lines they belong to** (breaking for `@chordsketch/wasm` and
  `@chordsketch/react`). A `{key}` directive line has `soundingKey` when its key
  sounds different from what is written, and a `{chorus}` line has `recall` when
  the replayed chorus differs from the definition. The
  `transposedKeyDirectives` field of `parseChordproWithWarnings` is removed, as
  are the `transposedKey` and `transposedKeyDirectives` options of
  `renderChordproAst`. See [the migration note](docs/migration/v0.12.md).

- **Breaking: more font, size and colour directives change the output.** HTML
  now applies the `tab`, `grid`, `chorus`, `label` and `title` directives, and
  PDF applies their size and colour as well as `{textcolour}` and
  `{chordcolour}`; before, HTML applied only `text` and `chord`, and PDF only
  `{textsize}` and `{chordsize}`. In HTML and PDF, comments now take the style
  of the lines around them. In the React components, grid sections take the
  `grid` style, a chorus style wins over `{text…}` on the chorus lines, and a
  section heading and chorus box take the style in force where the section
  starts. A song without these directives renders as before. Font names are
  not applied in PDF, and header, footer and table-of-contents directives are
  not applied anywhere;
  [known deviations](docs/known-deviations.md#font-size-and-colour-directives)
  has the full table.
- **Breaking: the React, Vue and Svelte packages share one public shape.**
  `useChordRender`, `useChordDiagram` and `useChordDiagramPitches` in
  `@chordsketch/react` take `(input, options, loader)` like their Vue and
  Svelte counterparts, and `useChordRender` with `format: 'html'` returns the
  body fragment instead of a complete HTML document. `PdfExport` and
  `usePdfExport` moved from the Vue and Svelte package roots to
  `@chordsketch/vue/pdf` and `@chordsketch/svelte/pdf`. Several React
  component props were renamed (`onSourceChange`, `defaultSource`,
  `wasmLoader`, `pdfFilename`, `showUrl` / `showBars` / `showPreview`). All
  three packages now export `TRANSPOSE_MIN`, `TRANSPOSE_MAX`,
  `TRANSPOSE_DEFAULT_MIN` and `TRANSPOSE_DEFAULT_MAX`. The `defines` of chord
  diagram components and hooks are `{ name, raw }` records instead of
  `[name, raw]` pairs, and the packages need `@chordsketch/wasm` of the same
  release: they no longer fall back to older function names. The
  [v0.12 migration guide](docs/migration/v0.12.md#react-vue-and-svelte-packages)
  shows each change.
- **Breaking: `version` is a function in `@chordsketch/chordpro-lite` and
  `@chordsketch/react-ui`.** Call `version()`, as in the other packages.
- **Breaking: the MusicXML converter moved into `chordsketch-convert`.** The
  `chordsketch-convert-musicxml` crate is no longer published; use
  `chordsketch_convert::musicxml` for `from_musicxml`, `to_musicxml`,
  `ImportError` and `MAX_INPUT_BYTES`. The functions behave as before, and the
  `chordsketch` command is unchanged. See
  [the migration guide](docs/migration/v0.12.md).
- **Breaking: `ConversionError::NotImplemented` is removed.** No conversion
  ever returned it.
- **Breaking: the WebAssembly, Node.js and UniFFI bindings report errors the
  same way.** A rejected call carries one of four codes: `InvalidArgument`,
  `InvalidConfig`, `UnknownInstrument`, `ConversionFailed`. See
  [the migration note](docs/migration/v0.12.md#binding-errors).
  - WebAssembly throws an `Error` with a `code` property instead of a string.
  - Node.js sets `err.code` to these codes; `InvalidArg` and `GenericFailure`
    are gone.
  - In the Python, Ruby, Swift and Kotlin bindings an unsupported instrument is
    `UnknownInstrument` (was `InvalidConfig`), `NoSongsFound` is removed (it was
    never raised), `InvalidArgument` is new, and `diagram_pitches` can raise.
- **Breaking: bindings reject values they used to ignore or round.** An unknown
  diagram orientation, an unknown render-option key, and a `transpose` that is
  not a whole number in `-128..=127` are errors. Node.js used to truncate `2.7`
  to `2` and turn `NaN` into `0`, and its stylesheet function did not check
  `transpose`. `diagramPitches` throws for an unsupported instrument
  instead of returning no value.
- **Breaking: `@chordsketch/wasm` returns `null` for "no value"** from
  `chordPitches`, `diagramPitches`, `chordStaffNotes`, `keyScalePitches` and
  `keyTonicTriad` (was `undefined`), and its `.d.ts` types options and results
  instead of declaring `any`.
- **Breaking: the GitHub Action no longer installs `latest` by default.** The
  `version` input now defaults to the action's own major (`v0`): the newest
  release of that major. A workflow that pins the action by tag will not move
  to the next major CLI. Until 1.0.0, `v0` covers every 0.x release. `version`
  accepts a major such as `v0`, an exact tag, or `latest` to follow every
  release, and any other value now fails the step before anything is
  downloaded.
- **Breaking: every binding has the same function names and options.** The
  WebAssembly, Node.js, Python, Ruby, Swift and Kotlin packages differ only in
  the naming convention of the language (`renderHtml` / `render_html`).
  Options are one optional last argument, and the `…WithOptions`,
  `…AndOptions`, `…WithDefines`, `…WithOrientation` and `…Compact` functions
  are gone, as are the `parse_and_render_*` functions and
  `render_html_css_with_config_json`. Render options are `{ config, transpose }`,
  chord diagram options are `{ defines, orientation, compact }`, and a
  `{define}` voicing is `{ name, raw }`. Node.js and the Python, Ruby, Swift
  and Kotlin packages gain `parseChordpro`, `parseChordproWithWarnings`,
  `chordTypography`, `listDirectives`, `directiveValueOptions` and compact
  chord diagrams. The
  [v0.12 migration guide](docs/migration/v0.12.md#function-names-and-options-in-the-bindings)
  lists the old and new names.
- **Breaking: the Kotlin package is `me.koeda.chordsketch`** (was
  `uniffi.chordsketch`). Change the imports; the Maven coordinates stay
  `me.koeda:chordsketch`.
- **Breaking: the bindings exchange versioned JSON documents that keep every
  song.** `parseChordpro`, `parseIrealb` and `chordTypography` return an object
  that starts with `formatVersion`. `parseChordpro` returns `songs`, one per
  `{new_song}` section (they used to be merged into one song), each with its
  own `firstLine` and `transposedKey`; the `transposedKey` next to `ast` in
  `parseChordproWithWarnings` is gone. `parseIrealb` returns every chart of a
  playlist in `songs` with its `name` (only the first chart was returned), and
  `serializeIrealb` takes that document and rejects a missing or unknown
  `formatVersion` with `InvalidArgument`. The section label kinds `chorus`,
  `outro` and `bridge` are gone from the TypeScript types: no document had
  them. The [JSON document format](docs/json-format.md) describes every
  member, and the [v0.12 migration guide](docs/migration/v0.12.md#json-documents)
  lists what to change.
- **Breaking: `@chordsketch/react` renders every song.** `<ChordSheet>`,
  `<ChordProPreview>` and the editors show all `{new_song}` sections,
  separated as the HTML renderer separates them. `useChordproAst` returns the
  ChordPro document and no `transposedKey`, `renderChordproAst` takes that
  document, `useIrealParse` returns `ast` (was `song`) and `useIrealSerialize`
  takes it. `<IrealBarGrid>` and `<IrealProEditor>` edit the first chart of a
  playlist and keep the others.
- **Checked against ChordPro R6.111.1.** The list of recognised directives and
  the saved reference output are now measured against ChordPro R6.111.1
  (previously R6.101.0). No directive that ChordSketch reads was added or
  removed upstream. `docs/known-deviations.md` lists the differences.
- **The Rust crates require each other at exactly their own version.** Each
  published crate now names its sibling crates as `=X.Y.Z` (previously
  `^X.Y.Z`). The crates share helpers that are not public API and may change
  in any release, so a crate is now always built against the siblings from
  its own release. If your `Cargo.toml` names more than one of these crates,
  give them the same version: asking for two different patch versions of them
  may no longer resolve.

### Fixed

- The published playground carries the license texts of what it ships:
  `THIRD_PARTY_LICENSES.txt` and `NOTICE.txt` are part of the site and linked
  from its pages, `font-licenses.txt` names the holders of the fonts inside the
  PDF and PNG export, and the build fails when it bundles an npm package the
  third-party list does not name.
- The top bar of the Vue and Svelte live demos is styled like the rest of the
  playground.
- The bar grid of an iReal Pro chart no longer prints one mark over another.
  Chords sharing a bar move apart and narrow when the bar is too small for
  them, two
  alterations of a chord quality are stacked instead of being joined by a `|`,
  and rows leave room for section labels, ending brackets, music symbols and
  staff text, including a note above a change of time signature. A chart too
  tall for the page is scaled down, to 60% at the least. A raised staff text is now drawn either
  above its row or below it, whichever its raise is nearer to, not at the
  height the raise names. Each chord and staff text in the SVG states its
  width, so a viewer that lacks the fonts the chart was measured with cannot
  run one into the next.
- A repeat, double or final barline in the middle of a row of an iReal Pro
  chart is drawn; only the last one of the row was.
- PNG and PDF export of iReal Pro charts draw their text: title, composer,
  style, chords, time signatures, section and ending labels and staff text
  were all missing. The fonts are built in, Japanese included; see
  [known deviations](docs/known-deviations.md#fonts-of-ireal-chart-png-and-pdf-export)
  for the scripts they do not cover.
- Naming a section Chorus, Outro or Bridge in the iReal Pro editors labels it
  with its first letter, the only part an `irealb://` URL can store;
  `serializeIrealb` rejected the chart.
- An `=` in the chart (a section label, a staff text or a chord) no longer
  produces an iReal Pro URL that reads back without its bars, and
  `serialize_open_protocol` accepts one in the title, composer and style. It
  is written as the full-width `＝`.
- `serializeIrealb` reads `\u` surrogate pairs, which Python's `json.dumps`
  writes for emoji and other characters outside the Basic Multilingual Plane.
- Formatting no longer rewrites lines inside verbatim sections, lowercases
  attribute values such as `label="Intro"`, or lowercases the whole of a
  directive written without a colon (`{soc}Hello{eoc}`, `{t My Song}`).
- A directive value may contain braces (`{comment: Key %{key}, done}`,
  `format="%{root}m7"`); it was cut at the first `}`.
- A verbatim section closes on an end directive with a selector
  (`{eot-guitar}`).
- An indented directive is read as a directive, and whitespace after a
  directive no longer adds an empty lyrics line.
- A line ending in `\` continues on the next line, outside verbatim sections.
- Chords in parentheses or written with `on` are transposed (`[(Am)]`,
  `[C on E]`).
- A configuration file that starts with a byte order mark is read.
- ABC import keeps text annotations such as `^"D.C."` as annotations
  (`[*D.C.]`) instead of chords.
- Plain-text import places chords by display column, so they land on the
  right character over Japanese and other wide text, and with tabs. It no
  longer drops chord lines spaced with ideographic spaces, keeps `(x2)`, bar
  lines and other words on a chord line as annotations, and reads `♯`, `♭`,
  `on` bass notes and `N.C.`.
- MusicXML export no longer changes chords such as `Cm11`, `Cm7b9`, `CmM7`,
  `Cmadd9` or `Caug7` into other chords, and writes the time signature, capo,
  composer and mid-song key and tempo changes. A chord inside a word no longer
  splits the word.
- MusicXML import keeps every chord of a measure without lyrics, applies
  `<degree>` alterations, reads `minor-11th` and double sharps and flats, and
  reads a `none` kind as `N.C.`. Title, composer, key, time, tempo and capo are
  kept in the converted ChordPro.
- Converting ChordPro to iReal Pro no longer turns minor and major-seventh
  chords such as `Cm9`, `Cm6`, `CmM7` or `Cmaj9` into major triads, and reads
  `♯`, `♭` and a lowercase bass note. A chord iReal cannot write is dropped with
  a warning instead of becoming `C`, `N.C.` becomes iReal's no-chord mark, and
  `{key: F# minor}` stays minor.
- A `=` in a title, composer or style no longer makes an `irealb://` URL
  unreadable.
- A time signature change in the middle of a song stays where it is instead of
  replacing the opening time signature.
- `irealbook_serialize` writes a playlist of several charts without a name, or
  with a `=` in its name, so that it reads back with the same charts and name.
- Converting iReal Pro to a ChordPro chart as text keeps the title and composer,
  and a collection of several songs says that only the first one was converted.
- The built-in guitar diagrams of B♭maj7, Bmaj7, D♭maj7 and E♭maj7 (and
  their enharmonic spellings) showed a minor third, so they played a minor
  major seventh.
- A chord name with a part that chord diagrams cannot read no longer draws the
  diagram of the rest. It gets no diagram and an `undrawable-diagram` warning.
  `C-7` and `C^7` draw the minor and major seventh, `C7sus` suspends the third,
  and `♭` / `♯` inside an extension are read like `b` / `#`.
- A `{define}` with frets above the diagram grid no longer has them pulled down
  to the last row, which changed the chord. The diagram starts higher up the
  neck or gets more rows, and a shape past fret 24 gets no diagram and a
  warning.
- `{define}` and `{chord}` now follow `copy` and `copyall`, including copies of
  built-in chords and of earlier definitions.
- Official finger spellings in `{define}` (`x`, `-`, `N` and letters) keep the
  other finger numbers in place, and letters are drawn on the diagram. A `-` in
  `frets` mutes the string.
- A `{define}` without a shape, for example one that only sets a display name,
  no longer removes the chord from the diagrams at the end of the song.
- **Breaking: the PDF renderer of the CLI reads `{image}` files next to the
  song** (changes where relative image paths are looked up). They were looked
  up in the directory the command ran in, so a song rendered from elsewhere
  lost its pictures. Rust callers of the PDF renderer give the directory of
  each song in `RenderOptions::image_dirs`. See
  [the migration note](docs/migration/v0.12.md#images-in-pdf-output).
- **PDF output no longer loses lyrics at the right edge.** Long lyrics, chord
  lines, comments, titles and section labels wrap between words, inside the
  column when `{columns}` is set, and each chord stays above the syllable it
  belongs to.
- **PDF output keeps images in a file with several songs**, shows
  `{image: score.png}` written without `src=`, accepts `scale=50%`, and
  expands tab characters like the text output. An image that cannot be drawn is
  reported as an `unreadable-image` or `rejected-image` warning.
- A character that no PDF font can draw is reported as a `missing-glyph`
  warning instead of disappearing without a word.
- **A block without its end directive no longer swallows the rest of the
  song.** A `{start_of_svg}`, `{start_of_abc}`, `{start_of_ly}` or
  `{start_of_musicxml}` that is never closed is read as ordinary lines, and it
  is reported as an `unclosed-section` warning, as are unclosed `tab`, `grid`
  and `textblock` sections.
- A line with a syntax error no longer disappears from an export without a
  trace. The `*_with_warnings` / `*WithWarnings` render functions of the npm,
  Python, Swift, Kotlin and Ruby packages report it as a `parse-error` warning
  with its line and column, the other render functions print that warning, and
  **Export As…** in the VS Code extension says how many lines are missing.
- **`{transpose}` directives stack** (changes the output of songs that use more
  than one). A later value now adds to the one in force instead of replacing it,
  `{transpose}` without a value goes back to the transposition before the latest
  one instead of to none, and `{transpose: 0}` or an unreadable value changes
  nothing instead of resetting. `{transpose}` also adds to
  `{+config.settings.transpose}` instead of replacing it. This matches the Perl
  reference implementation and the specification's "possibly restoring a
  preceding transposition". See
  [the migration note](docs/migration/v0.12.md).
- **`{transpose: 3f}` and `{transpose: 3s}` transpose the song.** The `f` or `s`
  suffix that the ChordPro specification allows was rejected with a warning and
  the song was not transposed. The value now transposes, and the suffix spells
  the result with flats or sharps (`b`, `♭`, `#`, `♯` and `k` are accepted too).
- **Chord diagrams follow the transposition.** Diagrams from `{diagrams}` showed
  the written chords while the lyrics showed the transposed ones, and a guitar
  or ukulele diagram for `Bb` was titled `A#`.
- **React preview: `{transpose}` in the file is applied.** The parse-to-AST
  entry points ignored `{transpose}` and `+config.settings.transpose`, so only
  the host's `transpose` option moved the chords. While the file itself
  transposes, chords cannot be repositioned from the preview. The `config`
  option now counts there too: `settings.transpose` is applied, and an
  invalid configuration is an error, as in the renderers.
- **`settings.transpose` works in the bindings.** Only the CLI applied it. A
  configuration passed to the npm, WebAssembly, Python, Swift, Kotlin or Ruby
  packages, or to a Rust renderer, now transposes the chords too, on top of the
  `transpose` argument. Code that read the value itself and also passed it as
  `transpose` now transposes twice.
- **A comment with a selector is drawn when the selector matches.**
  `{comment-piano: …}` and the other comment directives with an instrument or
  user suffix never appeared in the CLI output, whatever was selected.
- **`diagrams.frets` applies to the built-in chord shapes.** It changed only
  diagrams of chords the song `{define}`s; `Am`, `C` and the other built-in
  shapes always showed five frets. A value smaller than a shape needs shows as
  many frets as the shape needs.
- **Chords in a grid follow transposition and `{capo}`.** `--transpose`,
  `{transpose}` and `{capo}` moved the chords over the lyrics but left the
  chords inside `{start_of_grid}` as written, in the text, HTML and PDF
  renderers and in `transpose()`. The chords under a `{chorus}` recall that
  holds a grid now move too.
- **Chord diagrams below a song match its chords.** The diagrams were drawn
  for the chords as written, so a transposed or capo song showed diagrams for
  chords that no longer appeared above the lyrics. A chord written `Eb` or
  `Db` also keeps its flat in the diagram title (it was titled `D♯`, `C♯`),
  and the chord diagram functions of the library and the bindings now name a
  diagram as it was asked for.
- **Grid chords are typeset with `♭` and `♯` in every output.** HTML did this
  already; text and PDF printed `b` and `#` in grids.
- **PDF: `♭` and `♯` no longer overlap the next character in Courier text**,
  such as grid rows and tab lines.
- **Annotations are no longer read as chords.** `[*Coda]` was drawn as a chord
  named `*Coda`. The text, HTML, PDF and React outputs now print `Coda`
  without the `*`, never transpose or re-spell it, and draw no diagram for it;
  MusicXML export writes no harmony for it. In the AST and its JSON, an
  annotation keeps `*Coda` in `name` and carries `Coda` in `display`, and
  `Song::used_chord_names` leaves annotations out.
- **A `label` attribute on a section is read as the label.**
  `{start_of_verse: label="V 1"}` was headed `[Verse: label="V 1"]`; it is now
  headed `[Verse: V 1]`, also in `{chorus}` recalls and MusicXML section names.
- **PDF: enlarged text no longer overlaps.** Text made larger with a size
  directive was drawn over the line above it, and over its own chords. A
  `{chorus}` recall now also keeps the directives set inside the chorus.
- **`config` without `transpose` no longer fails in `@chordsketch/wasm`.** A
  property that is present but `undefined`, which is what the React, Vue and
  Svelte components pass when only one of the two is set, was rejected as an
  invalid type. It now selects the default.
- **React: the capo and key helpers read directives the way the parser does.**
  The last `{capo}` wins, the `{capo 2}` and `{meta: capo 2}` forms are read,
  and a directive inside a comment, a lyric line or a verbatim block such as
  `{start_of_tab}` is ignored. Setting the capo rewrites the directive that is
  in effect. The iReal bar-grid section prompt no longer turns a typed `ß`
  into `SS`.
- **Language server: accepting a completion no longer doubles what was
  typed.** In VS Code, completing `{start_of_` wrote
  `{start_of_start_of_chorus`. Each completion now says which text it
  replaces.
- **VS Code: Export As… follows the transposition of the preview.** While a
  song's preview is transposed, the exported HTML, text or PDF is in that
  key. It used to be in the written key.
- **VS Code: changing the capo in the preview keeps edits made since.** If the
  song had been closed and reopened while its preview stayed open, the change
  was written from the old text and dropped the later edits. Only the capo
  lines are rewritten now, and they are found the way the parser reads them.
- **Desktop: the report button on the error screen opens the issue form.** It
  did nothing before.
- **Vue and Svelte: `<ChordSheet>` and the preview of `<ChordTextarea>` follow
  the format their output was rendered in.** `useChordRender` now also returns
  `outputFormat`, the format of `output`.
- **Ruby: `rescue Chordsketch::ChordSketchError` now catches the errors of the
  gem.** The generated error classes did not belong to it, so that clause
  caught none of them.
- **MusicXML: minor keys no longer shift by three sharps or flats.** The
  `<fifths>` value of a minor key was read and written as the position of the
  tonic on the circle of fifths. MusicXML defines it as "the number of flats
  or sharps in a traditional key signature", so A minor is 0 and C minor is
  -3. Importing a score from another program now gives `Am` for fifths 0 and
  `Cm` for fifths -3 (it gave `Cm` for fifths 0 before), and
  exporting `{key: Am}` writes fifths 0 (it wrote 3, which other programs
  show as F♯ minor). Major keys are unchanged. This changes the output for
  every minor key: a MusicXML file written by an earlier version is read as a
  different key by this version. Export such songs again from the ChordPro
  source; see [the migration note](docs/migration/v0.12.md#musicxml-files-written-before-the-minor-key-fix).

- **CLI: iReal Pro input from a pipe is recognised.** `/dev/stdin` and other
  inputs that can be read only once were treated as ChordPro.
- **CLI: `| head` no longer ends in `error: Broken pipe`.** A reader that
  closes stdout early is not a failure.
- **CLI: converting several files keeps them apart.** When a file did not end
  in a newline, `convert` put `{new_song}` on the same line as its last text.

- **HTML output: `{columns}` inside a section keeps the page intact.** The
  column block was opened inside the section and closed after it, so the tags
  did not nest and everything after the section fell out of the columns or
  into the wrong one. The section is now continued inside the new columns,
  without repeating its heading. A section that is never closed ends with the
  song, and an `{end_of_...}` with no open section writes nothing.
- **PDF output: `{columns}` in the middle of a page no longer overlaps text.**
  The second and later columns started at the top of the page, next to the
  title, and the text after `{columns: 1}` was drawn over the first column.
  Every column now starts where `{columns}` appears, and the text after a
  column layout continues below its longest column.
- **The Zed extension can be installed as a dev extension.** Building it from
  a checkout failed because Cargo took it for a member of the repository's
  workspace, and `extension.toml` named a placeholder where the grammar's
  commit belongs.

## [0.11.0] - 2026-12-23

### Changed

- **Text output: chord names above the lyrics use `♭` and `♯`.** The chord
  line of the plain-text output now spells accidentals with the musical
  symbols (`B♭ E♭ F♯m7♭5`) instead of ASCII `b` and `#` (`Bb Eb F#m7b5`),
  matching the `[Key: ...]` line and the HTML output. Column alignment with
  the lyrics is unchanged. Anything that parses the chord line of the text
  output for `b` / `#` needs to accept the new symbols.
- **PDF output: chord names above the lyrics use `♭` and `♯`.** The chord
  line of the PDF now spells accidentals with the musical symbols, like the
  text and HTML output, and the `Key:` line and chord diagram titles show
  them instead of a blank. The symbols come from two small embedded fonts
  (about 3.6 KB each, regular and bold), so a song with accidentals but no
  CJK, Greek or Cyrillic text no longer embeds the 6.5 MB CJK font and its
  PDF drops from about 6.5 MB to a few KB.

### Fixed

- **MusicXML import: a document with millions of elements or attributes no
  longer exhausts memory.** The 50 MiB input limit still let a file of 13
  million empty elements expand into a tree of about 2 GB, and a file of
  millions of attributes into several hundred MB. The importer now rejects a
  document with more than 2,000,000 elements and attributes together with an
  error (`XML node count limit of 2000000 (elements and attributes)
  exceeded`). Real scores of up to roughly 30–40 MiB are unaffected.
- **PDF output: CJK, Greek and Cyrillic text was drawn with the wrong
  glyphs.** The text was written with glyph indices where the embedded
  CID-keyed font expects CIDs, so PDF viewers showed unrelated
  characters in place of the lyrics and titles. The text is now written
  with the CIDs, and copying or searching the text of the PDF is unchanged.
- **Transposing chords written with `♭` and `♯`.** A root or bass note
  followed by `♭` or `♯` (`[D♭]`, `[C♯m]`, `[E♭/G]`) is now read as a flat or
  sharp, so it transposes like `Db`, `C#m` and `Eb/G`. Previously the symbol was
  kept as an extension and the result was a malformed name such as `D#♭`.
  Tensions like the `♭9` in `C7♭9` are unchanged.
- **Chords with a `6/9` were not transposed.** The slash in `[C6/9]` was read
  as the start of a bass note, so the chord was not recognised and stayed in
  the original key. A slash between two digits is now part of the extension
  (`C6/9` up a semitone is `C#6/9`), and `[C6/9/E]` keeps `E` as the bass.
  Plain-text chord lines, the iReal export and the iReal import read these
  chords the same way.
- **PDF output: text after bold text overlapped it.** Bold text and chord
  names were measured with the widths of the regular font, which are
  narrower. They are now measured with the bold font's own widths.
- **Language server: diagnostics, completion and hover agree on line numbers
  in a file whose lines end in a bare CR.** Completion and hover used a line
  splitter that ignores a bare CR, so they pointed at different lines than
  the diagnostics. All three now count lines the same way; columns are
  unchanged.
- **Text output: chords drifted away from lyrics that contain a tab.** A
  tab was measured as zero columns, but a terminal advances it to the next
  multiple of 8, so every chord after a tab sat left of its lyrics. Tabs in
  lyrics are now expanded to spaces at 8-column tab stops before the width is
  measured, so each chord stays above the lyrics it belongs to.
- **HTML output: markup in an `{start_of_svg}` section could escape the
  section.** An unclosed `<title>` outside an `<svg>` element hid the rest
  of the page, and a leading `</svg>` let elements such as `<a>` become
  part of the page. Only an `<svg>` element and what is inside it is
  written now, every end tag closes an element written before, and
  elements left open are closed at the end of the section.
- **A file that starts with a UTF-8 byte order mark lost its first
  directive.** Files saved by editors such as Windows Notepad begin with
  U+FEFF, which made the first line a lyrics line. It is now skipped.
- **Inline markup with many unclosed `<span ` tags took time quadratic in
  its length** (about a minute for 200 000 of them).
- **`chordsketch fmt` could make a directive unreadable.** A name or value
  ending in `\` lost the space after it, so the backslash escaped the
  closing brace. It also replaced a symbolic link with a regular file and
  left the linked file unformatted; the file the link points to is now
  formatted.
- **`chordsketch` rendered nothing for piped input.** `chordsketch
  /dev/stdin` and `chordsketch <(...)` read the input once to detect the
  format and then found it empty. Only regular files are inspected now.
- **`chordsketch --from ireal` truncated the `-o` file when every input
  failed.** The file is left as it was, as the ChordPro path already did.
- **Errors in the second and later songs of a `{new_song}` file reported
  the wrong line**, counted from the start of the song instead of the
  file.
- **PDF output: an interlaced PNG was embedded scrambled.** It is now left
  out, like the other PNG forms the renderer cannot read.
- **MusicXML import: a `<fifths>` value near the `i32` limit overflowed.**

### Security

- **Text output: terminal control characters in a song are replaced.** A
  song file could put ESC, BEL or C1 control characters (title and clipboard
  escape sequences, reset, CSI) into the plain-text output and have them
  reach the terminal that printed it. Every control character other than tab
  and newline is now replaced with U+FFFD, and column alignment is measured
  after the replacement.
- **`serde_json` is updated to 1.0.157**, which fixes RUSTSEC-2026-0649,
  RUSTSEC-2026-0650 and RUSTSEC-2026-0659 reported against 1.0.154.

## [0.10.0] - 2026-12-08

See the [v0.10 migration guide](docs/migration/v0.10.md) for the steps the
breaking changes need.

### Changed

- **Claude Code plugin: renamed from `chordsketch` to `koedame`.** The
  plugin is now installed as `koedame@chordsketch` (the marketplace is
  still `chordsketch`), and its skill appears as `koedame:chordpro`, in line
  with the other plugins koedame publishes. To switch, uninstall the old one
  and install the new one:
  `/plugin uninstall chordsketch@chordsketch`, then
  `/plugin install koedame@chordsketch`.
- **Every release asset is now listed in `checksums.txt` and attested.**
  The npm tarballs and the XCFramework were missing from `checksums.txt`
  and nothing carried an attestation. The release workflow now regenerates
  `checksums.txt` over all assets and attests them with build provenance;
  see "Verifying a download" in the README.
- **Before 1.0, only the newest version of each package is installable.**
  Once a release is published, `yank-old-versions.yml` yanks every older
  version of the workspace crates on crates.io and deprecates every older
  version of the npm packages. Existing lockfiles keep working; a new
  install just no longer picks an older version, which may carry a
  vulnerability a later version fixed. Both marks can be undone
  (`cargo yank --undo`, `npm deprecate <package>@<version> ""`).
- **VS Code extension: `chordsketch.lsp.path` is now machine-scoped.** The
  setting is read only from user (or remote) settings and is ignored in
  workspace and folder settings. If you set it in a workspace
  `settings.json`, move it to your user settings.
- **Breaking: external notation tools are off by default.** ABC, Lilypond
  and MusicXML sections are no longer handed to abc2svg, Lilypond or
  MuseScore just because the tool is installed: `delegates.abc2svg`,
  `delegates.lilypond` and `delegates.musescore` now default to `false`, and
  only `true` enables a tool (`null` no longer means "auto-detect"). Turn one
  on with `--define delegates.abc2svg=true`, a `--config` file, the user or
  system config, or the configuration a library caller passes; a project
  config, a song-specific config, or a `{+config...}` directive in a song
  still cannot. These tools execute code that can be embedded in the
  notation, so enable them only for song files you trust. The Explorer /
  Quick Look previews and `chordsketch mcp` never run them, whatever the
  configuration. Anyone who relied on auto-detection needs to set the key
  to `true`.
- **Breaking: ABC content passed to abc2svg keeps only known layout
  directives.** Stylesheet directives (`%%...` and `I:...` lines) outside a
  fixed allowlist of layout, spacing, font and score-structure directives
  are removed before abc2svg runs, together with the body of any block they
  open. Previously only a few named directives were removed.
- **Lilypond is invoked without `-dsafe`.** Lilypond 2.23.12 removed its
  safe mode and treats the flag as a fatal error, so every Lilypond section
  fell back to plain text on current Lilypond releases. There is no
  replacement sandbox: Lilypond content runs with your privileges, which is
  why the delegate is off unless you enable it for trusted files.

- **Breaking: the CLI exits with a different code for each kind of
  failure** instead of `1` for all of them, so a script can tell a bad song
  from a missing file: `2` invalid command line (now also a malformed
  `--define` and several inputs to `convert --to musicxml`), `65` invalid
  input (a parse error, an oversized or non-UTF-8 input, an undetectable
  `convert` format), `66` input file missing or unreadable, `73` output
  file cannot be written, `74` stdin / stdout I/O error, `78` bad
  `--config` file, and for `chordsketch mcp` `76` failed handshake and
  `70` server failure. `1` now only means `fmt --check` found a file to
  format. With several failures the code is that of the first one
  reported. Scripts that test for failure with `!= 0` are unaffected;
  scripts that test for `== 1` need updating. The full table is in the
  [CLI README](crates/cli/README.md#exit-codes).
- **The minimum supported Rust version is now 1.89** (was 1.88).
  `cargo install chordsketch` without `--locked` did not build on Rust 1.88:
  Cargo picks the newest `uuid` 1.x, and `uuid` 1.29 requires Rust 1.89. The
  declared floor now matches what a plain install needs. Pre-1.0, an MSRV
  raise ships in a `0.x` release rather than waiting for `1.0.0`.
  Consumers on Rust 1.88 stay on the previous release and install it with
  `--locked`.

### Fixed

- **`tree-sitter-chordpro` gives a CRLF file the same tree as an LF file.**
  The carriage return of each line ending used to reach the tree as a
  stray `content_line` holding a `lyrics` node of just `\r`, after every
  directive and delegate block, and it was part of every comment and of
  the last `lyrics` of a line. The grammar now leaves the `\r` out of
  `lyrics`, `chord_name` and comments, and a corpus file with CRLF input
  keeps this covered.
- **PDF output: PNG images with transparency are painted correctly.** An
  RGBA or gray + alpha PNG came out as its alpha mask instead of the
  picture (the page referenced the soft-mask object rather than the image),
  so the image looked like a grey silhouette or was invisible in every PDF
  viewer. Indexed PNGs with a `tRNS` chunk and gray / RGB PNGs with a
  transparent color are now transparent too, and indexed PNGs stored with
  the Sub, Average or Paeth filter no longer decode with a wrong pixel
  size. The alpha mask built for an indexed PNG with a `tRNS` chunk is held
  to the same 256 MiB decode limit as the image data; an image over the
  limit is skipped like any other image the decoder refuses.
- **The npm packages that inline Lucide icons ship its license.**
  `@chordsketch/react`, `@chordsketch/react-ui`, `@chordsketch/vue` and
  `@chordsketch/svelte` draw the `chevrons-up-down` caret in their
  stylesheets from Lucide (ISC, with the Feather-derived icons under MIT),
  and the tarballs did not carry the notice. Each now includes
  `LICENSE-LUCIDE.txt`.
- **Transposing a minor-key song now spells the key and its chords as
  F♯m / C♯m / G♯m** instead of the 9-, 8- and 7-flat keys `Gbm` / `Dbm` /
  `Abm`. The key spelling table is now mode-aware (`Bbm` and `Ebm` keep
  their flat spelling), and every renderer and binding that decides the
  flat / sharp side of a transposed key follows it.

### Security

- **`libz-sys` 1.1.33** clears RUSTSEC-2026-0544. It moves the bundled zlib
  from 1.3.2 to 1.4.
- **`url` 2.5.9** clears RUSTSEC-2026-0592.
- **`cookie` 0.18.3** clears RUSTSEC-2026-0594.
- **`dompurify` 3.5.0** clears GHSA-qm7q-q8h9-jg8q (a `SAFE_FOR_TEMPLATES`
  bypass). It is used only at build time by the documentation renderer,
  which does not enable that option.
- **`cross-spawn`, `minimatch`, `glob` and `ws`** are raised to their patched
  releases in the VS Code extension, Vue, playground and lint lockfiles,
  clearing GHSA-ghv9-86vm-4v8m, GHSA-cf2h-pxjq-68xw, GHSA-c859-jr93-m5j4,
  GHSA-hqmv-qgp3-jx75, GHSA-qxr8-q827-836c and GHSA-37g9-w4hg-h9qr.

## [0.9.1] - 2026-11-16

### Changed

- **Only the newest release of the CLI (`v*`) and of the desktop app
  (`desktop-v*`) stays on the GitHub Releases page** while the version is
  0.x, so nobody installs an older version that carries a fixed
  vulnerability. Older releases and their downloads are removed when a new
  release is published; the git tags remain.
- **The container images now run on Distroless** (`ghcr.io/koedame/chordsketch`
  and the `Dockerfile` build). The image no longer contains a shell or a
  package manager, and the process runs as the `nonroot` user (uid 65532
  instead of 1000). `docker run` with the CLI as the entrypoint works as
  before; `--entrypoint sh` no longer does.

### Fixed

- **`{define}` with an unquoted `display=` or `format=` value that follows
  whitespace no longer panics** on a multi-byte character; the attribute is
  removed from the definition at the right position.
- **HTML output of a `{start_of_svg}` section that holds many comments no
  longer slows down with the number of comments**; the section is scanned
  once.

### Security

- **The desktop app uses `tauri-plugin-updater` 2.14.1, which moves `zip`
  to 9.1.3**, clearing GHSA-m665-v7pm-7grj, GHSA-q7v9-x93c-xqv3,
  GHSA-8hxf-qr8p-62x4 and RUSTSEC-2026-0367/0368/0369. `zip` is reached only
  through the updater (Windows ZIP update bundles). The update pulls the
  Tauri 2.12 line, so building `chordsketch-desktop` from source now needs
  Rust 1.90; the rest of the workspace keeps its 1.88 floor.
- **The VS Code extension bundles `minimatch` 11**, clearing
  GHSA-g3hv-75wg-m249 (globpart amplification during preprocessing).
- **The MCP server uses `rmcp` 3.9.0**, clearing RUSTSEC-2026-0457 (OAuth
  client SSRF filter) and RUSTSEC-2026-0462 (unbounded Streamable HTTP
  response buffering). `chordsketch-mcp` serves over stdio only, so neither
  code path was reachable from the shipped binary.
- **`rustix` 1.1.6** clears RUSTSEC-2026-0486. `rustix` comes in through
  `tempfile`, which does not call the affected xattr functions.
- **`libz-sys` 1.1.31** clears RUSTSEC-2026-0418, which logged the full
  build environment from the zlib probe when building from source.

## [0.9.0] - 2026-10-26

### Added

- **Chord diagrams for the charango** from the WebAssembly, Node.js and UniFFI
  bindings and the MCP server: `chordDiagramSvg` / `chord_diagram_svg` and
  `diagramPitches` / `diagram_pitches` accept `"charango"` next to `"guitar"`,
  `"ukulele"` and `"piano"`, and the React, Vue and Svelte `instrument` types
  include it. The core already drew and sounded charango voicings; the
  entry points were the only place that refused the name.
- **`{diagrams: charango}`** selects the charango for the song's chord diagram
  list in the text, HTML and PDF output and the React renderer, next to
  `{diagrams: guitar}`, `{diagrams: ukulele}` and `{diagrams: piano}`. The
  value used to be unrecognised and fell back to the default instrument.

### Changed

- **Raw SVG in the HTML output is rewritten through an allowlist.** `{start_of_svg}`
  sections and the SVG returned by abc2svg, LilyPond and MuseScore keep only SVG
  drawing elements and attributes. `<style>` elements, HTML elements (forms,
  images, links outside SVG) and links to other documents are removed, `href`
  keeps only `#fragment` targets, and character references in attribute values
  are decoded before the value is checked.

### Fixed

- **`{textsize: NaN}` (and the other size directives) is ignored like any
  non-numeric size** instead of reaching the HTML as `font-size: NaN;` and the
  PDF as a NaN font size, and the React renderer drops a non-numeric size the
  same way.
- **A fractional size such as `{textsize: 12.5}` gets its `pt` unit in the HTML
  renderer** (and in the React renderer); it was emitted as the invalid
  unitless `font-size: 12.5;`.

- **`convertIrealbToChordproText` returns the text renderer's warnings** (Node.js,
  WebAssembly and UniFFI bindings). They were printed to stderr
  and never reached the caller.
- **`chordsketch convert --warnings-json`** now emits the "format could not be
  detected" warning as JSONL like the render mode does.
- **A song's `{+config.settings.wraplines}` override reaches the HTML
  document's embedded CSS**, and **a song's `{+config.pdf.margins.top}` override
  moves the first page of that song in a multi-song PDF** (it was applied only
  from the second page on, and the previous song's margin leaked onto the next
  song's first page).
- **`{define}`'s `display` name titles the diagrams `{diagrams}` draws** in the
  text, HTML and PDF renderers, for fretted and keyboard instruments.
- **`@chordsketch/node` declares `renderHtmlCssWithOptions`,
  `chordDiagramSvgWithOrientation` and `chordDiagramSvgWithDefinesOrientation`**
  in `index.d.ts`; a test now fails when an exported function has no
  declaration.
- Song-level config override warnings now stop at the same cap as every other
  renderer warning.

### Changed

- **The WebAssembly and Node.js bindings report an invalid `config` as
  `invalid config: not a known preset and not valid RRJSON: …`**, the wording
  the UniFFI bindings already used (it was `invalid config (not a known preset
  and not valid RRJSON): …`).
- **`chordsketch-chordpro` exposes `song_walk`**, the transpose, chorus-recall and
  notation-block bookkeeping the text, HTML and PDF renderers share
  (`SongTranspose`, `ChorusTracker`, `NotationSkip`, `replay_chorus_body`).
  Rendered output is unchanged.
- Every public function that returns a `Result` or an `Option` carries
  `#[must_use]`; CI checks it with `scripts/check-must-use.py`.
- **The CLI refuses ChordPro input over 10 MiB up front** (`input exceeds the
  10 MiB limit`), from a file and from stdin, instead of reading up to 50 MiB
  and then failing in the parser with a parse error — the parser has always
  refused a source over 10 MiB. This covers rendering and `fmt` (which used to
  accept up to 50 MiB); `convert` still reads up to 50 MiB, the MusicXML
  converter's own limit, which is now exported as
  `chordsketch_convert_musicxml::MAX_INPUT_BYTES` instead of being copied into
  the CLI. The desktop app, its Explorer preview and the MCP server already used
  10 MiB, and now read it from one constant.

### Removed

- **ChordSketch is no longer published to CocoaPods.** CocoaPods trunk
  becomes read-only on 2026-12-02, and the 0.8.0 push was rejected by it.
  Use the Swift package. Version 0.7.0 stays on trunk.

## [0.8.0] - 2026-10-05

### Changed

- **The playground, docs site, and design-system reference pages serve their
  own web fonts instead of fetching Inter, JetBrains Mono, Noto Sans JP,
  Roboto, Source Serif 4 and Bravura Text from Google Fonts / jsDelivr.**
  Opening any of those pages no longer sends the visitor's IP address to a
  third party. The kitchen-sink ChordPro sample's `{image}` directive now
  points at the bundled logo instead of `raw.githubusercontent.com`. The
  README's new Privacy section lists every network connection ChordSketch
  itself makes, including the desktop app's update check.
- **The README and package descriptions no longer say "100% ChordPro
  compatible".** ChordSketch parses every directive that ChordPro R6.101.0
  recognises except six obsolete ones (`grid`, `g`, `no_grid`, `ng`,
  `titles`, `pagesize`), a new test keeps that list honest, and
  `docs/known-deviations.md` is re-measured against R6.101.0. The output is
  not identical to Perl's, only some configuration keys are implemented, and
  the CLI is not a drop-in replacement for `chordpro`.
- **`NOTICE` credits the iReal Pro de-obfuscation source.** The
  `irealb://` unscramble is a translation of MIT-licensed ireal-reader and
  accompaniser code. `NOTICE`, `THIRD_PARTY_LICENSES.md` and the crate now
  carry the license text and say what changed.
- **Charango chord diagrams are searched out from the chord's tones instead of
  read from a table copied from ChordPro.** The table had been taken from
  ChordPro's `charango.json` under the Artistic License 2.0; it is gone, and
  so is the `Artistic-2.0` in `chordsketch-chordpro`'s license field. The
  shapes for the same chord names differ from before (every one now sounds
  as many of the five strings as the chord allows).
- **`<PdfExport>` and `usePdfExport` moved to `@chordsketch/react/pdf`.**
  The main entry point no longer references `@chordsketch/wasm-export`, so
  Next.js and other bundlers that resolve dynamic imports at build time no
  longer need the optional peer installed for apps that never export a PDF.
  `<RendererPreview>` and `<PreviewToolbar>` take the component through a new
  `pdfExportComponent` prop (forwarded by `<ChordProPreview>` and
  `<ChordProEditor>`); without it `format="pdf"` shows a hint and the Export
  group is hidden. Import `PdfExport` from `@chordsketch/react/pdf` and pass
  it as `pdfExportComponent` to keep the PDF button.

### Added

- **The desktop app can turn off its automatic update check.** Help →
  *Check for Updates Automatically* is a checkbox that stops the check at
  launch and every 24 hours, and the choice is kept between launches. Help →
  *Check for Updates Now* checks once when asked. Neither item appears in the
  Flatpak build, which never checks.
- **The macOS desktop app has a Quick Look extension.** Pressing Space on a
  `.cho`, `.chopro`, `.crd` or `.chordpro` file in Finder shows the rendered
  song. Release bundles are still not signed with a Developer ID, and whether
  macOS loads the ad-hoc signed extension from such a bundle has not been
  verified.
- **A Homebrew formula, `chordsketch-desktop`, builds the desktop app from
  source.** An app compiled on the user's machine is not quarantined, so it
  opens without clearing the flag the downloaded DMG needs. The formula is
  published to the tap on release and turns the app's own update check off.

### Fixed

- **The Swift package installs from Swift Package Manager.** The manifest
  was in `packages/swift/`, where Swift Package Manager does not look, so
  `.package(url: "https://github.com/koedame/chordsketch", from: ...)`, the
  documented way to add it, could not resolve. It is now `Package.swift` at
  the repository root. A tag also pointed at the previous release's
  XCFramework and shipped no Swift bindings; each release now carries the
  XCFramework's checksum and the bindings generated for it. Tags up to
  0.7.0 still cannot be resolved.
- **The CocoaPods pod has the Swift API.** `pod 'ChordSketch'` installed
  only the C module `chordsketchFFI`, so `import ChordSketch` failed and
  `parseAndRenderHtml` and the rest were not there. The pod now builds the
  release tag's Swift sources on top of the XCFramework, which it downloads
  and checks against the checksum the tag pins. Versions up to 0.7.0 on
  CocoaPods still have no Swift API.
- **`<ChordProEditor defaultValue="…">` is a type error instead of an empty
  editor.** The component takes its initial source as `defaultSource`, but
  its props also accepted the div attribute `defaultValue`, which
  type-checked and did nothing. The React embedding guide itself used it,
  along with an iReal Pro URL that did not parse and a Next.js setup that
  failed on every request; every recipe on that page now compiles in the
  test suite and was run in a fresh Vite app and a fresh Next.js app.
- **Every published package carries its licence text, and the licence
  notices say the same thing.** The MIT text was only at the repository
  root, so the crates.io, npm, PyPI and RubyGems packages named a licence
  without including it; each package directory now has a copy, and the
  publish checks fail when a package lacks it. The README, `NOTICE` and
  `TRADEMARK.md` called the AGPL-3.0-only desktop app a future layer or
  pointed at licence files that do not exist. They now list the directories
  per licence: `apps/desktop/`, `packages/playground/` and
  `packages/ui-irealb-editor/` are AGPL-3.0-only (each with its text and a
  `license` field); the rest is MIT. The Homebrew formula that builds the
  desktop app from source declares `AGPL-3.0-only`, `MIT` and `OFL-1.1`
  instead of MIT, `CONTRIBUTING.md` says contributions follow the licence of
  the directory they land in, and `LICENSE` and `NOTICE` name the same
  copyright holder.

## [0.7.0] - 2026-09-17

### Added

- **The desktop app builds as a Flatpak for Flathub** (`io.github.koedame.chordsketch`),
  entirely from source and without network access; `packaging/flatpak/`
  has the manifest, AppStream metadata and build steps. Inside a Flatpak
  the app does not check for updates itself, since Flathub delivers them.
  It is not on Flathub yet.

### Fixed

- **The desktop app shows the editor and the preview side by side again.**
  Nothing styled the window's split, so the two panes stacked vertically and
  a default-sized window showed the preview's title row and nothing else. The
  window now uses the same split layout, with a draggable divider, that the
  browser playground does.
- **ChordPro source is highlighted in the desktop app.** Chord names, the
  directives around them and comments were all rendered in the body colour:
  the highlighter labelled them with one set of class names and the
  stylesheet painted another. The class names and their colours now live
  together, and the colours are the design system's editor palette, the
  same one the browser playground uses. A second bug hid the highlighting
  of everything past the middle of a document, where the query was given a
  range in characters that tree-sitter reads as bytes.
- **`tree-sitter-chordpro` parses the chords inside a verse or a chorus.**
  It read every `{start_of_X}` … `{end_of_X}` as a verbatim delegate block,
  so a whole verse arrived as one opaque `block_content` node and its chords
  were invisible to `queries/highlights.scm`. Only the environments whose
  content really is verbatim — `abc`, `grid`, `ly`, `musicxml`, `svg`,
  `tab`, `textblock`, the list the reference parser uses — are delegate
  blocks now; a verse is a directive followed by ordinary song lines. Editors
  reading `queries/folds.scm` fold those delegate blocks as before, and no
  longer fold a verse, which is no longer a single node.
- **VS Code and the JetBrains IDEs highlight the right sections as
  verbatim.** The TextMate grammar decided by exclusion — every section
  except `verse`, `chorus`, `bridge`, `grid` and `tab` was a verbatim
  block — so a custom section such as `{start_of_outro}` lost its chord
  colouring, while `{start_of_tab}` and `{start_of_grid}`, whose content
  really is verbatim, had theirs parsed as chords. The grammar now names
  the seven environments the parser in `crates/chordpro` treats as
  verbatim (`abc`, `grid`, `ly`, `musicxml`, `svg`, `tab`, `textblock`),
  and recognises forms it never matched at all: the `sot` / `sog`
  aliases and a label on either the start or the end directive
  (`{start_of_tab: Solo}` and `{end_of_tab: Solo}` both stay verbatim
  and close the section, matching `is_verbatim_end_ahead`, which only
  inspects the directive's name token).
- **Every function the Python package documents can be imported.**
  `import chordsketch` exposed only 14 of the 36 bindings; the
  `*_with_warnings` variants, `parse_and_render_html_body`,
  `render_html_css`, the chord-diagram and pitch helpers, and the
  `StaffNote` / `ChordDefine` / `ValidationError` types raised
  `AttributeError`. The package now re-exports everything the generated
  bindings declare, so new functions no longer need a second list.
- **The desktop app finishes starting up.** Its permissions did not allow
  building the menu bar, so every launch showed "ChordSketch failed to
  start", with no menu bar, no unsaved marker in the window title and no
  prompt before closing with unsaved changes.
- **`tree-sitter-chordpro` no longer declares a Node entry point it does
  not ship.** Its `main` and `types` pointed at `bindings/node`, which
  was never in the package, so `require('tree-sitter-chordpro')` threw
  for every published version. The package is grammar source — `src/`
  and `queries/` for editors and the tree-sitter CLI — and now says so.
- **npm no longer rewrites the `package.json` of the published packages.**
  `repository.url` is in npm's canonical `git+https://…` form in every
  published package; npm had been normalising it at publish time.
- **The `@chordsketch/node` platform packages ship a README** pointing at
  the package to install instead.
- **`me.koeda:chordsketch` loads its native library.** Every published jar
  carried the libraries under `jni-linux-x86-64/` and the like, where JNA
  does not look, so the bindings could not find `chordsketch_ffi` without
  a manual `jna.library.path`. They are now at `linux-x86-64/`,
  `darwin-aarch64/`, … .
- **The VS Code extension no longer ships its source maps**; the
  `.vscodeignore` rule only matched the top level.
- **The winget manifests download the 0.6.0 zip.** They were bumped to
  0.6.0 but still pointed at the 0.5.0 archive and its checksum.
- **The CocoaPods podspec inlines its MIT licence text.** It named a
  `LICENSE` file the XCFramework zip does not contain.

### Security

- **The desktop app uses `rustls` 0.23.45**, clearing RUSTSEC-2026-0285
  (TLS 1.3 handshake messages accepted across encryption level
  boundaries). `rustls` is reached only through `tauri` and
  `tauri-plugin-updater`, so `chordsketch-desktop` is the only affected
  artefact. Lockfile-only update within the existing semver range, which
  also moves `rustls-webpki` to 0.103.15.

### Changed

- **Every pull request now proves every published package can still be
  published** — crates, npm packages, the VS Code extension, the Python
  wheel, the gem, the Maven artifact, the container image, the release
  archives and the Homebrew, Scoop, Chocolatey, AUR, Snap, CocoaPods,
  Swift, winget, MacPorts, nixpkgs, JetBrains and desktop-updater
  manifests — the required `Publishable` check builds,
  packs and dry-runs each one, fails on any publish-tool warning, and
  checks size limits, metadata, entry points and contents; the release
  preflight runs the same checks
  ([ADR-0070](docs/adr/0070-publishability-is-checked-on-every-pull-request.md),
  [`docs/publishing-requirements.md`](docs/publishing-requirements.md)).
  `Cargo.lock` no longer pins the yanked `fastrand` 2.4.0.
- **The AUR `chordsketch` package builds from source**, and the prebuilt
  binary moves to a new `chordsketch-bin` package, as the AUR submission
  guidelines ask
  ([ADR-0071](docs/adr/0071-aur-ships-a-source-package-and-a-bin-package.md)).
- **`@chordsketch/react`, `@chordsketch/react-ui`, `@chordsketch/vue`,
  `@chordsketch/svelte` and `@chordsketch/chordpro-lite` now carry the
  workspace version and are published with every release**, depending on
  the `@chordsketch/wasm` of that same release. They had versioned on their
  own: npm served `@chordsketch/react` 0.4.0, which still depended on
  `@chordsketch/wasm` 0.5, and the other four at 0.1.0. They jump to this
  release's version
  ([ADR-0073](docs/adr/0073-packages-built-on-the-engine-release-with-it.md)).

## [0.6.0] - 2026-09-14

### Added

- **`@chordsketch/chordpro-lite@0.1.0` — dependency-free ChordPro
  helpers.** `detectFormat` (ChordPro / `irealb://` / neither),
  `extractLyrics` (the sung words with chord and directive scaffolding
  removed) and `extractPreview` (the opening chord and lyric lines,
  capped by `maxLines` / `maxChordsPerLine` / `maxLyricChars`) — the
  three ChordPro questions that are pure string work, answered with no
  dependencies at all so a server, an edge runtime, a build script or a
  CLI wrapper can sniff and index charts and load the engine only when
  it actually renders one. No `@chordsketch/wasm*` anywhere in the
  dependency graph, asserted by `tests/no-wasm-dep.test.ts` as in
  ADR-0029. The value-less directive names `detectFormat` recognises are
  generated from a new `BARE_DIRECTIVE_NAMES` in the
  [ADR-0028](docs/adr/0028-shared-directive-catalog.md) directive
  catalog by `scripts/generate-bare-directives.py`, and the unfiltered
  `directive-catalog-sync` CI job fails on drift, so the sniffer cannot
  fall behind the parser
  ([ADR-0060](docs/adr/0060-wasm-free-chordpro-text-helpers-package.md)).

- **`chordsketch mcp` — a Model Context Protocol server.** An AI
  assistant that speaks MCP can now render, parse, validate, format
  and draw diagrams from ChordPro charts by calling tools instead of
  shelling out and scraping output. Six tools ship: `render_chordpro`
  (text / HTML, with transpose), `parse_chordpro` (one syntax tree per
  song as JSON — the one operation the command line has no path for),
  `validate_chordpro` (parse errors with positions, plus semantic
  warnings), `format_chordpro`, `chord_diagram_svg` (guitar / ukulele
  / piano) and `list_directives`. The server rides the existing binary
  rather than a new package, so every install channel and the Docker
  image serve it: point a client at `{"command": "chordsketch",
  "args": ["mcp"]}`. It has no filesystem and no network access —
  every tool takes the song's source as a string. PDF and iReal Pro
  are deliberately not exposed; the CLI keeps those
  ([ADR-0063](docs/adr/0063-mcp-server-is-a-cli-subcommand.md),
  [docs/sdk/tasks/mcp.md](docs/sdk/tasks/mcp.md)).

- **Live demo pages for the Vue and Svelte bindings.** The playground
  now serves `/chordsketch/vue/` and `/chordsketch/svelte/` — one
  editable page per UI package, mounting that package's
  `<ChordTextarea>` and `<Transpose>` against the same WebAssembly
  engine the ChordPro playground uses. Both are linked from the
  playground landing page and from their recipe page under
  `docs/sdk/tasks/`; React's live surface stays the ChordPro
  playground. They are also the only browser coverage either binding
  has had — `tests-e2e/framework-demos.spec.ts` asserts on every PR
  that each one boots the real wasm module, renders, re-renders from
  typed input, and re-renders on transpose. Closes the
  `examples/docs-site/` request in #2046 without a second site
  ([ADR-0053](docs/adr/0053-framework-demos-live-in-the-playground.md)).

- **`@chordsketch/svelte@0.1.0` — Svelte 5 bindings for the ChordPro
  surface.** `<ChordSheet>`, `<ChordTextarea>`, `<ChordDiagram>`,
  `<Transpose>` and `<PdfExport>`, plus the `useChordRender` /
  `useChordDiagram` / `usePdfExport` / `useTranspose` /
  `useDebounced` rune helpers behind them, with the same prop names,
  defaults and class vocabulary as `@chordsketch/react`. Svelte 5.0+
  is a peer dependency (the components are written with runes);
  `@chordsketch/wasm-export` is an optional peer used only by
  `<PdfExport>`. `<ChordSheet format="html">` renders the
  static-output HTML surface (`render_html_body`) and injects
  `render_html_css` rewritten so every rule is scoped to the
  component's own wrapper, leaving the host page untouched. Ships as
  preprocessed `.svelte` sources plus generated declarations via
  `svelte-package`; CSS at `@chordsketch/svelte/styles.css`;
  published manually per
  [ADR-0008](docs/adr/0008-npm-publishing-is-local.md).

- **`@chordsketch/vue@0.1.0` — Vue 3 bindings for the ChordPro
  surface.** `<ChordSheet>`, `<ChordTextarea>`, `<ChordDiagram>`,
  `<Transpose>` and `<PdfExport>`, plus the `useChordRender` /
  `useChordDiagram` / `usePdfExport` / `useTranspose` /
  `useDebounced` composables behind them, with the same prop names,
  defaults and class vocabulary as `@chordsketch/react`. Vue 3.3+ is a
  peer dependency; `@chordsketch/wasm-export` is an optional peer used
  only by `<PdfExport>`. `<ChordSheet format="html">` renders the
  static-output HTML surface (`render_html_body`) and injects
  `render_html_css` rewritten so every rule is scoped to the
  component's own wrapper, leaving the host page untouched. Dual ESM +
  CJS build via tsup; CSS at `@chordsketch/vue/styles.css`; published
  manually per [ADR-0008](docs/adr/0008-npm-publishing-is-local.md).

- **Docs site: "Embed in a Vue app" recipe page**
  (`/chordsketch/docs/embed-vue/`). Eight copy-paste recipes for
  `@chordsketch/vue` in the same order as the React page — editor
  drop-in, read-only sheet, custom layout, transposition, PDF export,
  chord diagrams, `useChordRender`, and SSR / Nuxt — plus an explicit
  table of the React surfaces (iReal Pro, the AST walker and the
  interaction props built on it) that have no Vue counterpart. Vue
  SFC fences are syntax-highlighted at build time like every other
  language in the corpus.

- **Docs site: "Embed in a Svelte app" recipe page**
  (`/chordsketch/docs/embed-svelte/`). The same eight recipes in the
  same order as the React and Vue pages, written in Svelte idiom —
  snippets instead of render-prop fallbacks, `bind:value` /
  `bind:transpose` instead of change callbacks, getter-taking rune
  helpers — plus the SvelteKit SSR notes and an explicit table of the
  React surfaces (iReal Pro, the AST walker and the interaction props
  built on it) that have no Svelte counterpart. `.svelte` fences are
  syntax-highlighted at build time like every other language in the
  corpus.

- **`@chordsketch/react-ui@0.1.0`** — wasm-free React design-system
  primitives: `Button`, `Card`, `Badge`/`Pill`, and form controls
  (`Input`/`Textarea`/`Select`/`Checkbox`/`Radio`/`Switch`/`Segmented`/
  `Field`), each a thin composition over the canonical class vocabulary
  in `design-system/DESIGN.md` §6. The package carries no
  `@chordsketch/wasm*` dependency (enforced by
  `tests/no-wasm-dep.test.ts`), so an app shell that only needs the
  visual language does not pull in the WebAssembly engine. It later
  gained the chrome and layout vocabulary too — `.topnav`, `.sidenav`,
  the `.pane`/`.pane-head`/`.pane-body` frame, and `.stack` with its
  gap modifiers — generated from the same design-system reference
  pages instead of being hand-copied by each consumer. (#2590, #2852)
- **Claude Code plugin** — install `chordsketch@chordsketch` from the
  repository's own marketplace (`/plugin marketplace add
  koedame/chordsketch`) to drive the CLI from natural language
  ("render this as a PDF", "put it a whole step up", "is this chart
  broken?"). Ships a `SKILL.md` with the command for each task plus an
  on-demand CLI flag reference and wasm AST reference. (#2847)
- Tree-sitter ChordPro grammar: added `queries/folds.scm` /
  `queries/indents.scm` (fold the `{start_of_X}`…`{end_of_X}` delegate
  blocks; pin flat line constructs to column 0), satisfying
  nvim-treesitter's highlight/indent/fold submission trio, and a
  `queries/helix/highlights.scm` translating the existing highlight
  queries into Helix's own capture vocabulary — `docs/editors.md` §
  Helix now points at it instead of the nvim-flavoured file.
  (#2791, #2811)
- Windows Explorer preview handler for ChordPro files
  (`.cho`/`.chopro`/`.crd`/`.chordpro`): an in-process COM server
  (`chordsketch-preview-handler`) that Explorer loads into
  `prevhost.exe`, rendering through `chordsketch-render-html` and
  displaying it via a WebView2 (`wry`) control — the same preview as
  the desktop app, `chordsketch --format html`, and the browser
  playground. Ships inside the Windows desktop installer; both the
  per-user `.exe` and the per-machine MSI register it declaratively,
  with no administrator rights needed for the per-user install. (#2827)
- Chord editor: explicit, unambiguous chord-extension notation
  (ADR-0037). The flat suffix palette is replaced by orthogonal
  triad-quality / seventh / tension controls that compose only
  explicit suffixes (`G7(13)`, `G7(9,11,13)`, `Cadd9`, `C7(9)`) —
  never bare stacks or seventh-less parens. Ambiguous notation already
  in a chart is still parsed and rendered unchanged for ChordPro/Perl
  compatibility, but every render surface (text/HTML/PDF/React) now
  emits a validation warning pointing at the explicit spelling, via
  the new tone-preserving `suggest_canonical_chord` API. (#2708)
- ChordPro chord-editor footer: a five-line treble staff beneath the
  "Editing chord" header shows the selected chord's constituent notes,
  spelled diatonically from the chord's structure (e.g. `Ebm7` → `Eb
  Gb Bb Db`; `Cdim7`'s seventh as a double-flat `B`) and drawn with
  real Bravura SMuFL glyph outlines (clef, accidentals, noteheads)
  rather than hand-rolled shapes. It reflects the song key in effect
  at the selected chord's position — honouring mid-song modulation —
  drawing that key's signature and rendering each notehead relative to
  it (in-key tones drop their inline accidental, out-of-key tones gain
  one). The staff paints in the primary ink rather than the muted
  secondary tone it inherited by accident. Backed by the new
  `chord_staff_notes` core export (wasm/napi/ffi) and the
  `useChordStaff` hook / `<ChordStaff>` component.
  (#2696, #2700, #2704, #2709)
- Chord diagrams are now clickable when chord-audio is enabled:
  clicking a diagram (standalone, inline, hover, or in the
  end-of-song grid) sounds the chord, sharing the click/keyboard
  activation and pulse affordance with the chord-name click-to-play.
  It auditions the diagram's own voicing — the actual fretted pitches
  for guitar/ukulele or the highlighted keys for the keyboard diagram
  — rather than the generic name-derived voicing, via a new
  `chord_diagram::diagram_pitches` core export (wasm/napi/ffi
  bindings) and `useChordDiagramPitches`, falling back gracefully on
  older wasm bundles. (#2687, #2737)
- Every chord type in the ChordPro editor's chord-type palette now
  renders a valid, playable diagram on every supported instrument
  (guitar/ukulele/charango/keyboard). A new `voicing_synth` module
  derives a fretboard or keyboard voicing from a chord's tones as the
  final fallback after `{define}` directives and the curated voicing
  tables, bounded to a hand a player can actually fret (guitar/
  ukulele/charango voicings cap at four fingers, with an index-barre
  credit, inside a four-fret window — dense extended/altered chords
  drop droppable tones rather than synthesising an unfrettable shape).
  LSP hover now shares the same coverage via the same lookup path.
  (#2656, #2672)
- Audible metronome for the `{tempo}` chip: clicking the whole chip
  (not just an icon) toggles a Web Audio metronome at the directive's
  BPM, with the animated glyph's pendulum swing, a BPM-synced
  blinking beat dot, and the chip's frame colour all pulsing in sync
  via a shared `metronomePeriodSeconds`/CSS helper so the animations
  cannot drift apart; the beat dot later moved from an eased fade to
  a crisp on/off snap. Degrades to a static glyph under SSR or
  without Web Audio, and respects `prefers-reduced-motion`.
  (#2612, #2613, #2623, #2643)
- Chord diagrams now label the fret-number axis across their full
  visible window — the absolute fret number pressed at each cell
  (e.g. open position reads `1 2 3 4 5`, not `0 1 2 3…`), on both the
  regular SVG/PDF diagrams and the compact inline/hover diagrams
  (using a smaller dedicated font and wider gutter), replacing the
  legacy single base-fret label. (#2605, #2617, #2619)
- Structured slash-bass note picker — a `None` chip plus the seven
  note letters and natural/sharp/flat accidentals — added to the
  ChordPro chord-editor footer's Bass control and, matching it, to
  the iReal Pro bar popover (both the React and vanilla
  `@chordsketch/ui-irealb-editor` editors). The free-form `/ Bass`
  field stays available as an escape hatch for a bass note outside
  A–G. (#2717, #2826)
- `@chordsketch/react`: a selected chord in the preview can now be
  repositioned one lyric character at a time without a precise drag.
  Clicking a chord reveals left/right nudge buttons; ArrowLeft/
  ArrowRight move the focused chord, Enter/Space select it, and
  Escape or an outside click clears the selection — the
  touch-friendly complement to the existing drag-and-drop reposition.
  (#2615)
- Docs site code fences (`/chordsketch/docs/*`) are now
  syntax-highlighted at build time via Shiki instead of shipping as
  plain white-on-dark text, covering bash/json/kotlin/python/ruby/
  rust/shell/swift/tsx/typescript plus ChordPro fences (via the
  in-repo TextMate grammar also used by the VS Code, Zed and
  JetBrains editor integrations). Adds zero runtime JS; an unknown
  fence language degrades to plain escaped text. (#2571)
- README now documents the MacPorts install path (`sudo port install
  chordsketch`, accepted into `macports-ports` as
  `textproc/chordsketch`) alongside Homebrew. (#2809)

### Fixed

- **Every playground route scores 100 for accessibility.** Lighthouse
  measured `/chordsketch/chordpro/` at 91, `/chordsketch/irealpro/` at
  95 and each docs recipe page at 95 before this change; all seven
  deployed routes are at 100 after it. Six distinct defects:

  - *Small copy painted with the tertiary ink.* `--cs-text-tertiary`
    (`#8A8790`) is 3.53:1 on white and 3.38:1 on the canvas, under the
    4.5:1 WCAG 1.4.3 asks of text below 18.66px. The pane-head meta
    caption, the sample-picker and iReal Pro toolbar eyebrows, the
    URL-card and inspector labels, the CodeMirror line-number gutter,
    the chord-editor eyebrow and the inline `{key}` / `{tempo}` chip
    labels now use `--cs-text-secondary` (5.80:1 / 5.55:1). The token
    keeps its value and is documented as a non-text tone —
    separators, borders and disabled controls still use it
    ([ADR-0054](docs/adr/0054-tertiary-ink-is-not-a-body-text-tone.md)).
  - *The preview toolbar's labels were muted with `opacity: 0.7`*,
    compositing `--cs-text-secondary` down to 3.03:1 against the
    toolbar. They now name the tone instead of thinning it.
  - *Docs code fences used a theme built for a different surface.* The
    build strips the Shiki theme's own background so the code surface
    is `--cs-ink-1000`, but `github-dark`'s palette assumes `#24292E`
    and paints comments `#6A737D` — 4.11:1 on ours. The theme is now
    `github-dark-default`, designed for a `#0D1117` surface, whose
    lowest token colour over the docs corpus is 6.43:1
    ([ADR-0055](docs/adr/0055-docs-shiki-theme-matches-the-code-surface.md)).
  - *`role="status"` on the status bar's `<footer>`* is not a role
    ARIA in HTML allows there. The polite live region now rides on the
    global `aria-live` attribute, and the element keeps its
    `contentinfo` landmark.
  - *The CodeMirror editing surface had no accessible name.* Its
    `contenteditable` div carries `role="textbox"`, and
    `aria-placeholder` does not name a control; `<ChordSourceArea>`
    gained an `ariaLabel` prop, defaulting to "ChordPro source".
  - *Three buttons named themselves after their action, not their
    visible text*, failing WCAG 2.5.3 (Label in Name). The chord-audio
    toggle drops its redundant `aria-label` so the visible "Chord
    audio" is its name; the `{key}` and `{tempo}` chips lead with the
    text on screen. The tempo chip's separating space also moved out
    of `.meta-inline__marking` and into its parent, matching
    `chordsketch-render-html` — a leading space inside the child span
    is trimmed out of the computed visible label, which made
    "80 BPM (Andante)" read as "80 BPM(Andante)".

  `tests-e2e/accessibility.spec.ts` now runs axe-core — the engine
  behind Lighthouse's accessibility category — against all seven
  routes on every PR, so the class fails CI instead of waiting for the
  next manual audit.

- **Docs sidebar and outline labels meet the WCAG contrast floor.**
  `.docs-nav-group-label` and `.docs-outline-label` were painted with
  `--cs-text-tertiary`, 3.38:1 against the docs canvas and below the
  4.5:1 minimum WCAG 1.4.3 sets for text that size — the one
  accessibility failure Lighthouse reports against the deployed docs
  route. Both now use `--cs-text-secondary` (5.55:1). Same defect and
  same fix as the playground toolbar labels below.

- **Playground toolbar labels meet the WCAG contrast floor.** The
  eyebrow label beside each toolbar control (`.tool-group .label`) was
  painted with `--cs-text-tertiary`, 3.53:1 against the white toolbar
  and below the 4.5:1 minimum WCAG 1.4.3 sets for text that size — the
  one accessibility failure Lighthouse reported against every
  playground route. It now uses `--cs-text-secondary` (5.8:1), which
  still reads as de-emphasised next to the control it labels.

- `@chordsketch/react`'s wasm-backed hooks and components now load
  correctly under Node, SSR and `jsdom`. Every one of the twelve call
  sites that lazily import a `@chordsketch/wasm` /
  `@chordsketch/wasm-export` module — `useChordRender`,
  `useChordDiagram`, `useChordDiagramPitches`, `useChordStaff`,
  `useChordproAst`, `useIrealParse`, `useIrealRender`,
  `useIrealSerialize`, `usePdfExport`, `usePitchModule` (backing
  `useChordAudio` / `useKeyAudio`), the CodeMirror directive-completion
  catalog, and `<IrealBarGrid>` — called `mod.default()`
  unconditionally after the import resolved. `default` is the init
  function `wasm-pack --target web` (the browser build) exports; the
  `--target nodejs` build is CommonJS that instantiates itself at
  require time and exports no init at all, so under ESM interop
  `default` is the module namespace object instead — calling it threw
  `mod.default is not a function`, which each hook's `try`/`catch`
  turned into a permanent `error` state with no preview ever
  rendering. All twelve sites now route through a shared `initWasm`
  helper (`packages/react/src/wasm-init.ts`) that calls `default` only
  when it is callable, the same guard `@chordsketch/vue` and
  `@chordsketch/svelte` already used in their `loadWasm` helper.

- The `x86_64-unknown-linux-gnu` release archive now runs on
  distributions older than the CI runner. It was the only Linux target
  built natively on `ubuntu-latest` instead of through `cross`, so it
  linked against that runner's glibc 2.39 and died with
  ``version `GLIBC_2.39' not found`` on Ubuntu 22.04, Debian 11 and
  RHEL 8 — after installing successfully. Every Linux target now builds
  through `cross`, putting the gnu archives back on a glibc 2.18 floor,
  and `scripts/check-glibc-floor.py` fails the release build if a future
  archive raises it again. Affects every channel that redistributes the
  gnu tarball (Homebrew, AUR, Flatpak, Snap), not only Homebrew where it
  was reported. See
  [ADR-0046](docs/adr/0046-linux-release-binaries-target-an-old-glibc.md).

- The Linux artifacts of the Node, Ruby and Kotlin bindings now run on
  distributions older than the CI runner, the same defect the release
  archives had. `napi.yml`, `ruby.yml` and `kotlin.yml` built them with
  the runner's own toolchain — natively for x86_64, and through apt's
  `gcc-aarch64-linux-gnu` for aarch64 — so five of the six published
  v0.5.0 Linux binaries require GLIBC_2.39 and fail to load on Ubuntu
  22.04, Debian 11 and Rocky Linux 8: `require('@chordsketch/node')`
  throws ``version `GLIBC_2.39' not found``, and so does the gem's and
  the JAR's native library. Only the Kotlin JAR's aarch64 library, which
  already built through `cross`, was unaffected. The Node addon now
  builds with `--use-napi-cross` (glibc 2.17 sysroot) and the Ruby and
  Kotlin libraries with `cross`, and each workflow runs
  `scripts/check-glibc-floor.py` over its own artifacts before the
  publishing job can start. See
  [ADR-0046](docs/adr/0046-linux-release-binaries-target-an-old-glibc.md).

- The Linux desktop bundles now start on Ubuntu 22.04 and Debian 12 —
  the last channel with the same defect. `desktop-release.yml` built
  them on `ubuntu-latest`, so the `desktop-v0.5.0` `.deb`, `.rpm` and
  `.AppImage` all require GLIBC_2.39: they resolve their dependencies,
  install, and then fail to launch with ``version `GLIBC_2.39' not
  found``. The AppImage carried a second floor besides the executable's,
  because `linuxdeploy` packs the build host's own webkit2gtk, systemd
  and pango libraries (GLIBC_2.38) in beside it. `cross`'s sysroot
  cannot build a Tauri app — it has no webkit2gtk — so both desktop
  matrices pin `ubuntu-22.04` instead, the oldest runner image carrying
  webkit2gtk 4.1, which puts the bundles on a measured glibc 2.35 floor.
  The shared build composite now runs
  `scripts/check-glibc-floor.py --channel desktop` over all three bundle
  formats (the AppImage's bundled libraries included) before they are
  uploaded, on pull requests as well as at tag time. The `.rpm` remains
  Fedora-only: the RHEL family packages webkit2gtk 4.0 exclusively. See
  [ADR-0056](docs/adr/0056-desktop-bundles-target-ubuntu-2204.md).

- Further WCAG 1.4.3 contrast fixes following the accessibility sweep
  above, for sites Lighthouse could not measure (routes it doesn't
  render) or that the sweep deliberately deferred: the toast
  description text (now inherits the toast's foreground colour
  instead of a fixed translucent white), the ChordPro source editor's
  punctuation and comment syntax-highlighting tokens (moved from
  `--cs-text-tertiary` to `--cs-text-secondary`, collapsing the source
  pane's three-tone ramp to two), and the remaining small-text
  tertiary sites that never render on a route Lighthouse crawls
  (`@chordsketch/react`'s capo hint / attribution / meta labels /
  comments / grid glyphs, the CLI's self-contained HTML document, and
  the design-system card/form reference markup).
  (#2838, #2841, #2843)
- Fixed `docker build .` (the from-source Dockerfile) failing to
  compile: its builder stage was pinned to `rust:1.85-bookworm`, below
  the workspace's declared MSRV of 1.88. No workflow built this
  Dockerfile — the published release images come from
  `Dockerfile.release`, which copies a prebuilt binary — so the break
  went undetected. (#2853)
- **Fixed the README's Homebrew install commands failing on Homebrew
  6.x** (`Error: Refusing to load formula koedame/tap/chordsketch from
  untrusted tap koedame/tap`). `HOMEBREW_REQUIRE_TAP_TRUST` defaults to
  true as of Homebrew 6.0.0, so a non-official tap must be explicitly
  trusted before use; installing by fully-qualified name (`brew
  install koedame/tap/chordsketch`) has Homebrew trust only that
  formula/cask automatically, matching Homebrew's own recommendation
  for a one-off install. (#2800)
- Chord-diagram titles now typeset accidentals (`Bb` → `B♭`, `C#` →
  `C♯`) like every other chord-name surface, instead of drawing the
  raw ASCII source text. (#2727)
- **Chord-editor footer polish.** Several small UX fixes to the
  ChordPro chord-editor footer (`<ChordInspector>`, added earlier this
  cycle): dropping editor focus when a chord selection is cleared from
  the preview so the caret stops blinking after deselect; suppressing
  the redundant focus ring on a keyboard-nudged selected chord (the
  crimson "selected" badge already carries the cue); top-aligning the
  footer's control clusters instead of bottom-aligning them; a clear
  disabled style (muted fill/border/text, `title` tooltip) for the
  7th/tension chips that cannot apply to the current chord; and
  relabeling the move control from "lyric position" to "Move chord" /
  "one step" so the visible copy matches its accessible name.
  (#2663, #2664, #2711, #2713, #2716)
- Removed a chord-audio hover background tint that outranked the
  "just played" ringing-chord highlight on specificity, making a
  just-clicked chord look like it had vanished (white text on a light
  background) in chord-audio preview mode. (#2684)
- `@chordsketch/react`'s chord editor now records each chord
  bracket's real UTF-16 source column through the parser → AST → JSON
  pipeline, fixing mis-computed chord columns (and therefore caret/
  selection targeting) across lines containing escaped ChordPro
  specials. (#2682)
- Fixed a transposed multi-`{key}` song in the React preview pairing
  only the song-primary key's "Original → Playing" chip — the wasm
  parse surface serialized its per-directive key map as an ES `Map`,
  which the JSX walker's plain bracket access reads as `undefined`.
  Every JS-object-returning wasm entry point now serializes maps as
  plain objects. (#2629)
- Fixed the `{key}`/`{tempo}`/`{time}` inline metadata chips rendering
  at slightly different heights — the `{tempo}` chip is a `<button>`
  (border-box) while the others are `<span>` (content-box);
  `box-sizing: border-box` is now pinned on the shared chip rule in
  both the React and Rust HTML renderers. (#2625)
- **Playground preview-only view fixes.** The preview pane is now
  genuinely read-only when the editor is unmounted: chord
  drag-and-drop repositioning is disabled (`onChordReposition` is
  gated on split view), and the stale active-line highlight / caret
  marker relayed from the (unmounted) editor no longer leaks into the
  rendered sheet. (#2577, #2604)
- **Fixed a browser-freezing infinite loop** when editing a
  `{start_of_grid}` body line into certain bare-`:` states (e.g. `...
  :|: G7 . | % . :`). The grid-row tokeniser's cell-text fallback
  could advance zero characters and pin its cursor in place; both the
  React JSX walker and the Rust `tokenize_grid_line` now detect a
  no-progress scan and drop the orphan terminator instead of looping
  forever. (#2557)
- Fixed `{key: Dbm}` / `{key: Gbm}` / `{key: Cbm}` (reachable via
  transpose, e.g. `{key: Am}` transposed +4) rendering an empty
  key-signature staff with no accidentals and an `aria-label` that
  still claimed a key — the flat-side enharmonic minor entries were
  missing from the key-signature lookup table on both the Rust HTML
  renderer and the React glyph sister. Backfilled using the
  conventional borrowed-signature mapping (`Dbm` ↔ `C♯m`, `Gbm` ↔
  `F♯m`, `Cbm` ↔ `Bm`). (#2543)
- Fixed TypeScript resolution failures when consuming
  `@chordsketch/react` from a workspace install (pnpm workspace / git
  submodule / `workspace:` protocol): a fresh checkout no longer hits
  `TS7016`/`TS2307` for the not-yet-built `@chordsketch/wasm` type
  declarations, and the optional-peer `@chordsketch/wasm-export`
  import in `use-pdf-export.ts` tolerates the peer resolving or not
  resolving without a stale `@ts-expect-error` breaking the package's
  DTS build. (#2541, #2542)

### Security

- Cleared two RUSTSEC advisories in the desktop dependency graph,
  reached only through `tauri`'s `plist`/`cookie` dependencies
  (`chordsketch-desktop` is the only affected published artefact):
  `time` bumped to 0.3.55, clearing RUSTSEC-2026-0009 (stack-
  exhaustion denial of service); `plist` bumped to 1.10.0, pulling in
  `quick-xml` 0.41 and clearing RUSTSEC-2026-0194/0195 (quadratic
  attribute scanning / unbounded namespace-declaration allocation).
  Both are lockfile-only updates within existing semver ranges.
  (#2822, #2849)

### Changed

- Inline chord diagrams (`{diagrams: inline}`) are now centred on the lyric
  position their chord marks in the React preview (`@chordsketch/react`),
  instead of having their left edge aligned there. A compact diagram is far
  wider than the syllable beneath it (63px against an 18px kana for the
  vertical guitar layout, 136px for the keyboard one), so left-edge alignment
  left the whole diagram hanging to the right of the note it belongs to. Each
  chord cell is shifted half its own width, which paints the diagram over the
  note while leaving every chord-block width and every lyric position exactly
  as they were — the lyric line reads as one continuous run, and the
  per-segment caret / drag positioning is untouched. Because every diagram
  moves by the same fraction of its own width, diagrams cannot collide on any
  instrument. The whole song carries a leading gutter
  (`--cs-inline-diagram-overhang`, default `4.5rem`) for the half-diagram that
  now overhangs the start of its leftmost line, so lyric lines, section
  labels, and comments all shift together and stay aligned; a host that only
  renders fretted diagrams can tighten it. Chord-name (`section`) and `hover`
  output is unchanged. Verified in a real browser by
  `tests-e2e/diagrams-inline-hover.spec.ts`. (#2741,
  [ADR-0051](docs/adr/0051-inline-chord-diagrams-centre-on-the-lyric-position.md))

- `packaging/macports/Portfile`'s `cargo.crates` block is now
  byte-identical to what MacPorts' canonical
  [`cargo2port`](https://ports.macports.org/port/cargo2port/) generates:
  the `{:<28}  {:>8}  {}` column layout, and same-named crates ordered by
  semver precedence rather than lexically (`float-cmp` 0.9.0 before
  0.10.0). `scripts/macports-regen-cargo-crates.py` produces that form,
  so the two generators agree and a MacPorts committer who regenerates
  the block during a version bump gets a diff of the crates that
  changed instead of all 732 lines reshuffled. Crate set, versions and
  checksums are unchanged — this is a formatting and ordering change
  only.

- **The minimum supported Rust version is now 1.88** (was 1.85). The
  `uniffi` 0.31 → 0.32 and `pdf-extract` 0.10 → 0.12 bumps both pull in
  transitive crates that declare a higher floor (`askama` 0.16 requires
  1.88), and neither could compile on 1.85. Pre-1.0, an MSRV raise ships
  in a `0.x` release rather than waiting for `1.0.0` — see
  [ADR-0044](docs/adr/0044-pre-1.0-breaking-changes-are-expected.md).
  Consumers on Rust 1.85–1.87 stay on the previous release.

- The release pipeline fans out through an explicit call graph instead of
  the `release: published` event. `release.yml` now calls `docker.yml`,
  `napi.yml`, `vscode-extension.yml`, `npm-publish.yml`,
  `npm-publish-tree-sitter.yml` and `post-release.yml` as reusable
  workflows once the GitHub Release exists, so a `desktop-v*` release can
  no longer start any of them (it failed five of them on both
  `desktop-v0.4.0` and `desktop-v0.5.0`) and no publish job can be read
  by a verifier before it has run. `vscode-extension.yml` no longer sets
  `continue-on-error`, so a failed extension publish colours the release
  run red instead of reporting success with nine of its ten jobs failed.
  `release-verify.yml` moves to a daily sweep plus manual dispatch,
  because most channels it checks are published by hand after the tag and
  it could never be green at release time. `RELEASE_DISPATCH_TOKEN` is
  retired — it existed only to make the removed event fire. See
  [ADR-0039](docs/adr/0039-release-fan-out-is-an-explicit-call-graph.md),
  which supersedes ADR-0009.

- Modernized the elevation system (`--e-2`/`--e-3`/`--e-overlay` are
  now two-layer key+ambient shadows with a negative spread, softening
  their edges without changing prominence) and added a near-flat,
  border-led `--e-panel` token for large floating panels, so the
  app-shell sidebar no longer borrows the popover-weight `--e-2`
  shadow. Applies across `@chordsketch/react-ui`, `@chordsketch/react`,
  and `@chordsketch/ui-irealb-editor`'s stylesheets; `--e-1` is
  unchanged. (#2745)
- Further tightened the compact (inline/hover) chord-diagram grid
  spacing (string pitch 9→7px, fret pitch 11→9px, shrinking the
  bounding box to match) and the horizontal diagram's title margin (no
  longer reusing the vertical layout's budget for an above-nut glyph
  row it doesn't draw), removing the dead band between the chord name
  and the fretboard in compact horizontal diagrams. (#2722, #2739)
- **Breaking**: `{key}` notation is now lenient on input and canonical
  (spelled-out) on output. `chordsketch_chordpro::parse_key` accepts
  common human key spellings — `G minor` / `G m` / `Gminor` / `G min`,
  `G major` / `Gmajor`, `Cmin`, the church modes — and normalises
  them; every render surface (text/HTML/PDF/React) now prints the
  canonical spelled-out form (`G major` / `G minor`, modal `C dorian`,
  slash-bass `G major/B`) in place of the previous compact `G` / `Gm`.
  A value that isn't a key (or a malformed one) renders verbatim with
  a validation warning on every surface. Supersedes ADR-0033 via
  ADR-0034 (lenient input) and ADR-0035 (spelled-out canonical form).
  (#2667, #2675, #2679)
- Reworked `{start_of_grid}` rendering (`chordpro-jsx`) so bar
  boundaries, label/comment gutters, and barline glyphs line up
  consistently across every row of a section regardless of how the
  source mixes bar counts and barline kinds — sections now lay out as
  a shared 5-column subgrid instead of each row computing its own
  column widths independently. (#2547)

### Added

- Chord diagrams with long names (e.g. `Dmaj7(9,11,13)`) no longer overflow
  the diagram frame. The title is now split into a base name drawn at full
  size plus a smaller column of tensions stacked vertically inside
  parentheses, ordered ascending by scale degree from the bottom up
  (`Dmaj7` with `9` / `11` / `13` stacked low-to-high). Accidental-prefixed
  alterations embedded in the quality are pulled into the same stack, so
  `F#m7b5` renders as `F#m7` with a stacked `b5` — while a flat-root power
  chord like `Bb5` is left untouched. The split is shared by every diagram
  surface — the three SVG sites (vertical / horizontal fretboard + keyboard,
  which flow through to CLI HTML, wasm, React `<ChordDiagram>`, VS Code
  preview, and LSP hover) and the PDF renderer's three sites — via the new
  `chord_diagram::decompose_diagram_title` helper. The ChordPro source is
  unchanged: `[Dmaj7(9,11,13)]` round-trips exactly as before; only the
  diagram title's layout differs. (#2719)
- Chord diagrams now show finger numbers on every generated voicing. The
  renderer already drew the white finger digit inside each fretted dot when
  `fingers` data was present, but the curated voicing tables and the
  algorithmic voicing synthesiser both produced empty finger data, so only
  hand-authored `{define ... fingers ...}` diagrams showed numbers. A shared
  `chord_diagram::assign_fingers` now synthesises a conventional fingering
  from the shape (index-finger barre across the lowest fret, then one finger
  per remaining string in ascending order) for the synthesiser, the curated
  tables, and `{define}` directives that omit an explicit `fingers` list.
  This flows through every diagram surface (CLI HTML, wasm, React
  `<ChordDiagram>`, VS Code preview, LSP hover, and the PDF renderer). (#2701)
- Key audition: clicking the `{key}` chip in the React preview plays the
  key by ear — the movable-do scale "do re mi fa sol la ti do" followed
  by the tonic triad strummed. Major and minor keys are both supported.
  Like the `{tempo}` metronome chip, the `{key}` chip is always
  interactive when Web Audio is available (no toggle) and degrades to a
  static chip under SSR / browsers without `AudioContext`; when a
  transpose is active it auditions the sounding key. Backed by the new
  `keyScalePitches` / `keyTonicTriad` core exports (and their wasm / napi
  / ffi bindings) plus the `useKeyAudio` hook and `<KeySignatureButton>`
  in `@chordsketch/react`. (#2658)
- `@chordsketch/react` v0.4.0: the ChordPro chord editor is now a
  full-width footer that spans the editor + preview, driven by the
  editor caret. The chord under the caret is selected automatically and
  the footer edits it in place (retype root / accidental / quality /
  bass, move one lyric step, remove); when no chord is selected the
  edit-only footer shows a hint. While a chord is selected the preview's
  blinking caret-marker is suppressed so it does not fight the selected-
  chord badge. `<ChordProEditor>` and the playground render the lifted
  footer below the split via the new `useChordEditor` hook;
  `<ChordSheet>` gains a controlled-selection mode (`chordSelection` /
  `onChordSelectionChange`) and keeps its in-pane inspector for
  standalone use. New source helpers `findChordAtCaret`,
  `chordSelectionCaretOffset`, and `partsFromRawName` back the
  caret-driven editing (`applyChordInsert` is also available for the
  future insert-at-caret surface). Source-coordinate editing stays gated
  under an effective transpose / capo (ADR-0023). (#2644, #2646, #2648)
- `@chordsketch/react`: chord audio — an opt-in `chordAudio` flag on
  `<ChordSheet>` / `<RendererPreview>` (and a `<PreviewToolbar>` toggle)
  sounds a chord via the Web Audio API as a quick strum — a "jara-n" roll
  whose voices are staggered low-to-high rather than a simultaneous "ja-n"
  stab — backed by the new `useChordAudio` hook and the `chord_pitches`
  core export. The strum voicing — its roll spread and per-voice envelope —
  is shared with the `{key}` audition's tonic-triad roll via a single
  `scheduleStrummedChord` helper so the two surfaces cannot drift. Audio is
  additive: with editing wired, clicking a chord both plays it and
  selects it for in-place editing, and every panel-driven change
  (retype / move / drag / keyboard nudge) auditions the chord through a
  single shared voice manager — `useChordEditor` owns the instance and
  exposes a `chordAudio` config the host forwards to the preview.
  Degrades gracefully without Web Audio / under SSR and respects
  `prefers-reduced-motion`. The `<PreviewToolbar>` toggle now shows its
  on/off state explicitly — a crimson active fill, a state-aware tooltip,
  and an icon that changes shape with state (a volume-waves glyph when on
  vs. a struck-out muted-speaker glyph when off, so the state reads by
  shape, not colour alone) — so it no longer looks identical whether
  chord audio is enabled or not. (#2650, #2669, #2676, #2728)
- `@chordsketch/react`: a chord click in the preview is now an idempotent
  **select** rather than a toggle — re-clicking the already-selected
  chord keeps it selected (and, with chord audio on, re-auditions it)
  instead of clearing the selection. This removes the conflict where
  "click to hear" fought "click to deselect" on one gesture; a chord
  click can no longer clear the editing target by construction.
  Deselection is now exclusively Escape, click-outside, the inspector ✕,
  or moving the editor caret off the chord. (#2650)
- Horizontal (left-nut) orientation for fretted-instrument chord
  diagrams, alongside the existing vertical layout. Enable via the
  `diagrams.orientation = "horizontal"` config key (honoured by the
  Rust HTML and PDF renderers) or by passing
  `orientation="horizontal"` to `@chordsketch/react`'s
  `<ChordDiagram>` and `chordpro-jsx` walker option. Wasm / NAPI / FFI
  binding surfaces expose the new
  `chord_diagram_svg_with_orientation` and
  `chord_diagram_svg_with_defines_orientation` exports for hosts that
  need orientation control without going through the renderer config.
  Horizontal mode is reader-view only (high pitch on top, matching
  tablature stave order — see
  [ADR-0026](docs/adr/0026-horizontal-chord-diagram-default-string-order.md));
  the player-view layout is not exposed as a knob. ASCII output
  (`render_ascii`) and keyboard diagrams have no orientation knob —
  ASCII is a single line and the keyboard layout is already
  horizontal by nature. (#2572)
- `@chordsketch/react`: `chordDiagramsOrientation` prop on
  `<ChordSheet>` and `<RendererPreview>` forwards the orientation
  through to the auto-emitted diagrams grid, plus a Diagrams group
  in `<PreviewToolbar>` (orientation `<select>` styled to the
  design-system `.select` token set). `<ChordDiagram>` itself surfaces
  the active orientation as a `data-orientation` attribute on its
  wrapper so consumers and tests can observe it without parsing the
  SVG. (#2572)
- `{diagrams: inline}` and `{diagrams: hover}` chordsketch-only modes
  render compact chord diagrams directly above each lyric line rather
  than in the end-of-song diagram grid. `inline` replaces the chord
  name with the compact diagram; `hover` keeps the chord name as text
  and reveals the compact diagram on mouse hover or keyboard focus.
  The compact layout uses a separate geometry (not a CSS `scale()`) to
  keep the chord-name title and glyph text legible at smaller size.
  (#2585)
- Shared directive catalog (`directive_catalog.rs`) powers directive-name
  and directive-value completion in the LSP / VS Code extension and the
  web CodeMirror editor from a single source, replacing the previous
  hand-maintained copies. The catalog is exposed via the wasm
  `listDirectives()` and `directiveValueOptions()` exports so every
  editing surface reads the same list. (#2585)

### Changed

- Tightened the regular (full-size) SVG chord-diagram bounding box
  (`chordsketch_chordpro::chord_diagram`) so it crops to the fretboard
  instead of floating inside a large frame. The 6-string / 5-fret
  vertical diagram shrinks from 120×160 to 73×87px: the empty bottom
  padding (58px) is removed, the over-wide symmetric side margins are
  replaced with a left gutter only as wide as the fret-number axis (35→18px)
  plus a thin right gutter (5px) that just clears the rightmost dot, and
  the fret pitch tightens 14→12px. The fret-number axis stays clear of
  the leftmost string's finger dots while 2-digit (high-position) fret
  numbers still fit the gutter. The horizontal layout tightens the same
  way (140×102 → 93×89px) while keeping its wider-than-tall proportions
  via a dedicated horizontal fret pitch. This flows through every SVG
  consumer (CLI `--format html`, the wasm `chord_diagram_svg` exports,
  `@chordsketch/react`'s `<ChordDiagram>`, the VS Code preview, and the
  LSP hover). The compact inline/hover layout and the keyboard diagram
  are unchanged; the PDF renderer's own diagram geometry is not affected.
- Redesigned the regular (full-size) SVG chord-diagram layout
  (`chordsketch_chordpro::chord_diagram`) for a cleaner, more
  chart-like look. The fretboard grid is now compact (string spacing
  16→10px, fret pitch 20→14px) and centred inside the same bounding
  box with generous margins instead of bleeding to the edges, so the
  finger dots (radius unchanged at 5px) read as bold, prominent
  markers — the standard appearance of a printed chord chart. Open/
  muted glyphs sit closer to the nut (offset 10→7px). The 6-string /
  5-fret frame is preserved at 120×160px with the grid centred under
  the title; the horizontal layout follows the same proportions
  (height 130→102px). This flows through every SVG consumer (CLI
  `--format html`, the wasm `chord_diagram_svg` exports,
  `@chordsketch/react`'s `<ChordDiagram>`, the VS Code preview, and
  the LSP hover). The compact inline/hover layout and the keyboard
  diagram are unchanged; the PDF renderer's own diagram geometry is
  not affected.
- The `@chordsketch/react` Web Audio surface now sounds with more
  musical timbres. `useChordAudio` and `useKeyAudio` voice every pitch
  with a synthesized **piano** timbre (a piano-like `PeriodicWave`
  harmonic spectrum plus a percussive, no-sustain decay envelope) in
  place of the previous `triangle` oscillator, and `useMetronome` ticks
  with a synthesized **woodblock** click (a band-pass-filtered
  white-noise transient layered with a short pitched body) in place of
  the previous `square`-wave beep. The metronome click is uniform on
  every beat — there is no downbeat accent, since the metronome does
  not track beats. All synthesis stays sample-free (no audio assets, no
  new dependency) and shares the page-level `AudioContext`; the pitch
  source of truth stays in the wasm core. (#2668)
- **Breaking**: `{capo: N}` now transposes the rendered chord names
  by `-N` semitones across every rendering surface (text / HTML /
  PDF Rust renderers and the `@chordsketch/react` `chordpro-jsx`
  walker), matching what a guitarist expects when reaching for the
  capo control. The `{capo}` directive itself stays in the AST and
  each renderer's existing capo-annotation behaviour is unchanged.
  Composes with `{transpose}` and the CLI / API transpose offset
  via a new `effective_transpose(file, cli, capo)` helper in
  `chordsketch_chordpro::transpose`; renderers route through this
  helper so the rule lives in one place. See
  [ADR-0023](docs/adr/0023-capo-transposes-displayed-chords.md).
  Consumers that depended on the old "capo is a printed annotation
  only" behaviour will see chord-line output shift; strip the
  `{capo}` directive before rendering, or pass `cli_transpose +
  capo` explicitly, to recover the pre-change output. (#2560)
- `@chordsketch/react`: `<Capo>` and `<Transpose>` switch from
  `− / + / Reset` buttons to a native `<select>` dropdown, styled
  to match the rest of the design-system selects (white surface,
  `--border-strong` hairline, inline chevrons-up-down caret).
  Keyboard and screen-reader support come from the native select;
  the legacy `+ / = / − / _ / 0` wrapper-level shortcuts are
  removed. Options are listed highest-first (`<Transpose>`
  `+6 … -6`, `<Capo>` `12 … 0`). `<Capo>` accepts a new
  `bestPositions` prop that flags ★ on the "easiest capo position"
  options — pair with the new `computeBestCapoPositions` helper.
  `<Transpose>`'s default option range narrows to `±6` (down from
  `±11`); the feature ceiling `TRANSPOSE_MIN` / `TRANSPOSE_MAX`
  remains `±11` and hosts can pass explicit `min` / `max` to
  widen it. **Breaking**: the `resetValue` prop is removed from
  both `<Capo>` and `<Transpose>` — there is no longer a Reset
  button; a controlled `onChange(0)` from the host covers the
  same ergonomics. (#2560)
- `@chordsketch/react`: the `<Capo>` host-supplied `value`
  (controlled mode) and the source-derived `{capo: N}`
  (source-pair mode) are resolved to the nearest rendered
  `<option>` at render time, so an out-of-range or off-grid value
  (e.g. `value=10` with default `max=12`, or an off-step value)
  selects a real option instead of leaving the control showing
  the wrong fret. Same change applied to `<Transpose>`. (#2560)
- `@chordsketch/react`: `<Capo>`'s `aria-describedby` id is now
  generated via React 18's `useId()` instead of `Math.random()`,
  so server-rendered hosts (Next.js, Remix) no longer hit
  hydration mismatches when the ★ markers are visible. (#2560)
- `chordsketch_chordpro::render_result::validate_capo` warning
  messages now end with `(rendered as no capo)` so a user who
  writes an out-of-range or non-integer `{capo}` value learns
  both what was wrong with their input and what the rendered
  output represents. (#2560)
- `chordsketch-wasm`'s `do_parse_chordpro` (the React preview's
  parse entry point) now calls `validate_capo` so invalid
  `{capo}` values surface the same warning the Rust renderers
  emit, closing the validation-parity gap between the React
  surface and the static-output renderers. (#2560)

### Added

- `@chordsketch/react`: new `computeBestCapoPositions(ast)` helper
  (and the matching `BEST_CAPO_MAX` constant /
  `BestCapoResult` type) — computes the capo positions tied for
  the lowest accidental-glyph count from a parsed song, driving
  `<Capo>`'s ★ option flags. Mirrors the canonical-spelling
  pipeline from `chordsketch_chordpro::transpose::canonical_key_spelling`
  on the React side so no extra wasm function is needed. (#2560)
- `chordsketch_chordpro::transpose::effective_transpose(file, cli,
  capo)` — single-source helper that composes the file-level
  `{transpose}` value, the CLI / API transpose offset, and the
  song's `{capo}` value into the chord-line shift the four
  rendering surfaces apply. Wired into each Rust renderer in place
  of the previous `combine_transpose` call. (#2560)
- New [ADR-0023](docs/adr/0023-capo-transposes-displayed-chords.md)
  records the `{capo}` semantic change and the
  `effective_transpose` helper's place in the pipeline. (#2560)
- `@chordsketch/react`: new `<PreviewToolbar>` performance-toolbar
  component composing `<Transpose>` + `<Capo>` + `<PdfExport>`,
  plus the new `<Capo>` primitive (mirrors the `<Transpose>` API
  with an additional source-pair shape that round-trips through
  `{capo: N}` via the new `readCapo` / `setCapoInSource` helpers).
  `<ChordProPreview>` gains a `toolbar` prop
  (`"transpose-only"` (default, backwards-compatible) /
  `"performance"` / `false` / custom `ReactNode`) — opt into
  `"performance"` to surface the new toolbar without composing
  primitives by hand. (#2545)
- `@chordsketch/react`: exported `CAPO_MIN`, `CAPO_MAX`,
  `TRANSPOSE_MIN`, `TRANSPOSE_MAX` constants alongside the existing
  drag-to-reposition helpers in `chord-source-edit.ts`. (#2545)
- `@chordsketch/react`: exported `PDF_EXPORT_DEFAULT_LABEL`
  (`"Export PDF"`) — the single source of truth for the
  `<PdfExport>` button's default `children` and the
  `<PreviewToolbar>` Export group's button label. Downstream
  consumers building their own export UI can import the constant
  to stay in lockstep with the library's default. (#2558)
- `@chordsketch/react`: `<PreviewToolbar>` now accepts an
  `@internal` `wasmLoader` prop forwarded to the inner
  `<PdfExport>` so tests can drive the Export-group click path
  with a stubbed renderer. Production consumers do not supply
  this; the default dynamic import of `@chordsketch/wasm-export`
  resolves at click time as before. (#2558)
- VS Code extension: preview WebView now uses `<ChordProPreview
  toolbar="performance">` so the Capo and Export PDF controls
  reach feature parity with the playground. Capo edits round-trip
  through a new `edit-capo` host message that applies a
  `WorkspaceEdit` against the live `TextDocument`. (#2545)
- `@chordsketch/react` v0.3.0: new `<ChordProPreview>` Tier 2
  component — a preview pane with format toggle and transpose
  controls but no source editor. Drop-in for hosts that own the
  source (e.g. the VS Code WebView). (#2527, #2533)
- New [ADR-0022](docs/adr/0022-react-as-canonical-preview-surface.md)
  records the consolidation decision —
  `@chordsketch/react` becomes the canonical preview surface and
  `@chordsketch/ui-web` is retired. [ADR-0017](docs/adr/0017-react-renders-from-ast.md)'s
  "non-React consumers" list updated accordingly. (#2527)

### Changed

- `@chordsketch/react`: PDF export button label unified to
  `"Export PDF"` across `<RendererPreview>` (PDF branch) and
  `<PreviewToolbar>` to match `<PdfExport>`'s own default and the
  desktop app's `File → Export PDF…` menu. The default is now a
  single exported source of truth, `PDF_EXPORT_DEFAULT_LABEL`, which
  `<PdfExport>` uses as its `children` default and which
  `<PreviewToolbar>` consumes for its Export-group button so both
  call sites stay in lockstep with any future relabel. Tests and
  documentation examples updated; behaviour for direct `<PdfExport>`
  consumers is unchanged (the default value is the same string). (#2558)
- VS Code extension: command titles renamed from `ChordSketch: …`
  to `ChordPro: …` (Open Preview / Open Preview to the Side /
  Transpose Up / Transpose Down / Export As…) so the commands
  group with other file-format actions in the Command Palette
  search. Command IDs (`chordsketch.*`) and keybindings are
  unchanged. (#2544)
- Playground (`packages/playground`): preview pane now consumes
  the new `<PreviewToolbar>` from `@chordsketch/react` instead of
  the hand-rolled `pane-toolbar` block. The inline `readCapo` /
  `setCapoInSource` helpers and the `CAPO_*` / `TRANSPOSE_*`
  constants moved into the React package per
  [playground-is-a-sample.md](.claude/rules/playground-is-a-sample.md).
  (#2545)
- **Breaking — `@chordsketch/react` v0.3.0 component renames** (no
  deprecated aliases; external consumers must update imports at the
  v0.3.0 boundary):
  - `<Playground>` → `<ChordProEditor>`
  - `<IrealPlayground>` → `<IrealProEditor>`
  - `<ChordEditor>` → `<ChordTextarea>`
  - `<SourceEditor>` → `<ChordSourceArea>`
  - `<IrealEditor>` → `<IrealBarGrid>`

  The `Editor` suffix is now reserved for Tier 3 composed editors
  (`<ChordProEditor>`, `<IrealProEditor>`); Tier 1 atoms use
  widget-type names. The internal helper symbol `IrealBarGrid` was
  renamed to `IrealBarGridLayout` to free the public name. CSS
  classes mirror the new names (e.g. `chordsketch-playground*` →
  `chordsketch-chord-pro-editor*`). See
  [ADR-0022](docs/adr/0022-react-as-canonical-preview-surface.md)
  for the rationale. (#2533)
- **Breaking — `<ChordTextarea>` `minTranspose` / `maxTranspose`
  props renamed to `transposeMin` / `transposeMax`** to match the
  `<ChordProPreview>` prop names and the `<Transpose>` primitive's
  `min` / `max` props. No deprecated aliases. (#2534)
- **Breaking — `<IrealPreview>` `errorFallback` type narrowed**: the
  prop now accepts `((error: Error) => ReactNode) | null` only — the
  bare `ReactNode` branch was removed to make the type symmetric with
  `<ChordSheet>`, `<ChordProPreview>`, and `<ChordTextarea>`. Callers
  who passed a static `ReactNode` should wrap it: `() => node`.
  (#2534)
- VS Code preview WebView: rewritten as a React app mounting
  `<ChordProPreview>` from `@chordsketch/react`. The bespoke
  iframe-srcdoc implementation is gone. The WebView bundle grew
  +438 KB raw / +96 KB gzipped (one-time install cost; measured
  via `npm run build` in `packages/vscode-extension` against the
  pre-#2528 and post-#2528 esbuild outputs, gzipped via
  `gzip -9 -k`). (#2528)
- Tauri desktop: migrated off the deleted `mountChordSketchUi` flow
  to a React root. The shell composes Tier 1 / Tier 2 components
  for app-specific layout: a local `<ChordProDesktopEditor>`
  (CodeMirror 6 + `tree-sitter-chordpro`) plus `<ChordProPreview>`
  for ChordPro mode, and a local `<IrealGridEditor>` plus
  `<IrealPreview>` for iReal Pro mode. Tauri menus / Open-Save
  dialogs / updater events now route through a new `desktopBridge`
  singleton. (#2529)
- Playground page: `SAMPLE_CHORDPRO` / `SAMPLE_IREALB` moved to
  `packages/playground/src/sample.ts` and re-used by the Tauri
  desktop via a Vite alias. The page composes Tier 1 atoms
  directly (`<RendererPreview>`, `<Transpose>`, ...) into its own
  layout rather than mounting the all-in-one Tier 3 component, so
  the playground keeps full control of its chrome and routing.
  All component symbol references updated to v0.3.0 names.
  (#2530)

### Removed

- **Breaking** — `chordsketch.preview.defaultMode` VS Code setting
  removed; the preview pane is HTML-only. The Format `<select>` in
  the preview toolbar is hidden. Users who had explicitly set the
  setting will see an "unknown configuration" warning that can be
  cleared by deleting the key from `settings.json`. (#2535)
- **Breaking** — `@chordsketch/ui-web` private workspace package
  deleted entirely. It was a private package (never published to
  npm); external consumers should use `@chordsketch/react`
  directly per
  [ADR-0022](docs/adr/0022-react-as-canonical-preview-surface.md).
  (#2527, #2532)
- `packages/vscode-extension/webview/preview.ts` (the bespoke
  487-line WebView script) replaced by `webview/preview.tsx` (a
  319-line React entry).
- `apps/desktop/src/codemirror-editor.ts` lifted into
  `apps/desktop/src/ChordProDesktopEditor.tsx` (a React wrapper
  that preserves the tree-sitter-chordpro integration).
- `.github/workflows/ui-web.yml` removed (the package it tested no
  longer exists).

### Fixed

- Chord-diagram fretboard grids now render with filled rectangles
  instead of stroked lines, so the nut, strings, and fret lines meet at
  clean right-angle corners instead of leaving the unfilled notch a
  stroked line's butt cap produced where two perpendicular edges met.
  The line bodies and diagram dimensions are unchanged; only the corner
  rendering improves. Applies to every SVG surface (CLI `--format html`,
  the wasm `chord_diagram_svg` exports, `@chordsketch/react`'s
  `<ChordDiagram>`, the VS Code preview, the LSP hover) and to the PDF
  renderer's own diagram geometry. The PDF muted-string marker also
  switches from a text `X` glyph to crossing strokes, matching the SVG
  renderer's shape-based marker. (#2701)
- `@chordsketch/react`: dragging a chord in the `<ChordSheet>`
  preview and dropping it now leaves the moved chord **selected**, so
  it can be nudged or edited without a second click — matching the
  keyboard-nudge gesture, which already advanced the selection. The
  standalone walker reports the moved chord's new
  `(line, offset, ordinal)` after the drop; the controlled
  `useChordEditor` path lands the editor caret inside the moved
  bracket (which also fixes the preview keyboard nudge dropping the
  selection in that mode). New pure helper `repositionedChordOrdinal`
  backs the disambiguation-ordinal math. (#2651)

- **Inline `{key}` directive now follows the active transpose
  offset across all three Rust renderers, preserving modal
  qualifiers, extensions, and slash-bass notes (#2522).** Before
  this fix, `chordsketch --transpose=2` against a song authored
  `{key: G}` emitted `[Key: G]` (text) /
  `<span class="meta-inline__value">G</span>` (HTML) /
  `Key: G` (PDF) alongside chord lines transposed to A — the
  authored key leaked through unchanged.

  All three renderers now route through a new
  `chordsketch_chordpro::transpose::canonical_transposed_key_with_style(value, semitones, prefer_flat)`
  helper that:

  - **Uses the same `prefer_flat` as the chord lines** (derived
    via `transposed_key_prefers_flat(&song.metadata, transpose_offset)`),
    so a multi-`{key:}` song where the last anchor lands sharp
    side renders `[Key: G♯]` next to `G#` chord lines instead of
    the previously-divergent `[Key: A♭]` next to `G#`. Closes
    the §"Validation Parity" gap surfaced by the silent-failure
    audit of #2522.
  - **Preserves the modal qualifier** — `{key: C dorian}` ↦
    `[Key: D dorian]` at +2 (the trailing text "dorian" is not a
    transposable theory token; preserved verbatim from the
    parsed `ChordDetail::extension`). Sister cases:
    `{key: G mixolydian}`, `{key: A lydian}`, etc.
  - **Preserves spelled-out `minor`** — `{key: Bb minor}` ↦
    `[Key: C minor]` at +2 (the leading space prevents the
    chord parser's `min` prefix match, so "minor" lands in
    `ChordDetail::extension` and round-trips verbatim).
  - **Preserves extensions** — `{key: G7}` ↦ `[Key: A7]` at +2;
    `{key: Gmaj7}` ↦ `[Key: Amaj7]`; `{key: Gsus4}` ↦
    `[Key: Asus4]`.
  - **Transposes slash-bass** — `{key: G/B}` ↦ `[Key: A/C♯]` at
    +2 (the bass note transposes in lockstep with the root via
    `transpose_detail_with_style`).
  - **Compact-form minor** — `{key: Em}` ↦ `[Key: G♭m]` at +2
    (uses `ChordQuality::Minor`; emits `m` after the
    transposed-and-respelled accidental).
  - **Unparseable values** (e.g. a string that doesn't start
    with a note letter at all — `{key: Hidden}`) fall through
    to the authored text rather than producing nonsense.

  The React JSX walker
  (`packages/react/src/chordpro-jsx.tsx:3199-3234`) already
  emits an "Original → Playing" key-pair when the primary
  `{key}` differs from the host-supplied `transposedKey`, so
  the primary-key case is already correct over there. Mid-song
  `{key}` changes in the walker still fall through to the
  authored single chip per the walker's documented limitation
  (the host's `transposedKey` only carries the primary key's
  transposition) — a cross-surface parity gap with the Rust
  renderers' new behaviour is tracked as a follow-up.

  The v0.5.0 binaries shipped with this regression; it surfaced
  as `Test action (*)` failures across every PR after the
  v0.5.0 tag was pushed, because the github-action smoke does
  `grep -qw 'G'` on the transposed output to verify the chord
  lines actually transposed — and was catching the untransposed
  `[Key: G]` header.

## [0.5.0] - 2026-05-20

### Added

- **Documentation site at `chordsketch.koeda.me/docs/` (#2506,
  closes §4 of #2473; per-page static deploy landed in #2514).**
  Embedding recipes, per-component API reference for
  `@chordsketch/react`, and cross-binding render / transpose guides
  — co-located with the existing playground as a fourth Vite
  multi-page entry per
  [ADR-0021](docs/adr/0021-docs-site-co-located-with-playground.md).
  Canonical Markdown lives under `docs/sdk/`;
  `packages/playground/scripts/build-docs-static.mjs` renders it via
  `marked` + JSDOM + DOMPurify at build time and emits one
  `dist/docs/<slug>/index.html` file per registered page. Pages are
  served as plain static HTML at clean URLs like
  `/chordsketch/docs/embed-react/`; legacy `#/<slug>` hash URLs
  redirect via a small inline shim. Builds and deploys via the
  existing `deploy-playground.yml` workflow (now triggered by
  `docs/sdk/**` edits); covered by `playground-smoke.yml` Playwright
  assertions on every PR. Root README, `packages/react/README`, and
  the playground header bars cross-link to the docs URL.

### Fixed

- **Playground and VS Code extension preview no longer go blank
  on ChordPro / iRealb format toggle (#2422).** Chromium retains
  the previous DOM between `iframe.srcdoc` updates when only the
  inline doctype changes, surfacing as a blank preview pane after
  toggling between ChordPro and iRealb formats. The `srcdoc` value
  now gets a hidden cache-bust comment derived from a monotonically-
  incrementing counter so each format swap forces a fresh document
  navigation. Affects `@chordsketch/ui-web`'s host preview (lines
  ~936-940, 989) and `packages/vscode-extension/src/preview.ts:567-571`
  — both surfaces still render through an iframe per
  [ADR-0017](docs/adr/0017-react-renders-from-ast.md) (the React
  package's `<RendererPreview>` migrated off iframes in #2475, but
  the VS Code extension and the ui-web host still iframe the static
  HTML output).
- **`chordsketch-ireal` parser now accepts the spec's `n`
  absent-header sentinel in the open-protocol `irealbook://`
  TimeSig field (#2423).** The 6-field shape's worked example "A
  Walkin Thing" (per
  <https://www.irealpro.com/ireal-pro-custom-chord-chart-protocol>)
  encodes its key + meter as `=D-=n=` and carries the actual
  meter on an inline `T44` directive at the head of the music
  body. Previously, the strict-numeric parse arm added in #2424
  rejected the literal example with
  `InvalidNumericField("n")`. The parser now treats `n` as a
  documented "no header time signature; rely on the inline
  `T..` directive" marker and defers to the music body for the
  actual meter (falling back to the spec default 4/4 when the
  body declares no inline `T..` either). Other non-numeric
  TimeSig values still surface as `InvalidNumericField` to
  preserve sister-site parity with the 7-field path's strict
  numeric validation. New round-trip golden fixture at
  `crates/ireal/tests/fixtures/parser_open_protocol/a_walkin_thing/`
  drives the spec example through `parse` →
  `serialize_open_protocol` → `parse` and asserts AST equality,
  closing the umbrella's last load-bearing acceptance criterion.

### Added

- **`@chordsketch/react@0.2.0` — iReal Pro surface reaches
  `@chordsketch/ui-irealb-editor` parity ([#2505](https://github.com/koedame/chordsketch/issues/2505)).**
  Three slices land in the v0.2.0 release window:
  - **Foundation hooks + AST-helper parity
    ([#2510](https://github.com/koedame/chordsketch/pull/2510)).**
    `useFocusTrap` hook (focus trap + Escape + outside-click
    dismissal, sister-site to `popover.ts:451-525`); `useAnnouncer`
    hook (polite ARIA live region with same-tick coalescing
    semantics, sister-site to `index.ts:105-127`); AST helpers
    `irealCanonicalSymbolText` / `irealIsDaCapo` / `irealIsDalSegno`
    closing the asymmetry with `packages/ui-irealb-editor/src/ast.ts`.
  - **Interactive bar grid + structural editing + keyboard
    navigation
    ([#2511](https://github.com/koedame/chordsketch/pull/2511)).**
    `<IrealBarGrid>` component with ARIA grid semantics
    (`role="grid"` / `role="row"` / `role="gridcell"`,
    `aria-rowcount` / `aria-colcount={4}` / `aria-rowindex` /
    `aria-colindex`), roving tabindex per W3C APG (exactly one
    bar cell carries `tabindex="0"`), and per-bar accessible
    name that includes the chord text. Structural editing —
    section / bar add / rename / delete / move with re-anchoring
    of the active-bar ref. Keyboard shortcuts on the focused bar
    cell: `Arrow{Left,Right,Up,Down}` / `Home` / `End` roving
    navigation, `Alt+ArrowLeft` / `Alt+ArrowRight` reorder,
    `Delete` / `Backspace` to remove. Polite live-region
    announcements for every structural op. New
    `promptSectionLabel` / `confirmDeleteSection` props for hosts
    that want styled modals instead of `window.prompt` /
    `window.confirm`.
  - **Popover-based per-bar chord editing
    ([#2512](https://github.com/koedame/chordsketch/pull/2512),
    this PR).** `<IrealBarPopover>` modal dialog (`role="dialog"`
    `aria-modal="true"` with focus trap + Escape / outside-click
    dismissal). Edits every bar field: start / end barlines,
    chord rows (root + accidental + 12 named qualities + Custom
    + optional `/X` bass + beat position 1 / 1.5 / 2 / 2.5 / 3 /
    3.5 / 4 / 4.5; add / remove / reorder), N-th ending (empty /
    `0` untitled / `1..9` numbered), musical symbol (None +
    Segno + Coda + Fine + Fermata + Break + 11 D.C. / D.S. macro
    variants). Three-valued bass parser distinguishes empty /
    valid / invalid so a malformed entry keeps the previous
    bass and surfaces a
    `chordsketch-ireal-editor__input--invalid` modifier class.
    Save commits via the host's `emit` path; Cancel / Escape /
    outside-click discard the draft. A `...rest`-spread on the
    seed bar preserves AST fields the popover does not edit
    (staff-text, system-break hints, beat-grouping overrides).
  Architectural rationale recorded in
  [ADR-0020](docs/adr/0020-ireal-pro-react-surface.md): the
  React port replaces the imperative `renderChordsSection`
  rebuild from `packages/ui-irealb-editor/src/popover.ts` with
  React state; behaviour parity is preserved at the contract
  level (ARIA semantics, structural-op signatures, keyboard
  dispatch table, bass parser, ending range, symbol picker
  exhaustiveness). `packages/ui-irealb-editor/src/render.ts`'s
  bar-cell `aria-label` was updated in lockstep with the React
  port to include chord-text content per
  `.claude/rules/fix-propagation.md`.
- **`@chordsketch/react@0.1.0` — first publishable release (#2473).**
  The React component library moves from `0.0.0` (unpublished
  scaffold) to `0.1.0` and gains a full iReal Pro surface alongside
  the existing ChordPro components:
  - `<IrealEditor source onChange />` — header metadata form
    (title / composer / style / key root + accidental + mode /
    time numerator + denominator / tempo / transpose) +
    read-only bar grid + round-trip URL textarea, all wired
    through `@chordsketch/wasm`'s `parseIrealb` / `serializeIrealb`.
  - `<IrealPreview source />` — SVG preview via `renderIrealSvg`.
  - `<IrealPlayground />` — composite drop-in editor + preview
    analogous to `<Playground />` for ChordPro. Supports both
    uncontrolled (`defaultValue`) and controlled (`source` +
    `onChange`) modes.
  - Hooks: `useIrealParse`, `useIrealSerialize`, `useIrealRender`,
    each lazy-loading wasm once per hook instance.
  - AST types and helpers: `IrealSong`, `IrealSection`, `IrealBar`,
    `IrealChord`, `IrealChordQuality`, `IrealMusicalSymbol`, …
    plus `irealChordToString`, `irealSectionLabelToString`, …
  - Runtime dep on `@chordsketch/wasm` bumped from `^0.3.0` to
    `^0.4.0` to match the currently-published wasm major.
  - README extended to L3 quality bar from
    `.claude/rules/package-documentation.md`: API reference table
    covering every public export, platform compatibility table,
    peer-dependency table, Next.js / SSR notes, and the optional
    `@chordsketch/wasm-export` install hint for `<PdfExport>`.
  Architectural rationale recorded in
  [ADR-0020](docs/adr/0020-ireal-pro-react-surface.md): the iReal
  Pro React surface is a native React implementation (MVP feature
  set) rather than a wrapper around the private
  `@chordsketch/ui-irealb-editor`. `@chordsketch/ui-web` and
  `@chordsketch/ui-irealb-editor` READMEs gain prominent banners
  stating that external integrators should use `@chordsketch/react`
  rather than depending on the private packages directly.
- **`chordsketch-ireal` preserves full staff-text content (#2426).**
  New `StaffText` enum on the AST captures the spec's three staff-
  text shapes — `<text>` (plain caption), `<*XYtext>` (caption
  raised by a two-digit position `*XY` ∈ `00..=74`), and `<Nx>`
  (repeat-count override for the enclosing `{ ... }` block). The
  repeat-count payload is `core::num::NonZeroU16`, mirroring the
  `Ending::Numbered(NonZeroU8)` precedent — `<0x>` ("play zero
  times") falls through to a plain `Text` entry since the spec
  gives it no defined meaning. Each bar carries an ordered
  `Vec<StaffText>` on `Bar::staff_texts`, replacing the
  single-string `Bar::text_comment` so multiple `<...>` tokens on
  one bar round-trip in source order. Parser classifies the
  structured forms eagerly: `*XY` outside `0..=74` and single-digit
  prefixes fall through to plain captions so hand-authored exports
  survive verbatim. URL serializer zero-pads single-digit positions
  to match the parser's two-digit-prefix rule; JSON round-trip is
  additive (`staff_texts` omitted on bars that have none, preserving
  pre-#2426 snapshot byte stability) and `FromJson` rejects `<0x>` /
  `vertical_position > 74` / `count > u16::MAX` with typed errors.
  New `staff-text` SVG class in `chordsketch-render-ireal` paints
  each entry as an italic serif caption, interpolated linearly
  between the below-bar default baseline (`pos = 0`) and the
  music-symbol band (`pos = 74`). `convert::from_ireal` projects
  each entry into the ChordPro output and surfaces a structured
  `LossyDrop` warning when a `vertical_position` is dropped
  (ChordPro has no equivalent surface).
- **`chordsketch-ireal` open-protocol plain-text serializer (#2425).**
  New `serialize_open_protocol(&IrealSong) -> String` and
  `serialize_open_protocol_collection(&[IrealSong], Option<&str>)`
  emitting the 6-field `Title=Composer=Style=Key=TimeSig=Music`
  shape documented at
  <https://www.irealpro.com/ireal-pro-custom-chord-chart-protocol>.
  Music is plain text (no `MUSIC_PREFIX`, no `obfusc50`); TimeSig
  is the spec's packed-digit form (`44`, `34`, `68`, `128`). The
  percent-encoder covers the spec's reserved set
  (`=`, space, `{`, `}`, `[`, `]`, `<`, `>`, `,`, `#`, `^`) plus
  the `%` sigil itself, every byte >= 0x80 (UTF-8 safety per RFC
  3986), and the HTML-attribute hazards (`"`, `'`, `&`) so the
  output is safe inside a quoted `href`. Single-song output
  round-trips through `crate::parse`; tempo and transpose are not
  represented by the 6-field shape and are documented as dropped.
- **`chordsketch-ireal` distinguishes the eleven player-recognised
  D.C. / D.S. macro variants (#2427).** `MusicalSymbol::DaCapo` and
  `DalSegno` now carry a `JumpTarget` enum (`Unspecified` for the
  legacy bare `<D.C.>` / `<D.S.>` forms; `AlCoda`, `AlFine`,
  `AlEnding(NonZeroU8)` for the spec phrases). `MusicalSymbol::canonical_text`
  is the single source of truth shared with the SVG renderer
  (`crates/render-ireal`), the URL serializer, and the ChordPro
  converter (`crates/convert`). Parser uses exact-phrase
  classification (case-insensitive, whitespace-tolerant) with
  synonym tolerance for `End` / `Ending` alongside the spec
  `End.`; strict ordinal-suffix check (`1st`/`2nd`/`3rd`/`Nth`)
  matches the JSON deserializer's grammar.
- **`chordsketch-ireal` compound-time beat grouping (#2449).**
  Recognises iReal Pro v2024.4+'s `<a+b(+c)*>` staff-text
  directive that customises how an odd-meter time signature is
  felt internally (5/4 as `3+2` or `2+3`, 7/8 as `4+3` / `3+4` /
  `3+2+2`, …). New [`BeatGrouping`] struct holding a non-empty
  `Vec<NonZeroU8>` of subgroup sizes plus a `Bar::beat_grouping_override`
  field. Parser validates the sum against the active time
  signature's numerator and persists the override across bars
  ("remains until the opposite is used"); meter changes reset the
  running state. Malformed inputs (`<2++3>`, `<+3>`, sum
  mismatches) fall through to `Bar::staff_texts` (#2426) so the
  original token round-trips losslessly. The 6-field `irealbook://`
  header's time signature now seeds the music-body parser's
  meter state so `<a+b>` directives validate against the
  declared chart meter even when the body has no inline `T..`
  directive. URL serializer emits `<a+b>` only at change points
  to match the spec's one-token-per-change convention. JSON
  serialiser uses the additive-omit pattern (default `None`
  omitted) so pre-#2449 snapshots stay byte-stable.

- **`chordsketch-ireal` pause-slash (`p`) support.** The spec's
  pause-slash token (`|C7ppF7|`: repeat the preceding chord at
  each `p` beat slot) now round-trips through the AST instead of
  being silently dropped. New `BarChordKind { Played, SlashRepeat }`
  enum on [`BarChord`]; the parser emits a `SlashRepeat` entry
  whose `chord` field carries a snapshot of the preceding chord
  (across bar boundaries when the slash sits in a new bar), the
  URL serializer re-emits `p` for each `SlashRepeat`, and the
  SVG renderer paints a single `/` glyph in the bar's beat
  column. JSON serializer uses the same additive-omit convention
  as `size` so existing snapshots stay byte-stable (#2435).
- **`chordsketch-ireal` Fermata (`f`) marker (#2474).** New
  `MusicalSymbol::Fermata` variant attaches an arc-and-dot
  fermata to the bar in which the token appears. Parser
  classifies the bare lower-case `f` token alongside `S` / `Q` /
  `<Fine>` / `<Break>`; URL serializer round-trips it back to
  the same single-character form. JSON serialiser stays additive
  (`musical_symbol: "Fermata"`) so prior snapshots remain
  byte-stable. SVG renderer paints the fermata above the bar's
  music-symbol band using a Bravura SMuFL outline (sister-site
  to the segno / coda glyphs baked in #2348). `convert::from_ireal`
  projects it as a `(Fermata) ` inline lyrics-text segment, the
  same shape used for the rest of the Segno / Coda / D.C. / D.S.
  / Fine / Break family — no warning is emitted because the
  symbol carries a visible text representation in the ChordPro
  output.
- **`chordsketch-ireal` `<Break>` drum-silence marker (#2489).**
  The spec's `<Break>` staff-text directive (one bar of complete
  rhythm-section silence) is now recognised as the structured
  `MusicalSymbol::Break` variant instead of falling through to a
  plain `<text>` caption. Parser uses exact-phrase
  classification (case-insensitive); URL serializer re-emits
  `<Break>`; the SVG renderer paints `Break` as italic staff text
  at the bar cell's left-edge music-symbol slot (the same
  `emit_text_directive` path D.C. / D.S. / Fine route through);
  `convert::from_ireal` projects it as a `(Break) ` inline
  lyrics-text segment, matching the rest of the canonical-symbol
  family.
- **`chordsketch-ireal` chord-size markers `s` / `l` (#2477).**
  iReal Pro's per-chord size prefix (`|s C7 lF7|`: small `C7`,
  default `F7`) round-trips through the AST via a new
  `ChordSize { Default, Small }` field on [`BarChord`]. Parser
  recognises `s` / `l` as state-mode markers between chord tokens,
  updating the running chord-size state that applies to every
  subsequent chord until the next opposite marker; URL serializer
  tracks a matching `current_size` state and re-emits the
  transition marker on every change (so a `Default` chord
  following a `Small` chord serialises with a leading `l`). JSON
  serializer uses the additive-omit pattern (default omitted) so
  pre-#2477 snapshots stay byte-stable. **The SVG renderer paints
  `ChordSize::Small` chords in a narrower font (#2487)** so the
  size hint reaches the rendered chart.
- **`chordsketch-ireal` vertical-space hint `Y` / `YY` / `YYY`
  (#2472).** The spec's between-system vertical-space directive
  (one, two, or three `Y` tokens hinting "leave 1/2/3 extra
  blank line(s) before the next system") is now preserved on
  `Bar::system_break_space` (clamped to `0..=3`). URL serializer
  re-emits the exact `Y` count at the bar's position; JSON
  serialiser uses additive-omit (default `0` omitted); the SVG
  renderer adds proportional vertical padding above the row
  whose leading bar carries a non-zero hint
  (`VERTICAL_BREAK_PER_LEVEL` user-units per level).

### Changed

- **`chordsketch-wasm` / `chordsketch-napi` ABI surfaces moved to
  `bindings.rs` (#2516, closes #2352).** Every `#[wasm_bindgen]`
  / `#[napi]` declaration is now in a sibling `bindings.rs` file
  per binding crate, excluded from `cargo llvm-cov` measurement
  via `codecov.yml`'s `ignore:` list. The proc-macro-generated
  ABI thunks were depressing the bindings-group line-coverage
  number (~67% napi / ~73% wasm) without being reachable from
  unit tests — moving them out lifts both crates above 95% and
  brings the bindings group's intra-group skew from ~21 pp to
  ~10 pp per `.claude/rules/fix-propagation.md` §"Coverage
  Floors". No public-API change; the wasm / napi npm packages
  expose exactly the same surface as 0.4.x.

- **iReal Pro CI smoke is hard-gating on every install path
  except winget (#2403).** v0.4.0 (2026-05-06) shipped iReal Pro
  binaries to Homebrew, Scoop, Snap, Docker, and crates.io;
  these channels' iReal smoke steps are now hard-gating (the
  pre-release `continue-on-error: true` carve-out is removed
  from `.github/actions/cli-render-smoke/action.yml`'s three
  iReal Pro steps for every install path that uses the default
  `tolerate-ireal-failure: false`). winget-pkgs has not yet
  ingested the v0.4.0 manifest — `winget install chordsketch`
  currently resolves to the pre-iReal 0.1.0 binary — so the
  winget job alone passes `tolerate-ireal-failure: 'true'` to
  the composite action; the iReal Pro smoke remains
  informational on that channel until the
  `packaging/winget/koedame.chordsketch.installer.yaml`
  manifest is refreshed (stale SHA256 → v0.4.0 SHA256) and
  submitted to winget-pkgs. `readme-smoke.yml`'s `library-smoke`
  job's crates.io-mode branch is also flipped on for the iReal
  half: `chordsketch-ireal = "^0.4"` and
  `chordsketch-render-ireal = "^0.4"` are now pinned alongside
  the existing ChordPro constraints. Daily-cron smoke now
  covers the iReal Pro snippet end-to-end against the published
  crates.

- **React surface renders ChordPro AST → JSX directly**
  ([ADR-0017](docs/adr/0017-react-renders-from-ast.md), #2475).
  `<ChordSheet format="html">` and `<RendererPreview format="html">`
  no longer round-trip through `chordsketch-render-html`'s
  string output and no longer wrap the preview in an
  `<iframe srcdoc>`. The wasm bundle exposes the parsed `Song`
  AST via `parseChordpro` / `parseChordproWithOptions`; the new
  `chordpro-jsx` walker in `@chordsketch/react` emits a React
  tree matching the Rust HTML renderer's DOM contract
  (`.song`, `.line`, `.chord-block`, `.chord`, `.lyrics`,
  `<section class="…">`, `<p class="comment">`, `<h1>`, `<h2>`,
  `<p class="meta">`). The Rust HTML renderer
  (`chordsketch-render-html`) stays as the canonical static-HTML
  emitter for the CLI (`--format html`), FFI bindings, GitHub
  Action, and the VS Code extension's iframe preview — every
  surface that does not own a JS / React runtime. Sister-site
  parity rules (`.claude/rules/renderer-parity.md` and
  `.claude/rules/fix-propagation.md`) updated to track the
  React JSX walker as a fourth rendering surface alongside the
  text / HTML / PDF Rust renderers.

### Added

- `chordsketch-chordpro::json` — hand-rolled, zero-dep JSON
  serialiser for the full `Song` AST, mirroring the
  `chordsketch-ireal::json` pattern (#2055).
- `parseChordpro` / `parseChordproWithOptions` wasm exports
  (`@chordsketch/wasm` 0.4.x and later) returning the AST as
  a JSON string; TS shape declared in
  `packages/react/src/chordpro-ast.ts`.
- `useChordproAst(source, options)` hook in `@chordsketch/react`
  paralleling `useChordRender`, plus the public
  `renderChordproAst(song)` walker for consumers that need to
  drive their own React tree off the same AST without the
  `<ChordSheet>` shell.

- `chordsketch-ireal` URL grammar coverage extended to the full
  iReal Pro chart format used by community charts:
  - `(altchord)` parens — substitution chords stack above the
    primary in the renderer (`Chord::alternate`).
  - `n` (No Chord) — `Bar::no_chord` flag drives the `N.C.`
    glyph in the renderer.
  - `Kcl` / `x` / `r` (repeat-previous-measure simile) —
    `Bar::repeat_previous` flag drives the percent-style 1-bar
    simile glyph (SMuFL U+E500).
  - `<text>` free-form captions (`<13 measure lead break>`,
    `<D.S. al 2nd ending>`) — preserved verbatim on
    `Bar::staff_texts` (see the dedicated #2426 entry above for
    the structured `StaffText` shape and the `<*XYtext>` /
    `<Nx>` variants). Anchored macro detection on `D.C.` /
    `D.S.` / `Fine` prefixes (start-of-comment, followed by
    space/dot/end) replaces a substring match that mis-fired
    on common English words like `refine` / `define`.
  - `irealbook://` 6-field URL shape
    (`Title=Composer=Style=Key=TimeSig=Music`) joins the
    canonical 7..=9-field `irealb://` shape. The 6-field path's
    numeric `TimeSig` is strictly validated and surfaces
    `ParseError::InvalidNumericField` on malformed input
    (sister-site parity with the 7-field BPM / Transpose
    validation per `.claude/rules/code-style.md` "Silent
    Fallback").
  - `S` (Segno), `Q` (Coda), `<D.C.>` / `<D.S.>` / `<Fine>`
    markers attach to the bar in which they appear (was
    previously queued for the next bar, leaking the marker
    onto the wrong bar in `,S,E-7|A7|`-style URL fragments).
  - Section-label vocabulary reconciled with iReal Pro's own
    rehearsal-mark set (`A` / `B` / `C` / `D` / `IN` / `V`).
    Uppercase `*V` now maps to `SectionLabel::Verse` per the
    spec example (#2432). The `*c` / `*b` / `*o` tokens were
    never emitted by iReal Pro — `SectionLabel::Chorus`,
    `Bridge`, and `Outro` variants have been removed; the
    convert crate now round-trips ChordPro's
    `start_of_chorus` / `start_of_bridge` directives via
    `Custom("Chorus")` / `Custom("Bridge")` so the
    ChordPro-side semantics are preserved without producing
    out-of-spec `irealb://` tokens (#2450).
- `JsonValue::Bool` variant — used by the `Bar::repeat_previous`
  and `Bar::no_chord` flags in the JSON debug serializer.
- `chordTypography` wasm export
  (`#[wasm_bindgen(js_name = chordTypography)]`) — exposes the
  same span layout the SVG renderer uses so React / Svelte /
  external consumers can drive consistent chord-name glyph
  layout without re-rendering the SVG.
- `chord_typography` URL-shorthand translation (`b`→♭, `^`→Δ,
  `h`→ø, `o`→°, `-`→−, `#`→♯) and two-or-more-alteration
  vertical stacking (`7♭9♯5` renders as `7♭9 / ♯5` via a
  `|`-separated payload the renderer reads as a stacked
  quality block).
- `convert::from_ireal` propagates the new AST fields into the
  ChordPro output: `no_chord` → `N.C.` text segment,
  `repeat_previous` → previous-chord replay (or `LossyDrop`
  warning when there is none), `staff_texts` → parenthesised
  inline text (plain captions verbatim, `<Nx>` overrides as
  `(Nx)`, `<*XYtext>` raises surfaced as `LossyDrop` warnings
  per the #2426 entry above), `chord.alternate` → parenthesised
  alternate chord after the primary.
- `.claude/rules/playground-is-a-sample.md` — establishes the
  rule that the playground at `packages/playground/` is a
  thin sample consumer of the chordsketch libraries; gaps in
  chart output are fixed in the libraries, not the playground.

### Changed

- iReal Pro playground (`packages/playground/`) rewritten as a
  minimal sample consumer:
  - Editable `irealb://` URL textarea on top, chart preview
    below; metadata form, bar inspector, Format / Insert /
    Export tool-groups and player-controls all removed.
  - Sample selector + Layout readout consolidated into the
    topnav header alongside the breadcrumb.
  - Three real samples (Autumn Leaves / Spain / Moon River)
    replace the previous editor-irealb mock data.
  - Chart layout: section markers centred above the left
    barline (raised when the bar also carries an ending
    bracket); ending brackets are 75 % cell width with both
    sides open; double-end glyph suppressed when followed by
    a double-start so section boundaries paint a single
    double barline; chord-line wrap continues across section
    boundaries (4-bars-per-row); root accidental lifted to
    cap-line superscript with daylight from the root letter;
    alternate chord rendered above the primary at ~50 %
    optical size in the inter-row whitespace.
  - Breadcrumb `Playground` is now a link on both the
    iRealPro and ChordPro sub-pages.
- `crates/render-ireal/src/lib.rs::write_header` SVG
  `font-family` attribute serialised with single-quoted inner
  font names (`'Source Serif 4', Georgia, serif`) instead of
  the inner `\"…\"` form that broke svg2pdf / resvg downstream.
- `crates/ireal/src/parser.rs::queue_ending` and
  `queue_symbol` set the field directly on `current_bar`
  (was queued for the NEXT bar via a pending field). Mirrors
  iReal Pro's convention where `N1` / `S` / `Q` /
  `<D.C.>` / `<D.S.>` / `<Fine>` label the bar that contains
  them. The pending-symbol-and-ending model produced phantom
  trailing bars at section ends and shifted markers off by
  one bar.

### Fixed

- `scripts/check-release-channels.py`: the `ghcr`, `docker-hub`,
  and `maven-central` probes returned `<error>` on every release in
  the rollup table, even though the underlying publishes succeeded.
  Three independent bugs:
  - **Docker Hub / GHCR**: the probe URLs prepended a `v` to the
    version (`tags/v0.4.0/`, `manifests/v0.4.0`), but `docker.yml`
    uses `metadata-action` with `pattern={{version}}` which strips
    the `v` and pushes images as `0.4.0`, `0.4`, `latest`. The
    probe URLs now match the bare semver.
  - **GHCR auth**: anonymous GET against the v2 manifest endpoint
    always returned 401 because the Docker Registry v2 protocol
    requires `Authorization: Bearer <token>` even for public
    packages. The probe now fetches a pull token from
    `https://ghcr.io/token?…&scope=repository:<repo>:pull` first.
    Token availability is itself the visibility check for public
    packages.
  - **GHCR Accept header**: the manifest endpoint returns 404
    unless the request advertises a manifest media type via
    `Accept`. Multi-arch images come back as either OCI
    image-index or Docker manifest-list, so the probe now sends
    both content types in the negotiation list.
  - **Maven Central**: `ci/release-channels.toml` declared the
    package as `io.github.koedame:chordsketch`, but the actual
    publish coordinates are `me.koeda:chordsketch` (reverse-DNS
    of the `koeda.me` domain registered on Sonatype Central
    Portal). The probe is also rebuilt to read the authoritative
    `repo1.maven.org/maven2/<group>/<artifact>/maven-metadata.xml`
    rather than `search.maven.org/solrsearch`, which was
    empirically not indexing this artifact at all. Sister
    references in `.github/workflows/kotlin.yml` deployment URL
    and `docs/releasing.md` Distribution Channels table are
    corrected. (#2418)

### Changed

- `scripts/macports-regen-cargo-crates.py --check`: when the tag
  auto-resolved from `packaging/macports/Portfile`'s `github.setup`
  line does not yet exist (release-cut PR window), gracefully fall
  back to comparing the `cargo.crates` block against
  `HEAD:Cargo.lock` with an advisory note on stderr instead of
  failing. Explicit `--from-ref REF` invocations still fail
  loudly when `REF` is missing — preserves user intent. The
  next normal CI run, after the tag is pushed, validates against
  the real tagged `Cargo.lock` per the original tag-relative
  invariant (ADR-0012). Removes the workaround that forced the
  v0.4.0 release-cut PR to revert its Portfile bump and ship a
  separate post-release Portfile refresh PR. (#2413)

## [0.4.0] - 2026-05-06

### Added

#### iReal Pro support (multi-format track, #2050)

- New crate `chordsketch-ireal` — iReal Pro AST + zero-dependency JSON
  debug serializer / parser foundation. (#2055)
- New crate `chordsketch-render-ireal` — iReal Pro chart SVG renderer
  with a 4-bars-per-line grid layout engine, superscript chord-name
  typography, repeat / final / double barlines, N-th-ending brackets,
  section-letter labels, and music-symbol glyphs. Segno / coda glyphs
  use real Bravura SMuFL outlines baked into `bravura.rs` as static SVG
  `<path>` data; `D.C.` / `D.S.` / `Fine` remain italic text because
  iReal Pro models them as text directives. (#2058, #2060, #2057, #2059,
  #2062, #2348 / ADR-0014)
- `chordsketch-render-ireal`: PNG rasterisation via `resvg` (#2064) and
  PDF conversion via `svg2pdf` (#2063).
- `chordsketch-ireal`: parse `irealb://` URLs into iReal AST (#2054)
  and serialize `IrealSong` back to `irealb://` (#2052).
- New crate `chordsketch-convert` — bidirectional ChordPro ↔ iReal Pro
  conversion. (#2051, #2053, #2061)
- CLI auto-detects ChordPro vs `irealb://` input. (#2335)
- CLI: `.irealb` (single song) and `.irealbook` (collection) file
  extensions are authoritative for iReal-pipeline dispatch
  (case-insensitive); the existing first-KiB content sniffer is
  retained as fallback for untyped files. (#2358)
- Desktop (Tauri): Open / Save dialogs surface a dedicated iReal Pro
  filter group, and `bundle.fileAssociations` registers `.irealb` /
  `.irealbook` as OS-level associations on macOS, Windows, and Linux.
  (#2358)
- `@chordsketch/ui-web`: routes `irealb://` input through
  `render_ireal_svg` to render a read-only iReal Pro chart preview
  alongside the ChordPro pipeline. (#2362)
- VS Code extension: registers `.irealb` / `.irealbook` as a new
  language id with TextMate grammar so iReal files highlight
  separately from ChordPro. (#2359)
- JetBrains plugin and Zed extension: register `.irealb` /
  `.irealbook` extensions for the same separate-language treatment.
  (#2360)

#### iReal Pro bar-grid editor (`@chordsketch/ui-irealb-editor`)

- New private workspace package — pluggable bar-grid GUI editor for
  iReal Pro charts that slots into `@chordsketch/ui-web`'s
  `MountOptions.createEditor` via the `EditorAdapter` contract.
  Scaffolded with header metadata editing (title / composer / style /
  key / time / tempo / transpose) plus a 4-bars-per-line read-only
  grid. (#2363)
- Bar popover for inline editing of chord, barline, ending, and
  music-symbol fields. (#2364)
- Structural section / bar add / remove / reorder operations with
  ChordPro round-trip stability. (#2365)
- Keyboard shortcuts for bar delete and reorder. (#2376)
- Roving-tabindex grid navigation, `role="grid"` / `role="row"` /
  `role="gridcell"` ARIA semantics, and a polite live region for
  structural-edit announcements. (#2368)
- Playground / `@chordsketch/ui-web`: runtime editor swap via
  `ChordSketchUiHandle.replaceEditor` driving a ChordPro / iRealb
  format toggle in the playground header. (#2366)
- Desktop (Tauri): Open / Save dispatch routes `.irealb` /
  `.irealbook` files to the grid editor, with a View → Edit as Grid
  / Edit as URL Text menu pair to switch between the bar-grid GUI
  and the raw URL textarea. (#2367)

#### Bindings (multi-format track, #2067)

- All bindings (WASM / NAPI / FFI, with FFI flowing to Python / Kotlin /
  Swift / Ruby) expose the iReal Pro surface in four phases: conversion
  APIs (Phase 1, #2339), `render_ireal_svg` (Phase 2a, #2340), AST parse
  / serialize (Phase 2b, #2341), and `render_ireal_png` /
  `render_ireal_pdf` (Phase 2c, #2342).

#### ChordPro parser

- `settings.strict` mode + missing-`{key}` warning for songs without
  an explicit key directive. (#2293)
- `keys.force-common` / `keys.flats` config + canonicalizer to drive
  enharmonic spelling. (#2301)
- Transposable `{chord: [X]}` / `{define: [X]}` directives — the chord
  inside the directive value now follows the song's transpose. (#2303)
- Charango instrument voicings added to the built-in chord-diagram
  database. (#2299)

#### Renderers

- `chordsketch-render-html`: body-only HTML export + new
  `render_html_css()` to surface the embedded stylesheet separately.
  (#2284)
- `chordsketch-render-html`: new `settings.wraplines` option for
  long-line wrapping behavior. (#2297)
- `chordsketch-render-pdf`: PDF `/Info` `/Title` is now populated from
  `{title}` for single-song renders, encoded as a UTF-16BE hex string.
  Multi-song renders deliberately omit `/Info` because chordsketch has
  no songbook abstraction. Mirrors upstream ChordPro R6.101.0. (#2399)

#### Desktop app

- Native menu filled out (About / Preferences / Window / Help). (#2283)
- File I/O keyboard shortcuts: `Cmd/Ctrl+O` / `Cmd/Ctrl+S` /
  `Cmd/Ctrl+Shift+S`. (#2307)
- Focus-toggle keyboard shortcuts: `Cmd/Ctrl+Shift+E` /
  `Cmd/Ctrl+Shift+P`. (#2314)
- Transpose keyboard shortcuts: `Cmd/Ctrl+Alt+ArrowUp` /
  `Cmd/Ctrl+Alt+ArrowDown`. (#2315)

#### Linux

- Standalone GNOME thumbnailer for `.cho` files (part of #861). (#2290)

### Changed

- All `@chordsketch/*` npm publishing is now maintainer-local rather
  than CI-driven; the corresponding `environment:` blocks were removed
  from the publish workflows. (#2275, ADR-0008)
- `release.yml` and `desktop-release.yml` now require
  `RELEASE_DISPATCH_TOKEN` (a fine-grained PAT, not `GITHUB_TOKEN`) on
  the `gh release create` step so the eight downstream `release:
  published` workflows fire automatically. (#2277, ADR-0009)

### Fixed

- `chordsketch-render-pdf`: ToC no longer emits adjacent duplicate
  entries. (#2295)
- VS Code extension: body-only render preview eliminates lyric baseline
  drift between editor and preview. (#2285)
- Desktop updater: rotated pubkey to one paired with a non-empty
  password and superseded ADR-0005 accordingly. (#2256, #2259, #2262,
  ADR-0007)
- Desktop release: per-arch `.app.tar.gz` naming and `desktop-v*`
  releases are no longer marked as the repo's `latest`. (#2278)
- `ui-web`: apply viewport flex chain to the mount root so the
  preview pane fills available height. (#2281)
- Playground / `ui-web`: drop double-wrapped HTML doc, ship favicon,
  add defensive iframe reload. (#2322)
- `@chordsketch/ui-web`: `mountChordSketchUi` now awaits
  `Renderers.init()` before invoking the editor factory, so factories
  may safely use wasm-backed helpers in their constructors.
  Playground gains a Playwright browser smoke
  (`packages/playground/tests-e2e/`) so the wasm-init race that
  motivated this fix cannot recur silently. (#2397)

## [0.3.0] - 2026-04-25

### Added

- `@chordsketch/react` — npm package scaffold (no components yet; the
  surface lands in #2041–#2045). Dual ESM + CJS build via tsup,
  React 18+ peer dependency, `@chordsketch/wasm` runtime dependency,
  stylesheet at `@chordsketch/react/styles.css`, `version()` as the
  only exported symbol. CI workflow `.github/workflows/react.yml`
  covers typecheck, vitest smoke, and a build-artefact integrity
  check. (#2040)
- `@chordsketch/react`: `<PdfExport>` button + `usePdfExport` hook.
  Lazy-loads `@chordsketch/wasm` on first call, caches the
  initialised module for subsequent calls, renders to PDF via
  `render_pdf` / `render_pdf_with_options`, and triggers a browser
  download. `<PdfExport>` sets `disabled` + `aria-busy` while the
  render is in flight and forwards `onExported` / `onError`
  callbacks alongside all standard `<button>` attributes. (#2041)
- `@chordsketch/react`: `<Transpose>` control + `useTranspose`
  hook. Accessible `−` / readout / `+` / reset UI with per-button
  `aria-label`s, an `<output aria-live="polite">` indicator, and
  `+` / `-` / `0` keyboard shortcuts while focus is inside.
  `useTranspose` returns `{ value, increment, decrement, reset,
  setValue }` with configurable `initial` / `min` / `max` bounds
  (default `-11`…`+11`); every setter clamps into range and
  `setValue` normalises `NaN` to `min` so direct binding to a
  numeric input is safe. Baseline styles under
  `@chordsketch/react/styles.css` use transparent backgrounds and
  `currentColor` so the control inherits the host theme. (#2044)
- `@chordsketch/react`: `<ChordSheet>` component + `useChordRender`
  hook. Renders ChordPro source to HTML (default) or plain text
  via `@chordsketch/wasm`. Memoises the render against
  `(source, format, transpose, config)` so re-renders without
  input changes do not re-parse. Errors (parse / WASM init /
  render) surface via an inline `role="alert"` fallback by
  default — pass `errorFallback={(err) => ...}` to customise or
  `errorFallback={null}` to hide entirely and keep the stale
  previous render visible. `aria-busy` is set on the wrapper
  during init and in-flight renders so assistive tech observes
  the loading state. (#2042)
- `@chordsketch/react`: `<ChordEditor>` component +
  `useDebounced` hook. Split-pane editor with a plain `<textarea>`
  (auto-correct / spell-check / auto-capitalise disabled so
  ChordPro tokens don't trigger browser corrections) and a
  debounced `<ChordSheet>` live preview on the right. Supports
  controlled (`value` + `onChange`) and uncontrolled
  (`defaultValue`) modes. Keyboard shortcuts
  `Ctrl+ArrowUp` / `Ctrl+ArrowDown` (`Cmd` on macOS) fire
  `onTransposeChange` with the next value clamped into
  `[minTranspose, maxTranspose]`, so consumers can bind the
  editor directly to `useTranspose()` for live transposition
  without leaving the textarea. `readOnly`, `previewFormat`,
  `config`, `errorFallback`, and `debounceMs` (default 250 ms;
  `0` flushes synchronously for tests) are all forwarded.
  `useDebounced(value, delay)` is exported standalone for
  hosts that want the debouncer without the editor shell. (#2043)
- `chordsketch-wasm` (`@chordsketch/wasm` npm package): new
  `chord_diagram_svg(chord, instrument)` export. Looks up the
  chord in the built-in voicing database (156 voicings: 60
  guitar / 36 ukulele / 60 piano) and returns inline SVG, or
  `null` when the database has no entry. Accepted
  `instrument` values: `"guitar"`, `"ukulele"` (alias
  `"uke"`), and `"piano"` (aliases `"keyboard"`, `"keys"`).
  Unknown instruments reject with a `JsError`. The underlying
  Rust `chord_diagram::render_svg` / `render_keyboard_svg`
  generators are unchanged; this change only widens the WASM
  public API. (#2045)
- `@chordsketch/react`: `<ChordDiagram>` component +
  `useChordDiagram` hook. Renders inline SVG chord diagrams
  for guitar / ukulele / piano via the new
  `chord_diagram_svg` WASM export. The SVG inherits
  `currentColor` so diagrams match the host theme without
  extra styling. `notFoundFallback` (default: inline
  `role="note"` with the chord name) covers chords outside
  the built-in database; `errorFallback` (default: inline
  `role="alert"`; pass `null` to hide) covers unsupported
  instruments or WASM init failures. (#2045)
- `chordsketch-napi` (`@chordsketch/node` npm package):
  `chordDiagramSvg(chord, instrument)` export. Sister of
  the WASM export added in #2164. Accepted `instrument`
  values + error semantics match the WASM binding;
  unknown instruments reject with a napi `Error`
  (`InvalidArg`). `crates/napi/index.d.ts` carries the new
  declaration. (#2167)
- `chordsketch-ffi` (UniFFI): `chord_diagram_svg(chord,
  instrument)` UDL function. Picked up automatically by the
  Python (`chordsketch.chord_diagram_svg`), Swift
  (`ChordSketch.chordDiagramSvg`), Kotlin
  (`uniffi.chordsketch.chordDiagramSvg`), and Ruby
  (`Chordsketch.chord_diagram_svg`) bindings. Unknown
  instrument errors via
  `ChordSketchError::InvalidConfig`. Five new unit tests
  exercise the happy path, unknown chord (returns `None`),
  unsupported instrument (errors), and the
  `uke` / `keyboard` aliases. (#2165)

### Changed

- **Breaking:** Renamed the core parser/AST crate from `chordsketch-core`
  to `chordsketch-chordpro` (and directory `crates/core/` →
  `crates/chordpro/`). Rust consumers must update dependency names
  and `use` paths (`chordsketch_core::` → `chordsketch_chordpro::`);
  public APIs are otherwise unchanged. Part of the v0.3.0 multi-format
  track (iReal Pro support). See the
  [v0.3.0 migration guide](docs/migration/v0.3.md) for the bulk-rename
  commands and per-binding impact matrix. (#2056, #2050, #2065)

## [0.2.2] - 2026-04-18

### Added

- Bundle `chordsketch-lsp` binary in platform-specific VS Code extension VSIXes (#1789)

### Changed

- Refactor render-html `{define}` arm to remove redundant block wrapper (#1804)
- VS Code extension: add L2-compliant README (#1808)
- VS Code extension: package.json keyword + README command table follow-ups (#1812)
- Document VS Code README PNG requirement (SVG rejected by `vsce package`) (#1813)
- Document Open VSX first-time setup procedure in releasing.md (#1801)
- Document 8-VSIX procedure and release-verify workflow in releasing.md (#1803)
- Document manual workflow dispatch in release checklist (#1785)
- Swift `Package.swift` bumped to v0.2.1 (#1783)
- CI: document fail-closed intent in matrix-publish workflows (#1818)

### Fixed

- CI: fix YAML parse error in post-release Flathub heredoc (#1782)
- CI: remove incorrect environment blocks from npm/napi publish workflows (#1791)
- CI(vscode): add `continue-on-error` to build-platform job (#1805)

### Security

- CI: audit release workflows for `inputs.tag` script-injection vectors (#1814)
- CI(npm-publish): validate `inputs.version` format before `npm version` (#1819)
- CI: route release workflow step outputs via env to prevent injection (#1820)
- CI(readme-smoke): adopt `set -euo pipefail` for fail-closed script behavior (#1807)

## [0.2.1] - 2026-04-16

### Added

- Publish `tree-sitter-chordpro` grammar to npm with CI workflow (#1745)
- Publish chordsketch to AUR (`yay -S chordsketch`) (#1609)
- Publish chordsketch to Snap Store (`sudo snap install chordsketch`) (#1613)
- Publish ChordSketch podspec to CocoaPods (#1614)
- Register chordsketch on Chocolatey (auto-publish on next release) (#1611)
- Add nixpkgs reference derivation with verified hashes (#1762)
- Submit nixpkgs PR (NixOS/nixpkgs#510263) (#1610)
- Add CLI `convert` subcommand integration tests (13 tests) (#1732)
- Add Chocolatey, AUR, Snap install sections to README (#1773)

### Fixed

- Replace hardcoded `/tmp` paths in CLI tests with `NamedTempFile` (#1736, #1739, #1741, #1743)
- Switch Snap base from core22 to core24 for glibc 2.39 compatibility (#1774)

### Changed

- Add missing crates and packages to README workspace tables (#1731)
- Document npm new-package publish procedure in releasing.md (#1748)
- Document AUR, Snap, CocoaPods first-time setup procedures (#1766)

## [0.2.0] - 2026-04-12

### Added

#### WASM / npm (`@chordsketch/wasm`)

- New crate `chordsketch-wasm` exposing the full parse-and-render API to
  JavaScript via `wasm-bindgen`
- npm package `@chordsketch/wasm` published to npmjs.com — dual package
  layout (browser ESM + Node.js CJS) so the same package works in both
  environments without configuration
- Render functions: `renderHtml`, `renderText`, `renderPdf`,
  `renderHtmlWithOptions`, `renderTextWithOptions`, `renderPdfWithOptions`,
  `validate`, `version`
- Render warnings (transpose saturation, chorus recall limits, etc.) routed
  to `console.warn` instead of being silently dropped
- Panic hook via `console_error_panic_hook` — unexpected panics now surface
  as readable messages in the browser console instead of opaque wasm traps

#### Web Playground

- Interactive browser playground deployed to GitHub Pages at
  `https://koedame.github.io/chordsketch/`
- Editor pane with live ChordPro input and three output modes: HTML preview,
  plain text, and PDF download
- Imports `@chordsketch/wasm` via npm for the rendering backend

#### Native Node.js addon (`chordsketch-napi`)

- New crate `chordsketch-napi` providing a native Node.js addon via napi-rs
- Same API surface as the WASM package but as a compiled `.node` binary —
  no WASM runtime overhead
- Transpose parameter accepts any integer (same as CLI and UniFFI bindings);
  values outside `i8` range are clamped before the renderer reduces modulo 12

#### Python (`chordsketch` on PyPI)

- Python package published to PyPI via maturin + UniFFI
- Supports CPython 3.8+ on Linux x86_64/aarch64, macOS aarch64, and
  Windows x86_64
- Uses PyPI Trusted Publishing (OIDC) — no long-lived API token

#### Swift (`ChordSketch` via Swift Package Manager)

- Swift package published via Swift Package Manager pointing to a pre-built
  XCFramework uploaded to each GitHub Release
- Supports macOS 12+, iOS 15+, with both arm64 and x86_64 slices
- Automated checksum update in `Package.swift` after each release via CI

#### Kotlin (`me.koeda:chordsketch` on Maven Central)

- Kotlin/JVM package published to Maven Central under the `me.koeda`
  namespace (reverse-DNS of `koeda.me`)
- Built via Gradle with the Vanniktech maven-publish plugin targeting the
  Sonatype Central Portal
- GPG-signed; sources jar included

#### Ruby (`chordsketch` on RubyGems)

- Ruby gem published to RubyGems.org via UniFFI
- Supports Linux x86_64/aarch64, macOS aarch64, and Windows x86_64
- Uses RubyGems Trusted Publishing (OIDC) — no long-lived API key

#### Docker images

- Multi-arch Docker images (linux/amd64, linux/arm64) published to:
  - `ghcr.io/koedame/chordsketch` (GitHub Container Registry)
  - `docker.io/koedame/chordsketch` (Docker Hub)
- Image tags: `latest` (most recent release), `X.Y.Z`, `X.Y`
- Based on Alpine 3 (release image) and Debian bookworm (build stage)

#### Package managers

- **Homebrew**: `brew tap koedame/tap && brew install chordsketch`
- **Scoop**: `scoop bucket add koedame https://github.com/koedame/scoop-bucket && scoop install chordsketch`
- **winget**: `winget install koedame.chordsketch` (pending Microsoft review)
- Homebrew formula and Scoop manifest auto-updated by CI on each release

### Changed

- `@chordsketch/wasm`: upgraded from broken single-target `0.1.0` (browser
  only, broken on Node.js) to dual-package `0.1.1+`; the Rust crate version
  (returned by `version()`) remains at `0.2.0`

### Fixed

- WASM render warnings were silently dropped via `eprintln!` in browser
  context; they now surface through `console.warn`
- napi binding previously rejected `transpose` values outside `[-12, 12]`
  while all other bindings (CLI, WASM, UniFFI) accept the full `i8` range;
  napi now matches the other bindings by clamping to `i8` range

## [0.1.0] - 2026-04-04

Initial release of ChordSketch.

### Added

#### Core Parser (`chordsketch-chordpro`)

- Full ChordPro file format parser with zero external dependencies
- 100+ directive types supported
- Structured AST representation of songs
- Chord transposition (by semitone count)
- Metadata extraction (`{title}`, `{subtitle}`, `{artist}`, `{key}`, `{meta}`, etc.)
- Section environments: verse, chorus, tab, grid, custom sections
- Chorus recall (`{chorus}`)
- Inline markup (bold, italic, superscript, subscript)
- Delegate environments (ABC, Lilypond, SVG, textblock)
- Conditional directive selectors (instrument, user)
- Multi-song file support (`{new_song}` / `{ns}`)
- Font, size, and color directives (legacy formatting)
- Image directive
- Chord definition and diagram directives (`{define}`, `{chord}`)
- Configuration file system with RRJSON support
- `{transpose}` directive
- Input size limits and parser safety controls

#### Text Renderer (`chordsketch-render-text`)

- Plain text output with chords above lyrics
- Unicode-aware column alignment
- Multi-column layout support
- Section label rendering

#### HTML Renderer (`chordsketch-render-html`)

- Self-contained HTML5 document output
- Chord positioning above lyrics
- Metadata display (title, subtitle, artist)
- Section styling

#### PDF Renderer (`chordsketch-render-pdf`)

- PDF document generation (A4, Helvetica)
- Multi-page layout with page breaks
- Chord diagrams rendering
- Multi-column layout
- Text clipping at column boundaries
- Image embedding
- Font size and color support

#### CLI (`chordsketch`)

- Three output formats: text, HTML, PDF
- Chord transposition via `--transpose`
- Configuration file loading via `--config`
- Runtime config overrides via `--define`
- Instrument selection via `--instrument`
- Multiple input file processing
- Optional default config suppression via `--no-default-configs`

### Security

- Input size limits to prevent memory exhaustion
- Path traversal protections for file operations
- No unsafe code in the core parser

### Compatibility

- Tested against the Perl ChordPro reference implementation
- See [docs/known-deviations.md](docs/known-deviations.md) for known differences

[Unreleased]: https://github.com/koedame/chordsketch/compare/v0.2.0...HEAD
[0.2.0]: https://github.com/koedame/chordsketch/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/koedame/chordsketch/releases/tag/v0.1.0
