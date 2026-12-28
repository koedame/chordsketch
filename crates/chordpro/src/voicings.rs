//! Built-in chord voicing database for guitar, ukulele, charango, and
//! piano/keyboard.
//!
//! Provides 156 pre-defined chord voicings:
//! - 60 guitar voicings (5 families × 12 roots)
//! - 36 ukulele voicings (3 families × 12 roots)
//! - 60 keyboard/piano voicings (5 families × 12 roots: major, minor, dom7, maj7, min7)
//!
//! The charango has no table: its diagrams are searched out from the chord's
//! tones (see [`charango_voicing`]).
//!
//! # Provenance
//!
//! The tables were written for this crate. They follow only the string order
//! and fret encoding of ChordPro's instrument files; the common open-position
//! chords agree with ChordPro's because they are the standard shapes.
//!
//! All data is stored as compile-time static data — no external files, no runtime I/O.
//! The lookup priority is:
//!
//! 1. `{define}` in the song file (handled by the parser/AST)
//! 2. User `chordsketch.json` (future — not yet implemented)
//! 3. This built-in database (this module)
//!
//! # Fret encoding
//!
//! `frets` arrays follow the per-instrument string-numbering convention
//! used by the upstream voicing data — guitar strings 6→1, ukulele
//! strings 4→1, charango in tuning order (G4, C5, E4, A4, E5).
//! Values are:
//! - `-1` — muted (×)
//! - `0`  — open string (○)
//! - `1+` — fret number **relative to `base_fret`** (1 = first visible row)
//!
//! # Enharmonic equivalents
//!
//! Each sharp-root chord (A#, C#, D#, F#, G#) is stored once; the lookup
//! function accepts both spellings (e.g., "Bb" resolves to the same entry
//! as "A#").

use crate::ast::Song;
use crate::chord_diagram_impl::{DEFAULT_FRETS_SHOWN, DiagramData};
use crate::warning::{Warning, WarningKind};

// ---------------------------------------------------------------------------
// Internal data type
// ---------------------------------------------------------------------------

struct StaticVoicing {
    name: &'static str,
    base_fret: u32,
    frets: &'static [i32],
}

impl StaticVoicing {
    fn to_diagram(&self, requested_name: &str) -> DiagramData {
        let frets = self.frets.to_vec();
        // Synthesise a fingering from the shape so curated voicings show the
        // same finger numbers as every other generated diagram.
        let fingers = crate::chord_diagram_impl::assign_fingers(&frets);
        DiagramData {
            name: requested_name.to_string(),
            display_name: None,
            strings: self.frets.len(),
            frets_shown: DEFAULT_FRETS_SHOWN,
            base_fret: self.base_fret,
            frets,
            fingers,
        }
    }
}

// ---------------------------------------------------------------------------
// Guitar voicings (6 strings, standard EADGBE tuning)
//
// Fret order: [string6=low-E, string5=A, string4=D, string3=G, string2=B, string1=high-e]
// ---------------------------------------------------------------------------

/// Guitar major chord voicings (open position where possible, barre otherwise).
///
/// E-shape barre pattern  (relative): [1,3,3,2,1,1]
/// A-shape barre pattern  (relative): [-1,1,3,3,3,1]
const GUITAR_MAJOR: &[StaticVoicing] = &[
    // Open voicings
    StaticVoicing {
        name: "E",
        base_fret: 1,
        frets: &[0, 2, 2, 1, 0, 0],
    },
    StaticVoicing {
        name: "A",
        base_fret: 1,
        frets: &[-1, 0, 2, 2, 2, 0],
    },
    StaticVoicing {
        name: "G",
        base_fret: 1,
        frets: &[3, 2, 0, 0, 0, 3],
    },
    StaticVoicing {
        name: "C",
        base_fret: 1,
        frets: &[-1, 3, 2, 0, 1, 0],
    },
    StaticVoicing {
        name: "D",
        base_fret: 1,
        frets: &[-1, -1, 0, 2, 3, 2],
    },
    // E-shape barre voicings
    StaticVoicing {
        name: "F",
        base_fret: 1,
        frets: &[1, 3, 3, 2, 1, 1],
    },
    StaticVoicing {
        name: "F#",
        base_fret: 2,
        frets: &[1, 3, 3, 2, 1, 1],
    },
    StaticVoicing {
        name: "G#",
        base_fret: 4,
        frets: &[1, 3, 3, 2, 1, 1],
    },
    // A-shape barre voicings
    StaticVoicing {
        name: "A#",
        base_fret: 1,
        frets: &[-1, 1, 3, 3, 3, 1],
    },
    StaticVoicing {
        name: "B",
        base_fret: 2,
        frets: &[-1, 1, 3, 3, 3, 1],
    },
    StaticVoicing {
        name: "C#",
        base_fret: 4,
        frets: &[-1, 1, 3, 3, 3, 1],
    },
    StaticVoicing {
        name: "D#",
        base_fret: 6,
        frets: &[-1, 1, 3, 3, 3, 1],
    },
];

/// Guitar minor chord voicings.
///
/// Em-shape barre pattern (relative): [1,3,3,1,1,1]
/// Am-shape barre pattern (relative): [-1,1,3,3,2,1]
const GUITAR_MINOR: &[StaticVoicing] = &[
    // Open voicings
    StaticVoicing {
        name: "Em",
        base_fret: 1,
        frets: &[0, 2, 2, 0, 0, 0],
    },
    StaticVoicing {
        name: "Am",
        base_fret: 1,
        frets: &[-1, 0, 2, 2, 1, 0],
    },
    StaticVoicing {
        name: "Dm",
        base_fret: 1,
        frets: &[-1, -1, 0, 2, 3, 1],
    },
    // Em-shape barre voicings
    StaticVoicing {
        name: "Fm",
        base_fret: 1,
        frets: &[1, 3, 3, 1, 1, 1],
    },
    StaticVoicing {
        name: "F#m",
        base_fret: 2,
        frets: &[1, 3, 3, 1, 1, 1],
    },
    StaticVoicing {
        name: "Gm",
        base_fret: 3,
        frets: &[1, 3, 3, 1, 1, 1],
    },
    StaticVoicing {
        name: "G#m",
        base_fret: 4,
        frets: &[1, 3, 3, 1, 1, 1],
    },
    // Am-shape barre voicings
    StaticVoicing {
        name: "A#m",
        base_fret: 1,
        frets: &[-1, 1, 3, 3, 2, 1],
    },
    StaticVoicing {
        name: "Bm",
        base_fret: 2,
        frets: &[-1, 1, 3, 3, 2, 1],
    },
    StaticVoicing {
        name: "Cm",
        base_fret: 3,
        frets: &[-1, 1, 3, 3, 2, 1],
    },
    StaticVoicing {
        name: "C#m",
        base_fret: 4,
        frets: &[-1, 1, 3, 3, 2, 1],
    },
    StaticVoicing {
        name: "D#m",
        base_fret: 6,
        frets: &[-1, 1, 3, 3, 2, 1],
    },
];

/// Guitar dominant-7th chord voicings.
///
/// E7-shape barre pattern (relative): [1,3,1,2,1,1]
/// A7-shape barre pattern (relative): [-1,1,3,1,3,1]
const GUITAR_DOM7: &[StaticVoicing] = &[
    // Open voicings
    StaticVoicing {
        name: "E7",
        base_fret: 1,
        frets: &[0, 2, 0, 1, 0, 0],
    },
    StaticVoicing {
        name: "A7",
        base_fret: 1,
        frets: &[-1, 0, 2, 0, 2, 0],
    },
    StaticVoicing {
        name: "G7",
        base_fret: 1,
        frets: &[3, 2, 0, 0, 0, 1],
    },
    StaticVoicing {
        name: "C7",
        base_fret: 1,
        frets: &[-1, 3, 2, 3, 1, 0],
    },
    StaticVoicing {
        name: "D7",
        base_fret: 1,
        frets: &[-1, -1, 0, 2, 1, 2],
    },
    StaticVoicing {
        name: "B7",
        base_fret: 1,
        frets: &[-1, 2, 1, 2, 0, 2],
    },
    // E7-shape barre voicings
    StaticVoicing {
        name: "F7",
        base_fret: 1,
        frets: &[1, 3, 1, 2, 1, 1],
    },
    StaticVoicing {
        name: "F#7",
        base_fret: 2,
        frets: &[1, 3, 1, 2, 1, 1],
    },
    StaticVoicing {
        name: "G#7",
        base_fret: 4,
        frets: &[1, 3, 1, 2, 1, 1],
    },
    // A7-shape barre voicings
    StaticVoicing {
        name: "A#7",
        base_fret: 1,
        frets: &[-1, 1, 3, 1, 3, 1],
    },
    StaticVoicing {
        name: "C#7",
        base_fret: 4,
        frets: &[-1, 1, 3, 1, 3, 1],
    },
    StaticVoicing {
        name: "D#7",
        base_fret: 6,
        frets: &[-1, 1, 3, 1, 3, 1],
    },
];

/// Guitar major-7th chord voicings.
///
/// Emaj7-shape barre pattern (relative): [1,3,2,2,1,1]
/// Amaj7-shape barre pattern (relative): [-1,1,3,2,2,1]
const GUITAR_MAJ7: &[StaticVoicing] = &[
    // Open voicings
    StaticVoicing {
        name: "Emaj7",
        base_fret: 1,
        frets: &[0, 2, 1, 1, 0, 0],
    },
    StaticVoicing {
        name: "Amaj7",
        base_fret: 1,
        frets: &[-1, 0, 2, 1, 2, 0],
    },
    StaticVoicing {
        name: "Gmaj7",
        base_fret: 1,
        frets: &[3, 2, 0, 0, 0, 2],
    },
    StaticVoicing {
        name: "Cmaj7",
        base_fret: 1,
        frets: &[-1, 3, 2, 0, 0, 0],
    },
    StaticVoicing {
        name: "Dmaj7",
        base_fret: 1,
        frets: &[-1, -1, 0, 2, 2, 2],
    },
    // Emaj7-shape barre voicings
    StaticVoicing {
        name: "Fmaj7",
        base_fret: 1,
        frets: &[1, 3, 2, 2, 1, 1],
    },
    StaticVoicing {
        name: "F#maj7",
        base_fret: 2,
        frets: &[1, 3, 2, 2, 1, 1],
    },
    StaticVoicing {
        name: "G#maj7",
        base_fret: 4,
        frets: &[1, 3, 2, 2, 1, 1],
    },
    // Amaj7-shape barre voicings
    StaticVoicing {
        name: "A#maj7",
        base_fret: 1,
        frets: &[-1, 1, 3, 2, 3, 1],
    },
    StaticVoicing {
        name: "Bmaj7",
        base_fret: 2,
        frets: &[-1, 1, 3, 2, 3, 1],
    },
    StaticVoicing {
        name: "C#maj7",
        base_fret: 4,
        frets: &[-1, 1, 3, 2, 3, 1],
    },
    StaticVoicing {
        name: "D#maj7",
        base_fret: 6,
        frets: &[-1, 1, 3, 2, 3, 1],
    },
];

/// Guitar minor-7th chord voicings.
///
/// Em7-shape barre pattern (relative): [1,3,1,1,1,1]
/// Am7-shape barre pattern (relative): [-1,1,3,1,2,1]
const GUITAR_MIN7: &[StaticVoicing] = &[
    // Open voicings
    StaticVoicing {
        name: "Em7",
        base_fret: 1,
        frets: &[0, 2, 0, 0, 0, 0],
    },
    StaticVoicing {
        name: "Am7",
        base_fret: 1,
        frets: &[-1, 0, 2, 0, 1, 0],
    },
    StaticVoicing {
        name: "Dm7",
        base_fret: 1,
        frets: &[-1, -1, 0, 2, 1, 1],
    },
    // Em7-shape barre voicings
    StaticVoicing {
        name: "Fm7",
        base_fret: 1,
        frets: &[1, 3, 1, 1, 1, 1],
    },
    StaticVoicing {
        name: "F#m7",
        base_fret: 2,
        frets: &[1, 3, 1, 1, 1, 1],
    },
    StaticVoicing {
        name: "Gm7",
        base_fret: 3,
        frets: &[1, 3, 1, 1, 1, 1],
    },
    StaticVoicing {
        name: "G#m7",
        base_fret: 4,
        frets: &[1, 3, 1, 1, 1, 1],
    },
    // Am7-shape barre voicings
    StaticVoicing {
        name: "A#m7",
        base_fret: 1,
        frets: &[-1, 1, 3, 1, 2, 1],
    },
    StaticVoicing {
        name: "Bm7",
        base_fret: 2,
        frets: &[-1, 1, 3, 1, 2, 1],
    },
    StaticVoicing {
        name: "Cm7",
        base_fret: 3,
        frets: &[-1, 1, 3, 1, 2, 1],
    },
    StaticVoicing {
        name: "C#m7",
        base_fret: 4,
        frets: &[-1, 1, 3, 1, 2, 1],
    },
    StaticVoicing {
        name: "D#m7",
        base_fret: 6,
        frets: &[-1, 1, 3, 1, 2, 1],
    },
];

// ---------------------------------------------------------------------------
// Ukulele voicings (4 strings, standard GCEA tuning, high-G)
//
// Fret order: [string4=G, string3=C, string2=E, string1=A]
// Open strings: G(3), C(4), E(0), A(0) in semitones above C3
// ---------------------------------------------------------------------------

/// Ukulele major chord voicings.
///
/// Semitone offsets from open: G=0, C=0, E=0, A=0 (string open pitches: G4, C4, E4, A4)
const UKULELE_MAJOR: &[StaticVoicing] = &[
    StaticVoicing {
        name: "A",
        base_fret: 1,
        frets: &[2, 1, 0, 0],
    },
    StaticVoicing {
        name: "A#",
        base_fret: 1,
        frets: &[3, 2, 1, 1],
    },
    StaticVoicing {
        name: "B",
        base_fret: 1,
        frets: &[4, 3, 2, 2],
    },
    StaticVoicing {
        name: "C",
        base_fret: 1,
        frets: &[0, 0, 0, 3],
    },
    StaticVoicing {
        name: "C#",
        base_fret: 1,
        frets: &[1, 1, 1, 4],
    },
    StaticVoicing {
        name: "D",
        base_fret: 1,
        frets: &[2, 2, 2, 0],
    },
    StaticVoicing {
        name: "D#",
        base_fret: 1,
        frets: &[3, 3, 3, 1],
    },
    StaticVoicing {
        name: "E",
        base_fret: 1,
        frets: &[4, 4, 4, 2],
    },
    StaticVoicing {
        name: "F",
        base_fret: 1,
        frets: &[2, 0, 1, 0],
    },
    StaticVoicing {
        name: "F#",
        base_fret: 1,
        frets: &[3, 1, 2, 1],
    },
    StaticVoicing {
        name: "G",
        base_fret: 1,
        frets: &[0, 2, 3, 2],
    },
    StaticVoicing {
        name: "G#",
        base_fret: 1,
        frets: &[1, 3, 4, 3],
    },
];

/// Ukulele minor chord voicings.
const UKULELE_MINOR: &[StaticVoicing] = &[
    StaticVoicing {
        name: "Am",
        base_fret: 1,
        frets: &[2, 0, 0, 0],
    },
    StaticVoicing {
        name: "A#m",
        base_fret: 1,
        frets: &[3, 1, 1, 1],
    },
    StaticVoicing {
        name: "Bm",
        base_fret: 1,
        frets: &[4, 2, 2, 2],
    },
    StaticVoicing {
        name: "Cm",
        base_fret: 1,
        frets: &[0, 3, 3, 3],
    },
    StaticVoicing {
        name: "C#m",
        base_fret: 1,
        frets: &[1, 1, 0, 4],
    },
    StaticVoicing {
        name: "Dm",
        base_fret: 1,
        frets: &[2, 2, 1, 0],
    },
    StaticVoicing {
        name: "D#m",
        base_fret: 1,
        frets: &[3, 3, 2, 1],
    },
    StaticVoicing {
        name: "Em",
        base_fret: 1,
        frets: &[0, 4, 3, 2],
    },
    StaticVoicing {
        name: "Fm",
        base_fret: 1,
        frets: &[1, 0, 1, 3],
    },
    StaticVoicing {
        name: "F#m",
        base_fret: 1,
        frets: &[2, 1, 2, 0],
    },
    StaticVoicing {
        name: "Gm",
        base_fret: 1,
        frets: &[0, 2, 3, 1],
    },
    StaticVoicing {
        name: "G#m",
        base_fret: 1,
        frets: &[1, 3, 4, 2],
    },
];

/// Ukulele dominant-7th chord voicings.
const UKULELE_DOM7: &[StaticVoicing] = &[
    StaticVoicing {
        name: "A7",
        base_fret: 1,
        frets: &[0, 1, 0, 0],
    },
    StaticVoicing {
        name: "A#7",
        base_fret: 1,
        frets: &[1, 2, 1, 1],
    },
    StaticVoicing {
        name: "B7",
        base_fret: 1,
        frets: &[2, 3, 2, 2],
    },
    StaticVoicing {
        name: "C7",
        base_fret: 1,
        frets: &[0, 0, 0, 1],
    },
    StaticVoicing {
        name: "C#7",
        base_fret: 1,
        frets: &[1, 1, 1, 2],
    },
    StaticVoicing {
        name: "D7",
        base_fret: 1,
        frets: &[2, 2, 2, 3],
    },
    StaticVoicing {
        name: "D#7",
        base_fret: 1,
        frets: &[3, 3, 3, 4],
    },
    StaticVoicing {
        name: "E7",
        base_fret: 1,
        frets: &[1, 2, 0, 2],
    },
    StaticVoicing {
        name: "F7",
        base_fret: 1,
        frets: &[2, 3, 1, 0],
    },
    StaticVoicing {
        name: "F#7",
        base_fret: 1,
        frets: &[3, 4, 2, 4],
    },
    StaticVoicing {
        name: "G7",
        base_fret: 1,
        frets: &[0, 2, 1, 2],
    },
    StaticVoicing {
        name: "G#7",
        base_fret: 1,
        frets: &[1, 3, 2, 3],
    },
];

// ---------------------------------------------------------------------------
// Enharmonic root normalisation
//
// Splits the chord name into a flat root + suffix, normalises the root to
// its sharp equivalent, and reassembles.  Only the root changes; the suffix
// is passed through unchanged, so this works for any chord family without
// manual expansion.
// ---------------------------------------------------------------------------

/// Converts a flat-spelled chord name to its sharp-spelled canonical form.
///
/// Splits `name` into a flat root (Bb, Db, Eb, Gb, Ab) and an arbitrary
/// suffix, normalises the root to its sharp equivalent, and returns the
/// reassembled string.  Returns `None` when the root is not a recognised
/// flat enharmonic (already in canonical form or unrecognised).
///
/// Because only the root is mapped, this handles any chord suffix — dom9,
/// sus4, add9, dim7, etc. — without requiring additions to this function.
pub(crate) fn flat_to_sharp(name: &str) -> Option<String> {
    const ROOTS: &[(&str, &str)] = &[
        ("Bb", "A#"),
        ("Db", "C#"),
        ("Eb", "D#"),
        ("Gb", "F#"),
        ("Ab", "G#"),
    ];
    for (flat, sharp) in ROOTS {
        if let Some(suffix) = name.strip_prefix(flat) {
            return Some(format!("{sharp}{suffix}"));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Public lookup API
// ---------------------------------------------------------------------------

/// Looks up a guitar voicing for `chord_name`.
///
/// Returns `None` if no voicing is available for the requested chord.
/// Accepts both sharp and flat spellings (e.g., `"Bb"` → same as `"A#"`);
/// the diagram is named as asked.
#[must_use]
pub fn guitar_voicing(chord_name: &str) -> Option<DiagramData> {
    let canonical = flat_to_sharp(chord_name);
    let name = canonical.as_deref().unwrap_or(chord_name);
    let tables: &[&[StaticVoicing]] = &[
        GUITAR_MAJOR,
        GUITAR_MINOR,
        GUITAR_DOM7,
        GUITAR_MAJ7,
        GUITAR_MIN7,
    ];
    for table in tables {
        if let Some(v) = table.iter().find(|v| v.name == name) {
            return Some(v.to_diagram(chord_name));
        }
    }
    None
}

/// Looks up a ukulele voicing for `chord_name`.
///
/// Returns `None` if no voicing is available for the requested chord.
/// Accepts both sharp and flat spellings.
#[must_use]
pub fn ukulele_voicing(chord_name: &str) -> Option<DiagramData> {
    let canonical = flat_to_sharp(chord_name);
    let name = canonical.as_deref().unwrap_or(chord_name);
    let tables: &[&[StaticVoicing]] = &[UKULELE_MAJOR, UKULELE_MINOR, UKULELE_DOM7];
    for table in tables {
        if let Some(v) = table.iter().find(|v| v.name == name) {
            return Some(v.to_diagram(chord_name));
        }
    }
    None
}

/// Looks up a charango voicing for `chord_name`.
///
/// Returns `None` if `chord_name` is not a chord the parser understands.
/// There is no curated charango table: the voicing is searched out from the
/// chord's tones on the five-string tuning (G4 C5 E4 A4 E5), preferring shapes
/// that sound every string, since a charango is strummed across all of them.
/// Flat and sharp spellings of a root give the same shape.
#[must_use]
pub fn charango_voicing(chord_name: &str) -> Option<DiagramData> {
    crate::voicing_synth::synth_fretted_voicing(chord_name, "charango", DEFAULT_FRETS_SHOWN)
}

/// Looks up a chord diagram by name using a prioritised lookup chain.
///
/// # Lookup order
///
/// 1. `defines` — fretted `{define}` entries from the song file (highest priority).
/// 2. Built-in voicing database — `guitar_voicing` or `ukulele_voicing` based
///    on the `instrument` parameter. The charango has no table.
/// 3. Voicing synthesis from the chord's tones (all of the charango's chords).
///
/// Returns `None` when no diagram is available (unknown chord / keyboard-only
/// definition).
///
/// # Parameters
///
/// - `chord_name` — chord name as it appears in the lyrics (e.g., `"Am"`, `"C#m7"`).
/// - `defines` — list of `(name, raw)` pairs from `{define}` directives.
///   Obtain via [`Song::fretted_defines`](crate::ast::Song::fretted_defines).
/// - `instrument` — `"guitar"`, `"ukulele"`, or `"charango"` (case-insensitive).
///   Anything else falls back to guitar. Returns `None` immediately for
///   keyboard-family instruments (`"piano"`, `"keyboard"`, `"keys"`); use
///   [`lookup_keyboard_voicing`] for those.
/// - `frets_shown` — number of fret rows to display in the diagram.
#[must_use]
pub fn lookup_diagram(
    chord_name: &str,
    defines: &[(String, String)],
    instrument: &str,
    frets_shown: usize,
) -> Option<crate::chord_diagram_impl::DiagramData> {
    // Keyboard instruments have no fretted diagrams.
    if matches!(
        instrument.to_ascii_lowercase().as_str(),
        "piano" | "keyboard" | "keys"
    ) {
        return None;
    }

    // 1. Song-level {define} directives take priority.
    match defined_diagram(chord_name, defines, instrument, frets_shown) {
        Defined::Drawn(data) => return Some(data),
        Defined::Undrawable => return None,
        Defined::Absent | Defined::UnknownSource(_) => {}
    }
    built_in_diagram(chord_name, instrument, frets_shown)
}

/// What the song's `{define}` list says about a chord.
enum Defined {
    Absent,
    Drawn(DiagramData),
    Undrawable,
    UnknownSource(String),
}

fn defined_diagram(
    chord_name: &str,
    defines: &[(String, String)],
    instrument: &str,
    frets_shown: usize,
) -> Defined {
    // Names are compared in their canonical sharp form so that e.g. a
    // {define: A# …} entry is found when looking up "Bb", and vice-versa.
    let find = |name: &str, within: usize| {
        let canonical = |n: &str| flat_to_sharp(n).unwrap_or_else(|| n.to_string());
        let wanted = canonical(name);
        defines[..within]
            .iter()
            .position(|(n, _)| canonical(n) == wanted)
    };
    let Some(mut at) = find(chord_name, defines.len()) else {
        return Defined::Absent;
    };
    let mut overrides: Vec<&str> = Vec::new();
    let base = loop {
        let raw = defines[at].1.as_str();
        let mut tokens = raw.split_whitespace();
        if tokens.next() != Some("copy") {
            break raw.to_string();
        }
        let Some(source) = tokens.next() else {
            return Defined::Undrawable;
        };
        overrides.push(raw);
        if let Some(earlier) = find(source, at) {
            at = earlier;
            continue;
        }
        overrides.pop();
        let Some(shape) = built_in_diagram(source, instrument, frets_shown) else {
            return Defined::UnknownSource(source.to_string());
        };
        overrides.push(raw);
        break shape.to_raw();
    };
    let raw = overrides.iter().rev().fold(base, |shape, copy| {
        let own = copy.split_whitespace().skip(2).collect::<Vec<_>>();
        crate::ast::merge_properties(&shape, Some(&own.join(" ")))
    });
    if !raw
        .split_whitespace()
        .any(|t| t.eq_ignore_ascii_case("frets"))
    {
        return Defined::Absent;
    }
    match DiagramData::from_raw_infer_frets(chord_name, &raw, frets_shown) {
        Some(data) => Defined::Drawn(data),
        None => Defined::Undrawable,
    }
}

fn built_in_diagram(chord_name: &str, instrument: &str, frets_shown: usize) -> Option<DiagramData> {
    // 2. Built-in curated database.
    let curated = match instrument.to_ascii_lowercase().as_str() {
        "ukulele" | "uke" => ukulele_voicing(chord_name),
        "charango" => None,
        _ => guitar_voicing(chord_name),
    };
    if let Some(mut data) = curated {
        data.name = chord_name.to_string();
        let highest = data.frets.iter().copied().max().unwrap_or(0).max(0) as usize;
        data.frets_shown = frets_shown
            .clamp(
                crate::chord_diagram_impl::MIN_FRETS_SHOWN,
                crate::chord_diagram_impl::MAX_FRETS_SHOWN,
            )
            .max(highest);
        return Some(data);
    }

    // 3. Algorithmic synthesis. The curated tables cover only a few chord
    //    families; any other parseable chord is voiced by searching the
    //    fretboard from its pitch-class content, so the chord-type palette's
    //    diagram coverage stays at 100% with no per-type data to maintain.
    crate::voicing_synth::synth_fretted_voicing(chord_name, instrument, frets_shown)
}

/// The diagram a `{define}` or `{chord}` directive shows where it stands.
#[derive(Debug, Clone)]
pub enum DefinedDiagram {
    /// A fret grid.
    Fretted(DiagramData),
    /// A keyboard.
    Keyboard(KeyboardVoicing),
}

/// The diagram for the `{define}` or `{chord}` directive of `song` whose value
/// is `value`. `None` when it defines no shape or the shape cannot be drawn.
///
/// `instrument` and `frets_shown` are those of [`lookup_diagram`].
#[must_use]
pub fn defined_directive_diagram(
    song: &Song,
    value: &str,
    instrument: &str,
    frets_shown: usize,
) -> Option<DefinedDiagram> {
    let definition = song.definition(value);
    let keys: Vec<u8> = definition
        .keys
        .iter()
        .flatten()
        .filter_map(|&k| u8::try_from(k).ok().filter(|k| *k <= 127))
        .collect();
    if let Some(&root_key) = keys.first() {
        return Some(DefinedDiagram::Keyboard(KeyboardVoicing {
            name: definition.name,
            display_name: definition.display,
            keys,
            root_key,
        }));
    }
    let raw = definition.raw?;
    let keyboard = matches!(instrument, "piano" | "keyboard" | "keys");
    if keyboard && raw.starts_with("copy ") {
        let mut voicing = lookup_keyboard_voicing(&definition.name, &song.keyboard_defines())?;
        voicing.display_name = definition.display;
        return Some(DefinedDiagram::Keyboard(voicing));
    }
    let instrument = if keyboard { "guitar" } else { instrument };
    let defines = [(definition.name.clone(), raw)];
    let mut diagram = lookup_diagram(&definition.name, &defines, instrument, frets_shown)?;
    diagram.display_name = definition.display;
    Some(DefinedDiagram::Fretted(diagram))
}

/// The warning to report when `chord_name` gets no diagram, or not the one the
/// song asked for, because something could not be read. `None` when the
/// diagram is the one asked for, and for names that are not chords (`N.C.`).
///
/// The parameters are those of [`lookup_diagram`]; `instrument` may also be a
/// keyboard instrument.
#[must_use]
pub fn diagram_warning(
    chord_name: &str,
    defines: &[(String, String)],
    keyboard_defines: &[(String, Vec<i32>)],
    instrument: &str,
    frets_shown: usize,
) -> Option<Warning> {
    let keyboard = matches!(
        instrument.to_ascii_lowercase().as_str(),
        "piano" | "keyboard" | "keys"
    );
    let message = if keyboard {
        let unread = lookup_keyboard_voicing(chord_name, keyboard_defines).is_none();
        (unread && crate::chord::parse_chord(chord_name).is_some())
            .then(|| format!("no diagram for {chord_name}: the chord name is not fully understood"))
    } else {
        match defined_diagram(chord_name, defines, instrument, frets_shown) {
            Defined::Drawn(_) => None,
            Defined::Undrawable => Some(format!(
                "no diagram for {chord_name}: its definition cannot be drawn"
            )),
            Defined::UnknownSource(source) => Some(format!(
                "definition of {chord_name} ignored: unknown chord to copy: {source}"
            )),
            Defined::Absent => (built_in_diagram(chord_name, instrument, frets_shown).is_none()
                && crate::chord::parse_chord(chord_name).is_some()
                && !crate::chord_reading::is_fully_read(chord_name))
            .then(|| {
                format!("no diagram for {chord_name}: the chord name is not fully understood")
            }),
        }
    };
    message.map(|message| Warning::new(WarningKind::UndrawableDiagram, message))
}

// ---------------------------------------------------------------------------
// Piano / keyboard voicings
// ---------------------------------------------------------------------------

use crate::chord_diagram_impl::KeyboardVoicing;

/// Internal static piano voicing record.
struct StaticKeyVoicing {
    /// Chord name (sharp spelling).
    name: &'static str,
    /// MIDI note numbers for the chord tones (absolute, octave 4 unless noted).
    keys: &'static [u8],
    /// MIDI note number of the root key.
    root_key: u8,
}

impl StaticKeyVoicing {
    fn to_voicing(&self, requested_name: &str) -> KeyboardVoicing {
        KeyboardVoicing {
            name: requested_name.to_string(),
            display_name: None,
            keys: self.keys.to_vec(),
            root_key: self.root_key,
        }
    }
}

// Piano major voicings – root position, octave 4 (C4 = MIDI 60).
// Intervals: root (R), major third (+4), perfect fifth (+7).
const PIANO_MAJOR: &[StaticKeyVoicing] = &[
    StaticKeyVoicing {
        name: "C",
        keys: &[60, 64, 67],
        root_key: 60,
    },
    StaticKeyVoicing {
        name: "C#",
        keys: &[61, 65, 68],
        root_key: 61,
    },
    StaticKeyVoicing {
        name: "D",
        keys: &[62, 66, 69],
        root_key: 62,
    },
    StaticKeyVoicing {
        name: "D#",
        keys: &[63, 67, 70],
        root_key: 63,
    },
    StaticKeyVoicing {
        name: "E",
        keys: &[64, 68, 71],
        root_key: 64,
    },
    StaticKeyVoicing {
        name: "F",
        keys: &[65, 69, 72],
        root_key: 65,
    },
    StaticKeyVoicing {
        name: "F#",
        keys: &[66, 70, 73],
        root_key: 66,
    },
    StaticKeyVoicing {
        name: "G",
        keys: &[67, 71, 74],
        root_key: 67,
    },
    StaticKeyVoicing {
        name: "G#",
        keys: &[68, 72, 75],
        root_key: 68,
    },
    StaticKeyVoicing {
        name: "A",
        keys: &[69, 73, 76],
        root_key: 69,
    },
    StaticKeyVoicing {
        name: "A#",
        keys: &[70, 74, 77],
        root_key: 70,
    },
    StaticKeyVoicing {
        name: "B",
        keys: &[71, 75, 78],
        root_key: 71,
    },
];

// Piano minor voicings.
// Intervals: root, minor third (+3), perfect fifth (+7).
const PIANO_MINOR: &[StaticKeyVoicing] = &[
    StaticKeyVoicing {
        name: "Cm",
        keys: &[60, 63, 67],
        root_key: 60,
    },
    StaticKeyVoicing {
        name: "C#m",
        keys: &[61, 64, 68],
        root_key: 61,
    },
    StaticKeyVoicing {
        name: "Dm",
        keys: &[62, 65, 69],
        root_key: 62,
    },
    StaticKeyVoicing {
        name: "D#m",
        keys: &[63, 66, 70],
        root_key: 63,
    },
    StaticKeyVoicing {
        name: "Em",
        keys: &[64, 67, 71],
        root_key: 64,
    },
    StaticKeyVoicing {
        name: "Fm",
        keys: &[65, 68, 72],
        root_key: 65,
    },
    StaticKeyVoicing {
        name: "F#m",
        keys: &[66, 69, 73],
        root_key: 66,
    },
    StaticKeyVoicing {
        name: "Gm",
        keys: &[67, 70, 74],
        root_key: 67,
    },
    StaticKeyVoicing {
        name: "G#m",
        keys: &[68, 71, 75],
        root_key: 68,
    },
    StaticKeyVoicing {
        name: "Am",
        keys: &[69, 72, 76],
        root_key: 69,
    },
    StaticKeyVoicing {
        name: "A#m",
        keys: &[70, 73, 77],
        root_key: 70,
    },
    StaticKeyVoicing {
        name: "Bm",
        keys: &[71, 74, 78],
        root_key: 71,
    },
];

// Piano dominant-seventh voicings.
// Intervals: root, major third (+4), perfect fifth (+7), minor seventh (+10).
const PIANO_DOM7: &[StaticKeyVoicing] = &[
    StaticKeyVoicing {
        name: "C7",
        keys: &[60, 64, 67, 70],
        root_key: 60,
    },
    StaticKeyVoicing {
        name: "C#7",
        keys: &[61, 65, 68, 71],
        root_key: 61,
    },
    StaticKeyVoicing {
        name: "D7",
        keys: &[62, 66, 69, 72],
        root_key: 62,
    },
    StaticKeyVoicing {
        name: "D#7",
        keys: &[63, 67, 70, 73],
        root_key: 63,
    },
    StaticKeyVoicing {
        name: "E7",
        keys: &[64, 68, 71, 74],
        root_key: 64,
    },
    StaticKeyVoicing {
        name: "F7",
        keys: &[65, 69, 72, 75],
        root_key: 65,
    },
    StaticKeyVoicing {
        name: "F#7",
        keys: &[66, 70, 73, 76],
        root_key: 66,
    },
    StaticKeyVoicing {
        name: "G7",
        keys: &[67, 71, 74, 77],
        root_key: 67,
    },
    StaticKeyVoicing {
        name: "G#7",
        keys: &[68, 72, 75, 78],
        root_key: 68,
    },
    StaticKeyVoicing {
        name: "A7",
        keys: &[69, 73, 76, 79],
        root_key: 69,
    },
    StaticKeyVoicing {
        name: "A#7",
        keys: &[70, 74, 77, 80],
        root_key: 70,
    },
    StaticKeyVoicing {
        name: "B7",
        keys: &[71, 75, 78, 81],
        root_key: 71,
    },
];

// Piano major-seventh voicings.
// Intervals: root, major third (+4), perfect fifth (+7), major seventh (+11).
const PIANO_MAJ7: &[StaticKeyVoicing] = &[
    StaticKeyVoicing {
        name: "Cmaj7",
        keys: &[60, 64, 67, 71],
        root_key: 60,
    },
    StaticKeyVoicing {
        name: "C#maj7",
        keys: &[61, 65, 68, 72],
        root_key: 61,
    },
    StaticKeyVoicing {
        name: "Dmaj7",
        keys: &[62, 66, 69, 73],
        root_key: 62,
    },
    StaticKeyVoicing {
        name: "D#maj7",
        keys: &[63, 67, 70, 74],
        root_key: 63,
    },
    StaticKeyVoicing {
        name: "Emaj7",
        keys: &[64, 68, 71, 75],
        root_key: 64,
    },
    StaticKeyVoicing {
        name: "Fmaj7",
        keys: &[65, 69, 72, 76],
        root_key: 65,
    },
    StaticKeyVoicing {
        name: "F#maj7",
        keys: &[66, 70, 73, 77],
        root_key: 66,
    },
    StaticKeyVoicing {
        name: "Gmaj7",
        keys: &[67, 71, 74, 78],
        root_key: 67,
    },
    StaticKeyVoicing {
        name: "G#maj7",
        keys: &[68, 72, 75, 79],
        root_key: 68,
    },
    StaticKeyVoicing {
        name: "Amaj7",
        keys: &[69, 73, 76, 80],
        root_key: 69,
    },
    StaticKeyVoicing {
        name: "A#maj7",
        keys: &[70, 74, 77, 81],
        root_key: 70,
    },
    StaticKeyVoicing {
        name: "Bmaj7",
        keys: &[71, 75, 78, 82],
        root_key: 71,
    },
];

// Piano minor-seventh voicings.
// Intervals: root, minor third (+3), perfect fifth (+7), minor seventh (+10).
const PIANO_MIN7: &[StaticKeyVoicing] = &[
    StaticKeyVoicing {
        name: "Cm7",
        keys: &[60, 63, 67, 70],
        root_key: 60,
    },
    StaticKeyVoicing {
        name: "C#m7",
        keys: &[61, 64, 68, 71],
        root_key: 61,
    },
    StaticKeyVoicing {
        name: "Dm7",
        keys: &[62, 65, 69, 72],
        root_key: 62,
    },
    StaticKeyVoicing {
        name: "D#m7",
        keys: &[63, 66, 70, 73],
        root_key: 63,
    },
    StaticKeyVoicing {
        name: "Em7",
        keys: &[64, 67, 71, 74],
        root_key: 64,
    },
    StaticKeyVoicing {
        name: "Fm7",
        keys: &[65, 68, 72, 75],
        root_key: 65,
    },
    StaticKeyVoicing {
        name: "F#m7",
        keys: &[66, 69, 73, 76],
        root_key: 66,
    },
    StaticKeyVoicing {
        name: "Gm7",
        keys: &[67, 70, 74, 77],
        root_key: 67,
    },
    StaticKeyVoicing {
        name: "G#m7",
        keys: &[68, 71, 75, 78],
        root_key: 68,
    },
    StaticKeyVoicing {
        name: "Am7",
        keys: &[69, 72, 76, 79],
        root_key: 69,
    },
    StaticKeyVoicing {
        name: "A#m7",
        keys: &[70, 73, 77, 80],
        root_key: 70,
    },
    StaticKeyVoicing {
        name: "Bm7",
        keys: &[71, 74, 78, 81],
        root_key: 71,
    },
];

/// Looks up a built-in piano/keyboard voicing for `chord_name`.
///
/// Returns `None` if no voicing is available for the requested chord.
/// Accepts both sharp and flat spellings (e.g., `"Bb"` → same as `"A#"`).
///
/// The built-in database covers major, minor, dominant-seventh, major-seventh,
/// and minor-seventh chord families for all twelve roots.
#[must_use]
pub fn keyboard_voicing(chord_name: &str) -> Option<KeyboardVoicing> {
    let canonical = flat_to_sharp(chord_name);
    let name = canonical.as_deref().unwrap_or(chord_name);
    let tables: &[&[StaticKeyVoicing]] =
        &[PIANO_MAJOR, PIANO_MINOR, PIANO_DOM7, PIANO_MAJ7, PIANO_MIN7];
    for table in tables {
        if let Some(v) = table.iter().find(|v| v.name == name) {
            return Some(v.to_voicing(chord_name));
        }
    }
    None
}

/// Looks up a keyboard voicing by chord name using a prioritised chain.
///
/// # Lookup order
///
/// 1. `keyboard_defines` — `{define: Name keys n1 n2 ...}` entries from the
///    song file (highest priority).
/// 2. Built-in piano voicing database ([`keyboard_voicing`]).
///
/// Returns `None` when no voicing is found.
///
/// # Parameters
///
/// - `chord_name` — chord name as it appears in the lyrics (e.g., `"Am"`, `"Cmaj7"`).
/// - `keyboard_defines` — list of `(name, keys)` pairs from keyboard `{define}`
///   directives. Obtain via [`Song::keyboard_defines`](crate::ast::Song::keyboard_defines).
///
/// # Root key convention
///
/// When a voicing is constructed from a song-level `{define}` entry, the
/// **first key in the `keys` list** is treated as the root key. Song authors
/// should list the root note first (e.g., `{define: Am keys 57 60 64}` where
/// 57 = A3 is the root). Built-in voicings always have the root first.
#[must_use]
pub fn lookup_keyboard_voicing(
    chord_name: &str,
    keyboard_defines: &[(String, Vec<i32>)],
) -> Option<KeyboardVoicing> {
    // 1. Song-level {define: name keys ...} directives take priority.
    let canonical_owned = flat_to_sharp(chord_name);
    let canonical = canonical_owned.as_deref().unwrap_or(chord_name);
    if let Some((_, keys)) = keyboard_defines.iter().find(|(n, _)| {
        let cn_owned = flat_to_sharp(n.as_str());
        let cn = cn_owned.as_deref().unwrap_or(n.as_str());
        cn == canonical
    }) {
        let keys_u8: Vec<u8> = keys
            .iter()
            .filter_map(|&k| {
                if (0i32..=127).contains(&k) {
                    Some(k as u8)
                } else {
                    None
                }
            })
            .collect();
        if !keys_u8.is_empty() {
            let root = keys_u8[0];
            return Some(KeyboardVoicing {
                name: chord_name.to_string(),
                display_name: None,
                keys: keys_u8,
                root_key: root,
            });
        }
    }
    // 2. Built-in curated database.
    if let Some(v) = keyboard_voicing(chord_name) {
        return Some(v);
    }

    // 3. Algorithmic synthesis from the chord's pitch-class content, so the
    //    chord-type palette's keyboard-diagram coverage stays at 100%.
    crate::voicing_synth::synth_keyboard_voicing(chord_name)
}

/// MIDI note numbers **sounded** by the chord diagram that the renderers draw
/// for `chord_name` on `instrument` — the audio companion to the SVG / ASCII
/// diagram lookups.
///
/// This runs the *same* lookup chain the diagram renderers use, so the pitches
/// returned here are exactly the pitches of the shape drawn on screen and the
/// two cannot drift:
///
/// - **Fretted** instruments (`"guitar"`, `"ukulele"` / `"uke"`,
///   `"charango"`, and any unrecognised value, which falls back to guitar)
///   route through [`lookup_diagram`] and decode each non-muted string to its
///   sounding pitch via [`DiagramData::voiced_pitches`](crate::chord_diagram::DiagramData::voiced_pitches)
///   against the instrument's standard tuning. The pitches are returned in
///   string (strum) order, keeping octave doublings.
/// - **Keyboard** instruments (`"piano"`, `"keyboard"`, `"keys"`) route
///   through [`lookup_keyboard_voicing`] and return the highlighted keys
///   (pitch classes normalised to octave 4, matching the rendered keyboard
///   diagram).
///
/// Returns `None` when no diagram is available for the chord (the same
/// condition under which the renderers draw nothing), or when the resolved
/// diagram sounds no strings/keys.
///
/// `defines` is the song's fretted `{define}` list (as for [`lookup_diagram`]);
/// it is ignored for keyboard instruments, mirroring the diagram renderers'
/// current keyboard path. `frets_shown` matches the value passed to the SVG
/// lookup so the resolved voicing is identical.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::diagram_pitches;
///
/// // Open C major on guitar (x32010): C3 E3 G3 C4 E4.
/// assert_eq!(
///     diagram_pitches("C", &[], "guitar", 5),
///     Some(vec![48, 52, 55, 60, 64]),
/// );
///
/// // Keyboard C major: the highlighted keys in octave 4.
/// assert_eq!(diagram_pitches("C", &[], "piano", 5), Some(vec![60, 64, 67]));
/// ```
#[must_use]
pub fn diagram_pitches(
    chord_name: &str,
    defines: &[(String, String)],
    instrument: &str,
    frets_shown: usize,
) -> Option<Vec<u8>> {
    match instrument.to_ascii_lowercase().as_str() {
        "piano" | "keyboard" | "keys" => {
            // Keyboard diagrams carry no fretted `{define}` data; the SVG path
            // passes an empty keyboard-defines slice today, so audition the
            // same built-in / synthesised voicing it draws.
            let voicing = lookup_keyboard_voicing(chord_name, &[])?;
            let (keys, _root) =
                crate::chord_diagram_impl::normalise_keyboard_keys(&voicing.keys, voicing.root_key);
            // `normalise_keyboard_keys` is length-preserving (maps 1-to-1,
            // no filtering). This call passes `&[]` for keyboard_defines, so
            // `lookup_keyboard_voicing` only reaches the curated or synthesiser
            // paths. Curated voicings always have at least one key (an empty
            // entry would also break the SVG renderer). The synthesiser path
            // goes through `chord_pitches`, which always includes the root
            // interval when it returns `Some`. So `keys` is guaranteed
            // non-empty here; the `?` above already handles the no-voicing case.
            Some(keys)
        }
        _ => {
            let data = lookup_diagram(chord_name, defines, instrument, frets_shown)?;
            let tuning = crate::voicing_synth::instrument_tuning(instrument);
            let pitches = data.voiced_pitches(tuning);
            if pitches.is_empty() {
                None
            } else {
                Some(pitches)
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    // --- guitar lookups ---

    #[test]
    fn a_built_in_shape_shows_the_requested_number_of_frets() {
        let diagram = lookup_diagram("Am", &[], "guitar", 8).unwrap();
        assert_eq!(diagram.frets_shown, 8);
    }

    #[test]
    fn a_built_in_shape_keeps_enough_frets_for_its_highest_finger() {
        let diagram = lookup_diagram("Am", &[], "guitar", 1).unwrap();
        assert_eq!(diagram.frets_shown, 2);
    }

    #[test]
    fn guitar_major_open_positions() {
        // Spot-check canonical open-position major chords.
        let e = guitar_voicing("E").unwrap();
        assert_eq!(e.frets, vec![0, 2, 2, 1, 0, 0]);
        assert_eq!(e.base_fret, 1);
        assert_eq!(e.strings, 6);

        let a = guitar_voicing("A").unwrap();
        assert_eq!(a.frets, vec![-1, 0, 2, 2, 2, 0]);

        let g = guitar_voicing("G").unwrap();
        assert_eq!(g.frets, vec![3, 2, 0, 0, 0, 3]);

        let c = guitar_voicing("C").unwrap();
        assert_eq!(c.frets, vec![-1, 3, 2, 0, 1, 0]);

        let d = guitar_voicing("D").unwrap();
        assert_eq!(d.frets, vec![-1, -1, 0, 2, 3, 2]);
    }

    #[test]
    fn guitar_barre_major() {
        // F uses E-shape barre at fret 1.
        let f = guitar_voicing("F").unwrap();
        assert_eq!(f.frets, vec![1, 3, 3, 2, 1, 1]);
        assert_eq!(f.base_fret, 1);

        // B uses A-shape barre at fret 2.
        let b = guitar_voicing("B").unwrap();
        assert_eq!(b.frets, vec![-1, 1, 3, 3, 3, 1]);
        assert_eq!(b.base_fret, 2);
    }

    #[test]
    fn guitar_minor_open_positions() {
        let em = guitar_voicing("Em").unwrap();
        assert_eq!(em.frets, vec![0, 2, 2, 0, 0, 0]);

        let am = guitar_voicing("Am").unwrap();
        assert_eq!(am.frets, vec![-1, 0, 2, 2, 1, 0]);

        let dm = guitar_voicing("Dm").unwrap();
        assert_eq!(dm.frets, vec![-1, -1, 0, 2, 3, 1]);
    }

    #[test]
    fn guitar_dom7_open_positions() {
        let e7 = guitar_voicing("E7").unwrap();
        assert_eq!(e7.frets, vec![0, 2, 0, 1, 0, 0]);

        let g7 = guitar_voicing("G7").unwrap();
        assert_eq!(g7.frets, vec![3, 2, 0, 0, 0, 1]);

        let d7 = guitar_voicing("D7").unwrap();
        assert_eq!(d7.frets, vec![-1, -1, 0, 2, 1, 2]);
    }

    #[test]
    fn guitar_maj7_and_min7() {
        let emaj7 = guitar_voicing("Emaj7").unwrap();
        assert_eq!(emaj7.frets, vec![0, 2, 1, 1, 0, 0]);

        let em7 = guitar_voicing("Em7").unwrap();
        assert_eq!(em7.frets, vec![0, 2, 0, 0, 0, 0]);

        let am7 = guitar_voicing("Am7").unwrap();
        assert_eq!(am7.frets, vec![-1, 0, 2, 0, 1, 0]);
    }

    #[test]
    fn guitar_flat_spelling_aliases() {
        // Bb should resolve to the same voicing as A#.
        let bb = guitar_voicing("Bb").unwrap();
        let as_ = guitar_voicing("A#").unwrap();
        assert_eq!(bb.frets, as_.frets);
        assert_eq!(bb.base_fret, as_.base_fret);

        assert_eq!(
            guitar_voicing("Db").unwrap().frets,
            guitar_voicing("C#").unwrap().frets
        );
        assert_eq!(
            guitar_voicing("Eb").unwrap().frets,
            guitar_voicing("D#").unwrap().frets
        );
        assert_eq!(
            guitar_voicing("Gb").unwrap().frets,
            guitar_voicing("F#").unwrap().frets
        );
        assert_eq!(
            guitar_voicing("Ab").unwrap().frets,
            guitar_voicing("G#").unwrap().frets
        );

        // Minor flat aliases
        assert_eq!(
            guitar_voicing("Bbm").unwrap().frets,
            guitar_voicing("A#m").unwrap().frets
        );
        assert_eq!(
            guitar_voicing("Ebm").unwrap().frets,
            guitar_voicing("D#m").unwrap().frets
        );

        // 7th flat aliases
        assert_eq!(
            guitar_voicing("Bb7").unwrap().frets,
            guitar_voicing("A#7").unwrap().frets
        );
    }

    #[test]
    fn flat_to_sharp_extended_chord_types() {
        // Root-based normalisation handles any suffix without manual expansion.
        assert_eq!(flat_to_sharp("Bb9").as_deref(), Some("A#9"));
        assert_eq!(flat_to_sharp("Bbsus4").as_deref(), Some("A#sus4"));
        assert_eq!(flat_to_sharp("Bbadd9").as_deref(), Some("A#add9"));
        assert_eq!(flat_to_sharp("Bbdim").as_deref(), Some("A#dim"));
        assert_eq!(flat_to_sharp("Bbdim7").as_deref(), Some("A#dim7"));
        assert_eq!(flat_to_sharp("Bbaug").as_deref(), Some("A#aug"));
        assert_eq!(flat_to_sharp("Bb6").as_deref(), Some("A#6"));
        assert_eq!(flat_to_sharp("Bbm6").as_deref(), Some("A#m6"));
        assert_eq!(flat_to_sharp("Bb11").as_deref(), Some("A#11"));
        assert_eq!(flat_to_sharp("Bb13").as_deref(), Some("A#13"));

        // All five flat roots
        assert_eq!(flat_to_sharp("Dbsus2").as_deref(), Some("C#sus2"));
        assert_eq!(flat_to_sharp("Ebadd9").as_deref(), Some("D#add9"));
        assert_eq!(flat_to_sharp("Gbdim7").as_deref(), Some("F#dim7"));
        assert_eq!(flat_to_sharp("Absus2").as_deref(), Some("G#sus2"));

        // Sharp spellings must not be altered.
        assert_eq!(flat_to_sharp("A#9").as_deref(), None);
        assert_eq!(flat_to_sharp("C#sus4").as_deref(), None);

        // Unknown root returns None.
        assert_eq!(flat_to_sharp("Xyzzy").as_deref(), None);
        assert_eq!(flat_to_sharp("").as_deref(), None);
    }

    #[test]
    fn lookup_diagram_define_extended_chord_flat_sharp() {
        // {define: Bb9 …} in the song, [A#9] in the lyrics → define must be found.
        let defines = vec![(
            "Bb9".to_string(),
            "base-fret 1 frets 1 2 3 4 5 1".to_string(),
        )];
        let d = lookup_diagram("A#9", &defines, "guitar", 5).unwrap();
        assert_eq!(d.frets, vec![1, 2, 3, 4, 5, 1]);
    }

    #[test]
    fn lookup_diagram_define_extended_chord_sharp_flat() {
        // {define: A#sus4 …} in the song, [Bbsus4] in the lyrics → define must be found.
        let defines = vec![(
            "A#sus4".to_string(),
            "base-fret 1 frets 1 2 3 4 5 1".to_string(),
        )];
        let d = lookup_diagram("Bbsus4", &defines, "guitar", 5).unwrap();
        assert_eq!(d.frets, vec![1, 2, 3, 4, 5, 1]);
    }

    #[test]
    fn guitar_unknown_chord_returns_none() {
        assert!(guitar_voicing("Xmaj13").is_none());
        assert!(guitar_voicing("").is_none());
    }

    // --- ukulele lookups ---

    #[test]
    fn ukulele_major_basic() {
        let c = ukulele_voicing("C").unwrap();
        assert_eq!(c.frets, vec![0, 0, 0, 3]);
        assert_eq!(c.strings, 4);

        let f = ukulele_voicing("F").unwrap();
        assert_eq!(f.frets, vec![2, 0, 1, 0]);

        let g = ukulele_voicing("G").unwrap();
        assert_eq!(g.frets, vec![0, 2, 3, 2]);
    }

    #[test]
    fn ukulele_minor_and_dom7() {
        let am = ukulele_voicing("Am").unwrap();
        assert_eq!(am.frets, vec![2, 0, 0, 0]);

        let g7 = ukulele_voicing("G7").unwrap();
        assert_eq!(g7.frets, vec![0, 2, 1, 2]);

        let c7 = ukulele_voicing("C7").unwrap();
        assert_eq!(c7.frets, vec![0, 0, 0, 1]);
    }

    #[test]
    fn ukulele_flat_aliases() {
        let bb = ukulele_voicing("Bb").unwrap();
        let as_ = ukulele_voicing("A#").unwrap();
        assert_eq!(bb.frets, as_.frets);
    }

    #[test]
    fn ukulele_unknown_chord_returns_none() {
        assert!(ukulele_voicing("Xsus13").is_none());
    }

    #[test]
    fn all_guitar_voicings_have_six_strings() {
        let tables: &[&[StaticVoicing]] = &[
            GUITAR_MAJOR,
            GUITAR_MINOR,
            GUITAR_DOM7,
            GUITAR_MAJ7,
            GUITAR_MIN7,
        ];
        for table in tables {
            for v in *table {
                assert_eq!(
                    v.frets.len(),
                    6,
                    "voicing '{}' has {} frets, expected 6",
                    v.name,
                    v.frets.len()
                );
            }
        }
    }

    #[test]
    fn all_ukulele_voicings_have_four_strings() {
        let tables: &[&[StaticVoicing]] = &[UKULELE_MAJOR, UKULELE_MINOR, UKULELE_DOM7];
        for table in tables {
            for v in *table {
                assert_eq!(
                    v.frets.len(),
                    4,
                    "voicing '{}' has {} frets, expected 4",
                    v.name,
                    v.frets.len()
                );
            }
        }
    }

    // --- lookup_diagram ---

    #[test]
    fn lookup_diagram_builtin_guitar() {
        let d = lookup_diagram("Am", &[], "guitar", 5).unwrap();
        assert_eq!(d.name, "Am");
        assert_eq!(d.strings, 6);
    }

    #[test]
    fn lookup_diagram_builtin_ukulele() {
        let d = lookup_diagram("Am", &[], "ukulele", 5).unwrap();
        assert_eq!(d.name, "Am");
        assert_eq!(d.strings, 4);
    }

    #[test]
    fn lookup_diagram_unknown_returns_none() {
        assert!(lookup_diagram("Xyzzy", &[], "guitar", 5).is_none());
    }

    #[test]
    fn lookup_diagram_define_overrides_builtin() {
        // Override Am with a different voicing (3 strings, frets 1 2 3).
        let defines = vec![("Am".to_string(), "base-fret 1 frets 1 2 3".to_string())];
        let d = lookup_diagram("Am", &defines, "guitar", 5).unwrap();
        assert_eq!(d.frets, vec![1, 2, 3]);
        assert_eq!(d.strings, 3); // inferred from fret count
    }

    #[test]
    fn lookup_diagram_titles_a_curated_shape_with_the_spelling_asked_for() {
        for instrument in ["guitar", "ukulele"] {
            let flat = lookup_diagram("Bb", &[], instrument, 5).unwrap();
            let sharp = lookup_diagram("A#", &[], instrument, 5).unwrap();
            assert_eq!(flat.title(), "Bb");
            assert_eq!(sharp.title(), "A#");
            assert_eq!(flat.frets, sharp.frets);
        }
    }

    #[test]
    fn lookup_diagram_define_flat_sharp_alias() {
        // User writes {define: A# …} but lyrics use [Bb]; the define must be found.
        // Use frets 1 2 3 4 5 1 (all ≤ frets_shown=5 to avoid clamping).
        let defines = vec![(
            "A#".to_string(),
            "base-fret 1 frets 1 2 3 4 5 1".to_string(),
        )];
        let d = lookup_diagram("Bb", &defines, "guitar", 5).unwrap();
        assert_eq!(d.frets, vec![1, 2, 3, 4, 5, 1]);
    }

    #[test]
    fn lookup_diagram_define_sharp_flat_alias() {
        // User writes {define: Bb …} but lyrics use [A#]; the define must be found.
        let defines = vec![(
            "Bb".to_string(),
            "base-fret 1 frets 1 2 3 4 5 1".to_string(),
        )];
        let d = lookup_diagram("A#", &defines, "guitar", 5).unwrap();
        assert_eq!(d.frets, vec![1, 2, 3, 4, 5, 1]);
    }

    // --- piano / keyboard voicing lookups ---

    #[test]
    fn piano_major_c_voicing() {
        let v = keyboard_voicing("C").unwrap();
        assert_eq!(v.keys, vec![60, 64, 67]);
        assert_eq!(v.root_key, 60);
        assert_eq!(v.name, "C");
    }

    #[test]
    fn piano_minor_am_voicing() {
        let v = keyboard_voicing("Am").unwrap();
        assert_eq!(v.keys, vec![69, 72, 76]);
        assert_eq!(v.root_key, 69);
    }

    #[test]
    fn piano_maj7_cmaj7_voicing() {
        let v = keyboard_voicing("Cmaj7").unwrap();
        assert_eq!(v.keys, vec![60, 64, 67, 71]);
        assert_eq!(v.root_key, 60);
    }

    #[test]
    fn piano_flat_alias_bb() {
        // Bb is stored as A#; lookup_keyboard_voicing with flat name should work.
        let v = keyboard_voicing("Bb").unwrap();
        // name preserved as requested
        assert_eq!(v.name, "Bb");
        // keys are for A# major (same as Bb major)
        assert_eq!(v.keys, vec![70, 74, 77]);
    }

    #[test]
    fn piano_unknown_chord_returns_none() {
        assert!(keyboard_voicing("Xyzzy").is_none());
    }

    #[test]
    fn lookup_keyboard_voicing_define_overrides_builtin() {
        let defines = vec![("Am".to_string(), vec![57i32, 60, 64])];
        let v = lookup_keyboard_voicing("Am", &defines).unwrap();
        assert_eq!(v.keys, vec![57, 60, 64]);
        assert_eq!(v.root_key, 57);
    }

    #[test]
    fn lookup_keyboard_voicing_falls_back_to_builtin() {
        let v = lookup_keyboard_voicing("G7", &[]).unwrap();
        assert_eq!(v.keys, vec![67, 71, 74, 77]);
    }

    #[test]
    fn lookup_keyboard_voicing_flat_sharp_alias_in_define() {
        // Define uses A# but lookup uses Bb
        let defines = vec![("A#".to_string(), vec![58i32, 62, 65])];
        let v = lookup_keyboard_voicing("Bb", &defines).unwrap();
        assert_eq!(v.keys, vec![58, 62, 65]);
    }

    // --- lookup_diagram piano rejection ---

    #[test]
    fn lookup_diagram_rejects_piano_instrument() {
        // Passing "piano" to lookup_diagram must return None; it has no fretted
        // diagram database. Callers should use lookup_keyboard_voicing instead.
        assert!(
            lookup_diagram("Am", &[], "piano", 5).is_none(),
            "piano should return None from lookup_diagram"
        );
        assert!(
            lookup_diagram("Am", &[], "keyboard", 5).is_none(),
            "keyboard should return None from lookup_diagram"
        );
        assert!(
            lookup_diagram("Am", &[], "keys", 5).is_none(),
            "keys should return None from lookup_diagram"
        );
    }

    // --- charango (synthesised; there is no curated table) ---------------

    #[test]
    fn charango_voicing_when_chord_is_a_plain_triad_sounds_the_chord_on_five_strings() {
        let v = charango_voicing("E").expect("E must be voiced");
        assert_eq!(v.strings, 5, "charango is a 5-string instrument");
        assert_eq!(v.frets.len(), 5);
        assert_eq!(
            crate::voicing_synth::sounded_pitch_classes(&v, "charango"),
            vec![4, 8, 11],
            "E major sounds E, G# and B"
        );
    }

    #[test]
    fn charango_voicing_when_root_is_spelled_flat_gives_the_sharp_spelling_shape() {
        let by_sharp = charango_voicing("A#").expect("A# must be voiced");
        let by_flat = charango_voicing("Bb").expect("Bb must be voiced");
        assert_eq!(by_sharp.frets, by_flat.frets);
        assert_eq!(by_sharp.base_fret, by_flat.base_fret);
    }

    #[test]
    fn charango_voicing_when_chord_has_four_tones_still_sounds_every_string() {
        // A charango is strummed across all five strings; a seventh chord
        // that fits a shape with no muted string must get that shape.
        let v = charango_voicing("Am7").expect("Am7 must be voiced");
        assert!(
            !v.frets.contains(&-1),
            "Am7 should leave no string muted, got {:?}",
            v.frets
        );
    }

    #[test]
    fn charango_voicing_unknown_returns_none() {
        assert!(charango_voicing("NotAChord").is_none());
    }

    #[test]
    fn lookup_diagram_dispatches_to_charango() {
        let v = lookup_diagram("A", &[], "charango", 5).expect("charango dispatch");
        assert_eq!(v.strings, 5, "charango dispatch must give 5 strings");
        // Case-insensitivity (cf. the ukulele "Ukulele"/"UKULELE" precedent).
        let upper = lookup_diagram("A", &[], "Charango", 5).expect("case-insensitive");
        assert_eq!(upper.frets, v.frets);
    }

    #[test]
    fn lookup_diagram_unknown_instrument_falls_back_to_guitar_not_charango() {
        // Sanity: an unrecognised instrument string MUST still go to guitar.
        // Charango voicings have 5 strings, guitar has 6.
        let v = lookup_diagram("A", &[], "lute", 5).expect("fallback to guitar");
        assert_eq!(v.strings, 6, "unknown instrument must fall back to guitar");
    }

    // -- Chord-type palette diagram coverage ---------------------------------
    //
    // Coverage guarantee: every chord type the
    // editor's structured chord-type controls can produce MUST yield a valid
    // diagram on every instrument, for every root. This is the mechanical
    // guard for that — changing the editor's producible suffix set
    // (`packages/react/src/chord-source-edit.ts`) without keeping coverage at
    // 100% fails here.

    /// The canonical chord-type suffixes the React editor's structured
    /// controls (triad × seventh × tensions) can produce.
    ///
    /// SISTER LIST: the output of `enumerateEditorSuffixes()`
    /// (`packages/react/src/chord-source-edit.ts`). `tests/chord-type-coverage.test.ts`
    /// asserts this exact set equals that enumeration, so when the editor's
    /// producible set changes, mirror the change here (and vice versa).
    /// Multi-altered tension
    /// combinations beyond this representative set are covered structurally by
    /// the voicing synthesiser; combinations that demand more essential tones
    /// than an instrument has strings are inherently unplayable and fall back
    /// to "no diagram for this instrument".
    const PALETTE_SUFFIXES: &[&str] = &[
        "",
        "5",
        "6",
        "69",
        "7",
        "7(#11)",
        "7(#5)",
        "7(#9)",
        "7(11)",
        "7(13)",
        "7(9)",
        "7(9,11)",
        "7(9,11,13)",
        "7(b13)",
        "7(b5)",
        "7(b9)",
        "7sus2",
        "7sus4",
        "add11",
        "add13",
        "add9",
        "aug",
        "aug7",
        "augmaj7",
        "dim",
        "dim7",
        "m",
        "m6",
        "m69",
        "m7",
        "m7(#11)",
        "m7(#5)",
        "m7(#9)",
        "m7(11)",
        "m7(13)",
        "m7(9)",
        "m7(9,11)",
        "m7(9,11,13)",
        "m7(b13)",
        "m7(b5)",
        "m7(b9)",
        "mMaj7",
        "madd11",
        "madd13",
        "madd9",
        "maj7",
        "maj7(#11)",
        "maj7(#5)",
        "maj7(#9)",
        "maj7(11)",
        "maj7(13)",
        "maj7(9)",
        "maj7(9,11)",
        "maj7(9,11,13)",
        "maj7(b13)",
        "maj7(b5)",
        "maj7(b9)",
        "maj7sus2",
        "maj7sus4",
        "sus2",
        "sus4",
    ];

    /// The twelve chromatic roots (sharp spelling).
    const ROOTS: &[&str] = &[
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];

    fn pc_mask(pcs: &[u8]) -> u16 {
        pcs.iter().fold(0u16, |m, &pc| m | (1u16 << (pc % 12)))
    }

    /// Asserts a fretted diagram exists for `name` on `instrument`, sounds only
    /// chord tones, contains every essential tone, and sounds the bass.
    fn assert_fretted_valid(name: &str, instrument: &str) {
        let data = lookup_diagram(name, &[], instrument, 5)
            .unwrap_or_else(|| panic!("no {instrument} diagram for {name}"));
        let tones = crate::chord::chord_tones(name).unwrap();
        let target = pc_mask(&tones.pitch_classes);
        let essential = pc_mask(&tones.essential);
        let sounded = crate::voicing_synth::sounded_pitch_classes(&data, instrument);
        let sounded_mask = pc_mask(&sounded);

        for &pc in &sounded {
            assert!(
                target & (1u16 << pc) != 0,
                "{name} ({instrument}): sounds non-chord tone {pc} (frets {:?}, base {})",
                data.frets,
                data.base_fret,
            );
        }
        assert!(
            essential & !sounded_mask == 0,
            "{name} ({instrument}): missing essential tone(s); have {sounded:?}, essential mask {essential:012b}",
        );
        assert!(
            sounded_mask & (1u16 << tones.bass_pc) != 0,
            "{name} ({instrument}): bass {} not sounded",
            tones.bass_pc,
        );
        // Every shape must be fretable by a human hand: at most
        // `MAX_FINGERS` fingers, within a `SPAN`-fret reach. Assert against the
        // synthesiser's own constants so this sister test cannot drift from the
        // bound the synthesiser actually enforces.
        let (fingers, span) = crate::voicing_synth::diagram_playability(&data);
        assert!(
            fingers <= crate::voicing_synth::MAX_FINGERS,
            "{name} ({instrument}): needs {fingers} fingers (frets {:?}, base {})",
            data.frets,
            data.base_fret,
        );
        assert!(
            span <= i64::from(crate::voicing_synth::SPAN),
            "{name} ({instrument}): fret span {span} exceeds {} (frets {:?}, base {})",
            crate::voicing_synth::SPAN,
            data.frets,
            data.base_fret,
        );
    }

    const CURATED_OMISSIONS: &[(&str, &str, &str)] =
        &[("guitar", "C7", "fifth"), ("ukulele", "F7", "fifth")];

    #[test]
    fn a_curated_shape_sounds_its_chord_tones() {
        let tables: &[(&str, &[&[StaticVoicing]])] = &[
            (
                "guitar",
                &[
                    GUITAR_MAJOR,
                    GUITAR_MINOR,
                    GUITAR_DOM7,
                    GUITAR_MAJ7,
                    GUITAR_MIN7,
                ],
            ),
            ("ukulele", &[UKULELE_MAJOR, UKULELE_MINOR, UKULELE_DOM7]),
        ];
        let mut wrong = Vec::new();
        for &(instrument, families) in tables {
            for v in families.iter().copied().flatten() {
                let tones = crate::chord::chord_tones(v.name).unwrap();
                let data = v.to_diagram(v.name);
                let sounded = pc_mask(&crate::voicing_synth::sounded_pitch_classes(
                    &data, instrument,
                ));
                let omitted = CURATED_OMISSIONS
                    .iter()
                    .filter(|(i, n, _)| *i == instrument && *n == v.name)
                    .map(|(_, _, degree)| match *degree {
                        "fifth" => 1u16 << ((tones.root_pc + 7) % 12),
                        other => panic!("unknown degree {other}"),
                    })
                    .fold(0, |mask, bit| mask | bit);
                let expected = pc_mask(&tones.pitch_classes) & !omitted;
                if sounded != expected {
                    wrong.push(format!(
                        "{instrument} {} {:?}: sounds {sounded:012b}, chord is {expected:012b}",
                        v.name, v.frets
                    ));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[test]
    fn a_curated_keyboard_voicing_sounds_its_chord_tones() {
        let families = [PIANO_MAJOR, PIANO_MINOR, PIANO_DOM7, PIANO_MAJ7, PIANO_MIN7];
        for v in families.iter().copied().flatten() {
            let tones = crate::chord::chord_tones(v.name).unwrap();
            let pcs: Vec<u8> = v.keys.iter().map(|k| k % 12).collect();
            assert_eq!(pc_mask(&pcs), pc_mask(&tones.pitch_classes), "{}", v.name);
            assert_eq!(v.root_key % 12, tones.root_pc, "{}", v.name);
        }
    }

    #[test]
    fn palette_chord_types_have_fretted_diagrams_for_every_root() {
        for &suffix in PALETTE_SUFFIXES {
            for &root in ROOTS {
                let name = format!("{root}{suffix}");
                for instrument in ["guitar", "ukulele", "charango"] {
                    assert_fretted_valid(&name, instrument);
                }
            }
        }
    }

    #[test]
    fn palette_chord_types_have_keyboard_diagrams_for_every_root() {
        for &suffix in PALETTE_SUFFIXES {
            for &root in ROOTS {
                let name = format!("{root}{suffix}");
                let v = lookup_keyboard_voicing(&name, &[])
                    .unwrap_or_else(|| panic!("no keyboard diagram for {name}"));
                if keyboard_voicing(&name).is_some() {
                    // Curated keyboard voicing: required only to exist.
                    continue;
                }
                let tones = crate::chord::chord_tones(&name).unwrap();
                let target = pc_mask(&tones.pitch_classes);
                let mut root_present = false;
                for &k in &v.keys {
                    let pc = k % 12;
                    assert!(
                        target & (1u16 << pc) != 0,
                        "{name} (keyboard): key {k} (pc {pc}) is not a chord tone",
                    );
                    if pc == tones.root_pc {
                        root_present = true;
                    }
                }
                assert!(root_present, "{name} (keyboard): root not present in keys");
                assert_eq!(
                    v.root_key % 12,
                    tones.root_pc,
                    "{name} (keyboard): root_key must spell the root",
                );
            }
        }
    }

    // --- diagram_pitches (#2736) -------------------------------------------

    #[test]
    fn diagram_pitches_guitar_open_chords_sound_the_shape() {
        // Open C major (x32010): C3 E3 G3 C4 E4, in low→high string order.
        assert_eq!(
            diagram_pitches("C", &[], "guitar", 5),
            Some(vec![48, 52, 55, 60, 64]),
        );
        // Open E major (022100): E2 B2 E3 G#3 B3 E4 — note the octave-doubled
        // E and B are kept, not deduped.
        assert_eq!(
            diagram_pitches("E", &[], "guitar", 5),
            Some(vec![40, 47, 52, 56, 59, 64]),
        );
        // Open A major (x02220): A2 E3 A3 C#4 E4.
        assert_eq!(
            diagram_pitches("A", &[], "guitar", 5),
            Some(vec![45, 52, 57, 61, 64]),
        );
    }

    #[test]
    fn diagram_pitches_ukulele_uses_reentrant_tuning() {
        // Open C on the re-entrant high-G ukulele (frets 0 0 0 3): the lowest
        // string (G4 = 67) is NOT the lowest pitch, so the sounded order is
        // not ascending — it is the diagram's string order.
        assert_eq!(
            diagram_pitches("C", &[], "ukulele", 5),
            Some(vec![67, 60, 64, 72]),
        );
        // `uke` is an accepted alias for the same tuning.
        assert_eq!(
            diagram_pitches("C", &[], "uke", 5),
            diagram_pitches("C", &[], "ukulele", 5)
        );
    }

    #[test]
    fn diagram_pitches_keyboard_returns_highlighted_keys() {
        assert_eq!(
            diagram_pitches("C", &[], "piano", 5),
            Some(vec![60, 64, 67])
        );
        assert_eq!(
            diagram_pitches("Am", &[], "keyboard", 5),
            Some(vec![69, 72, 76])
        );
        // `keys` is an accepted alias.
        assert_eq!(
            diagram_pitches("C", &[], "keys", 5),
            diagram_pitches("C", &[], "piano", 5)
        );
    }

    #[test]
    fn diagram_pitches_honours_song_defines() {
        // A song-level fretted {define} takes priority over the built-in table,
        // and its voicing is what gets auditioned.
        let defines = vec![("C".to_string(), "base-fret 1 frets 0 3 2 0 1 0".to_string())];
        assert_eq!(
            diagram_pitches("C", &defines, "guitar", 5),
            Some(vec![40, 48, 52, 55, 60, 64]),
        );
    }

    #[test]
    fn diagram_pitches_unknown_chord_is_none() {
        // Not parseable as a chord → no diagram → no pitches.
        assert_eq!(diagram_pitches("xyzzy", &[], "guitar", 5), None);
        assert_eq!(diagram_pitches("xyzzy", &[], "piano", 5), None);
    }

    #[test]
    fn diagram_pitches_match_the_rendered_diagram_for_the_whole_palette() {
        // Audio must sound exactly what the diagram draws: for every palette
        // chord × instrument, `diagram_pitches` equals decoding the diagram
        // `lookup_diagram` produces through the instrument tuning, and every
        // sounded pitch is a genuine chord tone.
        for &suffix in PALETTE_SUFFIXES {
            for &root in ROOTS {
                let name = format!("{root}{suffix}");
                let tones = crate::chord::chord_tones(&name).unwrap();
                let target = pc_mask(&tones.pitch_classes);
                for instrument in ["guitar", "ukulele", "charango"] {
                    let data = lookup_diagram(&name, &[], instrument, 5)
                        .unwrap_or_else(|| panic!("no diagram for {name} ({instrument})"));
                    let tuning = crate::voicing_synth::instrument_tuning(instrument);
                    let expected = data.voiced_pitches(tuning);
                    let got = diagram_pitches(&name, &[], instrument, 5)
                        .unwrap_or_else(|| panic!("no pitches for {name} ({instrument})"));
                    assert_eq!(
                        got, expected,
                        "{name} ({instrument}): diagram_pitches must equal the drawn voicing",
                    );
                    assert!(!got.is_empty(), "{name} ({instrument}): sounded nothing");

                    for p in got {
                        let pc = u16::from(p % 12);
                        assert!(
                            target & (1u16 << pc) != 0,
                            "{name} ({instrument}): sounded pitch {p} (pc {pc}) is not a chord tone",
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn diagram_pitches_keyboard_palette_sounds_only_chord_tones() {
        for &suffix in PALETTE_SUFFIXES {
            for &root in ROOTS {
                let name = format!("{root}{suffix}");
                let tones = crate::chord::chord_tones(&name).unwrap();
                let target = pc_mask(&tones.pitch_classes);
                let got = diagram_pitches(&name, &[], "piano", 5)
                    .unwrap_or_else(|| panic!("no keyboard pitches for {name}"));
                assert!(!got.is_empty(), "{name} (keyboard): sounded nothing");
                for p in got {
                    let pc = u16::from(p % 12);
                    assert!(
                        target & (1u16 << pc) != 0,
                        "{name} (keyboard): sounded pitch {p} (pc {pc}) is not a chord tone",
                    );
                }
            }
        }
    }
}
