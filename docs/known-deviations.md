# Known Deviations from Perl ChordPro

**Compared against**: Perl ChordPro core v6.111.1 (`App::Music::ChordPro`,
release R6.111.1, the version recorded in `.github/upstream-version`).

ChordSketch aims to read the same ChordPro files as the Perl implementation.
It is **not** a drop-in replacement: it does not reproduce the Perl output
byte for byte, it does not implement every directive and configuration key,
and it offers fewer output formats. This document lists the differences that
have been checked.

## What was compared

Perl ChordPro R6.111.1 was run over the 55 files in `tests/corpus/` (see
`tests/corpus/README.md`). The `text` output is compared on every `cargo test`;
the HTML output is not.

### Text output (checked in CI)

`tests/perl-baseline/text/` holds the text Perl prints for each corpus file.
CI does not install Perl;
the test `crates/cli/tests/perl_comparison.rs` renders the same files with
ChordSketch, passes both outputs through the normalisation described below,
and compares them.

<!-- perl-compare:summary:start -->
| Format | Identical after normalisation | Different (listed below) | Perl failed to render |
|--------|-------------------------------|--------------------------|-----------------------|
| `text` | 37 | 8 | 10 |
<!-- perl-compare:summary:end -->

A file whose output still differs after normalisation must be listed in
`tests/perl-baseline/accepted-differences.txt` with a reason. The test fails
when

- a file differs and is not listed (the output got worse),
- a listed file now matches (take it off the list),
- the saved Perl output was made with another release than the one in
  `.github/upstream-version`, or
- a corpus file has no saved Perl output.

The files that still differ:

<!-- perl-compare:accepted:start -->
| File | Why the output differs |
|------|------------------------|
| `delegate/01-abc.cho` | Perl prints nothing between the start and end of the ABC block; ChordSketch prints a note that the block is omitted from text output |
| `delegate/02-lilypond.cho` | Perl prints nothing between the start and end of the LilyPond block; ChordSketch prints a note that the block is omitted from text output |
| `delegate/03-svg.cho` | Perl prints nothing between the start and end of the SVG block; ChordSketch prints a note that the block is omitted from text output |
| `delegate/04-textblock.cho` | Perl's text output leaves out the body of the textblock (R6.101.0 still printed it); ChordSketch prints it |
| `delegate/05-multiple-delegates.cho` | Same as the ABC, LilyPond, SVG and textblock files above, for each block in the file |
| `directives/01-metadata.cho` | `{capo: 2}` lowers every chord by 2 semitones in ChordSketch; Perl prints the chords as written |
| `multi-song/03-songs-with-metadata.cho` | `{capo: 3}` lowers every chord of the second song by 3 semitones in ChordSketch; Perl prints the chords as written. Two of the lowered chords are also spelled `Gbm` and `Db` where F# minor would use sharps |
| `multi-song/04-song-with-transpose.cho` | After `{transpose: 3}` ChordSketch spells the chords for the flat-side key (`Eb`, `Ab`, `Bb`); Perl spells them with sharps (`D#`, `G#`, `A#`) |
<!-- perl-compare:accepted:end -->

To bump the upstream release or change the corpus, install the matching Perl
ChordPro and run `scripts/update-perl-baseline.sh`. It
rewrites the saved output and the generated parts of this document.

#### Normalisation

Both outputs are reduced to a common form before they are compared. Each rule
removes a presentation choice described under "Text Renderer Differences":

| Rule | Effect |
|------|--------|
| Line endings, quotes | CRLF becomes LF; typographic quotes become straight quotes. |
| Title, subtitle | Perl's `-- Title:` / `-- Subtitle:` prefix is dropped. |
| Section markers | `-- Start of verse` and `[Verse]` both become one `SECTION verse` line; Perl's `-- End of ...` line is dropped. |
| Comments | `-- text`, `(text)`, `(*text*)` and `[text]` become one `COMMENT text` line. |
| Chorus recall | Perl's `{chorus}` line is replaced by the text of the preceding chorus. |
| Accidentals | ChordSketch's `♭` and `♯` become `b` and `#`. |
| Hyphen fill | On both sides, runs of hyphens next to a space (`la la la-`, `- note`) become spaces. |
| Blank lines | Blank lines and trailing spaces are ignored. |
| ChordSketch-only lines | The metadata lines (`[Artist: ...]`, `[Capo: ...]`, `[Key: ...]`, ...), `[Image: ...]` lines and grid rows are dropped. |
| Perl-only lines | `-- New page`, `-- Column break` and `-- New song` are dropped. |

What the rules keep: chord names, the column of each chord over the lyrics,
lyric text, and the order of sections. The test suite checks that a changed
chord, a moved chord, a changed lyric and a reordered section each still
make the outputs differ.

What the rules hide, so that a change in these areas is not caught here:

- the number of blank lines between and inside sections;
- hyphens next to a space on either side: Perl's fill hyphens, but also a
  hyphen that the file itself has there (a ` - ` in a lyric, `A-` as a chord
  name), so a change to one of those is not caught;
- whether a comment is plain, italic or boxed, and whether a heading is a
  title or a subtitle;
- the metadata lines, image lines and grid rows ChordSketch prints.

The rules were written against these 55 files. A new corpus file can contain
output the rules do not cover; it then appears as a difference and has to be
either fixed or accepted with a reason.

### HTML output (not compared in CI)

The HTML and PDF output use their own stylesheet and layout and are not
intended to match Perl's markup or page layout. PDF output is not compared at
all. When the HTML output was last compared by hand
(`scripts/compare-with-perl.sh html`), no file was identical, 53 differed and
Perl failed on 2.

What CI also checks is the directive coverage described in the next section.

## Directive coverage

Every documented directive in the R6.111.1 directive table, its abbreviations, the
metadata keys of its default configuration, and its
`chord`/`chorus`/`footer`/`grid`/`label`/`tab`/`text`/`title`/`toc` ×
`font`/`size`/`colour` properties is parsed by ChordSketch, with six
exceptions. The test `crates/chordpro/tests/upstream_directives.rs` holds the
snapshot and fails if either side drifts.

The six names are directives that ChordPro itself documents as obsolete,
deprecated or not implemented. ChordSketch accepts them without error and
ignores them:

| Directive | Upstream status | Upstream behaviour |
|-----------|-----------------|--------------------|
| `{grid}` / `{g}` | obsolete, use `{diagrams}` | same as `{diagrams}` |
| `{no_grid}` / `{ng}` | obsolete, use `{diagrams: off}` | same as `{diagrams: off}` |
| `{titles: left\|right\|center}` | deprecated, use the configuration file | sets title alignment |
| `{pagesize}` | not implemented since ChordPro 5.0 (`{pagetype}` is documented the same way) | the Perl code still maps it to `{pagetype}` |

`{start_of_grille}` / `{end_of_grille}` are left out of this snapshot.
Neither ChordPro's own directive documentation nor this repository's test
corpus corroborates them as directives ChordPro specifically recognises, as
opposed to the generic `start_of_<name>` / `end_of_<name>` fallback that
accepts any name as a custom section (the same path a user-written
`{start_of_intro}` takes). ChordSketch parses them that way: as an ordinary
custom section titled "Grille", not as a grid.

Being parsed is not the same as being rendered the way Perl renders it. The
sections below describe where the output differs.

## Selectors

ChordSketch selects directives by instrument, user and metadata as described
in [Selector Filtering](configuration.md#selector-filtering), with these
differences:

- `user.name` has no default. Perl sets it from the name of the operating
  system account; ChordSketch renders the same song the same way for everyone
  unless the configuration names a user.
- A `{+config.instrument.type}` directive applies to the whole song. Perl
  applies it from the line it is written on.
- `{+config.user.name}` is ignored in a song; the active user comes from the
  configuration only.

## Output formats and configuration

- Perl ChordPro can also produce ChordPro, JSON, LaTeX, Markdown, MMA and
  metadata output. ChordSketch produces `text`, `html` and `pdf` (plus SVG for
  iReal Pro charts).
- Configuration uses the same RRJSON syntax, but ChordSketch reads
  `chordsketch.json` and the keys listed in
  [`docs/configuration.md`](configuration.md). An existing
  `chordpro.json` is not picked up, and upstream keys that ChordSketch does
  not implement are ignored. Among them are `settings.lyrics-only`,
  `settings.suppress-empty-chords`, `keys.*`, `chords.show`,
  `metadata.separator`, and the `pdf.papersize`, `pdf.theme`, `pdf.fonts`,
  `pdf.spacing` and `pdf.chorus` settings: ChordSketch prints A4 pages with its
  own fonts and spacing.
- Delegate environments (`{start_of_abc}`, `{start_of_ly}`) need ABC or
  LilyPond tooling installed on the machine and the matching `delegates.*`
  key set to `true` (they are off by default). Without both the notation is
  not drawn: HTML shows the section label and the source lines as text, while
  plain text and PDF show the label and leave the body out with a note. In the
  HTML run above, Perl failed on the corpus files that use these tools.

## Fonts of iReal chart PNG and PDF export

Perl ChordPro does not draw iReal Pro charts, so this is a limit of
ChordSketch rather than a difference from it. PNG and PDF export draw text
only with fonts built into ChordSketch, never with the fonts of the machine,
so that the result is the same everywhere. SVG output only names font
families and leaves the choice to the program that shows it (each chord and
note states the width it was given, so another font cannot run it into its
neighbour).

- Latin text is set in Roboto and in a subset of Source Serif 4. Japanese,
  Chinese (the common ideographs), Greek and Cyrillic come from Noto Sans CJK
  JP, and `♭` `♮` `♯` from Noto Sans JP.
- Noto Sans CJK JP is carried in one weight and upright only, so Japanese text
  in a bold title or an italic line is drawn in that face.
- A character in none of these fonts is drawn as an empty box. Examples are
  Korean Hangul, Arabic, Hebrew, Thai, Indic scripts, Vietnamese vowels with
  two marks (`ệ`), emoji, rarer ideographs, and symbols such as `♪`, `→`, `①`
  and `Ⅱ`.

## Chord diagrams

- `copy` of a chord that the song does not define takes ChordSketch's built-in
  voicing, which can differ from upstream's.
- A defined shape that does not fit the grid moves the diagram up the neck, or
  adds rows when open strings or a wide shape prevent that. Shapes past fret 24
  are not drawn.
- A chord name that ChordSketch only partly understands gets no diagram.
- A colour given to `diagram` in a `{define}` shows the diagram without that
  colour.
- The `keys` of a chord name that starts with no note letter count from C.

## Font, size and colour directives

| Directives | HTML and React | PDF | Text |
|------------|----------------|-----|------|
| `{textsize}` / `{textcolour}` and the same for `chord`, `tab`, `grid`, `chorus`, `label` and `title` | applied | applied | not applied |
| `{textfont}` and the same for those elements | applied | not applied: the PDF is drawn in Helvetica and Courier | not applied |
| `{header…}` and `{footer…}` | not applied: no running header or footer is drawn | not applied | not applied |
| `{toc…}` | not applied | not applied: the table of contents of a multi-song PDF keeps its built-in style | not applied |

How the applied ones combine:

- A line inside a tab, grid or chorus section takes that section's style. Each
  property the section does not set comes from `{text…}`. A tab or grid inside
  a chorus takes its own style first, then the chorus style.
- Comments take the style of the lines around them.
- Chord names keep the `{chord…}` style. In a grid, `{gridcolour}` colours the
  chords too.
- `{title…}` directives count only before the first lyrics line.
- A section heading takes the `{label…}` style in force where the section
  starts.
- Sizes are in points. In PDF a colour is `#rgb`, `#rrggbb` or one of `black`,
  `white`, `gray`, `grey`, `silver`, `red`, `maroon`, `yellow`, `olive`,
  `lime`, `green`, `aqua`, `cyan`, `teal`, `blue`, `navy`, `fuchsia`,
  `magenta`, `purple`, `orange`, `brown` and `pink`. Any other value is drawn
  black with a warning.

## Text Renderer Differences

The ChordPro specification defines the `.cho` file format but does **not**
prescribe a text output format. Both implementations produce valid
renderings; they differ in presentation style.

### Title Display

| Perl | Rust |
|------|------|
| `-- Title: My Song` | `My Song` |

Perl prefixes the title with `-- Title:`. Rust renders it as a plain heading.

### Accidentals

| Perl | Rust |
|------|------|
| `Bb  F#m7b5` | `B♭  F♯m7♭5` |

Perl prints chord names as written. Rust typesets the accidentals of chord
names with the musical symbols `♭` and `♯`, as it already did for the
`[Key: ...]` line. Each symbol is one column wide, so chords stay aligned over
the lyrics.

### Section Markers

| Perl | Rust |
|------|------|
| `-- Start of verse` | `[Verse]` |
| `-- End of verse` | *(not displayed)* |

Perl uses `-- Start of ...` / `-- End of ...` markers. Rust uses `[Section]`
headers at the start only, matching common lead-sheet convention.

### Comments

| Perl | Rust |
|------|------|
| `-- comment text` | `(comment text)` |
| *(italic)* `-- Play softly` | `(*Play softly*)` |
| *(boxed)* `-- Note` | `[Note]` |

Perl uses `--` prefix for all comment styles. Rust uses parentheses/brackets
with style indicators.

### Metadata Lines

Rust prints the song information under the title and subtitles, one line per
field: `[Artist: ...]`, `[Composer: ...]`, `[Lyricist: ...]`,
`[Arranger: ...]`, `[Capo: ...]`, `[Duration: ...]`, `[Album: ...]`,
`[Year: ...]` and `[Copyright: ...]`. It prints `{key}`, `{tempo}` and `{time}`
where they occur, as `[Key: G major]`, `[Tempo: 120 BPM (Allegro)]` and
`[Time: 4/4]`. Perl prints no such lines in its text output.

The HTML, PDF and text outputs show the same fields; only the wording and
layout differ (HTML shows `by ...`, PDF `Artist: ...`). None of them prints
`{tag}`, `{sorttitle}`, `{sortartist}` or custom metadata.

### Grid Sections

Perl's text output contains only the start and end markers of a
`{start_of_grid}` section. Rust prints the grid rows (`| G . . . | C . . . |`).

### Chorus Recall

Perl prints a literal `{chorus}` for a `{chorus}` recall. Rust repeats the
chorus text.

### Trailing Hyphen

Perl appends `-` to a line that ends in a chord-bearing syllable
(`la la la-`). Rust leaves the lyric as written.

### Smart Quotes

Perl ChordPro performs typographic ("smart") quote conversion on output
(e.g., `'` → `’`). Rust preserves the original characters from the `.cho`
file without modification.

### Blank Line Spacing

Perl inserts extra blank lines between lyrics lines and around sections. Rust
uses single blank lines for section boundaries only, producing a more compact
output.

### Capo

`{capo: N}` lowers every displayed chord by N semitones, so the chords are the
shapes to play with a capo on fret N. The `[Key: ...]` line is lowered with
them: `{key: Bb}` with `{capo: 2}` shows `A♭ major`, the key of those shapes,
and the `[Capo: 2]` line above it says where the capo goes.
Perl prints the chords as written. In the corpus this accounts for
`directives/01-metadata.cho` and `multi-song/03-songs-with-metadata.cho`.

### Chord Spelling After Transposition

After `{transpose: N}` ChordSketch spells the chords for the flat or sharp
side of the circle of fifths that the transposed `{key}` is on (`Eb`, `Ab`,
`Bb` for a song now in Eb). In `multi-song/04-song-with-transpose.cho` Perl
spells the same chords with sharps (`D#`, `G#`, `A#`). The pitches are the
same. An `s` or `f` after the value (`{transpose: 3s}`) picks the spelling in
both programs.

### Line Continuation

A line ending in `\` is joined with the next one. Perl does this everywhere.
ChordSketch leaves verbatim sections (tab, grid, textblock and the delegate
environments) as written, so a `\` in ASCII art or ABC source is kept.

### Delegate Blocks

For `{start_of_abc}`, `{start_of_ly}` and `{start_of_svg}` the text output
cannot show the rendered result. Perl prints the start and end markers with
nothing between them. ChordSketch prints a note that the block is omitted and
can be viewed in the HTML output.

For `{start_of_textblock}` Perl's text output also prints only the markers, so
the text of the block is lost (R6.101.0 still printed it). ChordSketch prints
the text.

## What the differences leave intact

After the normalisation described under "What was compared", the chord names,
the chord positions over the lyrics and the section order of the corpus files
that Perl renders match, except for the files listed there. The test
`crates/cli/tests/perl_comparison.rs` checks this on every run.

## Perl Errors on Test Corpus

With R6.111.1 and the `Text` backend, Perl ChordPro fails on these corpus
files (it exits with an error or prints nothing). ChordSketch renders all of
them. The list is generated from `tests/perl-baseline/perl-failed.txt`.

<!-- perl-compare:perl-failed:start -->
- `basic/01-empty.cho`
- `basic/02-title-only.cho`
- `edge-cases/10-mixed-everything.cho`
- `formatting/01-bold.cho`
- `formatting/02-italic.cho`
- `formatting/03-mixed-markup.cho`
- `formatting/06-span-attrs.cho`
- `formatting/07-unclosed-tags.cho`
- `formatting/08-case-insensitive.cho`
- `formatting/09-markup-with-chords.cho`
<!-- perl-compare:perl-failed:end -->

`basic/01-empty.cho` is an empty file, so Perl prints nothing, and
`basic/02-title-only.cho` has no song body (Perl stops with an undefined array
reference in its text backend). The `formatting/` files and
`edge-cases/10-mixed-everything.cho` use inline markup; Perl stops there with
an undefined font family in its layout code. That may depend on the fonts of
the machine used for the saved output, and was not investigated.

With the `HTML` backend, Perl fails on `delegate/02-lilypond.cho` and
`delegate/05-multiple-delegates.cho`.

The Perl runs above were made with Perl 5.40 on a machine without LilyPond
tooling and with a minimal set of fonts. ABC is rendered by the tooling that
ChordPro bundles. A different environment may change which files Perl fails on.
