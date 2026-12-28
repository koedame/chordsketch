# JSON document format

The language bindings (`@chordsketch/wasm`, `@chordsketch/node`, and the
Python, Swift, Kotlin and Ruby packages) exchange three kinds of JSON
document. Each one is an object that starts with `formatVersion`.

| Document | Returned by | Accepted by | `formatVersion` |
|---|---|---|---|
| [ChordPro](#chordpro-document) | `parseChordpro`, and the `ast` member of `parseChordproWithWarnings` | nothing | 1 |
| [iReal Pro](#ireal-pro-document) | `parseIrealb` | `serializeIrealb` | 1 |
| [Chord typography](#chord-typography-document) | `chordTypography` | nothing | 1 |

The names above are the JavaScript and Kotlin spellings. Python and Ruby
use `parse_chordpro`, `parse_irealb` and so on; Swift uses the same names
as JavaScript.

The Rust crates export each version as a constant:
`chordsketch_chordpro::json::FORMAT_VERSION`,
`chordsketch_ireal::json::FORMAT_VERSION` and
`chordsketch_render_ireal::chord_typography::CHORD_TYPOGRAPHY_FORMAT_VERSION`.

## Version policy

Each of the three documents has its own `formatVersion`.

These changes **keep** the version:

- A new member on any object. Ignore members you do not know.
- In the ChordPro and typography documents, a new value of `kind`, `tag`
  or `style` that describes something the document did not carry before.
  Skip a line, directive, inline span or typography span whose `kind`
  (`tag` for directives) you do not know, and render a comment with an
  unknown `style` as a `normal` one. The set of directive tags in
  particular grows as directives are added. A directive you read as
  `unknown` today can get its own tag later; its `name` and `value` stay as
  they are.

These changes **raise** the version:

- Removing or renaming a member.
- Changing the meaning or the type of a member, including moving content
  that was already in the document to another `kind`.
- A new value in any enumeration of the iReal Pro document. That document
  is read back by `serializeIrealb`, so a value cannot be skipped without
  changing the chart.
- A new value of the ChordPro chord fields `root`, `rootAccidental`,
  `quality` or `accidental`.

## ChordPro document

```json
{ "formatVersion": 1, "songs": [ { "firstLine": 1, "transposedKey": null,
  "metadata": { }, "lines": [ ] } ] }
```

`songs` holds one entry for each `{new_song}` section, in source order,
split the way the renderers split the source. A source without
`{new_song}` has one song. Each song is transposed on its own.

`parseChordproWithWarnings` returns `{ ast, warnings }`: `ast` is the
document as a JSON string and `warnings` is a list of
`{ kind, message, line?, column? }`, where `line` counts from the start of
the source.

The `parse_chordpro` tool of `chordsketch mcp` is not this document: it
returns `{ songs, errors }`, where a song has `metadata` and `lines` only
and is neither transposed nor key-canonicalised.

### Song

| Member | Type | Meaning |
|---|---|---|
| `firstLine` | integer | 1-based source line of `lines[0]`. `lines[i]` is source line `firstLine + i`. |
| `transposedKey` | string or null | The key the song's `{key}` sounds in, when transposition moves it away from the written one. |
| `metadata` | [Metadata](#metadata) | Values collected from the song's metadata directives. |
| `lines` | array of [Line](#line) | Every line of the song in order. A line that cannot be parsed is `empty` and is reported in the warnings. |

Chord names in `lines` are transposed. `metadata` holds the values as
written. `{key}` values that can be read as a key are spelled canonically
(`Gm` and `Gmin` become `G minor`), both in `metadata` and in `lines`.

### Metadata

Single values are a string or null: `title`, `album`, `year`, `key`,
`tempo`, `time`, `capo`, `sortTitle`, `sortArtist`, `copyright`,
`duration`.

Lists are arrays of strings in source order: `subtitles`, `artists`,
`composers`, `lyricists`, `keys`, `tempos`, `times`, `arrangers`, `tags`.
`key`, `tempo` and `time` are the last entry of `keys`, `tempos` and
`times`.

`custom` is an array of `[name, value]` pairs for metadata that has no
field of its own.

### Line

| `kind` | Other members |
|---|---|
| `lyrics` | `value`: `{ "segments": [Segment] }` |
| `directive` | `value`: [Directive](#directive) |
| `comment` | `style`: `normal`, `italic`, `boxed` or `highlight`; `text`: string |
| `sourceComment` | `text`: string (a `#` line, or an empty string for a line that a [selector](configuration.md#selector-filtering) leaves out) |
| `empty` | none |

### Segment

A chord and the lyric text that starts under it.

| Member | Type | Meaning |
|---|---|---|
| `chord` | [Chord](#chord) or null | Null for text with no chord. |
| `text` | string | The lyric text without inline markup. |
| `spans` | array of [Span](#span) | The text with its markup. Empty when the text has none. |
| `sourceColumn` | integer or null | 0-based column, in UTF-16 code units, of the chord's `[` in its source line. |

### Span

| `kind` | Other members |
|---|---|
| `plain` | `value`: string |
| `bold`, `italic`, `highlight`, `comment` | `children`: array of Span |
| `span` | `children`: array of Span; `attributes`: `{ fontFamily, size, foreground, background, weight, style }`, each a string or null |

### Chord

| Member | Type | Meaning |
|---|---|---|
| `name` | string | The chord as written, after transposition. |
| `detail` | object or null | The parsed parts, null when the name is not recognised as a chord. |
| `display` | string or null | Text to show instead of `name`: a `{define}` `display=` value, or an annotation (`[*Coda]`) without its `*`. |

`detail` is `{ root, rootAccidental, quality, extension, bassNote }`:

- `root`: `C`, `D`, `E`, `F`, `G`, `A` or `B`
- `rootAccidental`: `sharp`, `flat` or null
- `quality`: `major`, `minor`, `diminished` or `augmented`
- `extension`: string or null
- `bassNote`: `{ note, accidental }` or null, with the values of `root` and
  `rootAccidental`

### Directive

| Member | Type | Meaning |
|---|---|---|
| `name` | string | The canonical directive name, for example `start_of_chorus`. |
| `value` | string or null | The text after the colon. |
| `kind` | object | `{ "tag": ... }`, with a `value` member for some tags. |
| `selector` | null | Always null: only the directives that apply are in the document, and their selector is removed. |
| `soundingKey` | string, optional | On `{key}`: the key as it sounds, when that differs from `value`. |
| `recall` | object, optional | On `{chorus}`: the chorus as this recall sounds, when that differs from the chorus as defined. `{ "startLine": integer, "lines": [Line] }`, where `startLine` is the source line of `lines[0]`. |

Tags without a `value`:

- Metadata: `title`, `subtitle`, `artist`, `composer`, `lyricist`, `album`,
  `year`, `key`, `tempo`, `time`, `capo`, `sortTitle`, `sortArtist`,
  `arranger`, `copyright`, `duration`, `tag`
- Transposition and recall: `transpose`, `chorus`
- Comments: `comment`, `commentItalic`, `commentBox`, `highlight`
- Sections: `startOfChorus`, `endOfChorus`, `startOfVerse`, `endOfVerse`,
  `startOfBridge`, `endOfBridge`, `startOfTab`, `endOfTab`, `startOfGrid`,
  `endOfGrid`
- Delegate environments: `startOfAbc`, `endOfAbc`, `startOfLy`, `endOfLy`,
  `startOfSvg`, `endOfSvg`, `startOfTextblock`, `endOfTextblock`,
  `startOfMusicxml`, `endOfMusicxml`
- Fonts, sizes and colours: `textFont`, `textSize`, `textColour`, and the
  same three for `chord`, `tab`, `title`, `chorus`, `footer`, `header`,
  `label`, `grid` and `toc` (`chordFont`, `tocColour`, ...)
- Page control: `newPage`, `newPhysicalPage`, `columnBreak`, `columns`,
  `pagetype`
- Songs, chords and diagrams: `newSong`, `define`, `chordDirective`,
  `diagrams`, `noDiagrams`

Tags with a `value`:

| `tag` | `value` |
|---|---|
| `startOfSection`, `endOfSection` | The custom section name. |
| `meta` | The first word of the `{meta}` value. |
| `configOverride` | The dot-separated configuration key. |
| `unknown` | The directive name, lowercased. |
| `image` | `{ src, width, height, scale, title, anchor }`: `src` is a string, the others are a string or null. |

## iReal Pro document

```json
{ "formatVersion": 1, "name": null, "songs": [ ] }
```

| Member | Type | Meaning |
|---|---|---|
| `name` | string or null | The playlist name of an `irealbook://` URL. |
| `songs` | array of Song | Never empty. A single chart is a document with one song. |

Member names in this document are `snake_case`. All numbers are integers.

### Song

| Member | Type |
|---|---|
| `title` | string |
| `composer`, `style` | string or null |
| `key_signature` | `{ "root": Root, "mode": "major" \| "minor" }` |
| `time_signature` | `{ "numerator": 1..12, "denominator": 2 \| 4 \| 8 }` |
| `tempo` | integer 1..65535 or null |
| `transpose` | integer -11..11 |
| `sections` | array of `{ "label": Label, "bars": [Bar] }` |

`Root` is `{ "note": "A".."G", "accidental": "natural" \| "flat" \| "sharp" }`.

`Label` is one of `{ "kind": "letter", "value": <one character> }`,
`{ "kind": "verse" }`, `{ "kind": "intro" }` or
`{ "kind": "custom", "value": <string> }`. An `irealb://` URL stores one
character per label, so `serializeIrealb` writes only the first character of
a `custom` value.

### Bar

| Member | Type | Meaning |
|---|---|---|
| `start`, `end` | `single`, `double`, `final`, `open_repeat` or `close_repeat` | Barlines. |
| `chords` | array of BarChord | |
| `ending` | integer 0..255 or null | Number of the ending bracket; `0` is a bracket without a number. |
| `symbol` | string or null | `segno`, `coda`, `fine`, `fermata`, `break`, `da_capo`, `dal_segno`, or `da_capo` / `dal_segno` followed by `_al_coda`, `_al_fine` or `_al_<ordinal>_end` (`_al_2nd_end`). |
| `repeat_previous` | boolean, optional | Repeats the previous bar. Default false. |
| `no_chord` | boolean, optional | An `N.C.` bar. Default false. |
| `staff_texts` | array, optional | `{ "type": "text", "text": string, "vertical_position"?: 0..74 }` or `{ "type": "repeat_count", "count": integer }`. |
| `system_break_space` | integer 0..3, optional | Extra space before the bar's system. Default 0. |
| `beat_grouping_override` | array of two or more positive integers, optional | For example `[3, 2]`. |
| `time_signature` | object, optional | Present on the bar where the time signature changes. |

### BarChord

| Member | Type | Meaning |
|---|---|---|
| `chord` | Chord | |
| `position` | `{ "beat": integer from 1, "subdivision": integer }` | |
| `size` | `default` or `small`, optional | Default `default`. |
| `kind` | `played` or `slash_repeat`, optional | Default `played`. |

`Chord` is `{ "root": Root, "quality": Quality, "bass": Root | null }`, with
an optional `alternate` member holding another Chord.

`Quality` is `{ "kind": ... }` with `major`, `minor`, `diminished`,
`augmented`, `major7`, `minor7`, `dominant7`, `half_diminished`,
`diminished7`, `suspended2`, `suspended4`, or
`{ "kind": "custom", "value": <string> }`.

### Reading a document back

`serializeIrealb` takes the document `parseIrealb` returns. It writes an
`irealb://` URL for one song without a playlist name, and an `irealbook://`
URL otherwise.

- A missing or unsupported `formatVersion` is an `InvalidArgument` error
  whose message names the supported version.
- Every member not marked optional above is required, and `songs` must hold
  at least one song.
- Members the format does not define are ignored, and they do not survive
  the round trip.
- The parser accepts integers only, and no `\u` surrogate pairs: write
  characters outside the Basic Multilingual Plane as UTF-8. `JSON.stringify`
  does that already; in Python pass `ensure_ascii=False` to `json.dumps`.
- The document is limited to 64 MiB and 128 levels of nesting.

## Chord typography document

`chordTypography` takes one `Chord` of an iReal Pro document as JSON and
returns how to lay out its name.

```json
{ "formatVersion": 1, "spans": [ { "kind": "Root", "text": "C" },
  { "kind": "Extension", "text": "−7" } ] }
```

`kind` is `Root`, `Accidental`, `Extension`, `Slash` or `Bass`, and `text`
is the string to draw, with `♭` and `♯` as their own glyphs.
