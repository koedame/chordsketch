//! Chord transposition — shift all chords in a song by N semitones.
//!
//! The [`transpose`] function walks every chord in a [`Song`] and shifts its
//! root (and bass note, for slash chords) by the given number of semitones,
//! wrapping around the 12-tone chromatic scale.
//!
//! Chords whose notation could not be parsed structurally (i.e., `detail` is
//! `None`) are left unchanged — only their raw `name` is preserved.

use crate::ast::{Chord, ChordDefinition, Directive, DirectiveKind, Line, LyricsSegment, Song};
use crate::chord::{Accidental, ChordDetail, ChordQuality, Note, respell_chord};
use crate::formatting::BodySection;
use crate::grid::transpose_grid_row;

/// The chromatic scale using sharps for enharmonic equivalents.
const SHARP_NAMES: [(Note, Option<Accidental>); 12] = [
    (Note::C, None),
    (Note::C, Some(Accidental::Sharp)),
    (Note::D, None),
    (Note::D, Some(Accidental::Sharp)),
    (Note::E, None),
    (Note::F, None),
    (Note::F, Some(Accidental::Sharp)),
    (Note::G, None),
    (Note::G, Some(Accidental::Sharp)),
    (Note::A, None),
    (Note::A, Some(Accidental::Sharp)),
    (Note::B, None),
];

/// The chromatic scale using flats for enharmonic equivalents.
const FLAT_NAMES: [(Note, Option<Accidental>); 12] = [
    (Note::C, None),
    (Note::D, Some(Accidental::Flat)),
    (Note::D, None),
    (Note::E, Some(Accidental::Flat)),
    (Note::E, None),
    (Note::F, None),
    (Note::G, Some(Accidental::Flat)),
    (Note::G, None),
    (Note::A, Some(Accidental::Flat)),
    (Note::A, None),
    (Note::B, Some(Accidental::Flat)),
    (Note::B, None),
];

/// Convert a note + accidental to a semitone index (0 = C, 11 = B).
fn note_to_semitone(note: Note, accidental: Option<Accidental>) -> u8 {
    let base = match note {
        Note::C => 0,
        Note::D => 2,
        Note::E => 4,
        Note::F => 5,
        Note::G => 7,
        Note::A => 9,
        Note::B => 11,
    };
    match accidental {
        Some(Accidental::Sharp) => (base + 1) % 12,
        Some(Accidental::Flat) => (base + 11) % 12,
        None => base,
    }
}

/// Shift a semitone index by the given number of semitones.
fn shift_semitone(semitone: u8, shift: i8) -> u8 {
    ((i16::from(semitone) + i16::from(shift)).rem_euclid(12)) as u8
}

/// Choose sharp or flat spelling based on the original accidental.
///
/// If the original chord used a flat, the transposed result prefers flats.
/// Otherwise it uses sharps. This preserves the musical intent of the
/// original notation.
fn transposed_note(semitone: u8, prefer_flat: bool) -> (Note, Option<Accidental>) {
    if prefer_flat {
        FLAT_NAMES[semitone as usize]
    } else {
        SHARP_NAMES[semitone as usize]
    }
}

/// Canonical spelling for a chromatic pitch class as a **major** key root.
///
/// Used after transposition to pick the conventional name
/// (e.g. `A#` → `Bb`, `D#` → `Eb`, `G#` → `Ab`) rather than the
/// raw sharp/flat spelling carried over from the source. The
/// table is opinionated and ALWAYS prefers flats for ambiguous
/// black-key pitches (positions 1, 3, 6, 8, 10) — pop and folk
/// chord-sheet authors expect flat spellings (`Db`, `Eb`, `Gb`,
/// `Ab`, `Bb`); classical music sometimes prefers the sharp
/// form but the flat side is the more common pop standard. If
/// you need to preserve the source's sharp spelling for an
/// F#-major song that doesn't transpose, special-case it
/// upstream — `transpose(song, 0)` already short-circuits to
/// preserve the authored key.
///
/// Minor keys have their own table — see
/// [`canonical_key_spelling_for_mode`]; the major table would
/// spell `F#m` / `C#m` / `G#m` as `Gbm` / `Dbm` / `Abm`, which
/// are 9 / 8 / 7-flat keys nobody writes.
///
/// Returns `(note, accidental)` for the canonical major-root
/// spelling.
#[must_use]
pub fn canonical_key_spelling(semitone: u8) -> (Note, Option<Accidental>) {
    canonical_key_spelling_for_mode(semitone, false)
}

/// Canonical spelling for a chromatic pitch class as a key root,
/// given whether the key is minor.
///
/// The spelling is the one with the fewest accidentals in the key
/// signature. Major keys: `Db` (5♭), `Eb` (3♭), `Gb` (6♭, tied with
/// `F#` at 6♯ — flat side wins for pop / folk convention), `Ab`
/// (4♭), `Bb` (2♭). Minor keys: `C#m` (4♯, not `Dbm` at 8♭), `F#m`
/// (3♯, not `Gbm` at 9♭), `G#m` (5♯, not `Abm` at 7♭), `Bbm` (5♭,
/// not `A#m` at 7♯); `Ebm` and `D#m` tie at 6 accidentals, and the
/// flat side wins, matching the `Gb` major tie-break.
#[must_use]
pub fn canonical_key_spelling_for_mode(semitone: u8, is_minor: bool) -> (Note, Option<Accidental>) {
    match semitone % 12 {
        0 => (Note::C, None),
        1 if is_minor => (Note::C, Some(Accidental::Sharp)), // C#m, not Dbm
        1 => (Note::D, Some(Accidental::Flat)),              // Db, not C#
        2 => (Note::D, None),
        3 => (Note::E, Some(Accidental::Flat)), // Eb / Ebm (D#m ties at 6 — flat wins), not D#
        4 => (Note::E, None),
        5 => (Note::F, None),
        6 if is_minor => (Note::F, Some(Accidental::Sharp)), // F#m, not Gbm
        6 => (Note::G, Some(Accidental::Flat)), // Gb (F#/Gb tie — flat-side wins for pop / folk convention)
        7 => (Note::G, None),
        8 if is_minor => (Note::G, Some(Accidental::Sharp)), // G#m, not Abm
        8 => (Note::A, Some(Accidental::Flat)),              // Ab, not G#
        9 => (Note::A, None),
        10 => (Note::B, Some(Accidental::Flat)), // Bb / Bbm, not A#
        11 => (Note::B, None),
        _ => unreachable!(),
    }
}

/// Does the given key spelling sit on the FLAT side of the
/// circle of fifths? Used to decide whether transposed chords
/// in this song should use flat or sharp accidentals.
///
/// Flat-side major keys: `F`, `Bb`, `Eb`, `Ab`, `Db`, `Gb`,
/// `Cb`. Anything with a sharp accidental, plus `C` / `G` / `D`
/// / `A` / `E` / `B`, is sharp-side. For minor keys we look at
/// the relative major's side.
#[must_use]
pub fn key_prefers_flat(root: Note, accidental: Option<Accidental>, is_minor: bool) -> bool {
    match accidental {
        Some(Accidental::Flat) => true,
        Some(Accidental::Sharp) => false,
        None => {
            if is_minor {
                // Relative major of these minor roots is a
                // flat-side key (Dm→F, Gm→Bb, Cm→Eb, Fm→Ab).
                matches!(root, Note::D | Note::G | Note::C | Note::F)
            } else {
                // Only F (no accidental) is flat-side. C major
                // is neutral but defaults to sharps for chromatic
                // accidentals — match the convention.
                matches!(root, Note::F)
            }
        }
    }
}

/// Transpose a [`ChordDetail`] by the given number of semitones.
///
/// Returns a new `ChordDetail` with the root and bass note shifted.
/// Quality and extensions are preserved.
#[must_use]
pub(crate) fn transpose_detail(detail: &ChordDetail, semitones: i8) -> ChordDetail {
    let prefer_flat = detail.root_accidental == Some(Accidental::Flat);

    let root_semitone = note_to_semitone(detail.root, detail.root_accidental);
    let new_semitone = shift_semitone(root_semitone, semitones);
    let (new_root, new_acc) = transposed_note(new_semitone, prefer_flat);

    let new_bass = detail.bass_note.map(|(bass_note, bass_acc)| {
        let bass_prefer_flat = bass_acc == Some(Accidental::Flat);
        let bass_semitone = note_to_semitone(bass_note, bass_acc);
        let new_bass_semitone = shift_semitone(bass_semitone, semitones);
        transposed_note(new_bass_semitone, bass_prefer_flat)
    });

    ChordDetail {
        root: new_root,
        root_accidental: new_acc,
        quality: detail.quality,
        extension: detail.extension.clone(),
        bass_note: new_bass,
    }
}

/// Transpose a single [`Chord`] by the given number of semitones.
///
/// If the chord has a parsed `detail`, both the detail and the display
/// `name` are updated. If the chord could not be parsed (detail is `None`),
/// it is returned unchanged.
///
/// Uses the chord's own root accidental to choose sharp / flat
/// spelling. For song-wide transpose where every chord should
/// follow the SAME spelling convention (matching the target
/// key signature side), use
/// [`transpose_chord_with_style`] instead.
#[must_use]
pub fn transpose_chord(chord: &Chord, semitones: i8) -> Chord {
    match &chord.detail {
        Some(detail) => {
            let new_detail = transpose_detail(detail, semitones);
            let new_name = respell_chord(&chord.name, &new_detail);
            Chord {
                name: new_name,
                detail: Some(new_detail),
                display: chord.display.clone(),
            }
        }
        None => chord.clone(),
    }
}

/// Like [`transpose_chord`] but forces a song-wide flat/sharp
/// spelling preference on every transposed root + bass note.
///
/// Pass `prefer_flat = true` when the song's transposed key is
/// flat-side (F major, Bb major, Eb major, …), and `false` when
/// it's sharp-side (G, D, A, E, B, F#, C#) or the neutral C
/// major. Used by [`transpose`] so a song transposed into
/// e.g. Eb gets every chord re-spelled with flats (avoiding
/// the mixed `D#` / `Ab` output you'd otherwise get from
/// per-chord style preservation).
#[must_use]
pub fn transpose_chord_with_style(chord: &Chord, semitones: i8, prefer_flat: bool) -> Chord {
    match &chord.detail {
        Some(detail) => {
            let new_detail = transpose_detail_with_style(detail, semitones, prefer_flat);
            let new_name = respell_chord(&chord.name, &new_detail);
            Chord {
                name: new_name,
                detail: Some(new_detail),
                display: chord.display.clone(),
            }
        }
        None => chord.clone(),
    }
}

/// Like [`transpose_detail`] but forces a song-wide
/// flat/sharp spelling on root + bass. See
/// [`transpose_chord_with_style`].
#[must_use]
pub(crate) fn transpose_detail_with_style(
    detail: &ChordDetail,
    semitones: i8,
    prefer_flat: bool,
) -> ChordDetail {
    let root_semitone = note_to_semitone(detail.root, detail.root_accidental);
    let new_semitone = shift_semitone(root_semitone, semitones);
    let (new_root, new_acc) = transposed_note(new_semitone, prefer_flat);

    let new_bass = detail.bass_note.map(|(bass_note, bass_acc)| {
        let bass_semitone = note_to_semitone(bass_note, bass_acc);
        let new_bass_semitone = shift_semitone(bass_semitone, semitones);
        transposed_note(new_bass_semitone, prefer_flat)
    });

    ChordDetail {
        root: new_root,
        root_accidental: new_acc,
        quality: detail.quality,
        extension: detail.extension.clone(),
        bass_note: new_bass,
    }
}

/// Transpose all chords in a [`Song`] by the given number of semitones.
///
/// Returns a new `Song` with every chord shifted. Metadata, directives,
/// comments, and lyrics text are preserved. Chords without a parsed
/// `detail` are left unchanged.
///
/// A shift of 0 produces an equivalent copy.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse;
/// use chordsketch_chordpro::transpose::transpose;
///
/// let song = parse("[G]Hello [C]world").unwrap();
/// let transposed = transpose(&song, 2); // up 2 semitones
/// // G → A, C → D
/// let first_line = &transposed.lines[0];
/// if let chordsketch_chordpro::ast::Line::Lyrics(l) = first_line {
///     assert_eq!(l.segments[0].chord.as_ref().unwrap().name(), "A");
///     assert_eq!(l.segments[1].chord.as_ref().unwrap().name(), "D");
/// }
/// ```
#[must_use]
pub fn transpose(song: &Song, semitones: i8) -> Song {
    // A zero shift is a no-op — preserve the source's chord
    // spellings byte-for-byte instead of re-spelling through
    // the canonical table. Callers (notably the wasm parser at
    // `transpose_steps != 0`) already guard against this case,
    // but the public `transpose()` entry must round-trip
    // correctly so `{key: F#}` with no shift doesn't get
    // rewritten to `Gb`.
    if semitones == 0 {
        return song.clone();
    }
    // Pick a song-wide flat/sharp preference based on the
    // TRANSPOSED key (= the key signature the player reads
    // after the transpose is applied). Every chord gets
    // re-spelled with that preference so the output is
    // consistent — no mixed `D#` / `Ab` in a song that's
    // landed in Eb. Falls back to per-chord style preservation
    // when the song has no parseable `{key}`.
    let prefer_flat = transposed_key_prefers_flat(&song.metadata, semitones);
    let mut section = BodySection::default();
    let new_lines = song
        .lines
        .iter()
        .map(|line| {
            let in_grid = section.is_grid();
            if let Line::Directive(directive) = line {
                section.apply(&directive.kind);
            }
            transpose_line_with_style(line, semitones, prefer_flat, in_grid)
        })
        .collect();

    // Leave `metadata` untouched — the AST's `{key}` holds the
    // AUTHORED key, and the transposed value is communicated to
    // consumers via a separate channel (e.g. wasm returns it as
    // a sibling field). Renderers and consumers that want the
    // transposed-key spelling call `canonical_transposed_key`
    // explicitly.
    Song {
        metadata: song.metadata.clone(),
        lines: new_lines,
    }
}

/// `line` with its chords, or its transposable `{define}` / `{chord}` name,
/// shifted by `semitones` and spelled on the given side. The chords of a row
/// inside a grid are in its text.
pub(crate) fn transpose_line_with_style(
    line: &Line,
    semitones: i8,
    prefer_flat: bool,
    in_grid: bool,
) -> Line {
    match line {
        Line::Lyrics(lyrics_line) if in_grid => {
            let mut row = lyrics_line.clone();
            for segment in &mut row.segments {
                segment.text = transpose_grid_row(&segment.text, semitones, prefer_flat);
            }
            Line::Lyrics(row)
        }
        Line::Lyrics(lyrics_line) => Line::Lyrics(transpose_lyrics_with_style(
            lyrics_line,
            semitones,
            prefer_flat,
        )),
        Line::Directive(directive) => Line::Directive(
            transpose_transposable_define_with_style(directive, semitones, prefer_flat)
                .unwrap_or_else(|| directive.clone()),
        ),
        other => other.clone(),
    }
}

/// Compute the canonical spelling for the song's primary
/// `{key}` after transposition by `semitones`. Pop / folk
/// convention: prefer flats for ambiguous black-key pitches
/// (`Bb` over `A#`, `Eb` over `D#`, `Gb` over `F#`, etc.) — the
/// preference is derived per-key via a private heuristic. For
/// callers that need explicit control over flat-vs-sharp
/// (e.g. to match the chord-line spelling decided by
/// [`transposed_key_prefers_flat`]), use
/// [`canonical_transposed_key_with_style`].
///
/// This "simple" variant emits a spelled-out major / minor key
/// label (transposed root + accidental + `" major"` / `" minor"`)
/// and so cannot represent a mode or a slash-bass. It therefore
/// returns `None` for a modal `{key}` (e.g. `{key: C dorian}`)
/// rather than fabricating a misleading major label like
/// `D major` — callers fall back to the authored value. Use
/// [`canonical_transposed_key_with_style`] when you need to
/// preserve the modal qualifier and the slash-bass (every Rust
/// renderer's inline `{key:}` marker does, per #2522).
///
/// Returns `None` when the song key is not a key per [`crate::key::parse_key`]
/// (a chord extension like `{key: G7}`, a non-note root), **or** when it is a
/// modal key — callers fall back to displaying the authored value verbatim and
/// untransposed, so a non-key `{key}` is never silently shifted on a guessed
/// quality and a mode is never silently flattened to a major label.
#[must_use]
pub fn canonical_transposed_key(song_key: Option<&str>, semitones: i8) -> Option<String> {
    // `parse_key` is the single source of truth: a recognised key is lowered
    // straight to a `ChordDetail` (no second permissive parse), and a non-key
    // value ({key: G7}, {key: H}, …) returns None so the caller renders it as
    // authored instead of transposing a guessed quality.
    let key = crate::key::parse_key(song_key?)?;
    // A bare major/minor label can't carry a mode; defer to the authored value
    // (the `_with_style` variant is the one that preserves `C dorian` → `D
    // dorian`).
    if matches!(key.mode, crate::key::KeyMode::Mode(_)) {
        return None;
    }
    let detail = key.to_chord_detail();
    let transposed = transpose_detail_with_style(
        &detail,
        semitones,
        key_prefers_flat_for_song(&detail, semitones),
    );
    Some(canonical_key_string(&transposed))
}

/// Compute the transposed canonical spelling for a `{key:}`
/// directive value, **preserving the modal qualifier and the
/// slash-bass note** (`{key: C dorian}` ↦ `D dorian` at +2;
/// `{key: G/B}` ↦ `A/C#` at +2). The caller provides
/// `prefer_flat` explicitly so the displayed key uses the SAME
/// flat/sharp preference the chord lines do (the renderer
/// computes `prefer_flat = transposed_key_prefers_flat(&song.metadata,
/// semitones)` and passes it in — the two decisions MUST agree, or a song
/// with mid-song `{key:}` changes can surface the same pitch as
/// `A♭` (key marker) and `G#` (chord lines) in the same vicinity;
/// see #2522).
///
/// This is the strictly-superset variant of
/// [`canonical_transposed_key`] used by every Rust renderer when
/// rendering the inline `{key:}` marker. It preserves what the
/// simpler helper drops: the modal qualifier (`" <mode>"` extension
/// text, kept verbatim because it's not a transposable music-theory
/// token) and the slash `/bass` (transposed alongside the root).
/// Non-modal keys spell out `" minor"` / `" major"`.
///
/// Returns `None` when the value is not a key per [`crate::key::parse_key`] —
/// same contract as [`canonical_transposed_key`] minus the modal exclusion. A
/// lenient minor spelling (`G minor`), a modal qualifier (`C dorian`), and a
/// slash-bass (`G/B`) are all keys and preserved; a non-key value (`G7`, `H`)
/// returns `None` so the caller shows it verbatim.
#[must_use]
pub fn canonical_transposed_key_with_style(
    song_key: Option<&str>,
    semitones: i8,
    prefer_flat: bool,
) -> Option<String> {
    // Single parse → `ChordDetail` (see `canonical_transposed_key`);
    // no second permissive parse, so the two parsers cannot drift.
    let detail = crate::key::parse_key(song_key?)?.to_chord_detail();
    let transposed = transpose_detail_with_style(&detail, semitones, prefer_flat);
    Some(transposed_key_display_string(&transposed))
}

/// Canonical display spelling for a `{key:}` directive value, for **any**
/// transpose offset. At a zero offset this normalises the
/// authored spelling to its canonical form (`Gm` → `G minor`, `Gmin` →
/// `G minor`, `C Dorian` → `C dorian`) without re-spelling the accidental; at a
/// non-zero offset it defers to [`canonical_transposed_key_with_style`] (which applies
/// the song-wide `prefer_flat`). Returns `None` when the value is not a key
/// (chord extensions, no note-letter root) so the caller renders it verbatim.
///
/// This is the single helper every Rust renderer routes its inline `{key:}`
/// marker through, so the editor stays lenient while the rendered key is
/// always canonical — and identical across text / HTML / PDF.
#[must_use]
pub fn canonical_key_for_display(
    song_key: Option<&str>,
    semitones: i8,
    prefer_flat: bool,
) -> Option<String> {
    if semitones == 0 {
        // Canonical form straight from the parsed key — preserves the authored
        // accidental side (no `prefer_flat` re-spelling when nothing moved).
        Some(crate::key::parse_key(song_key?)?.to_string())
    } else {
        canonical_transposed_key_with_style(song_key, semitones, prefer_flat)
    }
}

fn key_prefers_flat_for_song(detail: &ChordDetail, semitones: i8) -> bool {
    let root_semitone = note_to_semitone(detail.root, detail.root_accidental);
    let new_semitone = shift_semitone(root_semitone, semitones);
    let is_minor = detail.quality == ChordQuality::Minor;
    let (new_root, new_acc) = canonical_key_spelling_for_mode(new_semitone, is_minor);
    key_prefers_flat(new_root, new_acc, is_minor)
}

/// Compute the canonical-spelling string for a transposed key
/// detail. A key is a root + a spelled-out quality word (not a
/// chord type), so this emits e.g. `"Bb major"` / `"F# minor"`.
///
/// `extension` and `bass_note` are intentionally dropped here —
/// see [`canonical_transposed_key`]'s doc-comment. Callers that
/// need to preserve those should use
/// [`canonical_transposed_key_with_style`] /
/// [`transposed_key_display_string`].
fn canonical_key_string(detail: &ChordDetail) -> String {
    let root_semitone = note_to_semitone(detail.root, detail.root_accidental);
    let (new_root, new_acc) =
        canonical_key_spelling_for_mode(root_semitone, detail.quality == ChordQuality::Minor);
    let mut s = String::new();
    s.push(match new_root {
        Note::C => 'C',
        Note::D => 'D',
        Note::E => 'E',
        Note::F => 'F',
        Note::G => 'G',
        Note::A => 'A',
        Note::B => 'B',
    });
    if let Some(acc) = new_acc {
        match acc {
            Accidental::Sharp => s.push('#'),
            Accidental::Flat => s.push('b'),
        }
    }
    // Spelled-out canonical quality: `" minor"` / `" major"`, routed
    // through `key::quality_word` so this matches `Key`'s Display and the
    // `_with_style` builder. This variant never carries a mode (modal keys
    // return early in `canonical_transposed_key`), so the boolean is enough.
    s.push_str(crate::key::quality_word(
        detail.quality == ChordQuality::Minor,
    ));
    s
}

/// Format an already-transposed `ChordDetail` as a key-display
/// string that preserves the modal qualifier and slash-bass
/// (sister to [`ChordDetail`]'s `Display` impl, but emits the
/// **spelled-out** canonical quality `" major"` / `" minor"`
/// rather than a chord-type suffix).
///
/// Unlike [`canonical_key_string`], this trusts the spelling the
/// caller already picked (via `transpose_detail_with_style`'s
/// `prefer_flat` argument) instead of re-spelling through the
/// `canonical_key_spelling` table. That keeps the displayed key
/// in lockstep with the chord lines.
fn transposed_key_display_string(detail: &ChordDetail) -> String {
    let mut s = String::new();
    s.push(match detail.root {
        Note::C => 'C',
        Note::D => 'D',
        Note::E => 'E',
        Note::F => 'F',
        Note::G => 'G',
        Note::A => 'A',
        Note::B => 'B',
    });
    if let Some(acc) = detail.root_accidental {
        match acc {
            Accidental::Sharp => s.push('#'),
            Accidental::Flat => s.push('b'),
        }
    }
    // Quality / mode word. A modal key lowers to `ChordQuality::Major` with the
    // mode in `extension` (e.g. `" dorian"`), so the extension branch MUST win —
    // otherwise a modal key would render the impossible `"C major dorian"`. A
    // non-modal key has no extension and spells out `" minor"` / `" major"`
    // via the shared `key::quality_word`, matching `Key`'s Display.
    if let Some(ref ext) = detail.extension {
        // Extension is verbatim source text (e.g. " dorian", " mixolydian") —
        // not a transposable theory token, so we preserve it.
        s.push_str(ext);
    } else {
        s.push_str(crate::key::quality_word(
            detail.quality == ChordQuality::Minor,
        ));
    }
    // Slash bass — the bass note IS transposed in lockstep with the
    // root via `transpose_detail_with_style`.
    if let Some((bass, bass_acc)) = detail.bass_note {
        s.push('/');
        s.push(match bass {
            Note::C => 'C',
            Note::D => 'D',
            Note::E => 'E',
            Note::F => 'F',
            Note::G => 'G',
            Note::A => 'A',
            Note::B => 'B',
        });
        if let Some(acc) = bass_acc {
            match acc {
                Accidental::Sharp => s.push('#'),
                Accidental::Flat => s.push('b'),
            }
        }
    }
    s
}

/// Decide whether the song's transposed key is on the flat side
/// of the circle of fifths. Used by [`transpose`] to pick a
/// single spelling preference for the whole song.
/// Public wrapper: decide whether chords in `metadata`'s song
/// should be re-spelled with flats after transposing by
/// `semitones`. Renderers call this once at the top of their
/// entry point so every per-chord call to
/// [`transpose_chord_with_style`] picks the same side of the
/// circle of fifths — keeping chord lines internally consistent
/// (no mixed `D#` / `Ab`) when the song lands on a flat-side
/// key like `Eb`.
///
/// Returns `false` for unparseable / missing keys, so songs
/// without a `{key}` fall back to sharp-side (matches the
/// per-chord legacy [`transpose_chord`] behaviour for that
/// case).
#[must_use]
pub fn transposed_key_prefers_flat(metadata: &crate::ast::Metadata, semitones: i8) -> bool {
    let Some(key_str) = metadata.key.as_deref() else {
        return false;
    };
    // Route through the strict key parser so the flat/sharp decision agrees
    // with the displayed key, the glyph, and the audition on what a key is.
    // Malformed keys fall back to sharp-side (the historical default).
    let Some(key) = crate::key::parse_key(key_str) else {
        return false;
    };
    let root_semitone = note_to_semitone(key.root, key.accidental);
    let new_semitone = shift_semitone(root_semitone, semitones);
    let (new_root, new_acc) = canonical_key_spelling_for_mode(new_semitone, key.is_minor());
    key_prefers_flat(new_root, new_acc, key.is_minor())
}

/// Transpose every chord in a lyrics line using a fixed
/// flat/sharp style.
fn transpose_lyrics_with_style(
    lyrics_line: &crate::ast::LyricsLine,
    semitones: i8,
    prefer_flat: bool,
) -> crate::ast::LyricsLine {
    let new_segments = lyrics_line
        .segments
        .iter()
        .map(|seg| {
            let new_chord = seg
                .chord
                .as_ref()
                .map(|c| transpose_chord_with_style(c, semitones, prefer_flat));
            LyricsSegment {
                chord: new_chord,
                text: seg.text.clone(),
                spans: seg.spans.clone(),
                // Transposing rewrites the displayed chord name, not the
                // source: the `[` stays at the same source column, so carry
                // the original through unchanged (#2634).
                source_column: seg.source_column,
                position: seg.position,
            }
        })
        .collect();
    crate::ast::LyricsLine {
        segments: new_segments,
    }
}

/// If `directive` is a `{define: [X]}` or `{chord: [X]}` directive whose
/// chord name was written in the transposable bracket form (R6.100.0),
/// return a clone of the directive with the chord name shifted by
/// `semitones`. Returns `None` for any other directive (including
/// non-bracket / "fixed" defines), so the caller can keep the original
/// node untouched — matching upstream `Song.pm:define_chord`'s default
/// `$fixed = 1` path.
///
/// The re-emitted value preserves the bracket form: a transposable
/// `{define: [A]}` shifted by 2 becomes `{define: [B]}`. Bracket form
/// disallows other attributes (see [`ChordDefinition::parse_value`]), so
/// the rewrite is just `[<new_name>]`.
/// Routes through
/// [`transpose_chord_with_style`] so the song-wide flat/sharp
/// preference is applied to defined chord names too.
fn transpose_transposable_define_with_style(
    directive: &Directive,
    semitones: i8,
    prefer_flat: bool,
) -> Option<Directive> {
    if !matches!(
        directive.kind,
        DirectiveKind::Define | DirectiveKind::ChordDirective
    ) {
        return None;
    }
    let value = directive.value.as_deref()?;
    let def = ChordDefinition::parse_value(value);
    if !def.transposable {
        return None;
    }
    let chord = Chord::new(&def.name);
    let transposed = transpose_chord_with_style(&chord, semitones, prefer_flat);
    let new_value = format!("[{}]", transposed.name);
    Some(Directive {
        name: directive.name.clone(),
        value: Some(new_value),
        kind: directive.kind.clone(),
        selector: directive.selector.clone(),
        position: directive.position,
    })
}

/// The clamped result of composing two or three transpose operands,
/// paired with a diagnostic flag indicating whether the exact
/// arithmetic overflowed `i8` (in which case `offset` was clamped to
/// the nearest bound and the renderer should emit a user-visible
/// warning).
///
/// Returned by both [`combine_transpose`] and [`effective_transpose`].
/// The named struct (rather than a bare `(i8, bool)` tuple) lets the
/// invariant "saturated = the offset was silently clamped" live at the
/// type layer instead of in doc comments, and prevents accidental
/// field reordering at destructuring sites.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
#[non_exhaustive]
pub struct TransposeResult {
    /// The composed semitone offset, clamped to `i8::MIN..=i8::MAX`.
    pub offset: i8,
    /// `true` when the exact composition would have overflowed `i8`
    /// and the [`offset`] field carries a saturated value. Renderers
    /// surface this as a user-visible "transpose offset … clamped to …"
    /// warning so the user is not silently misled by the clamp.
    ///
    /// [`offset`]: TransposeResult::offset
    pub saturated: bool,
}

/// Combine a file-level transpose offset with a CLI transpose offset.
///
/// `offset` is the clamped sum and `saturated` is `true` if the exact
/// sum would have overflowed `i8`. The returned [`TransposeResult`]
/// is already `#[must_use]`, so callers cannot discard the saturation
/// flag silently.
pub fn combine_transpose(file_offset: i8, cli_offset: i8) -> TransposeResult {
    let exact = file_offset as i16 + cli_offset as i16;
    let saturated = !(i8::MIN as i16..=i8::MAX as i16).contains(&exact);
    TransposeResult {
        offset: file_offset.saturating_add(cli_offset),
        saturated,
    }
}

/// Compose a song's effective transpose offset from the file-level
/// `{transpose}` value, the CLI / API transpose offset, and the song's
/// `{capo}` value.
///
/// The rule is `file + cli - capo`: a capo on fret `N` lets the guitarist
/// keep the song's sounding pitch while displaying chord names shifted
/// down by `N` semitones (the shapes they actually hold). Capo therefore
/// subtracts from the chord-line offset, in contrast to `{transpose}` /
/// `--transpose` which add to it.
///
/// `offset` is the clamped result and `saturated` is `true` if the exact
/// arithmetic would have overflowed `i8`. Saturation semantics mirror
/// [`combine_transpose`] so renderers can route through one rule
/// without special-casing capo.
///
/// `capo` is the song's validated capo position in semitones (`1..=24`
/// for an in-range `{capo}` directive, `0` for "no capo" / unset /
/// out-of-range — call sites should derive `capo` from
/// [`crate::ast::Metadata::capo_validated`], which already rejects
/// values outside the guitarist-meaningful range).
///
/// Capo is subtracted because a guitarist who sets `{capo: N}` expects to
/// see the chord shapes to hold with the capo on, i.e. the names shifted
/// down by `N` semitones.
///
/// # Panics
///
/// In debug builds, panics if `capo > 24`. `capo_validated` already
/// caps the meaningful range at 24 frets; a larger value indicates a
/// bug at the call site rather than legitimate input. Release builds
/// silently clamp (the arithmetic itself is overflow-safe via `i16`).
pub fn effective_transpose(file_offset: i8, cli_offset: i8, capo: u8) -> TransposeResult {
    debug_assert!(
        capo <= 24,
        "capo {capo} exceeds the 1..=24 range guarded by Metadata::capo_validated",
    );
    let exact = file_offset as i16 + cli_offset as i16 - capo as i16;
    let saturated = !(i8::MIN as i16..=i8::MAX as i16).contains(&exact);
    let clamped = exact.clamp(i8::MIN as i16, i8::MAX as i16) as i8;
    TransposeResult {
        offset: clamped,
        saturated,
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chord::parse_chord;

    // --- canonical_key_spelling ---

    #[test]
    fn canonical_key_spelling_prefers_flat_for_black_keys() {
        // 12-tone chromatic spellings used in pop / folk
        // chord-sheet conventions.
        assert_eq!(canonical_key_spelling(0), (Note::C, None));
        assert_eq!(canonical_key_spelling(1), (Note::D, Some(Accidental::Flat)));
        assert_eq!(canonical_key_spelling(3), (Note::E, Some(Accidental::Flat)));
        assert_eq!(canonical_key_spelling(6), (Note::G, Some(Accidental::Flat)));
        assert_eq!(canonical_key_spelling(8), (Note::A, Some(Accidental::Flat)));
        assert_eq!(
            canonical_key_spelling(10),
            (Note::B, Some(Accidental::Flat))
        );
    }

    #[test]
    fn canonical_key_spelling_for_mode_uses_conventional_minor_keys() {
        let minor = |n| canonical_key_spelling_for_mode(n, true);
        assert_eq!(minor(1), (Note::C, Some(Accidental::Sharp)));
        assert_eq!(minor(3), (Note::E, Some(Accidental::Flat)));
        assert_eq!(minor(6), (Note::F, Some(Accidental::Sharp)));
        assert_eq!(minor(8), (Note::G, Some(Accidental::Sharp)));
        assert_eq!(minor(10), (Note::B, Some(Accidental::Flat)));
        // Major keys are unchanged by the mode-aware entry point.
        for n in 0..12 {
            assert_eq!(
                canonical_key_spelling_for_mode(n, false),
                canonical_key_spelling(n)
            );
        }
    }

    #[test]
    fn transposed_minor_key_never_lands_on_gbm_dbm_or_abm() {
        // Am shifted to every pitch class: the transposed key and the
        // chord lines must use the conventional minor-key spelling.
        let expected = [
            (0, "A minor"),
            (1, "Bb minor"),
            (2, "B minor"),
            (3, "C minor"),
            (4, "C# minor"),
            (5, "D minor"),
            (6, "Eb minor"),
            (7, "E minor"),
            (8, "F minor"),
            (9, "F# minor"),
            (10, "G minor"),
            (11, "G# minor"),
        ];
        for (shift, key) in expected {
            let shift_i8 = shift as i8;
            assert_eq!(
                canonical_transposed_key(Some("Am"), shift_i8).as_deref(),
                Some(key),
                "canonical_transposed_key(Am, {shift})"
            );
        }
    }

    #[test]
    fn transpose_minor_song_spells_sharp_side_minor_chords_with_sharps() {
        let chords = |input: &str, semitones: i8| -> Vec<String> {
            let song = transpose(&parse_song(input), semitones);
            song.lines
                .iter()
                .filter_map(|l| match l {
                    Line::Lyrics(l) => Some(l),
                    _ => None,
                })
                .flat_map(|l| l.segments.iter().filter_map(|s| s.chord.as_ref()))
                .map(|c| c.name.clone())
                .collect()
        };
        let src = "{key: Am}\n[Am]a [Dm]b [E]c";
        assert_eq!(chords(src, -3), ["F#m", "Bm", "C#"]);
        assert_eq!(chords(src, 4), ["C#m", "F#m", "G#"]);
        assert_eq!(chords(src, 3), ["Cm", "Fm", "G"]);
        assert_eq!(chords(src, 8), ["Fm", "Bbm", "C"]);
    }

    // --- transpose(song, …) normalises spelling song-wide ---

    fn parse_song(input: &str) -> Song {
        crate::parser::parse(input).expect("parse failed")
    }

    #[test]
    fn canonical_transposed_key_normalises_to_pop_spelling() {
        // C major transposed +1 lands at canonical Db (NOT C#),
        // even though the chromatic-shift table would otherwise
        // emit C# for a source with no flat accidental. The quality
        // is spelled out.
        assert_eq!(
            canonical_transposed_key(Some("C"), 1).as_deref(),
            Some("Db major")
        );
        // C +10 → Bb (NOT A#).
        assert_eq!(
            canonical_transposed_key(Some("C"), 10).as_deref(),
            Some("Bb major")
        );
        // C +3 → Eb (NOT D#).
        assert_eq!(
            canonical_transposed_key(Some("C"), 3).as_deref(),
            Some("Eb major")
        );
        // C +8 → Ab (NOT G#).
        assert_eq!(
            canonical_transposed_key(Some("C"), 8).as_deref(),
            Some("Ab major")
        );
        // Missing key returns None.
        assert_eq!(canonical_transposed_key(None, 1), None);
    }

    #[test]
    fn transpose_song_keeps_authored_key_in_metadata() {
        // `transpose(song, …)` re-spells the chord LINES with the
        // target key's flat/sharp side preference, but leaves
        // `metadata.key` alone — that field is the AUTHORED key.
        // Renderers / wasm communicate the transposed value
        // through a separate channel.
        let song = parse_song("{key: C}\n[C]Hello");
        let transposed = transpose(&song, 1);
        assert_eq!(transposed.metadata.key.as_deref(), Some("C"));
    }

    #[test]
    fn transpose_song_picks_flat_or_sharp_side_per_target_key() {
        // C transposed +3 → Eb (flat-side). Chords like F# would
        // re-spell as flats (Gb).
        let song = parse_song("{key: C}\n[F#]Hello");
        let transposed = transpose(&song, 3);
        // `metadata.key` stays as authored `"C"`; the canonical
        // transposed spelling is exposed via the dedicated helper.
        assert_eq!(transposed.metadata.key.as_deref(), Some("C"));
        assert_eq!(
            canonical_transposed_key(Some("C"), 3).as_deref(),
            Some("Eb major")
        );
        // Walk the lyrics to find the transposed chord.
        let chord_names: Vec<&str> = transposed
            .lines
            .iter()
            .filter_map(|line| {
                if let Line::Lyrics(l) = line {
                    l.segments
                        .iter()
                        .find_map(|s| s.chord.as_ref().map(|c| c.name.as_str()))
                } else {
                    None
                }
            })
            .collect();
        // F# transposed +3 = A. Spelling is canonical for an
        // Eb-major song, but A has no accidental either way.
        // Use a more interesting example: F# transposed +3 → A,
        // but we expect chord_names = ["A"].
        assert_eq!(chord_names, vec!["A"]);
    }

    #[test]
    fn transpose_song_normalises_a_sharp_to_b_flat() {
        // C transposed +10 → A#/Bb. Canonical is Bb.
        let song = parse_song("{key: C}\n[C]Hi");
        let transposed = transpose(&song, 10);
        // metadata.key unchanged (authored C). canonical spelling = Bb.
        assert_eq!(transposed.metadata.key.as_deref(), Some("C"));
        assert_eq!(
            canonical_transposed_key(Some("C"), 10).as_deref(),
            Some("Bb major")
        );
    }

    #[test]
    fn transpose_song_landing_on_g_uses_sharps() {
        // C transposed +7 → G (sharp-side). A song that lands on
        // G should keep sharp accidentals for chromatic chords.
        let song = parse_song("{key: C}\n[F]Hi");
        let transposed = transpose(&song, 7);
        // metadata.key unchanged (authored C). canonical spelling = G.
        assert_eq!(transposed.metadata.key.as_deref(), Some("C"));
        assert_eq!(
            canonical_transposed_key(Some("C"), 7).as_deref(),
            Some("G major")
        );
    }

    #[test]
    fn transpose_song_landing_on_flat_key_normalises_chord_chromatics() {
        // C transposed +3 → Eb (flat-side). A C# chord (which
        // would parse as enharmonic Db at +3) should land as Db,
        // not C#... wait, C# transposed +3 = E. Better example:
        // C transposed +6 → F#. Then C# transposed +6 = G.
        // Let's test the flat-side case with a chord that has a
        // sharp in the source but should be re-spelled flat:
        // Source: C with C# chord. Transpose +3 → Eb song. C# +3
        // = E (natural), no spelling ambiguity. Hmm.
        // Use a clearer case: source C major with a D# chord
        // transposed +3 → Eb song. D# +3 = F# in sharp spelling
        // or Gb in flat. We expect Gb for the flat-side target.
        let song = parse_song("{key: C}\n[D#]Hi");
        let transposed = transpose(&song, 3);
        // metadata.key unchanged; canonical lookup gives Eb.
        assert_eq!(
            canonical_transposed_key(Some("C"), 3).as_deref(),
            Some("Eb major")
        );
        let chord_name = transposed
            .lines
            .iter()
            .find_map(|line| {
                if let Line::Lyrics(l) = line {
                    l.segments
                        .iter()
                        .find_map(|s| s.chord.as_ref().map(|c| c.name.clone()))
                } else {
                    None
                }
            })
            .expect("expected a chord");
        // Flat-side target → Gb, not F#.
        assert_eq!(chord_name, "Gb");
    }

    // `metadata.keys` is the AUTHORED list; `transpose(song, …)`
    // does not re-spell it. Consumers that want the canonical
    // transposed spelling call `canonical_transposed_key`
    // directly for each entry.

    // --- non-C-rooted source keys ---

    #[test]
    fn canonical_transposed_key_from_flat_source_keys() {
        // Eb +2 → F (no accidental either way; F is canonical).
        assert_eq!(
            canonical_transposed_key(Some("Eb"), 2).as_deref(),
            Some("F major")
        );
        // F +1 → Gb (flat-side; F is already flat-side).
        assert_eq!(
            canonical_transposed_key(Some("F"), 1).as_deref(),
            Some("Gb major")
        );
        // Bb +2 → C (sharp-side, but C has no accidental).
        assert_eq!(
            canonical_transposed_key(Some("Bb"), 2).as_deref(),
            Some("C major")
        );
    }

    #[test]
    fn canonical_transposed_key_from_sharp_source_keys() {
        // F# +1 → G (canonical, plain).
        assert_eq!(
            canonical_transposed_key(Some("F#"), 1).as_deref(),
            Some("G major")
        );
        // G +6 → Db (canonical for pitch 1).
        assert_eq!(
            canonical_transposed_key(Some("G"), 6).as_deref(),
            Some("Db major")
        );
    }

    #[test]
    fn canonical_transposed_key_for_minor_keys() {
        // Em +3 → Gm (relative-major was G; +3 → Bb → relative
        // minor Gm). Function should preserve the minor quality.
        assert_eq!(
            canonical_transposed_key(Some("Em"), 3).as_deref(),
            Some("G minor")
        );
        // Am +1 → Bbm.
        assert_eq!(
            canonical_transposed_key(Some("Am"), 1).as_deref(),
            Some("Bb minor")
        );
        // F#m +1 → Gm.
        assert_eq!(
            canonical_transposed_key(Some("F#m"), 1).as_deref(),
            Some("G minor")
        );
    }

    #[test]
    fn canonical_transposed_key_minor_aliases_stay_minor() {
        // Issue #2665 / correctness review finding #1: the spec minor aliases
        // (`mi`, `min`, `-`) must transpose as MINOR, not silently collapse to
        // a major label. `Gmin` / `Gmi` / `G-` at +2 all land on A minor.
        for alias in ["Gm", "Gmi", "Gmin", "G-"] {
            assert_eq!(
                canonical_transposed_key(Some(alias), 2).as_deref(),
                Some("A minor"),
                "alias {alias} must transpose as minor"
            );
        }
    }

    #[test]
    fn canonical_transposed_key_returns_none_for_modal_keys() {
        // A bare major/minor label can't carry a mode, so the simple variant
        // defers to the authored value rather than fabricating a misleading
        // major label (`D`) for `C dorian` (#2665, correctness review #3).
        assert_eq!(canonical_transposed_key(Some("C dorian"), 2), None);
        // The `_with_style` variant DOES preserve the mode.
        assert_eq!(
            canonical_transposed_key_with_style(Some("C dorian"), 2, false).as_deref(),
            Some("D dorian")
        );
    }

    #[test]
    fn lenient_key_spellings_transpose_as_their_canonical_quality() {
        // Human spellings are accepted and transpose like `Gm`.
        for spelling in ["G minor", "G m", "Gminor", "G min"] {
            assert_eq!(
                canonical_transposed_key(Some(spelling), 2).as_deref(),
                Some("A minor"),
                "{spelling} must transpose as minor → A minor"
            );
        }
        // A spelled-out major transposes to the spelled-out canonical form.
        assert_eq!(
            canonical_transposed_key(Some("G major"), 2).as_deref(),
            Some("A major")
        );
    }

    #[test]
    fn canonical_transposed_key_rejects_non_keys() {
        // Chord extensions / non-note roots are not keys → None (verbatim).
        assert_eq!(canonical_transposed_key(Some("G7"), 2), None);
        assert_eq!(canonical_transposed_key(Some("Gm7"), 2), None);
        assert_eq!(
            canonical_transposed_key_with_style(Some("H"), 2, false),
            None
        );
    }

    #[test]
    fn canonical_key_for_display_normalises_at_zero_transpose() {
        // The transpose-0 path returns the spelled-out canonical form.
        assert_eq!(
            canonical_key_for_display(Some("G minor"), 0, false).as_deref(),
            Some("G minor")
        );
        assert_eq!(
            canonical_key_for_display(Some("G major"), 0, false).as_deref(),
            Some("G major")
        );
        assert_eq!(
            canonical_key_for_display(Some("C Dorian"), 0, false).as_deref(),
            Some("C dorian")
        );
        // Authored accidental side is preserved at zero transpose.
        assert_eq!(
            canonical_key_for_display(Some("F#m"), 0, true).as_deref(),
            Some("F# minor")
        );
        // Not a key → None (caller renders verbatim).
        assert_eq!(canonical_key_for_display(Some("G7"), 0, false), None);
    }

    #[test]
    fn transpose_song_from_eb_keeps_flat_side_chord_spellings() {
        // Eb-major source transposed +2 lands on F (1 flat → still
        // a flat-side key per `key_prefers_flat(F, None, false)`).
        // A C# chord in the source (semitone 1) becomes D# at
        // +2 in sharp spelling or Eb in flat spelling. Because
        // F is flat-side, the canonical spelling is Eb.
        let song = parse_song("{key: Eb}\n[C#]hi");
        let transposed = transpose(&song, 2);
        let chord_name = transposed
            .lines
            .iter()
            .find_map(|line| {
                if let Line::Lyrics(l) = line {
                    l.segments
                        .iter()
                        .find_map(|s| s.chord.as_ref().map(|c| c.name.clone()))
                } else {
                    None
                }
            })
            .expect("expected a chord");
        assert_eq!(chord_name, "Eb");
    }

    #[test]
    fn transpose_zero_is_noop_round_trip() {
        // Spelling preservation for zero shift — `{key: F#}` MUST
        // stay `F#`, not get re-spelled to `Gb`. Source-side
        // sharp accidentals on `[F#]` and `[C#]` are preserved.
        let song = parse_song("{key: F#}\n[F#]hi\n[C#]ho");
        let transposed = transpose(&song, 0);
        assert_eq!(transposed.metadata.key.as_deref(), Some("F#"));
        let chord_names: Vec<String> = transposed
            .lines
            .iter()
            .filter_map(|line| {
                if let Line::Lyrics(l) = line {
                    l.segments
                        .iter()
                        .find_map(|s| s.chord.as_ref().map(|c| c.name.clone()))
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(chord_names, vec!["F#", "C#"]);
    }

    // --- note_to_semitone ---

    #[test]
    fn test_note_to_semitone() {
        assert_eq!(note_to_semitone(Note::C, None), 0);
        assert_eq!(note_to_semitone(Note::C, Some(Accidental::Sharp)), 1);
        assert_eq!(note_to_semitone(Note::D, Some(Accidental::Flat)), 1);
        assert_eq!(note_to_semitone(Note::D, None), 2);
        assert_eq!(note_to_semitone(Note::E, None), 4);
        assert_eq!(note_to_semitone(Note::F, None), 5);
        assert_eq!(note_to_semitone(Note::G, None), 7);
        assert_eq!(note_to_semitone(Note::A, None), 9);
        assert_eq!(note_to_semitone(Note::B, None), 11);
        assert_eq!(note_to_semitone(Note::B, Some(Accidental::Sharp)), 0);
    }

    // --- transpose_detail ---

    #[test]
    fn test_transpose_c_up_2() {
        let detail = parse_chord("C").unwrap();
        let t = transpose_detail(&detail, 2);
        assert_eq!(t.root, Note::D);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_g_up_2() {
        let detail = parse_chord("G").unwrap();
        let t = transpose_detail(&detail, 2);
        assert_eq!(t.root, Note::A);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_b_up_1_wraps() {
        let detail = parse_chord("B").unwrap();
        let t = transpose_detail(&detail, 1);
        assert_eq!(t.root, Note::C);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_c_down_1() {
        let detail = parse_chord("C").unwrap();
        let t = transpose_detail(&detail, -1);
        assert_eq!(t.root, Note::B);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_preserves_quality() {
        let detail = parse_chord("Am7").unwrap();
        let t = transpose_detail(&detail, 3);
        assert_eq!(t.root, Note::C);
        assert_eq!(t.quality, ChordQuality::Minor);
        assert_eq!(t.extension.as_deref(), Some("7"));
    }

    #[test]
    fn test_transpose_sharp_chord() {
        let detail = parse_chord("F#m").unwrap();
        let t = transpose_detail(&detail, 2);
        assert_eq!(t.root, Note::G);
        assert_eq!(t.root_accidental, Some(Accidental::Sharp));
        assert_eq!(t.quality, ChordQuality::Minor);
    }

    #[test]
    fn test_transpose_bb_up_2_to_c() {
        let detail = parse_chord("Bb").unwrap();
        let t = transpose_detail(&detail, 2);
        // Bb (10) + 2 = 0 = C (natural — no accidental; flat spelling is
        // not preserved here because C has no flat form).
        assert_eq!(t.root, Note::C);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_eb_up_2_to_f() {
        let detail = parse_chord("Eb").unwrap();
        let t = transpose_detail(&detail, 2);
        // Eb (3) + 2 = 5 = F natural. F has no flat form in standard chord
        // notation, so the flat accidental is dropped.
        assert_eq!(t.root, Note::F);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_slash_chord() {
        let detail = parse_chord("G/B").unwrap();
        let t = transpose_detail(&detail, 2);
        assert_eq!(t.root, Note::A);
        assert_eq!(t.bass_note, Some((Note::C, Some(Accidental::Sharp))));
    }

    #[test]
    fn test_transpose_zero_is_noop() {
        let detail = parse_chord("Am7").unwrap();
        let t = transpose_detail(&detail, 0);
        assert_eq!(t, detail);
    }

    #[test]
    fn test_transpose_full_cycle() {
        let detail = parse_chord("C").unwrap();
        let t = transpose_detail(&detail, 12);
        assert_eq!(t.root, Note::C);
        assert_eq!(t.root_accidental, None);
    }

    #[test]
    fn test_transpose_negative_full_cycle() {
        let detail = parse_chord("Am").unwrap();
        let t = transpose_detail(&detail, -12);
        assert_eq!(t, detail);
    }

    // --- transpose_chord ---

    #[test]
    fn test_transpose_chord_updates_name() {
        let chord = Chord::new("G");
        let t = transpose_chord(&chord, 2);
        assert_eq!(t.name, "A");
    }

    #[test]
    fn test_transpose_chord_unparseable_unchanged() {
        let chord = Chord {
            name: "N.C.".to_string(),
            detail: None,
            display: None,
        };
        let t = transpose_chord(&chord, 5);
        assert_eq!(t.name, "N.C.");
        assert!(t.detail.is_none());
    }

    #[test]
    fn test_transpose_chord_preserves_display() {
        let mut chord = Chord::new("Am");
        chord.display = Some("A minor".to_string());
        let t = transpose_chord(&chord, 2);
        assert_eq!(t.name, "Bm");
        assert_eq!(t.display, Some("A minor".to_string()));
        assert_eq!(t.display_name(), "A minor");
    }

    #[test]
    fn test_transpose_chord_preserves_none_display() {
        let chord = Chord::new("Am");
        let t = transpose_chord(&chord, 2);
        assert_eq!(t.name, "Bm");
        assert_eq!(t.display, None);
        assert_eq!(t.display_name(), "Bm");
    }

    #[test]
    fn test_transpose_song_preserves_display() {
        let song = crate::parse("{define: Am display \"A minor\"}\n[Am]Hello").unwrap();
        let t = transpose(&song, 3);
        // First line is the {define} directive; lyrics are second.
        let lyrics_line = t.lines.iter().find_map(|line| {
            if let Line::Lyrics(l) = line {
                Some(l)
            } else {
                None
            }
        });
        let l = lyrics_line.expect("expected a lyrics line");
        let chord = l.segments[0].chord.as_ref().unwrap();
        assert_eq!(chord.name, "Cm");
        assert_eq!(chord.display_name(), "A minor");
    }

    // --- transpose (song-level) ---

    #[test]
    fn test_transpose_song() {
        let song = crate::parse("[G]Hello [C]world").unwrap();
        let t = transpose(&song, 2);
        if let Line::Lyrics(l) = &t.lines[0] {
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "A");
            assert_eq!(l.segments[1].chord.as_ref().unwrap().name, "D");
        } else {
            panic!("expected lyrics line");
        }
    }

    #[test]
    fn test_transpose_preserves_lyrics_text() {
        let song = crate::parse("[Am]Hello").unwrap();
        let t = transpose(&song, 3);
        if let Line::Lyrics(l) = &t.lines[0] {
            assert_eq!(l.segments[0].text, "Hello");
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "Cm");
        } else {
            panic!("expected lyrics line");
        }
    }

    #[test]
    fn test_transpose_preserves_metadata() {
        let song = crate::parse("{title: Test}\n[G]Hello").unwrap();
        let t = transpose(&song, 5);
        assert_eq!(t.metadata.title.as_deref(), Some("Test"));
    }

    #[test]
    fn test_transpose_all_12_keys() {
        let expected_roots = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        for (i, expected) in expected_roots.iter().enumerate() {
            let detail = parse_chord("C").unwrap();
            let t = transpose_detail(&detail, i as i8);
            assert_eq!(t.to_string(), *expected, "transpose C by {i}");
        }
    }

    // --- combine_transpose ---

    #[test]
    fn combine_transpose_no_overflow() {
        let result = combine_transpose(5, 3);
        assert_eq!(result.offset, 8);
        assert!(!result.saturated);
    }

    #[test]
    fn combine_transpose_positive_overflow() {
        let result = combine_transpose(100, 50);
        assert_eq!(result.offset, 127);
        assert!(result.saturated);
    }

    #[test]
    fn combine_transpose_negative_overflow() {
        let result = combine_transpose(-100, -50);
        assert_eq!(result.offset, -128);
        assert!(result.saturated);
    }

    #[test]
    fn combine_transpose_exact_max() {
        let result = combine_transpose(100, 27);
        assert_eq!(result.offset, 127);
        assert!(!result.saturated);
    }

    // --- effective_transpose ---

    #[test]
    fn effective_transpose_no_capo_matches_combine() {
        // capo = 0 -> identical to combine_transpose for in-range inputs.
        let eff = effective_transpose(2, 3, 0);
        let comb = combine_transpose(2, 3);
        assert_eq!(eff, comb);
    }

    #[test]
    fn effective_transpose_capo_subtracts() {
        // {capo: 2} on a song with no other transpose: the displayed
        // chords shift down by 2 semitones (the shapes the guitarist
        // holds with a capo on fret 2).
        let result = effective_transpose(0, 0, 2);
        assert_eq!(result.offset, -2);
        assert!(!result.saturated);
    }

    #[test]
    fn effective_transpose_composes_with_file_and_cli() {
        // file = +3, cli = +1, capo = 2 -> effective = 3 + 1 - 2 = 2.
        let result = effective_transpose(3, 1, 2);
        assert_eq!(result.offset, 2);
        assert!(!result.saturated);
    }

    #[test]
    fn effective_transpose_max_capo_does_not_saturate() {
        // capo = 24 (the upper bound of `capo_validated`'s valid
        // range) on a zero-transpose song lands at -24, well inside
        // i8::MIN.
        let result = effective_transpose(0, 0, 24);
        assert_eq!(result.offset, -24);
        assert!(!result.saturated);
    }

    #[test]
    fn effective_transpose_negative_saturation() {
        // file = i8::MIN, cli = 0, capo = 24 -> exact = -128 - 24
        // which underflows i8 and must saturate at i8::MIN.
        let result = effective_transpose(i8::MIN, 0, 24);
        assert_eq!(result.offset, i8::MIN);
        assert!(result.saturated);
    }

    #[test]
    fn effective_transpose_positive_saturation_via_file_cli() {
        // file + cli > i8::MAX must saturate even before subtracting
        // capo, mirroring combine_transpose's overflow contract.
        let result = effective_transpose(100, 50, 0);
        assert_eq!(result.offset, 127);
        assert!(result.saturated);
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic(expected = "capo 25 exceeds the 1..=24 range")]
    fn effective_transpose_panics_on_out_of_band_capo() {
        // `capo_validated` already gates the meaningful range at 24
        // frets; a caller that passes 25 is a contract violation,
        // not legitimate input. Debug builds panic via
        // `debug_assert!` so the call site is caught during
        // development. Release builds silently clamp via the
        // overflow-safe `i16` arithmetic.
        let _ = effective_transpose(0, 0, 25);
    }

    // -- transposable bracket-form defines (R6.100.0, #2302) -------------

    fn directive_value(line: &Line) -> &str {
        match line {
            Line::Directive(d) => d.value.as_deref().expect("directive must have value"),
            _ => panic!("expected Line::Directive"),
        }
    }

    #[test]
    fn transpose_rewrites_bracket_form_define() {
        // {define: [A]} is transposable — +2 must rewrite to [B].
        let song = crate::parse("{define: [A]}\n[A]Hello").unwrap();
        let transposed = transpose(&song, 2);
        assert_eq!(directive_value(&transposed.lines[0]), "[B]");
    }

    #[test]
    fn transpose_rewrites_bracket_form_chord_directive() {
        // {chord: [G]} (alias of {define}) follows the same rule.
        let song = crate::parse("{chord: [G]}\n[G]Hi").unwrap();
        let transposed = transpose(&song, 5);
        assert_eq!(directive_value(&transposed.lines[0]), "[C]");
    }

    #[test]
    fn transpose_leaves_fixed_define_alone() {
        // Non-bracket form is "fixed" (upstream `$fixed = 1` default).
        // The directive value MUST round-trip unchanged.
        let song = crate::parse("{define: A frets 0 2 2 1 0 0}\n[A]Hello").unwrap();
        let transposed = transpose(&song, 2);
        // The directive name "A" stays put, attributes preserved.
        let v = directive_value(&transposed.lines[0]);
        assert!(v.starts_with("A "), "fixed define must keep name 'A': {v}");
        assert!(v.contains("frets"), "fixed define must preserve attrs: {v}");
    }

    #[test]
    fn transpose_zero_is_noop_on_bracket_form() {
        let song = crate::parse("{define: [A]}\n[A]Hi").unwrap();
        let transposed = transpose(&song, 0);
        assert_eq!(directive_value(&transposed.lines[0]), "[A]");
    }

    #[test]
    fn transpose_negative_on_bracket_form() {
        let song = crate::parse("{define: [G]}\n[G]Hi").unwrap();
        let transposed = transpose(&song, -7);
        assert_eq!(directive_value(&transposed.lines[0]), "[C]");
    }

    #[test]
    fn transpose_bracket_form_with_extension() {
        let song = crate::parse("{define: [Am7]}\n[Am7]Hi").unwrap();
        let transposed = transpose(&song, 3);
        assert_eq!(directive_value(&transposed.lines[0]), "[Cm7]");
    }

    #[test]
    fn transpose_preserves_chord_source_column() {
        // Transposing rewrites the displayed chord name but not the source,
        // so the segment's `[` source column rides through unchanged (#2634).
        let song = crate::parse("do\\[re[Am]mi").unwrap();
        let transposed = transpose(&song, 2);
        let crate::ast::Line::Lyrics(line) = &transposed.lines[0] else {
            panic!("expected a lyrics line");
        };
        let chord_seg = line
            .segments
            .iter()
            .find(|s| s.chord.is_some())
            .expect("a chord-bearing segment");
        // Name transposed Am → Bm, but the source column stays at the real 6.
        assert_eq!(chord_seg.chord.as_ref().unwrap().name, "Bm");
        assert_eq!(chord_seg.source_column, Some(6));
    }

    #[test]
    fn transpose_unicode_flat_root_up_1_gives_d() {
        let out = transpose_chord(&Chord::new("D\u{266D}"), 1);
        assert_eq!(out.name, "D");
    }

    #[test]
    fn transpose_unicode_sharp_minor_up_1_gives_dm() {
        let out = transpose_chord(&Chord::new("C\u{266F}m"), 1);
        assert_eq!(out.name, "Dm");
    }

    #[test]
    fn transpose_unicode_flat_slash_chord_up_1_gives_e_over_g_sharp() {
        let out = transpose_chord(&Chord::new("E\u{266D}/G"), 1);
        assert_eq!(out.name, "E/G#");
    }

    #[test]
    fn test_transpose_six_slash_nine_up_one() {
        let d = parse_chord("C6/9").unwrap();
        assert_eq!(
            transpose_detail(&d, 1).to_string(),
            concat!("C", "#", "6/9")
        );
    }

    #[test]
    fn test_transpose_minor_six_slash_nine_up_one() {
        let d = parse_chord("Cm6/9").unwrap();
        assert_eq!(transpose_detail(&d, 1).to_string(), "C#m6/9");
    }
}

#[cfg(kani)]
mod proofs;
