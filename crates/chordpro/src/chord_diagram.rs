//! SVG chord diagram generator.
//!
//! Generates inline SVG chord diagram strings from chord definition data.
//! The diagrams show fret positions, open/muted strings, and finger numbers
//! for fretted string instruments.
//!
//! # Examples
//!
//! ```
//! use chordsketch_chordpro::chord_diagram::{DiagramData, render_svg};
//!
//! let data = DiagramData {
//!     name: "Am".to_string(),
//!     display_name: None,
//!     strings: 6,
//!     frets_shown: 5,
//!     base_fret: 1,
//!     frets: vec![-1, 0, 2, 2, 1, 0],
//!     fingers: vec![],
//! };
//! let svg = render_svg(&data);
//! assert!(svg.contains("<svg"));
//! assert!(svg.contains("Am"));
//! ```

/// Minimum number of strings for a valid chord diagram.
pub const MIN_STRINGS: usize = 2;

/// Maximum number of strings for a valid chord diagram (covers 12-string guitar).
pub const MAX_STRINGS: usize = 12;

/// Default number of frets shown in a chord diagram.
pub const DEFAULT_FRETS_SHOWN: usize = 5;

/// Maximum allowed `base_fret` value (typical 24-fret guitar).
pub const MAX_BASE_FRET: u32 = 24;

/// Minimum number of frets shown in a rendered chord diagram.
pub const MIN_FRETS_SHOWN: usize = 1;

/// Maximum number of frets shown in a rendered chord diagram (24-fret instrument).
pub const MAX_FRETS_SHOWN: usize = 24;

/// Data needed to render a chord diagram.
#[derive(Debug, Clone)]
pub struct DiagramData {
    /// Chord name (identifier used for matching).
    pub name: String,
    /// Display name override from `{define}` `display` attribute.
    ///
    /// When present, diagram titles should show this instead of `name`.
    pub display_name: Option<String>,
    /// Number of strings (e.g., 6 for guitar, 4 for ukulele).
    ///
    /// Valid range: 2–12 (enforced by [`from_raw`](Self::from_raw)).
    pub strings: usize,
    /// Number of frets shown in the diagram.
    pub frets_shown: usize,
    /// The base fret (1 = open position, >1 shows fret number).
    pub base_fret: u32,
    /// Fret values for each string: -1 = muted (x), 0 = open, 1+ = fret number.
    ///
    /// Positive values are relative to `base_fret`.
    pub frets: Vec<i32>,
    /// Optional finger for each string: 0 = none, a number, or the ASCII code
    /// of an uppercase letter. [`finger_label`] gives the text to draw.
    pub fingers: Vec<u8>,
}

impl DiagramData {
    /// Returns the title to display above the diagram.
    ///
    /// Uses the `display_name` override if present, otherwise falls back to `name`.
    #[must_use]
    pub fn title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }

    /// MIDI note numbers this fretted diagram **sounds**, in string order — the
    /// diagram's left-to-right order, which is also the order a downstroke
    /// strums across the strings.
    ///
    /// This is the audio companion to the SVG renderers: where they draw the
    /// shape, this returns the pitches that shape produces, so a diagram can be
    /// auditioned as exactly what it depicts (sister to
    /// [`crate::chord::chord_pitches`], which voices a chord from its *name*
    /// rather than from a concrete fingering).
    ///
    /// `tuning` is the open-string MIDI pitch of each string, in the same order
    /// as [`frets`](Self::frets). Use
    /// [`crate::voicings::diagram_pitches`] to resolve the standard tuning for
    /// an instrument automatically.
    ///
    /// Each string contributes one pitch unless it is **muted** (`-1`) or has
    /// no matching `tuning` entry (a `{define}` with more strings than the
    /// known tuning) — those strings are skipped. The fret encoding mirrors
    /// the renderers: a value of `0` is the open string, and a positive value
    /// `n` is `n` rows below `base_fret` (absolute fret `base_fret + n - 1`).
    /// Pitches outside the MIDI range `0..=127` are skipped defensively;
    /// duplicates (octave doublings the shape really sounds) are **kept** and
    /// the result is **not** sorted.
    ///
    /// # Examples
    ///
    /// ```
    /// use chordsketch_chordpro::chord_diagram::DiagramData;
    ///
    /// // Open C major on guitar (x32010), standard EADGBE tuning.
    /// let c = DiagramData {
    ///     name: "C".to_string(),
    ///     display_name: None,
    ///     strings: 6,
    ///     frets_shown: 5,
    ///     base_fret: 1,
    ///     frets: vec![-1, 3, 2, 0, 1, 0],
    ///     fingers: vec![0, 3, 2, 0, 1, 0],
    /// };
    /// let tuning = [40, 45, 50, 55, 59, 64];
    /// // Low E muted; A+3=48 (C3), D+2=52 (E3), G open=55 (G3),
    /// // B+1=60 (C4), high-e open=64 (E4).
    /// assert_eq!(c.voiced_pitches(&tuning), vec![48, 52, 55, 60, 64]);
    /// ```
    #[must_use]
    pub fn voiced_pitches(&self, tuning: &[i32]) -> Vec<u8> {
        // `base_fret` / `frets` are public fields, so a directly-constructed
        // `DiagramData` could carry an out-of-range `base_fret` or an absurd
        // fret value. Clamp `base_fret` to the same range the renderers guard
        // (`is_valid_diagram` / `from_raw_frets`) and use saturating
        // arithmetic so a hand-built struct can never overflow `i32` — the
        // out-of-range `midi` is then dropped by the `0..=127` check below.
        let base_fret = (self.base_fret.min(MAX_BASE_FRET)) as i32;
        let mut pitches = Vec::with_capacity(self.frets.len());
        for (i, &raw) in self.frets.iter().enumerate() {
            // Muted strings sound nothing; strings beyond the known tuning
            // (an over-long `{define}`) cannot be pitched, so skip them
            // rather than guess an open pitch.
            let Some(&open) = tuning.get(i) else { continue };
            if raw < 0 {
                continue;
            }
            // Reverse the `base_fret` encoding: `0` is the open string, a
            // positive `n` is the absolute fret `base_fret + n - 1`.
            let abs_fret = if raw == 0 {
                0
            } else {
                raw.saturating_add(base_fret).saturating_sub(1)
            };
            let midi = open.saturating_add(abs_fret);
            if (0..=127).contains(&midi) {
                pitches.push(midi as u8);
            }
        }
        pitches
    }
}

impl DiagramData {
    /// Parse fretted chord data from a raw definition string, inferring the
    /// string count from the number of fret values provided.
    ///
    /// This is equivalent to calling [`from_raw`](Self::from_raw) with
    /// `num_strings` set to `0`, so the actual fret count determines the
    /// number of strings in the diagram.
    #[must_use]
    pub fn from_raw_infer(name: &str, raw: &str) -> Option<Self> {
        Self::from_raw(name, raw, 0)
    }

    /// Like [`from_raw_infer`](Self::from_raw_infer) but uses a custom
    /// `frets_shown` value instead of the default (5).
    #[must_use]
    pub fn from_raw_infer_frets(name: &str, raw: &str, frets_shown: usize) -> Option<Self> {
        Self::from_raw_frets(name, raw, 0, frets_shown)
    }

    /// The properties that [`from_raw`](Self::from_raw) reads back as this shape.
    pub(crate) fn to_raw(&self) -> String {
        let frets: Vec<String> = self.frets.iter().map(ToString::to_string).collect();
        let fingers: Vec<String> = self
            .fingers
            .iter()
            .map(|&f| finger_label(f).unwrap_or_else(|| "-".to_string()))
            .collect();
        format!(
            "base-fret {} frets {} fingers {}",
            self.base_fret,
            frets.join(" "),
            fingers.join(" ")
        )
    }

    /// Parse fretted chord data from a `ChordDefinition` raw string.
    ///
    /// Expected format: `base-fret N frets f1 f2 ... [fingers g1 g2 ...]`
    /// where fret values are numbers or `x`/`X` for muted strings.
    ///
    /// `num_strings` sets a minimum string count; the actual count will be
    /// the maximum of this value and the number of fret values parsed.
    ///
    /// Returns `None` if:
    /// - No fret values are provided, or one of them cannot be read
    /// - The resulting string count is outside the valid range (2–12)
    /// - `base-fret` is above [`MAX_BASE_FRET`], or the frets are too far up
    ///   the neck to be shown
    ///
    /// Frets above the grid keep their pitch: `base_fret` moves up to the
    /// lowest fretted position, and the grid grows when the shape is still
    /// taller than `frets_shown`. Uses the default frets shown value
    /// ([`DEFAULT_FRETS_SHOWN`]).
    #[must_use]
    pub fn from_raw(name: &str, raw: &str, num_strings: usize) -> Option<Self> {
        Self::from_raw_frets(name, raw, num_strings, DEFAULT_FRETS_SHOWN)
    }

    /// Like [`from_raw`](Self::from_raw) but uses a custom `frets_shown`
    /// value instead of the default.
    ///
    /// The keywords `display` and `format` act as stop-words that terminate
    /// fret and finger value parsing when encountered as tokens.
    #[must_use]
    pub fn from_raw_frets(
        name: &str,
        raw: &str,
        num_strings: usize,
        frets_shown: usize,
    ) -> Option<Self> {
        let mut base_fret: u32 = 1;
        let mut frets: Vec<i32> = Vec::new();
        let mut fingers: Vec<u8> = Vec::new();
        // Whether a `fingers` keyword appeared at all. When it did but parsed
        // to nothing (e.g. an invalid leading token stopped the section), the
        // empty list is respected as authored — we do NOT synthesise over it.
        let mut fingers_seen = false;

        let tokens: Vec<&str> = raw.split_whitespace().collect();
        let mut i = 0;
        while i < tokens.len() {
            let tok_lower = tokens[i].to_ascii_lowercase();
            match tok_lower.as_str() {
                "base-fret" | "base_fret" if i + 1 < tokens.len() => {
                    base_fret = tokens[i + 1].parse::<u32>().unwrap_or(1).max(1);
                    if base_fret > MAX_BASE_FRET {
                        return None;
                    }
                    i += 2;
                }
                "frets" => {
                    i += 1;
                    while i < tokens.len() {
                        let low = tokens[i].to_ascii_lowercase();
                        if is_property_keyword(&low) {
                            break;
                        }
                        let val = match low.as_str() {
                            "x" | "n" | "-" => -1,
                            s => s.parse::<i32>().unwrap_or(-1).max(-1),
                        };
                        frets.push(val);
                        i += 1;
                    }
                }
                "fingers" => {
                    fingers_seen = true;
                    i += 1;
                    while i < tokens.len() {
                        let low = tokens[i].to_ascii_lowercase();
                        if is_property_keyword(&low) {
                            break;
                        }
                        // Stop finger parsing on any token that is not a
                        // finger. Previously this used `unwrap_or(0)`,
                        // which silently mapped overflow values like `256`
                        // and garbage tokens like `abc` to `0` — the same
                        // sentinel that means "no finger shown" — so a
                        // typo in a ChordPro `fingers` list would silently
                        // produce a visually plausible but wrong diagram.
                        let Some(n) = parse_finger(tokens[i]) else {
                            break;
                        };
                        fingers.push(n);
                        i += 1;
                    }
                }
                _ => {
                    i += 1;
                }
            }
        }

        if frets.is_empty() {
            return None;
        }

        let strings = num_strings.max(frets.len());

        // Validate string count is within reasonable range.
        if !(MIN_STRINGS..=MAX_STRINGS).contains(&strings) {
            return None;
        }

        // Clamp frets_shown to the valid range, mirroring base_fret clamping.
        let frets_shown = frets_shown.clamp(MIN_FRETS_SHOWN, MAX_FRETS_SHOWN);

        let (base_fret, frets, frets_shown) = fit_to_grid(base_fret, frets, frets_shown)?;

        // A `{define}` that lists `frets` but omits the `fingers` keyword
        // still gets finger numbers, synthesised from the shape, so every
        // diagram shows a consistent fingering. An explicit `fingers` list is
        // preserved — including a deliberately empty one left by an invalid
        // token (see `fingers_seen`), which is respected rather than guessed
        // over.
        let fingers = if !fingers_seen && fingers.is_empty() {
            assign_fingers(&frets)
        } else {
            fingers
        };

        Some(Self {
            name: name.to_string(),
            display_name: None,
            strings,
            frets_shown,
            base_fret,
            frets,
            fingers,
        })
    }
}

fn is_property_keyword(token: &str) -> bool {
    matches!(
        token,
        "frets" | "fingers" | "base-fret" | "base_fret" | "display" | "format" | "diagram"
    )
}

fn parse_finger(token: &str) -> Option<u8> {
    match token.as_bytes() {
        [b'-' | b'x' | b'X' | b'N'] | b"-1" => Some(0),
        [letter @ b'A'..=b'Z'] => Some(*letter),
        _ => token.parse().ok().filter(|&n| n < b'A'),
    }
}

fn fit_to_grid(
    base_fret: u32,
    mut frets: Vec<i32>,
    frets_shown: usize,
) -> Option<(u32, Vec<i32>, usize)> {
    let highest = frets.iter().copied().max().unwrap_or(0);
    if i64::from(highest) <= frets_shown as i64 {
        return Some((base_fret, frets, frets_shown));
    }
    let lowest = frets.iter().copied().filter(|&f| f > 0).min().unwrap_or(1);
    let moved = i64::from(base_fret) + i64::from(lowest) - 1;
    let moved = u32::try_from(moved.min(i64::from(MAX_BASE_FRET))).ok()?;
    let shift = i32::try_from(moved - base_fret).ok()?;
    for fret in frets.iter_mut().filter(|f| **f > 0) {
        *fret -= shift;
    }
    let needed = usize::try_from(highest - shift).ok()?;
    (needed <= MAX_FRETS_SHOWN).then(|| (moved, frets, frets_shown.max(needed)))
}

/// The text drawn for a value of [`DiagramData::fingers`], or `None` for a
/// string no finger presses.
#[must_use]
pub fn finger_label(finger: u8) -> Option<String> {
    match finger {
        0 => None,
        b'A'..=b'Z' => Some(char::from(finger).to_string()),
        number => Some(number.to_string()),
    }
}

/// Assign a fretting-hand finger (1 = index … 4 = pinky) to each fretted
/// string of a chord shape, returning a finger per string aligned with
/// `frets` (`0` for open / muted strings, which need no finger).
///
/// `frets` holds the per-string positions relative to the diagram's base
/// fret: `-1` = muted, `0` = open, `>= 1` = a fretted position. The
/// assignment mirrors the playability model the voicing synthesiser
/// (`voicing_synth`) uses: an index-finger **barre** across the lowest
/// fretted fret collapses the strings sharing it into finger `1` (credited
/// only when no open string is sounded, since a barre lies across every
/// string at that fret); every other fretted string takes the next finger
/// in ascending `(fret, string)` order. Muted (`-1`) and open (`0`)
/// strings both map to finger `0` ("no finger"). The result therefore
/// matches the conventional chart fingering — e.g. open C with frets
/// `[-1, 3, 2, 0, 1, 0]` yields fingers `[0, 3, 2, 0, 1, 0]`, and the F
/// barre `[1, 3, 3, 2, 1, 1]` yields `[1, 3, 4, 2, 1, 1]`.
///
/// Finger numbers are clamped to `4`; the synthesised and curated voicings
/// are bounded to four fingers, so the clamp only guards a hand-authored
/// `{define}` that specifies an unplayable shape.
#[must_use]
pub fn assign_fingers(frets: &[i32]) -> Vec<u8> {
    let mut fingers = vec![0u8; frets.len()];
    let Some(min_fret) = frets.iter().copied().filter(|&f| f > 0).min() else {
        // No fretted strings (all open / muted): no fingers.
        return fingers;
    };
    let has_open = frets.contains(&0);
    let at_min = frets.iter().filter(|&&f| f == min_fret).count();
    let barre = !has_open && at_min >= 2;

    let mut next: u8 = 1;
    if barre {
        for (i, &f) in frets.iter().enumerate() {
            if f == min_fret {
                fingers[i] = 1;
            }
        }
        next = 2;
    }

    // Remaining fretted strings (everything not covered by the barre), in
    // ascending fret order so lower frets take lower-numbered fingers; ties
    // break by string index for a stable, reproducible assignment.
    let mut rest: Vec<(usize, i32)> = frets
        .iter()
        .enumerate()
        .filter(|&(_, &f)| f > 0 && !(barre && f == min_fret))
        .map(|(i, &f)| (i, f))
        .collect();
    rest.sort_by_key(|&(i, f)| (f, i));
    for (i, _) in rest {
        fingers[i] = next;
        next = (next + 1).min(4);
    }

    fingers
}

// ---------------------------------------------------------------------------
// Stacked-tension diagram title (#2719)
// ---------------------------------------------------------------------------

/// A chord-diagram title decomposed into a base name and a vertical stack of
/// tension / alteration tokens.
///
/// Long chord names such as `Dmaj7(9,11,13)` overflow the narrow diagram
/// frame when drawn as a single line. [`decompose_diagram_title`] separates
/// the base (`Dmaj7`) from its tensions (`9`, `11`, `13`) so renderers can
/// draw the tensions in a smaller font, stacked vertically inside
/// parentheses, keeping the title within the frame. The ChordPro source is
/// unaffected — `[Dmaj7(9,11,13)]` round-trips unchanged; only the diagram
/// *title* is laid out differently.
///
/// This is the single source of truth every renderer (the three SVG title
/// sites here, plus the PDF renderer's three title sites) routes through, so
/// the base/tension split and ordering cannot drift between surfaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramTitle {
    /// The base chord name, drawn at full size (e.g. `Dmaj7`, `F#m7`).
    pub base: String,
    /// Tension / alteration tokens, drawn small and stacked, ordered
    /// ascending by scale degree (e.g. `["b5", "9", "11"]` — `b5` lowest).
    ///
    /// Empty when the name carries no parenthesised tensions and no
    /// accidental-prefixed alteration; the renderer then draws [`base`](Self::base)
    /// as a single line, exactly as before this feature landed.
    pub tensions: Vec<String>,
}

/// Length in bytes of the leading note-root prefix (`A`–`G` plus an optional
/// `b` / `#` / `♭` / `♯` accidental) of a chord name, or `0` when the string
/// does not begin with a note letter.
///
/// Used to skip the root before scanning the quality for alterations, so the
/// flat in a flat-root name (`Bb`, `Db`) is never mistaken for a `b5`-style
/// alteration.
fn root_prefix_len(s: &str) -> usize {
    let mut it = s.chars();
    let Some(first) = it.next() else { return 0 };
    if !('A'..='G').contains(&first) {
        return 0;
    }
    let mut len = first.len_utf8();
    if let Some(c) = it.next()
        && matches!(c, 'b' | '#' | '♭' | '♯')
    {
        len += c.len_utf8();
    }
    len
}

/// Whether `s` is a parenthesis tension token: an optional accidental
/// (`b` / `#` / `♭` / `♯`) followed by a 1–2 digit scale degree (`9`, `11`,
/// `b13`, `#11`). Used to distinguish a genuine `Dmaj7(9,11,13)` tension list
/// from free-form `display` text that merely ends in parentheses
/// (`"Cmaj7 (no 3rd)"`), which must NOT be restructured into a stacked title.
fn is_tension_token(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    let digits = if matches!(first, 'b' | '#' | '♭' | '♯') {
        chars.as_str()
    } else {
        s
    };
    !digits.is_empty() && digits.len() <= 2 && digits.bytes().all(|b| b.is_ascii_digit())
}

/// Leading scale-degree number of a tension token, used to order the stack
/// ascending: `b5` → 5, `#11` → 11, `13` → 13. Tokens with no digit sort
/// first (degree 0).
fn tension_degree(token: &str) -> u32 {
    let digits: String = token
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().unwrap_or(0)
}

/// Pull accidental-prefixed alteration tokens (`b5`, `#5`, `b9`, `#9`, `#11`,
/// `b13`, …) out of a chord *quality* (the part after the note root),
/// returning the quality with those tokens removed plus the extracted tokens
/// in source order.
///
/// Only accidental-prefixed degrees in {4, 5, 6, 9, 11, 13} are extracted, so
/// a plain `sus4`, `add9`, or `6/9` keeps its number inline (those are part
/// of the chord quality, not stacked tensions). A bare `b` / `#` not followed
/// by such a degree is left untouched.
fn extract_alterations(quality: &str) -> (String, Vec<String>) {
    const ALLOWED: [&str; 6] = ["4", "5", "6", "9", "11", "13"];
    let chars: Vec<char> = quality.chars().collect();
    let mut out = String::new();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, 'b' | '#' | '♭' | '♯') {
            let mut j = i + 1;
            while j < chars.len() && chars[j].is_ascii_digit() {
                j += 1;
            }
            let digits: String = chars[i + 1..j].iter().collect();
            if ALLOWED.contains(&digits.as_str()) {
                let mut tok = String::with_capacity(1 + digits.len());
                tok.push(c);
                tok.push_str(&digits);
                tokens.push(tok);
                i = j;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    (out, tokens)
}

/// Decompose a chord-diagram title into a [`DiagramTitle`] (base + ascending
/// tension stack).
///
/// The split combines two sources of tensions:
/// 1. an explicit parenthesised tail — `Dmaj7(9,11,13)` → base `Dmaj7`,
///    tensions `9, 11, 13`;
/// 2. accidental-prefixed alterations embedded in the quality — `F#m7b5` →
///    base `F#m7`, tension `b5`.
///
/// The merged tensions are sorted ascending by scale degree so the renderer
/// can stack them bottom-to-top in that order. When neither source yields a
/// tension the returned `tensions` is empty and `base` is the original name —
/// the single-line path.
///
/// The returned `base` and `tensions` are **display-ready**: ASCII accidentals
/// are typeset to their Unicode musical symbols via
/// [`crate::typography::unicode_accidentals`] (`Bb` → `B♭`, `F#m7b5` →
/// `F♯m7` + `♭5`), so the chord-diagram title reads as engraved music exactly
/// like the inline chord names every other renderer surface already typesets.
/// The structural split (which keys off the ASCII `b` / `#` forms) happens
/// first; the typography conversion is applied last, so it is the single
/// source of truth for diagram-title typography across the three SVG title
/// sites here plus the PDF renderer's three title sites — none of them re-runs
/// the conversion. The ASCII title
/// path ([`render_ascii`]) does not route through this function; it applies
/// [`crate::typography::unicode_accidentals`] to its title directly.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::chord_diagram::decompose_diagram_title;
///
/// let t = decompose_diagram_title("Dmaj7(9,11,13)");
/// assert_eq!(t.base, "Dmaj7");
/// assert_eq!(t.tensions, vec!["9", "11", "13"]);
///
/// // Accidentals are typeset: `F#` → `F♯`, `b5` → `♭5`.
/// let t = decompose_diagram_title("F#m7b5(9,11)");
/// assert_eq!(t.base, "F\u{266F}m7");
/// assert_eq!(t.tensions, vec!["\u{266D}5", "9", "11"]);
///
/// // A flat-root power chord is NOT split — the root's "b" is not a tension —
/// // but the root flat is still typeset: `Bb5` → `B♭5`.
/// let t = decompose_diagram_title("Bb5");
/// assert_eq!(t.base, "B\u{266D}5");
/// assert!(t.tensions.is_empty());
///
/// // Plain names round-trip unchanged.
/// let t = decompose_diagram_title("Am");
/// assert_eq!(t.base, "Am");
/// assert!(t.tensions.is_empty());
///
/// // Free-form `display` text that merely ends in parentheses is NOT split,
/// // and carries no accidental to typeset.
/// let t = decompose_diagram_title("Cmaj7 (no 3rd)");
/// assert_eq!(t.base, "Cmaj7 (no 3rd)");
/// assert!(t.tensions.is_empty());
/// ```
#[must_use]
pub fn decompose_diagram_title(name: &str) -> DiagramTitle {
    let single_line = || DiagramTitle {
        base: crate::typography::unicode_accidentals(name),
        tensions: Vec::new(),
    };

    // Only restructure strings that actually look like a chord — i.e. that
    // begin with a note root (A–G, optionally accidental). Free-form `display`
    // overrides such as `"A minor"` or `"Cmaj7 (no 3rd)"` start with a note
    // letter too, but the further guards below (chord-shaped head, tension-only
    // parenthesis tokens) keep them on the single-line path. A name that does
    // not start with a note root (`"(9)"`, `"Take 5"`) is never restructured.
    if root_prefix_len(name) == 0 {
        return single_line();
    }

    // 1. Peel a trailing parenthesised tension list — but ONLY when it really
    //    is one: a non-empty, whitespace-free head (a chord base has no
    //    spaces) where every comma-separated token is a tension token
    //    (optional accidental + 1–2 digit degree). This rejects free text like
    //    `"Cmaj7 (no 3rd)"` (space in head, `"no 3rd"` not a tension token),
    //    which must render as a single-line title.
    let mut base = name;
    let mut tensions: Vec<String> = Vec::new();
    if name.ends_with(')')
        && let Some(open) = name.rfind('(')
    {
        let head = &name[..open];
        let tokens: Vec<&str> = name[open + 1..name.len() - 1]
            .split(',')
            .map(str::trim)
            .collect();
        if !head.is_empty()
            && !head.contains(char::is_whitespace)
            && !tokens.is_empty()
            && tokens.iter().all(|t| is_tension_token(t))
        {
            tensions = tokens.into_iter().map(String::from).collect();
            base = head;
        }
    }

    // 2. Pull accidental-prefixed alterations out of the quality, skipping the
    //    note root so a flat-root accidental is never mistaken for a tension.
    let root_len = root_prefix_len(base);
    let (stripped_quality, mut alterations) = extract_alterations(&base[root_len..]);
    let new_base = format!("{}{}", &base[..root_len], stripped_quality);

    // 3. Merge (alterations first, then parenthesised) and sort ascending by
    //    degree. `sort_by_key` is stable, so equal-degree tokens keep their
    //    relative order.
    alterations.extend(tensions);
    alterations.sort_by_key(|t| tension_degree(t));

    if alterations.is_empty() {
        // No tensions extracted — keep the original name as a single-line title.
        return single_line();
    }
    DiagramTitle {
        base: crate::typography::unicode_accidentals(&new_base),
        tensions: alterations
            .iter()
            .map(|t| crate::typography::unicode_accidentals(t))
            .collect(),
    }
}

/// Rough per-glyph advance (in em units) for the diagram title font, using
/// Helvetica AFM widths for the chord charset. Only used to *lay out* the
/// stacked-tension title; the SVG box is widened past the estimate (see
/// [`STACK_SIDE_PAD`]) before drawing, so minor inaccuracy never clips.
fn glyph_advance_em(c: char) -> f32 {
    match c {
        'i' | 'j' | 'l' | 't' | 'r' | 'I' | '/' | ' ' | '\'' => 0.3,
        '0'..='9'
        | '#'
        | 'b'
        | 'a'
        | 'c'
        | 'd'
        | 'e'
        | 'g'
        | 'h'
        | 'k'
        | 'n'
        | 'o'
        | 'p'
        | 'q'
        | 'u'
        | '♭'
        | '♯'
        | '°'
        | 'ø'
        | 'Δ'
        | '−'
        | '-'
        | '+' => 0.556,
        '(' | ')' => 0.333,
        's' | 'v' | 'x' | 'y' | 'z' => 0.5,
        'm' | 'M' | 'w' | 'W' => 0.85,
        'A' | 'B' | 'E' | 'K' | 'P' | 'R' | 'S' | 'V' | 'X' | 'Y' | 'Z' => 0.667,
        'C' | 'D' | 'G' | 'H' | 'N' | 'O' | 'Q' | 'U' => 0.74,
        'F' | 'T' => 0.611,
        _ => 0.6,
    }
}

/// Estimated rendered width (SVG px) of `s` at `font_size`.
fn estimate_text_width(s: &str, font_size: f32) -> f32 {
    s.chars().map(|c| glyph_advance_em(c) * font_size).sum()
}

/// Horizontal gap (SVG px) between the base, parentheses, and tension stack.
const STACK_GAP: f32 = 1.5;
/// Extra horizontal padding (SVG px) added to each side of the SVG box when a
/// stacked title is wider than the grid, so the estimate-driven layout never
/// clips against the viewBox edge.
const STACK_SIDE_PAD: f32 = 4.0;
/// Safety inflation applied to the *box* width (not the layout positions) so
/// that even if the viewer's `sans-serif` font renders wider than the
/// Helvetica-based [`estimate_text_width`] (e.g. DejaVu Sans on Linux), the
/// centred title group still fits inside the (overflow-clipped) viewBox.
const STACK_WIDTH_SAFETY: f32 = 1.18;
/// Padding (SVG px) between the bottom of the title band and the open/muted
/// glyph row, on top of the glyph's own radius.
const STACK_GLYPH_PAD: f32 = 3.0;
/// Bold-weight width inflation applied to the (bold) base name estimate.
const BOLD_WIDTH_FACTOR: f32 = 1.05;

/// Resolved geometry for one stacked-title layout pass.
///
/// Independent of [`DiagramMetrics`] / [`KeyboardMetrics`] so the fretted and
/// keyboard SVG renderers share one stacked-title implementation — only the
/// three font sizes it needs are passed in.
struct StackedTitleLayout {
    base: String,
    tensions: Vec<String>,
    /// Base-name font size.
    title_font: f32,
    /// Tension-token font size.
    tension_font: f32,
    /// Line pitch of the tension column.
    tension_line_h: f32,
    /// Padding above the band.
    title_top_pad: f32,
    /// Estimated width of the bold base name.
    base_w: f32,
    /// Width of the widest tension token (stack column width).
    tens_w: f32,
    /// Width of one parenthesis glyph at [`paren_font`](Self::paren_font).
    paren_w: f32,
    /// Font size of the bracketing parentheses (scales with stack height).
    paren_font: f32,
    /// Height of the title band (max of the stack height and the base font).
    band_h: f32,
    /// Total width of the `base ( stack )` group.
    group_w: f32,
}

impl StackedTitleLayout {
    /// Compute the layout for a decomposed title, or `None` when it has no
    /// tensions (the single-line path).
    fn new(
        title_font: f32,
        tension_font: f32,
        tension_line_h: f32,
        title_top_pad: f32,
        title: &DiagramTitle,
    ) -> Option<Self> {
        if title.tensions.is_empty() {
            return None;
        }
        let stack_h = title.tensions.len() as f32 * tension_line_h;
        let band_h = stack_h.max(title_font);
        let base_w = estimate_text_width(&title.base, title_font) * BOLD_WIDTH_FACTOR;
        let tens_w = title
            .tensions
            .iter()
            .map(|t| estimate_text_width(t, tension_font))
            .fold(0.0_f32, f32::max);
        // Parentheses scale with the stack so they bracket all rows; floored
        // at the base font so a single-tension `(9)` still reads as a chord.
        let paren_font = (stack_h * 1.05).max(title_font);
        let paren_w = estimate_text_width("(", paren_font);
        let group_w = base_w + STACK_GAP + paren_w + STACK_GAP + tens_w + STACK_GAP + paren_w;
        Some(Self {
            base: title.base.clone(),
            tensions: title.tensions.clone(),
            title_font,
            tension_font,
            tension_line_h,
            title_top_pad,
            base_w,
            tens_w,
            paren_w,
            paren_font,
            band_h,
            group_w,
        })
    }

    /// Vertical centre of the title band.
    fn band_center_y(&self) -> f32 {
        self.title_top_pad + self.band_h / 2.0
    }

    /// Minimum SVG-box width needed to hold the centred title group without
    /// clipping, including the cross-platform font-width safety margin.
    fn box_width(&self) -> f32 {
        self.group_w * STACK_WIDTH_SAFETY + STACK_SIDE_PAD * 2.0
    }

    /// Top margin (SVG px) the title needs: the band plus `below_band` — the
    /// space reserved between the band and the grid (the fretted renderers
    /// pass the open/muted glyph zone; the keyboard passes a small pad).
    fn top_margin(&self, below_band: f32) -> f32 {
        self.title_top_pad + self.band_h + below_band
    }

    /// Append the stacked title to `svg`, horizontally centred on `center_x`.
    /// Tensions are drawn ascending bottom-to-top (`tensions[0]` on the
    /// bottom row).
    fn push(&self, svg: &mut String, center_x: f32) {
        let band_center_y = self.band_center_y();
        let mut x = center_x - self.group_w / 2.0;
        // Base name, baseline centred on the band.
        svg.push_str(&format!(
            "<text x=\"{x}\" y=\"{}\" text-anchor=\"start\" font-family=\"sans-serif\" \
             font-size=\"{}\" font-weight=\"bold\">{}</text>\n",
            band_center_y + self.title_font * 0.35,
            self.title_font,
            crate::escape::escape_xml(&self.base),
        ));
        x += self.base_w + STACK_GAP;
        // Opening parenthesis, vertically centred on the band.
        let paren_baseline = band_center_y + self.paren_font * 0.33;
        svg.push_str(&format!(
            "<text x=\"{x}\" y=\"{paren_baseline}\" text-anchor=\"start\" \
             font-family=\"sans-serif\" font-size=\"{}\">(</text>\n",
            self.paren_font,
        ));
        x += self.paren_w + STACK_GAP;
        // Tension stack — ascending bottom-to-top.
        let n = self.tensions.len();
        let stack_h = n as f32 * self.tension_line_h;
        let stack_top = band_center_y - stack_h / 2.0;
        let col_x = x + self.tens_w / 2.0;
        for (i, t) in self.tensions.iter().enumerate() {
            let row = n - 1 - i; // 0 = top row, gets the highest degree
            let yc = stack_top + (row as f32 + 0.5) * self.tension_line_h;
            svg.push_str(&format!(
                "<text x=\"{col_x}\" y=\"{}\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{}\" class=\"tension\">{}</text>\n",
                yc + self.tension_font * 0.35,
                self.tension_font,
                crate::escape::escape_xml(t),
            ));
        }
        x += self.tens_w + STACK_GAP;
        // Closing parenthesis.
        svg.push_str(&format!(
            "<text x=\"{x}\" y=\"{paren_baseline}\" text-anchor=\"start\" \
             font-family=\"sans-serif\" font-size=\"{}\">)</text>\n",
            self.paren_font,
        ));
    }
}

// ---------------------------------------------------------------------------
// Orientation
// ---------------------------------------------------------------------------

/// Layout orientation for fretted-instrument chord diagrams.
///
/// `Vertical` is the Western convention (nut on top, fretboard running
/// downward) that ChordPro renderers have always emitted. `Horizontal` (nut
/// on the left, fretboard running rightward) is the convention used in many
/// Japanese tablature publications (chord books and J-POP scores).
///
/// The horizontal layout is reader-view only — high pitch on top, matching
/// the six-line tablature stave order so a reader fluent with tab parses
/// the diagram with no mental flip. The historical player-view alternative
/// (low pitch on top, mirroring what a right-handed player sees looking
/// down at the instrument) is intentionally not offered as a knob:
/// threading a second string-order setting through every binding, config
/// key and UI control cost more than supporting both conventions was worth.
///
/// The enum is `#[non_exhaustive]` so future layout variants (e.g.
/// `HorizontalLefty` with the nut on the right) can be added without an
/// API break.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Orientation {
    /// Vertical layout — nut on top, frets running downward. Default.
    #[default]
    Vertical,
    /// Horizontal layout — nut on the left, frets running rightward,
    /// high pitch on top.
    Horizontal,
}

/// Physical size of a rendered chord diagram.
///
/// `Regular` is the original full-size diagram suited to the
/// end-of-song diagram grid. `Compact` is a chordsketch extension
/// laid out for sitting directly above a lyric line (the
/// `{diagrams: inline}` / `{diagrams: hover}` modes): the grid
/// geometry is shrunk substantially while the chord-name title and
/// the finger / open / muted glyphs are kept near their legibility
/// floor — a separate layout rather than a CSS `transform: scale()`,
/// which would shrink the text into illegibility along with the
/// geometry.
///
/// The enum is `#[non_exhaustive]` so a future intermediate size can
/// be added without an API break, mirroring [`Orientation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum DiagramSize {
    /// Full-size diagram — the original layout. Default.
    #[default]
    Regular,
    /// Compact layout for diagrams shown above a lyric line.
    Compact,
}

// ---------------------------------------------------------------------------
// SVG rendering constants
// ---------------------------------------------------------------------------

/// String-to-string spacing in SVG user units (pixels at 1:1 zoom).
///
/// Equal to the finger-dot diameter (`DOT_RADIUS * 2 = 10`): a fretted
/// dot therefore reads as a bold, prominent marker whose edges are
/// tangent to the adjacent strings — the standard look of a printed
/// chord chart. This is the tightest spacing that does not overlap
/// neighbouring same-fret dots; shrinking `CELL_W` below `DOT_RADIUS *
/// 2`, or enlarging `DOT_RADIUS`, would make them overlap. The grid is
/// tightly cropped — the surrounding gutters (`LEFT_MARGIN` /
/// `TOP_MARGIN` / `DiagramMetrics::right_margin`) are sized only to hold
/// the title, the fret-number axis, and the open/muted glyphs, rather
/// than padding the diagram out to a larger frame.
const CELL_W: f32 = 10.0;
/// Fret pitch in SVG user units for the VERTICAL layout. Larger than
/// [`CELL_W`] so the cells stay taller than they are wide, matching a real
/// fretboard's proportions. The horizontal layout uses its own, slightly
/// wider fret pitch (`DiagramMetrics::horizontal_fret_pitch`) so it reads
/// visibly wider than tall.
const CELL_H: f32 = 12.0;
/// Vertical space above the nut for the title row + open/muted glyph row.
const TOP_MARGIN: f32 = 27.0;
/// Left gutter. Holds the per-cell fret-number axis to the left of the
/// fretboard grid, sized so a 2-digit fret number (high-position barre
/// chords) clears both the left edge of the viewBox and the leftmost
/// string's finger dots. The grid is no longer centred inside a symmetric
/// margin (the historical edge-to-edge-avoidance trick); the right gutter
/// (`DiagramMetrics::right_margin`) is much narrower since it only has to
/// clear the rightmost dot. `total_w = grid_w + LEFT_MARGIN + right_margin`.
const LEFT_MARGIN: f32 = 18.0;
const DOT_RADIUS: f32 = 5.0;
const OPEN_RADIUS: f32 = 4.0;
/// Faint inlay-marker dot radius. Smaller and lighter than the
/// finger-position dots so it sits behind the chord shape
/// without competing for attention.
const POSITION_DOT_RADIUS: f32 = 2.2;
/// Distance from the nut at which open / muted single-string glyphs
/// sit. In the vertical renderer this is the vertical offset
/// `nut_y - 7.0` (above the nut); in the horizontal renderer it is
/// the analogous horizontal offset `nut_x - 7.0` (left of the nut).
/// Pinned at 7 SVG-pixels so glyphs sit close to the nut (a tight,
/// chart-like look) while still clearing the nut line + stroke width
/// without colliding with the chord title text above.
const NUT_MARGIN_GLYPH_OFFSET: f32 = 7.0;
/// Fraction of `CELL_W` / `CELL_H` by which the 12-fret octave inlay's
/// two dots offset from their cell centre. Slightly past the half-cell
/// (0.50) so the gap reads as "two dots" rather than "one dot wider
/// than usual" at typical viewing scales. The same factor is used in
/// both the vertical (along the x-axis) and horizontal (along the
/// y-axis) renderers so the visual weight stays consistent.
const OCTAVE_DOUBLE_DOT_OFFSET: f32 = 0.55;

/// All size-dependent measurements for one fretted-diagram render pass.
///
/// The vertical and horizontal renderers read every geometry value and
/// font size from this struct instead of the module-level constants
/// directly, so the only difference between a [`DiagramSize::Regular`] and
/// a [`DiagramSize::Compact`] render is which constructor
/// ([`regular`](Self::regular) / [`compact`](Self::compact)) built the
/// metrics. This keeps the two size variants from forking into duplicate
/// renderer functions — a geometry fix lands once and applies to both
/// sizes.
///
/// `regular()` and `compact()` are the two constructors; the
/// `render_svg_default_byte_identical_across_chord_shapes` test pins that
/// the `render_svg` wrapper stays in lockstep with the explicit
/// `Vertical` entry point across every chord shape.
#[derive(Debug, Clone, Copy)]
struct DiagramMetrics {
    /// String-to-string spacing (SVG x-axis in vertical mode).
    cell_w: f32,
    /// Fret pitch (SVG y-axis in vertical mode).
    cell_h: f32,
    /// Fret pitch for the HORIZONTAL layout's fret axis (SVG x-axis).
    /// Decoupled from [`cell_h`](Self::cell_h) — the horizontal diagram
    /// must read visibly wider than tall, which needs a longer fret axis
    /// than the compact vertical grid uses. The vertical renderer ignores
    /// this field.
    horizontal_fret_pitch: f32,
    /// Space above the nut for the title + open/muted glyph row.
    ///
    /// Used by the vertical layout, where the open/muted glyphs sit in a row
    /// above the nut, so the band must clear both the title and that glyph row.
    top_margin: f32,
    /// Space above the grid for the title in the HORIZONTAL layout.
    ///
    /// Decoupled from [`top_margin`](Self::top_margin) because the horizontal
    /// layout draws the open/muted glyphs in the LEFT gutter (left of the nut),
    /// not above it — so the title band only has to clear the title itself.
    /// Reusing the vertical `top_margin` here left a tall empty strip between
    /// the chord name and the fretboard.
    top_margin_horizontal: f32,
    /// Left gutter (holds the fret-number axis in vertical mode / the
    /// open-muted glyph column in horizontal mode).
    left_margin: f32,
    /// Right gutter. Only has to clear the rightmost finger dot, so it is
    /// much narrower than [`left_margin`](Self::left_margin). The grid is
    /// no longer centred in a symmetric margin: `total_w = grid_w +
    /// left_margin + right_margin`.
    right_margin: f32,
    /// Padding below the grid in the vertical layout.
    bottom_pad_vertical: f32,
    /// Padding below the grid in the horizontal layout.
    bottom_pad_horizontal: f32,
    /// Filled finger-position dot radius.
    dot_radius: f32,
    /// Open-string ring radius.
    open_radius: f32,
    /// Faint fretboard-inlay dot radius.
    position_dot_radius: f32,
    /// Distance from the nut at which open / muted glyphs sit.
    nut_margin_glyph_offset: f32,
    /// Chord-name title font size.
    title_font: f32,
    /// Baseline y of the chord-name title text.
    title_baseline: f32,
    /// Font size for stacked tension tokens — smaller than [`title_font`](Self::title_font)
    /// so a long name like `Dmaj7(9,11,13)` fits the narrow frame (#2719).
    tension_font: f32,
    /// Line pitch (SVG px) for the vertically-stacked tension column.
    tension_line_h: f32,
    /// Padding above the title band in the stacked-title layout.
    title_top_pad: f32,
    /// Font size for the per-cell fret-number axis labels.
    fret_label_font: f32,
    /// Gap (SVG px) subtracted from `left_margin` to place a vertical
    /// fret-number label's right edge anchor (`left_margin - fret_label_gap`).
    /// Smaller for the compact size so 2-digit labels fit its narrow margin.
    fret_label_gap: f32,
    /// Font size for finger numbers inside the dots.
    finger_font: f32,
    /// Baseline-centring offset added to a marker's centre y when drawing
    /// text on/near it (the historical `+ 3.0`).
    text_v_center: f32,
    /// Nut line stroke width.
    nut_stroke: f32,
    /// String / fret line stroke width.
    line_stroke: f32,
    /// Extra CSS class appended to the root `<svg>` `class` attribute
    /// (empty for regular, `" chord-diagram-compact"` for compact).
    class_extra: &'static str,
    /// Whether to draw a fret-number label centred in every visible fret
    /// cell — the absolute fret number a finger presses there
    /// (`base_fret - 1 + j` for cell `j ∈ 1..=frets_shown`). The open/nut
    /// position carries no number.
    ///
    /// `true` for both sizes — the full axis subsumes the legacy single
    /// base-fret label. The compact size draws it with a smaller
    /// [`fret_label_font`](Self::fret_label_font) so the inline / hover
    /// diagrams show the same press-position numbers as the regular size
    /// (see [`DiagramSize::Compact`]).
    show_fret_numbers: bool,
}

impl DiagramMetrics {
    /// Full-size metrics — the tightly-cropped fretboard layout used by
    /// the end-of-song diagram grid and every non-compact SVG consumer.
    const fn regular() -> Self {
        Self {
            cell_w: CELL_W,
            cell_h: CELL_H,
            horizontal_fret_pitch: 14.0,
            top_margin: TOP_MARGIN,
            // The title baseline is 14 at font 14, so the title's descenders
            // reach ~17.5; an ~18.5 band clears them with a hair of breathing
            // room. The vertical `top_margin` (27) additionally budgets for the
            // above-nut glyph row, which the horizontal layout does not use.
            top_margin_horizontal: 18.5,
            left_margin: LEFT_MARGIN,
            right_margin: 5.0,
            // The vertical fret-number axis sits in the left gutter and the
            // open/muted glyphs sit above the nut, so nothing extends below
            // the grid — the frame ends at the last fret line for a tight
            // crop: total_h = grid_h (5*12=60) + top_margin (27) = 87 for a
            // 6-string / 5-fret shape (was 160, mostly empty padding).
            bottom_pad_vertical: 0.0,
            // The horizontal fret-number axis is drawn below the grid, so
            // the horizontal layout keeps a bottom band wide enough for it.
            bottom_pad_horizontal: 12.0,
            dot_radius: DOT_RADIUS,
            open_radius: OPEN_RADIUS,
            position_dot_radius: POSITION_DOT_RADIUS,
            nut_margin_glyph_offset: NUT_MARGIN_GLYPH_OFFSET,
            title_font: 14.0,
            title_baseline: 14.0,
            tension_font: 8.0,
            tension_line_h: 8.5,
            title_top_pad: 2.0,
            // The gap places the right edge of a right-anchored fret number at
            // `left_margin - fret_label_gap = 18 - 6 = 12`, which clears the
            // leftmost string's finger dot (left edge `left_margin - dot_radius
            // = 13`) while a 2-digit label still fits inside the gutter (left
            // edge ≈ 0).
            fret_label_font: 10.0,
            fret_label_gap: 6.0,
            finger_font: 8.0,
            text_v_center: 3.0,
            nut_stroke: 3.0,
            line_stroke: 1.0,
            class_extra: "",
            show_fret_numbers: true,
        }
    }

    /// Compact metrics for diagrams shown directly above a lyric line
    /// (the `{diagrams: inline}` / `{diagrams: hover}` chordsketch modes).
    ///
    /// Grid geometry shrinks per axis — string pitch to 0.7x of regular
    /// (7 vs `CELL_W` 10) and vertical fret pitch to 0.75x (9 vs
    /// `CELL_H` 12) — while the glyph fonts shrink far less and never
    /// below a legibility floor: the title font is 0.79x of regular
    /// (11 vs 14) and the finger font 0.88x (7 vs 8). That divergence is
    /// the whole reason a compact layout exists rather than a CSS
    /// `transform: scale()`, which would shrink the text into illegibility
    /// along with the geometry. `top_margin` is kept generous enough (22)
    /// that the title and the open/muted glyph row do not collide.
    const fn compact() -> Self {
        Self {
            cell_w: 7.0,
            cell_h: 9.0,
            // Compact keeps a single fret pitch for both orientations
            // (matching its `cell_h`); its grid is small enough that the
            // horizontal layout already reads wider than tall.
            horizontal_fret_pitch: 9.0,
            top_margin: 22.0,
            // Title baseline 9 at font 11 → descenders reach ~11.5; a 13.5 band
            // clears them tightly. The vertical `top_margin` (22) reserves the
            // extra space for the above-nut glyph row that the horizontal
            // layout draws in the left gutter instead.
            top_margin_horizontal: 13.5,
            // Left gutter widened from 9 to 11 so a 2-digit fret-number label
            // (font 6, right-anchored at left_margin - fret_label_gap) clears
            // the left edge of the viewBox.
            left_margin: 11.0,
            // Kept symmetric with left_margin so the total width is
            // exactly `grid_w + 11 + 11` with no extra margin padding.
            right_margin: 11.0,
            bottom_pad_vertical: 10.0,
            bottom_pad_horizontal: 8.0,
            dot_radius: 3.2,
            open_radius: 2.6,
            position_dot_radius: 1.4,
            nut_margin_glyph_offset: 5.0,
            title_font: 11.0,
            title_baseline: 9.0,
            tension_font: 6.5,
            tension_line_h: 7.0,
            title_top_pad: 1.5,
            // Small axis font + gap so the per-cell fret numbers fit the
            // compact diagram's narrow gutter and bottom padding without
            // enlarging the inline layout further.
            fret_label_font: 6.0,
            fret_label_gap: 2.0,
            finger_font: 7.0,
            text_v_center: 2.4,
            nut_stroke: 2.0,
            line_stroke: 0.75,
            class_extra: " chord-diagram-compact",
            // Inline / hover diagrams show the same press-position fret numbers
            // as the regular size, drawn with the smaller fret_label_font.
            show_fret_numbers: true,
        }
    }

    /// Metrics for the requested [`DiagramSize`].
    const fn for_size(size: DiagramSize) -> Self {
        match size {
            DiagramSize::Regular => Self::regular(),
            DiagramSize::Compact => Self::compact(),
        }
    }
}

/// Fretboard position-marker frets for the given instrument
/// (number of strings). Western guitar (6 strings) has inlays
/// at 3, 5, 7, 9, 12, 15, 17, 19, 21. Ukulele (4 strings) has
/// inlays at 3, 5, 7, 10, 12, 15. Other string counts get no
/// inlays — chord diagrams for non-standard instruments stay
/// clean.
fn position_marker_frets(strings: usize) -> &'static [u8] {
    match strings {
        6 => &[3, 5, 7, 9, 12, 15, 17, 19, 21],
        4 => &[3, 5, 7, 10, 12, 15],
        _ => &[],
    }
}

/// Render a chord diagram as an inline SVG string in the default
/// (vertical) orientation.
///
/// Equivalent to calling [`render_svg_with_orientation`] with
/// `Orientation::Vertical` — kept for backward compatibility with every
/// pre-existing caller.
#[must_use]
pub fn render_svg(data: &DiagramData) -> String {
    render_svg_with_orientation(data, Orientation::Vertical)
}

/// Render a chord diagram as an inline SVG string in the specified
/// orientation.
///
/// `Orientation::Horizontal` is reader-view only (high pitch on top); the
/// variant is a unit case and carries no row-order parameter.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::{
///     DiagramData, Orientation, render_svg_with_orientation,
/// };
///
/// let data = DiagramData {
///     name: "Am".to_string(),
///     display_name: None,
///     strings: 6,
///     frets_shown: 5,
///     base_fret: 1,
///     frets: vec![-1, 0, 2, 2, 1, 0],
///     fingers: vec![],
/// };
/// let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
/// assert!(svg.contains("chord-diagram-horizontal"));
/// ```
#[must_use]
pub fn render_svg_with_orientation(data: &DiagramData, orientation: Orientation) -> String {
    render_svg_with_options(data, orientation, DiagramSize::Regular)
}

/// Render a chord diagram as an inline SVG string with explicit
/// orientation and [size](DiagramSize).
///
/// [`render_svg`] and [`render_svg_with_orientation`] are thin wrappers
/// that call this with [`DiagramSize::Regular`]; pass
/// [`DiagramSize::Compact`] for the smaller above-a-lyric layout used by
/// the `{diagrams: inline}` / `{diagrams: hover}` modes. The compact SVG
/// carries an extra `chord-diagram-compact` class on its root element so
/// consumers can target it from CSS.
///
/// Returns an empty string when `data.strings` or `data.frets_shown` is
/// outside the valid range (same guard as the other entry points).
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::{
///     DiagramData, DiagramSize, Orientation, render_svg_with_options,
/// };
///
/// let data = DiagramData {
///     name: "Am".to_string(),
///     display_name: None,
///     strings: 6,
///     frets_shown: 5,
///     base_fret: 1,
///     frets: vec![-1, 0, 2, 2, 1, 0],
///     fingers: vec![],
/// };
/// let svg = render_svg_with_options(&data, Orientation::Vertical, DiagramSize::Compact);
/// assert!(svg.contains("chord-diagram-compact"));
/// ```
#[must_use]
pub fn render_svg_with_options(
    data: &DiagramData,
    orientation: Orientation,
    size: DiagramSize,
) -> String {
    if data.strings < MIN_STRINGS
        || data.strings > MAX_STRINGS
        || data.frets_shown < MIN_FRETS_SHOWN
        || data.frets_shown > MAX_FRETS_SHOWN
        // `base_fret` is a public field, so a directly-constructed
        // `DiagramData` can carry an out-of-range value the parser would
        // have clamped. Reject it here the same way `strings` / `frets_shown`
        // are rejected, so the fret-number axis cannot emit a negative label
        // (`base_fret - 1` for `base_fret == 0`) or an absurd one.
        || data.base_fret < 1
        || data.base_fret > MAX_BASE_FRET
    {
        return String::new();
    }
    let metrics = DiagramMetrics::for_size(size);
    // Exhaustive inside the defining crate — `#[non_exhaustive]` only forces
    // a wildcard on downstream consumers (see `render-pdf`). Adding a new
    // `Orientation` variant fails compilation here until a layout is added.
    match orientation {
        Orientation::Vertical => render_svg_vertical_inner(data, &metrics),
        Orientation::Horizontal => render_svg_horizontal_inner(data, &metrics),
    }
}

fn render_svg_vertical_inner(data: &DiagramData, m: &DiagramMetrics) -> String {
    // Bind every metric to a local so the SVG format strings can
    // inline-capture them by name (`{cell_w}` etc.). The values come from
    // whichever `DiagramMetrics` constructor the caller chose (regular /
    // compact), so geometry lives in one place rather than in literals here.
    let DiagramMetrics {
        cell_w,
        cell_h,
        top_margin,
        left_margin,
        right_margin,
        bottom_pad_vertical,
        dot_radius,
        open_radius,
        position_dot_radius,
        nut_margin_glyph_offset,
        title_font,
        title_baseline,
        fret_label_font,
        finger_font,
        text_v_center,
        nut_stroke,
        line_stroke,
        class_extra,
        show_fret_numbers,
        ..
    } = *m;

    let num_strings = data.strings;
    let num_frets = data.frets_shown;
    let grid_w = (num_strings - 1) as f32 * cell_w;
    let grid_h = num_frets as f32 * cell_h;
    let grid_total_w = grid_w + left_margin + right_margin;

    // Stacked-tension title (#2719): a long name like `Dmaj7(9,11,13)` is
    // split into a base + a small vertically-stacked tension column so it fits
    // the narrow frame. `None` ⇒ the historical single-line title, which keeps
    // the geometry below byte-for-byte identical.
    let title = decompose_diagram_title(data.title());
    let stacked = StackedTitleLayout::new(
        m.title_font,
        m.tension_font,
        m.tension_line_h,
        m.title_top_pad,
        &title,
    );

    // The stacked title needs its own band + the open/muted glyph zone above
    // the nut, and may be wider than the grid; widen the box and re-centre the
    // grid inside it. `left_margin` / `top_margin` are shadowed so the rest of
    // the renderer (which uses them as the grid origin) is untouched.
    let (top_margin, total_w) = match &stacked {
        Some(st) => (
            st.top_margin(nut_margin_glyph_offset + open_radius + STACK_GLYPH_PAD),
            grid_total_w.max(st.box_width()),
        ),
        None => (top_margin, grid_total_w),
    };
    let left_margin = left_margin + (total_w - grid_total_w) / 2.0;
    let total_h = grid_h + top_margin + bottom_pad_vertical;

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w}\" height=\"{total_h}\" \
         viewBox=\"0 0 {total_w} {total_h}\" class=\"chord-diagram{class_extra}\">\n"
    );

    // Chord name (uses display override if present)
    let name_x = left_margin + grid_w / 2.0;
    match &stacked {
        Some(st) => {
            st.push(&mut svg, name_x);
        }
        None => {
            // Single-line path: draw the decomposed `base`, which carries the
            // display-ready typography (`Bb` → `B♭`). Re-reading `data.title()`
            // here would bypass `decompose_diagram_title`'s accidental
            // typesetting and reintroduce the ASCII `b`/`#` form.
            svg.push_str(&format!(
                "<text x=\"{name_x}\" y=\"{title_baseline}\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{title_font}\" \
                 font-weight=\"bold\">{}</text>\n",
                crate::escape::escape_xml(&title.base)
            ));
        }
    }

    // Nut (open position). Both sizes draw the full fret-number axis
    // (`show_fret_numbers` is `true` for regular and compact), so the
    // base-fret label is always covered by the axis; no standalone label
    // is needed. The nut is drawn only at fret 1.
    //
    // The grid lines are filled `<rect>`s rather than `<line>` strokes: a
    // stroked line centres its width on the path and uses butt caps, so two
    // perpendicular edge lines leave an unfilled notch where they meet and
    // the bodies straddle the pixel grid. Equal-area rects that span the
    // full grid extent union cleanly at every corner and T-junction. The
    // horizontal lines (nut + frets) are widened by `line_stroke` (half the
    // string stroke at each end) so they cover the outer strings' corners.
    let nut_y = top_margin;
    if data.base_fret == 1 {
        svg.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{ry}\" width=\"{rw}\" height=\"{nut_stroke}\" fill=\"black\"/>\n",
            rx = left_margin - line_stroke / 2.0,
            ry = nut_y - nut_stroke / 2.0,
            rw = grid_w + line_stroke,
        ));
    }

    // Fret-number axis: label every visible fret CELL with the absolute fret
    // number a finger presses there (`base_fret - 1 + j` for cell
    // `j ∈ 1..=frets_shown`), centred on the cell — not on the fret lines, so
    // the open/nut position carries no number (it is already shown by the nut
    // line + open-string markers). The labels sit left of the grid;
    // `text-anchor="end"` fixes their right edge at `left_margin - 4`, so 1-
    // and 2-digit numbers align without any width math (unlike the PDF
    // renderer, whose left-anchored text engine has to subtract an estimated
    // glyph width). They stay inside the existing left margin, so the
    // diagram's bounding box is unchanged. A `fret-number` class is emitted so
    // consumers can restyle or hide the axis via CSS.
    if show_fret_numbers {
        for j in 1..=num_frets {
            let fret_number = data.base_fret as i32 - 1 + j as i32;
            let y = nut_y + (j as f32 - 0.5) * cell_h + text_v_center;
            svg.push_str(&format!(
                "<text x=\"{}\" y=\"{y}\" text-anchor=\"end\" \
                 font-family=\"sans-serif\" font-size=\"{fret_label_font}\" \
                 class=\"fret-number\">{fret_number}</text>\n",
                left_margin - m.fret_label_gap,
            ));
        }
    }

    // Fretboard position-marker inlays (faint dots between the
    // strings, at the conventional fingerboard inlay frets).
    // Drawn BEFORE the strings + finger dots so the inlays sit
    // behind the visible chord diagram. The chosen frets follow
    // standard western guitar / ukulele inlay layouts (3, 5, 7,
    // 9, 12, 15, 17, 19, 21 for guitar; 3, 5, 7, 10, 12, 15 for
    // ukulele). The octave fret (12) gets a double dot on both
    // instruments to match real fretboard markers.
    let position_frets = position_marker_frets(num_strings);
    let center_x = left_margin + grid_w / 2.0;
    for &marker_fret in position_frets {
        // `marker_fret` is the absolute fret number on the real
        // fretboard. Convert to a row within the diagram by
        // subtracting `base_fret` (the topmost visible fret) and
        // adding 1 — so an Am chord at fret 1 shows the dot at
        // visible row 3 / 5 / 7 etc., while a barre chord with
        // base_fret = 5 shows the same absolute fret 7 inlay at
        // visible row 3.
        if (marker_fret as i32) < data.base_fret as i32 {
            continue;
        }
        let row = (marker_fret as i32) - (data.base_fret as i32) + 1;
        if row < 1 || row > num_frets as i32 {
            continue;
        }
        let y = nut_y + (row as f32 - 0.5) * cell_h;
        if marker_fret == 12 {
            // Octave: double dot. Place on either side of the
            // diagram's horizontal centre.
            svg.push_str(&format!(
                "<circle cx=\"{cx1}\" cy=\"{y}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n\
                 <circle cx=\"{cx2}\" cy=\"{y}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n",
                cx1 = center_x - cell_w * OCTAVE_DOUBLE_DOT_OFFSET,
                cx2 = center_x + cell_w * OCTAVE_DOUBLE_DOT_OFFSET,
            ));
        } else {
            svg.push_str(&format!(
                "<circle cx=\"{center_x}\" cy=\"{y}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n"
            ));
        }
    }

    for i in 0..num_strings {
        let x = left_margin + i as f32 * cell_w;
        svg.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{nut_y}\" width=\"{line_stroke}\" height=\"{grid_h}\" \
             fill=\"black\"/>\n",
            rx = x - line_stroke / 2.0,
        ));
    }

    for j in 0..=num_frets {
        let y = nut_y + j as f32 * cell_h;
        svg.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{ry}\" width=\"{rw}\" height=\"{line_stroke}\" fill=\"black\"/>\n",
            rx = left_margin - line_stroke / 2.0,
            ry = y - line_stroke / 2.0,
            rw = grid_w + line_stroke,
        ));
    }

    // Finger positions, open, and muted markers
    for (i, &fret) in data.frets.iter().enumerate() {
        if i >= num_strings {
            break;
        }
        let x = left_margin + i as f32 * cell_w;
        if fret == -1 {
            // Muted (X) — drawn as two crossing strokes (not a text glyph) so
            // it is geometrically centred on the marker, exactly like the
            // open-string ring below, independent of any font's metrics. Sized
            // to match the open ring (half-extent = open_radius). A
            // `muted-string` class makes the pair identifiable to CSS / tests.
            let cy = nut_y - nut_margin_glyph_offset;
            let r = open_radius;
            svg.push_str(&format!(
                "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" \
                 stroke=\"black\" stroke-width=\"{line_stroke}\" class=\"muted-string\"/>\n\
                 <line x1=\"{x1}\" y1=\"{y2}\" x2=\"{x2}\" y2=\"{y1}\" \
                 stroke=\"black\" stroke-width=\"{line_stroke}\" class=\"muted-string\"/>\n",
                x1 = x - r,
                y1 = cy - r,
                x2 = x + r,
                y2 = cy + r,
            ));
        } else if fret == 0 {
            // Open (O)
            let y = nut_y - nut_margin_glyph_offset;
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"{open_radius}\" \
                 fill=\"none\" stroke=\"black\" stroke-width=\"{line_stroke}\"/>\n"
            ));
        } else {
            // Fretted dot
            let y = nut_y + (fret as f32 - 0.5) * cell_h;
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"{dot_radius}\" fill=\"black\"/>\n"
            ));
            // Finger number inside the dot (if available and non-zero)
            if let Some(finger) = data.fingers.get(i).copied().and_then(finger_label) {
                svg.push_str(&format!(
                    "<text x=\"{x}\" y=\"{}\" text-anchor=\"middle\" \
                         font-family=\"sans-serif\" font-size=\"{finger_font}\" \
                         fill=\"white\">{finger}</text>\n",
                    y + text_v_center
                ));
            }
        }
    }

    svg.push_str("</svg>");
    svg
}

/// Horizontal counterpart to [`render_svg_vertical_inner`]: nut on the left,
/// fretboard running rightward, high pitch (1st string) on top. Reader-view
/// only — see [`Orientation`] for why the player-view alternative is not
/// exposed.
///
/// The geometric layout mirrors the vertical renderer so behaviour stays in
/// lockstep — anything that changes in one (open/muted placement, 12-fret
/// double-dot, base-fret label, finger numbers) must change in the other.
fn render_svg_horizontal_inner(data: &DiagramData, m: &DiagramMetrics) -> String {
    // See `render_svg_vertical_inner` for why every metric is bound to a
    // local — the values come from the caller's `DiagramMetrics`, not from
    // literals inlined here.
    let DiagramMetrics {
        cell_w,
        horizontal_fret_pitch,
        top_margin_horizontal,
        left_margin,
        right_margin,
        bottom_pad_horizontal,
        dot_radius,
        open_radius,
        position_dot_radius,
        nut_margin_glyph_offset,
        title_font,
        title_baseline,
        fret_label_font,
        finger_font,
        text_v_center,
        nut_stroke,
        line_stroke,
        class_extra,
        show_fret_numbers,
        ..
    } = *m;

    let num_strings = data.strings;
    let num_frets = data.frets_shown;
    // Semantic aliases — the horizontal layout's fret axis is the SVG
    // x-axis, so use the dedicated `horizontal_fret_pitch` along it.
    // This is kept slightly larger than the vertical layout's `cell_h`
    // so the fretboard reads visibly wider than tall (with the trimmed
    // margins a vertical-pitch fret axis would make the diagram nearly
    // square). The string axis is the SVG y-axis, so use `cell_w` (the
    // string-to-string spacing). The diagram looks like a real fretboard
    // rotated 90°, not a vertical diagram with the labels shuffled.
    let fret_pitch = horizontal_fret_pitch;
    let string_pitch = cell_w;
    let grid_w = num_frets as f32 * fret_pitch;
    let grid_h = (num_strings - 1) as f32 * string_pitch;
    let grid_total_w = grid_w + left_margin + right_margin;

    // Stacked-tension title (#2719) — same split as the vertical renderer so
    // the title reads identically across orientations. `None` ⇒ the historical
    // single-line title (byte-for-byte unchanged geometry).
    let title = decompose_diagram_title(data.title());
    let stacked = StackedTitleLayout::new(
        m.title_font,
        m.tension_font,
        m.tension_line_h,
        m.title_top_pad,
        &title,
    );

    // Widen the box + re-centre the grid when the stacked title is taller /
    // wider than the historical top margin. `left_margin` / `top_margin` are
    // shadowed so the body below (which uses them as the grid origin) is
    // untouched.
    let (top_margin, total_w) = match &stacked {
        Some(st) => (
            // Horizontal draws the open/muted glyphs in the left gutter, not
            // below the title band, so the band only needs a small pad before
            // the grid — not the full above-nut glyph zone the vertical layout
            // reserves (`nut_margin_glyph_offset + open_radius`).
            st.top_margin(STACK_GLYPH_PAD),
            grid_total_w.max(st.box_width()),
        ),
        None => (top_margin_horizontal, grid_total_w),
    };
    let left_margin = left_margin + (total_w - grid_total_w) / 2.0;
    let total_h = grid_h + top_margin + bottom_pad_horizontal;

    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w}\" height=\"{total_h}\" \
         viewBox=\"0 0 {total_w} {total_h}\" \
         class=\"chord-diagram chord-diagram-horizontal{class_extra}\">\n"
    );

    // Chord name (uses display override if present). Centred above the
    // fretboard so the visual weight matches the vertical layout's title.
    let name_x = left_margin + grid_w / 2.0;
    match &stacked {
        Some(st) => {
            st.push(&mut svg, name_x);
        }
        None => {
            // See the vertical renderer: the single-line title draws the
            // typeset `title.base` (`Bb` → `B♭`), not the raw `data.title()`.
            svg.push_str(&format!(
                "<text x=\"{name_x}\" y=\"{title_baseline}\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{title_font}\" \
                 font-weight=\"bold\">{}</text>\n",
                crate::escape::escape_xml(&title.base)
            ));
        }
    }

    // Nut (left edge at the open position). Both sizes draw the full
    // fret-number axis (`show_fret_numbers` is `true` for regular and
    // compact), so the base-fret label is always covered by the axis; no
    // standalone label is needed. The nut is drawn only at fret 1.
    //
    // As in the vertical renderer, the grid lines are filled `<rect>`s so
    // perpendicular edges union without the notch/blur a stroked line leaves
    // at a right-angle junction. Here the vertical lines (nut + frets) are
    // the ones lengthened by `line_stroke` (half the string stroke at each
    // end) to cover the outer strings' corners.
    let nut_x = left_margin;
    if data.base_fret == 1 {
        svg.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{ry}\" width=\"{nut_stroke}\" height=\"{rh}\" fill=\"black\"/>\n",
            rx = nut_x - nut_stroke / 2.0,
            ry = top_margin - line_stroke / 2.0,
            rh = grid_h + line_stroke,
        ));
    }

    // Fret-number axis: label every visible fret CELL below the grid with the
    // absolute fret number a finger presses there (`base_fret - 1 + j` for
    // cell `j ∈ 1..=frets_shown`), centred on the cell — not on the fret
    // lines, so the open/nut column carries no number. The labels sit inside
    // the existing bottom padding so the diagram's bounding box is unchanged;
    // the `fret-number` class lets consumers restyle/hide them.
    if show_fret_numbers {
        let label_y = top_margin + grid_h + fret_label_font;
        for j in 1..=num_frets {
            let fret_number = data.base_fret as i32 - 1 + j as i32;
            let x = nut_x + (j as f32 - 0.5) * fret_pitch;
            svg.push_str(&format!(
                "<text x=\"{x}\" y=\"{label_y}\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{fret_label_font}\" \
                 class=\"fret-number\">{fret_number}</text>\n"
            ));
        }
    }

    // Fretboard position-marker inlays — at the horizontal centre row. The
    // 12-fret marker becomes a double dot split along the **vertical**
    // axis at `cy ± string_pitch * OCTAVE_DOUBLE_DOT_OFFSET`, the geometric
    // mirror of the vertical layout's left/right split at
    // `cx ± cell_w * OCTAVE_DOUBLE_DOT_OFFSET` (in vertical mode cell_w is the string pitch).
    let position_frets = position_marker_frets(num_strings);
    let center_y = top_margin + grid_h / 2.0;
    for &marker_fret in position_frets {
        if (marker_fret as i32) < data.base_fret as i32 {
            continue;
        }
        let col = (marker_fret as i32) - (data.base_fret as i32) + 1;
        if col < 1 || col > num_frets as i32 {
            continue;
        }
        let x = nut_x + (col as f32 - 0.5) * fret_pitch;
        if marker_fret == 12 {
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{cy1}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n\
                 <circle cx=\"{x}\" cy=\"{cy2}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n",
                cy1 = center_y - string_pitch * OCTAVE_DOUBLE_DOT_OFFSET,
                cy2 = center_y + string_pitch * OCTAVE_DOUBLE_DOT_OFFSET,
            ));
        } else {
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{center_y}\" r=\"{position_dot_radius}\" \
                 fill=\"#D4D1D6\" class=\"position-marker\"/>\n"
            ));
        }
    }

    // The string lines themselves are symmetric; what matters is that
    // the per-string marker placement below maps each physical string
    // index (`i`) to the matching visual row via `row = num_strings -
    // 1 - i`, so the high-pitch string lands on the top row
    // (reader-view).
    for i in 0..num_strings {
        let y = top_margin + i as f32 * string_pitch;
        svg.push_str(&format!(
            "<rect x=\"{nut_x}\" y=\"{ry}\" width=\"{grid_w}\" height=\"{line_stroke}\" \
             fill=\"black\"/>\n",
            ry = y - line_stroke / 2.0,
        ));
    }

    for j in 0..=num_frets {
        let x = nut_x + j as f32 * fret_pitch;
        svg.push_str(&format!(
            "<rect x=\"{rx}\" y=\"{ry}\" width=\"{line_stroke}\" height=\"{rh}\" fill=\"black\"/>\n",
            rx = x - line_stroke / 2.0,
            ry = top_margin - line_stroke / 2.0,
            rh = grid_h + line_stroke,
        ));
    }

    // Finger positions, open, and muted markers. ChordPro convention orders
    // `data.frets` from low pitch (index 0) to high pitch — i.e. 6th string
    // (low E) first for guitar. Reader-view places the high pitch on top so
    // the i-th string maps to row `num_strings - 1 - i`.
    for (i, &fret) in data.frets.iter().enumerate() {
        if i >= num_strings {
            break;
        }
        let row = num_strings - 1 - i;
        let y = top_margin + row as f32 * string_pitch;
        if fret == -1 {
            // Muted (X) — two crossing strokes to the left of the nut, one
            // per string row, centred on the row exactly like the open-string
            // ring (see the vertical renderer for the rationale on using a
            // shape rather than a text glyph).
            let cx = nut_x - nut_margin_glyph_offset;
            let r = open_radius;
            svg.push_str(&format!(
                "<line x1=\"{x1}\" y1=\"{y1}\" x2=\"{x2}\" y2=\"{y2}\" \
                 stroke=\"black\" stroke-width=\"{line_stroke}\" class=\"muted-string\"/>\n\
                 <line x1=\"{x1}\" y1=\"{y2}\" x2=\"{x2}\" y2=\"{y1}\" \
                 stroke=\"black\" stroke-width=\"{line_stroke}\" class=\"muted-string\"/>\n",
                x1 = cx - r,
                y1 = y - r,
                x2 = cx + r,
                y2 = y + r,
            ));
        } else if fret == 0 {
            // Open (O) — to the left of the nut, one per string row.
            let x = nut_x - nut_margin_glyph_offset;
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"{open_radius}\" \
                 fill=\"none\" stroke=\"black\" stroke-width=\"{line_stroke}\"/>\n"
            ));
        } else {
            // Fretted dot — placed at the centre of its fret cell along the
            // string row.
            let x = nut_x + (fret as f32 - 0.5) * fret_pitch;
            svg.push_str(&format!(
                "<circle cx=\"{x}\" cy=\"{y}\" r=\"{dot_radius}\" fill=\"black\"/>\n"
            ));
            if let Some(finger) = data.fingers.get(i).copied().and_then(finger_label) {
                svg.push_str(&format!(
                    "<text x=\"{x}\" y=\"{}\" text-anchor=\"middle\" \
                         font-family=\"sans-serif\" font-size=\"{finger_font}\" \
                         fill=\"white\">{finger}</text>\n",
                    y + text_v_center
                ));
            }
        }
    }

    svg.push_str("</svg>");
    svg
}

/// Render a chord diagram as compact ASCII text.
///
/// Produces a multi-line string showing:
/// - The chord name (display name if set).
/// - Muted (`x`), open (`o`), and fretted (`1`–`N`) positions for each string.
/// - A base-fret marker when the diagram doesn't start at the nut.
///
/// # Format
///
/// ```text
/// Am
/// x o 2 2 1 o
/// ```
///
/// When `base_fret > 1`:
///
/// ```text
/// Bm
/// x 2 4 4 3 2   (fr. 2)
/// ```
///
/// Open strings are shown as `o`, muted strings as `x`, and fretted strings
/// as an integer representing the **absolute** fret number
/// (`base_fret + relative_fret - 1`).
///
/// [`Orientation`] has no effect on this output — the ASCII format is a
/// single line and carries no rotated/flipped variant.
#[must_use]
pub fn render_ascii(data: &DiagramData) -> String {
    // Typeset the title's accidentals (`Bb` → `B♭`, `F#` → `F♯`) so the
    // ASCII diagram's chord name matches the inline chord names the text
    // renderer already typesets via `typography::unicode_accidentals`.
    let title = crate::typography::unicode_accidentals(data.title());
    let mut positions: Vec<String> = Vec::with_capacity(data.frets.len());
    for &f in &data.frets {
        match f {
            -1 => positions.push("x".to_string()),
            0 => positions.push("o".to_string()),
            n => {
                // Convert relative fret to absolute fret number.
                let abs_fret = data.base_fret as i32 + n - 1;
                positions.push(abs_fret.to_string());
            }
        }
    }
    let frets_str = positions.join(" ");
    if data.base_fret > 1 {
        format!("{title}\n{frets_str}   (fr. {base})", base = data.base_fret)
    } else {
        format!("{title}\n{frets_str}")
    }
}

/// Data needed to render a keyboard (piano) chord diagram.
///
/// MIDI note numbers (0–127) identify which keys to highlight. Values in
/// the range 0–11 are treated as pitch-class offsets (C=0 … B=11) and
/// automatically mapped to octave 4 (MIDI 60–71) for display.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::{KeyboardVoicing, render_keyboard_svg};
///
/// let v = KeyboardVoicing {
///     name: "Cmaj7".to_string(),
///     display_name: None,
///     keys: vec![60, 64, 67, 71],
///     root_key: 60,
/// };
/// let svg = render_keyboard_svg(&v);
/// assert!(svg.contains("<svg"));
/// assert!(svg.contains("Cmaj7"));
/// ```
#[derive(Debug, Clone)]
pub struct KeyboardVoicing {
    /// Chord name (identifier used for matching).
    pub name: String,
    /// Display name override from `{define}` `display` attribute.
    ///
    /// When present, diagram titles show this instead of `name`.
    pub display_name: Option<String>,
    /// MIDI note numbers (0–127) for the chord tones to highlight.
    ///
    /// When all values are in the range 0–11 they are treated as
    /// pitch-class offsets (C=0 … B=11) and displayed in octave 4
    /// (MIDI 60–71).
    pub keys: Vec<u8>,
    /// MIDI note number of the root key.
    ///
    /// Displayed with extra visual emphasis (darker fill). When `keys` are
    /// normalised from pitch classes, `root_key` is normalised accordingly.
    pub root_key: u8,
}

impl KeyboardVoicing {
    /// Returns the title to display above the diagram.
    ///
    /// Uses the `display_name` override if present, otherwise falls back to `name`.
    #[must_use]
    pub fn title(&self) -> &str {
        self.display_name.as_deref().unwrap_or(&self.name)
    }
}

// ---------------------------------------------------------------------------
// Keyboard SVG layout constants
// ---------------------------------------------------------------------------

/// White key width in pixels for keyboard diagrams.
const KBD_WHITE_W: f32 = 15.0;
/// White key height in pixels.
const KBD_WHITE_H: f32 = 60.0;
/// Black key width in pixels.
const KBD_BLACK_W: f32 = 9.0;
/// Black key height in pixels.
const KBD_BLACK_H: f32 = 36.0;
/// Vertical space above keyboard for the chord name.
const KBD_TOP_PAD: f32 = 30.0;
/// Horizontal margin on each side.
const KBD_SIDE_PAD: f32 = 8.0;

/// White key semitone offsets within an octave and their left-edge x-offsets
/// (in pixels, relative to the octave's starting C key).
const WHITE_KEY_POSITIONS: [(u8, f32); 7] = [
    (0, 0.0 * KBD_WHITE_W),  // C
    (2, 1.0 * KBD_WHITE_W),  // D
    (4, 2.0 * KBD_WHITE_W),  // E
    (5, 3.0 * KBD_WHITE_W),  // F
    (7, 4.0 * KBD_WHITE_W),  // G
    (9, 5.0 * KBD_WHITE_W),  // A
    (11, 6.0 * KBD_WHITE_W), // B
];

/// Black key semitone offsets within an octave and their left-edge x-offsets
/// (in pixels, relative to the octave's starting C key).
///
/// Each black key is centred at the boundary between its two adjacent white
/// keys: `left_edge = (right_edge_of_left_white) - BLACK_W / 2`.
const BLACK_KEY_POSITIONS: [(u8, f32); 5] = [
    (1, 10.0),  // C# (between C and D: 15 − 4.5 ≈ 10)
    (3, 25.0),  // D# (between D and E: 30 − 4.5 ≈ 25)
    (6, 55.0),  // F# (between F and G: 60 − 4.5 ≈ 55)
    (8, 70.0),  // G# (between G and A: 75 − 4.5 ≈ 70)
    (10, 85.0), // A# (between A and B: 90 − 4.5 ≈ 85)
];

/// White-key boundary multiples (in white-key widths) at which each black
/// key is centred: C# at 1, D# at 2, F# at 4, G# at 5, A# at 6. Used to
/// derive the compact black-key x-offsets from the compact white-key
/// width — the regular [`BLACK_KEY_POSITIONS`] is kept as hand-rounded
/// literals for byte-for-byte backward compatibility, so the two are NOT
/// computed from a shared formula.
const BLACK_KEY_BOUNDARY_MULTIPLES: [(u8, f32); 5] =
    [(1, 1.0), (3, 2.0), (6, 4.0), (8, 5.0), (10, 6.0)];

/// All size-dependent measurements for one keyboard-diagram render pass.
///
/// Like [`DiagramMetrics`] for fretted diagrams, this lets the keyboard
/// renderer support [`DiagramSize::Compact`] without forking into a
/// duplicate function. [`regular`](Self::regular) reproduces the
/// historical literals (and reuses the existing position arrays) so the
/// regular keyboard SVG is unchanged.
#[derive(Debug, Clone)]
struct KeyboardMetrics {
    white_w: f32,
    white_h: f32,
    black_w: f32,
    black_h: f32,
    top_pad: f32,
    side_pad: f32,
    bottom_pad: f32,
    title_font: f32,
    title_baseline: f32,
    white_positions: [(u8, f32); 7],
    black_positions: [(u8, f32); 5],
    class_extra: &'static str,
}

impl KeyboardMetrics {
    /// Full-size keyboard metrics — the historical layout.
    fn regular() -> Self {
        Self {
            white_w: KBD_WHITE_W,
            white_h: KBD_WHITE_H,
            black_w: KBD_BLACK_W,
            black_h: KBD_BLACK_H,
            top_pad: KBD_TOP_PAD,
            side_pad: KBD_SIDE_PAD,
            bottom_pad: 8.0,
            title_font: 14.0,
            title_baseline: 15.0,
            white_positions: WHITE_KEY_POSITIONS,
            black_positions: BLACK_KEY_POSITIONS,
            class_extra: "",
        }
    }

    /// Compact keyboard metrics for diagrams shown above a lyric line.
    ///
    /// Key geometry shrinks; the title font holds at 11 (the same
    /// legibility floor the fretted compact layout uses). Black-key
    /// offsets are recomputed from the compact white-key width via
    /// [`BLACK_KEY_BOUNDARY_MULTIPLES`] — scaling the regular absolute
    /// px offsets would misalign the black keys.
    fn compact() -> Self {
        let white_w = 9.0;
        let black_w = 5.5;
        let white_positions = [
            (0u8, 0.0 * white_w),
            (2, 1.0 * white_w),
            (4, 2.0 * white_w),
            (5, 3.0 * white_w),
            (7, 4.0 * white_w),
            (9, 5.0 * white_w),
            (11, 6.0 * white_w),
        ];
        let mut black_positions = [(0u8, 0.0f32); 5];
        let mut i = 0;
        while i < BLACK_KEY_BOUNDARY_MULTIPLES.len() {
            let (semitone, mult) = BLACK_KEY_BOUNDARY_MULTIPLES[i];
            // Centre the black key on the white-key boundary.
            black_positions[i] = (semitone, mult * white_w - black_w / 2.0);
            i += 1;
        }
        Self {
            white_w,
            white_h: 34.0,
            black_w,
            black_h: 20.0,
            top_pad: 18.0,
            side_pad: 5.0,
            bottom_pad: 6.0,
            title_font: 11.0,
            title_baseline: 9.0,
            white_positions,
            black_positions,
            class_extra: " keyboard-diagram-compact",
        }
    }

    fn for_size(size: DiagramSize) -> Self {
        match size {
            DiagramSize::Regular => Self::regular(),
            DiagramSize::Compact => Self::compact(),
        }
    }
}

/// Normalise `keys` and `root_key` for display.
///
/// When all keys are in 0–11 (pitch classes), shifts them to octave 4
/// (adds 60). Otherwise returns them unchanged.
///
/// # Convention
///
/// When keys contain pitch classes, `root_key` is expected to also be a pitch
/// class (0–11). If `root_key >= 12` while the chord tones are all pitch
/// classes, it is left unchanged (no normalisation applied to the root).
/// Callers should ensure both `keys` and `root_key` use the same
/// representation.
///
/// # Empty-slice behaviour
///
/// When `keys` is empty, `all(|k| k < 12)` is vacuously true, so
/// `root_key` is still shifted to octave 4 if it is less than 12. Both
/// current callers guard against empty keys before calling this function,
/// but future callers should be aware of this edge case.
#[must_use]
pub fn normalise_keyboard_keys(keys: &[u8], root_key: u8) -> (Vec<u8>, u8) {
    if keys.iter().all(|&k| k < 12) {
        let normalised: Vec<u8> = keys.iter().map(|&k| k.saturating_add(60)).collect();
        let root = if root_key < 12 {
            root_key.saturating_add(60)
        } else {
            root_key
        };
        (normalised, root)
    } else {
        (keys.to_vec(), root_key)
    }
}

/// Render a keyboard chord diagram as an inline SVG string.
///
/// Shows the piano octave(s) containing the chord tones, with highlighted
/// keys for each chord tone and extra emphasis on the root key.
///
/// Returns an empty string when `voicing.keys` is empty.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::{KeyboardVoicing, render_keyboard_svg};
///
/// let v = KeyboardVoicing {
///     name: "Am".to_string(),
///     display_name: None,
///     keys: vec![69, 72, 76],
///     root_key: 69,
/// };
/// let svg = render_keyboard_svg(&v);
/// assert!(svg.contains("<svg"));
/// assert!(svg.contains("Am"));
/// assert!(svg.contains("class=\"keyboard-diagram\""));
/// ```
#[must_use]
pub fn render_keyboard_svg(voicing: &KeyboardVoicing) -> String {
    render_keyboard_svg_with_size(voicing, DiagramSize::Regular)
}

/// Render a keyboard chord diagram with an explicit [size](DiagramSize).
///
/// [`render_keyboard_svg`] is a thin wrapper that calls this with
/// [`DiagramSize::Regular`]; pass [`DiagramSize::Compact`] for the smaller
/// above-a-lyric layout used by the `{diagrams: inline}` / `{diagrams:
/// hover}` modes. The compact SVG carries an extra
/// `keyboard-diagram-compact` class on its root element.
///
/// Returns an empty string when `voicing.keys` is empty.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::{
///     DiagramSize, KeyboardVoicing, render_keyboard_svg_with_size,
/// };
///
/// let v = KeyboardVoicing {
///     name: "Am".to_string(),
///     display_name: None,
///     keys: vec![69, 72, 76],
///     root_key: 69,
/// };
/// let svg = render_keyboard_svg_with_size(&v, DiagramSize::Compact);
/// assert!(svg.contains("keyboard-diagram-compact"));
/// ```
#[must_use]
pub fn render_keyboard_svg_with_size(voicing: &KeyboardVoicing, size: DiagramSize) -> String {
    if voicing.keys.is_empty() {
        return String::new();
    }

    let m = KeyboardMetrics::for_size(size);

    let (keys, root) = normalise_keyboard_keys(&voicing.keys, voicing.root_key);

    let min_key = *keys.iter().min().unwrap_or(&60);
    let max_key = *keys.iter().max().unwrap_or(&71);

    // Start from C of the octave containing the lowest key.
    let start_octave = u32::from(min_key / 12);
    let end_octave = u32::from(max_key / 12);
    // Show at least 2 octaves, cap at 3 for readability.
    let num_octaves = ((end_octave - start_octave) + 1).clamp(2, 3) as usize;
    let start_midi = (start_octave * 12) as u8;

    let octave_w = 7.0 * m.white_w;
    let kbd_w = num_octaves as f32 * octave_w;
    let kbd_total_w = kbd_w + m.side_pad * 2.0;

    // Stacked-tension title (#2719): a long name is split into a base + small
    // stacked tension column, consistent with the fretted diagrams. The
    // keyboard derives the tension font from its title font (it has no
    // dedicated tension metric). `None` ⇒ historical single-line title.
    let title = decompose_diagram_title(voicing.title());
    let tension_font = m.title_font * 0.62;
    let stacked =
        StackedTitleLayout::new(m.title_font, tension_font, tension_font * 1.05, 2.0, &title);

    // A stacked title may be taller than the historical `top_pad` and wider
    // than the keyboard; grow the top band + box and re-centre the keyboard.
    let (top_pad, total_w) = match &stacked {
        Some(st) => (
            st.top_margin(STACK_GLYPH_PAD),
            kbd_total_w.max(st.box_width()),
        ),
        None => (m.top_pad, kbd_total_w),
    };
    let kbd_left = m.side_pad + (total_w - kbd_total_w) / 2.0;
    let total_h = top_pad + m.white_h + m.bottom_pad;

    let class_extra = m.class_extra;
    let mut svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{total_w}\" height=\"{total_h}\" \
         viewBox=\"0 0 {total_w} {total_h}\" class=\"keyboard-diagram{class_extra}\">\n"
    );

    // Chord name label
    let name_x = total_w / 2.0;
    match &stacked {
        Some(st) => st.push(&mut svg, name_x),
        None => {
            let title_font = m.title_font;
            let title_baseline = m.title_baseline;
            // See the vertical renderer: draw the typeset `title.base`
            // (`Bb` → `B♭`), not the raw `voicing.title()`.
            svg.push_str(&format!(
                "<text x=\"{name_x}\" y=\"{title_baseline}\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"{title_font}\" \
                 font-weight=\"bold\">{}</text>\n",
                crate::escape::escape_xml(&title.base)
            ));
        }
    }

    let white_w = m.white_w;
    let white_h = m.white_h;
    let black_w = m.black_w;
    let black_h = m.black_h;

    // --- Draw white keys first (black keys are drawn on top) ---
    for oct in 0..num_octaves {
        let oct_midi = start_midi.saturating_add((oct * 12) as u8);
        let oct_x = kbd_left + oct as f32 * octave_w;
        for (semitone, x_off) in m.white_positions {
            let midi = oct_midi.saturating_add(semitone);
            let x = oct_x + x_off;
            let highlighted = keys.contains(&midi);
            let is_root = highlighted && midi == root;
            let fill = if is_root {
                "#1a5fb4" // root key: dark blue
            } else if highlighted {
                "#4a90e2" // chord tone: medium blue
            } else {
                "white"
            };
            svg.push_str(&format!(
                "<rect x=\"{x}\" y=\"{top_pad}\" width=\"{white_w}\" \
                 height=\"{white_h}\" fill=\"{fill}\" stroke=\"black\" \
                 stroke-width=\"0.5\"/>\n"
            ));
        }
    }

    // --- Draw black keys on top ---
    for oct in 0..num_octaves {
        let oct_midi = start_midi.saturating_add((oct * 12) as u8);
        let oct_x = kbd_left + oct as f32 * octave_w;
        for (semitone, x_off) in m.black_positions {
            let midi = oct_midi.saturating_add(semitone);
            let x = oct_x + x_off;
            let highlighted = keys.contains(&midi);
            let is_root = highlighted && midi == root;
            let fill = if is_root {
                "#1a5fb4" // root: dark blue
            } else if highlighted {
                "#4a90e2" // chord tone: medium blue (contrasts with default dark key)
            } else {
                "#222" // normal black key
            };
            svg.push_str(&format!(
                "<rect x=\"{x}\" y=\"{top_pad}\" width=\"{black_w}\" \
                 height=\"{black_h}\" fill=\"{fill}\" stroke=\"black\" \
                 stroke-width=\"0.5\"/>\n"
            ));
        }
    }

    svg.push_str("</svg>");
    svg
}

/// Resolves the active instrument for a `{diagrams}` directive value.
///
/// Returns `None` when diagrams are disabled (`value` is `"off"`,
/// case-insensitive).  Returns `Some(instrument_name)` otherwise, normalising
/// known aliases (`"uke"` → `"ukulele"`, `"keyboard"` / `"keys"` → `"piano"`)
/// and falling back to `default_instrument` for unrecognised values.
///
/// This helper is shared by all renderer crates so the instrument-matching
/// logic stays in one place.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::chord_diagram::resolve_diagrams_instrument;
///
/// assert_eq!(resolve_diagrams_instrument(None, "guitar"), Some("guitar".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("off"), "guitar"), None);
/// assert_eq!(resolve_diagrams_instrument(Some("uke"), "guitar"), Some("ukulele".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("charango"), "guitar"), Some("charango".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("piano"), "guitar"), Some("piano".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("keys"), "guitar"), Some("piano".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("keyboard"), "guitar"), Some("piano".to_string()));
/// assert_eq!(resolve_diagrams_instrument(Some("unknown"), "guitar"), Some("guitar".to_string()));
/// ```
#[must_use]
pub fn resolve_diagrams_instrument(
    value: Option<&str>,
    default_instrument: &str,
) -> Option<String> {
    let val = value.unwrap_or("on");
    if val.eq_ignore_ascii_case("off") {
        return None;
    }
    let instr = match val.to_ascii_lowercase().as_str() {
        "ukulele" | "uke" => "ukulele",
        "guitar" => "guitar",
        "charango" => "charango",
        "piano" | "keyboard" | "keys" => "piano",
        _ => default_instrument,
    };
    Some(instr.to_string())
}

/// The instrument a `{diagrams}` directive draws for when it names none: the
/// `instrument.type` configuration value (what `--instrument` and the
/// instrument presets set), with the same aliases as
/// [`resolve_diagrams_instrument`]. A missing or unrecognised value gives
/// `"guitar"`.
#[must_use]
pub fn default_diagrams_instrument(config: &crate::config::Config) -> String {
    const FALLBACK: &str = "guitar";
    resolve_diagrams_instrument(config.get_path("instrument.type").as_str(), FALLBACK)
        .unwrap_or_else(|| FALLBACK.to_string())
}

/// Resolves the active [`Orientation`] from the `diagrams.orientation`
/// config value.
///
/// Accepted (case-insensitive): `"vertical"` → [`Orientation::Vertical`],
/// `"horizontal"` → [`Orientation::Horizontal`]. `None`, empty, or any
/// unrecognised string falls back to [`Orientation::Vertical`].
/// Inputs longer than [`MAX_RESOLVER_INPUT_LEN`] are rejected (returns
/// the default) to bound the `to_ascii_lowercase` allocation on hostile
/// binding input.
///
/// Use [`try_parse_orientation_value`] when the caller wants to surface
/// a warning for typo'd values instead of silently falling back.
///
/// Shared by every renderer + binding so parsing stays in one place — a
/// future orientation value (e.g. `"horizontal-lefty"`) lands here and
/// propagates to every downstream surface automatically.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::{chord_diagram::Orientation, internal::chord_diagram::resolve_orientation};
///
/// assert_eq!(resolve_orientation(None), Orientation::Vertical);
/// assert_eq!(resolve_orientation(Some("vertical")), Orientation::Vertical);
/// assert_eq!(resolve_orientation(Some("horizontal")), Orientation::Horizontal);
/// assert_eq!(resolve_orientation(Some("HORIZONTAL")), Orientation::Horizontal);
/// assert_eq!(resolve_orientation(Some("garbage")), Orientation::Vertical);
/// ```
#[must_use]
pub fn resolve_orientation(orientation: Option<&str>) -> Orientation {
    match try_parse_orientation_value(orientation) {
        Some(OrientationKind::Horizontal) => Orientation::Horizontal,
        // Vertical and any unrecognised / oversized / missing input — fall
        // back to the documented default.
        _ => Orientation::Vertical,
    }
}

/// Largest accepted byte length for an orientation string before the
/// resolver gives up and uses the default.
///
/// `to_ascii_lowercase` on an `&str` allocates a new buffer of the same
/// byte length, so a GB-scale hostile input from a binding consumer
/// would otherwise cost a GB-scale allocation. 64 bytes is generous for
/// every valid value (`"horizontal"` is 10, `"vertical"` is 8) and any
/// future variant slug.
pub const MAX_RESOLVER_INPUT_LEN: usize = 64;

/// Discriminant for [`try_parse_orientation_value`]. Mirrors the variants
/// of [`Orientation`] verbatim today.
///
/// Public so renderer call sites can build a warning when the raw config
/// string was non-empty but unparseable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OrientationKind {
    /// Matches `Orientation::Vertical`.
    Vertical,
    /// Matches `Orientation::Horizontal`.
    Horizontal,
}

/// Strict parser for the `diagrams.orientation` value. Returns `None` for
/// missing / empty / unrecognised / oversized input so callers can emit a
/// warning before falling back via [`resolve_orientation`].
#[must_use]
pub fn try_parse_orientation_value(value: Option<&str>) -> Option<OrientationKind> {
    let raw = value?.trim();
    if raw.is_empty() || raw.len() > MAX_RESOLVER_INPUT_LEN {
        return None;
    }
    match raw.to_ascii_lowercase().as_str() {
        "vertical" => Some(OrientationKind::Vertical),
        "horizontal" => Some(OrientationKind::Horizontal),
        _ => None,
    }
}

/// How chord diagrams are surfaced for a song — a chordsketch extension to
/// the `{diagrams}` directive.
///
/// `{diagrams: inline}` / `{diagrams: hover}` are NOT part of the ChordPro
/// spec (which only defines on/off + instrument + position); they are a
/// chordsketch-only facet that controls *where* diagrams appear relative
/// to the chords above the lyrics, orthogonal to the instrument and
/// position facets a value may also carry.
///
/// - [`Section`](Self::Section) (default) — the existing end-of-song
///   diagram grid. Unchanged behaviour.
/// - [`Inline`](Self::Inline) — each chord name above a lyric is replaced
///   by its compact diagram (the diagram still shows the chord name).
/// - [`Hover`](Self::Hover) — the chord name stays as text and the compact
///   diagram is revealed on hover / keyboard focus.
///
/// `#[non_exhaustive]` so a future surfacing mode can be added without an
/// API break, mirroring [`Orientation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum DiagramsMode {
    /// End-of-song diagram grid (the spec-standard placement). Default.
    #[default]
    Section,
    /// Compact diagram replaces the chord name above each lyric.
    Inline,
    /// Compact diagram revealed on hover / focus over the chord name.
    Hover,
}

/// Discriminant returned by [`try_parse_diagrams_mode`]. Mirrors the
/// variants of [`DiagramsMode`] verbatim today.
///
/// Public so renderer call sites can distinguish "value was a recognised
/// mode keyword" from "value was something else (instrument / position /
/// typo)" — only the mode keywords (`inline` / `hover` / `section`) yield
/// `Some`, so a `{diagrams: guitar}` line correctly returns `None` here
/// and is handled by the instrument facet instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum DiagramsModeKind {
    /// Matches `DiagramsMode::Section`.
    Section,
    /// Matches `DiagramsMode::Inline`.
    Inline,
    /// Matches `DiagramsMode::Hover`.
    Hover,
}

/// Strict parser for the chordsketch `{diagrams}` *mode* facet. Returns
/// `None` for missing / empty / oversized input **and** for any value that
/// is not one of the mode keywords (`section` / `inline` / `hover`) — so a
/// `{diagrams: guitar}` (instrument) or `{diagrams: top}` (position) value
/// returns `None` and is left for the instrument / position facets to
/// interpret.
///
/// Bounds the `to_ascii_lowercase` allocation at [`MAX_RESOLVER_INPUT_LEN`]
/// for the same reason [`try_parse_orientation_value`] does.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::chord_diagram::{DiagramsModeKind, try_parse_diagrams_mode};
///
/// assert_eq!(try_parse_diagrams_mode(Some("inline")), Some(DiagramsModeKind::Inline));
/// assert_eq!(try_parse_diagrams_mode(Some("HOVER")), Some(DiagramsModeKind::Hover));
/// assert_eq!(try_parse_diagrams_mode(Some("section")), Some(DiagramsModeKind::Section));
/// assert_eq!(try_parse_diagrams_mode(Some("guitar")), None);
/// assert_eq!(try_parse_diagrams_mode(None), None);
/// ```
#[must_use]
pub fn try_parse_diagrams_mode(value: Option<&str>) -> Option<DiagramsModeKind> {
    let raw = value?.trim();
    if raw.is_empty() || raw.len() > MAX_RESOLVER_INPUT_LEN {
        return None;
    }
    match raw.to_ascii_lowercase().as_str() {
        "section" => Some(DiagramsModeKind::Section),
        "inline" => Some(DiagramsModeKind::Inline),
        "hover" => Some(DiagramsModeKind::Hover),
        _ => None,
    }
}

/// Resolves the chordsketch `{diagrams}` mode facet, falling back to
/// [`DiagramsMode::Section`] for missing / empty / unrecognised input.
///
/// Use [`try_parse_diagrams_mode`] when the caller needs to distinguish a
/// recognised mode keyword from a non-mode value (instrument / position).
///
/// Shared by every renderer + binding so the mode parsing stays in one
/// place — a future mode keyword lands here and propagates to every
/// downstream surface automatically.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::chord_diagram::{DiagramsMode, resolve_diagrams_mode};
///
/// assert_eq!(resolve_diagrams_mode(None), DiagramsMode::Section);
/// assert_eq!(resolve_diagrams_mode(Some("inline")), DiagramsMode::Inline);
/// assert_eq!(resolve_diagrams_mode(Some("hover")), DiagramsMode::Hover);
/// assert_eq!(resolve_diagrams_mode(Some("guitar")), DiagramsMode::Section);
/// ```
#[must_use]
pub fn resolve_diagrams_mode(value: Option<&str>) -> DiagramsMode {
    match try_parse_diagrams_mode(value) {
        Some(DiagramsModeKind::Inline) => DiagramsMode::Inline,
        Some(DiagramsModeKind::Hover) => DiagramsMode::Hover,
        // Section, and any unrecognised / oversized / missing input — fall
        // back to the documented default.
        _ => DiagramsMode::Section,
    }
}

/// Returns the canonical (sharp-spelling) form of a chord name.
///
/// Enharmonic flat roots (`Bb`, `Db`, `Eb`, `Gb`, `Ab`) are converted to
/// their sharp equivalents; all other names are returned unchanged.
///
/// Use this when comparing chord names for equality across different spellings
/// (e.g., determining whether a `{define: Bb …}` entry covers `[A#]` in lyrics).
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::chord_diagram::canonical_chord_name;
///
/// assert_eq!(canonical_chord_name("Bb"), "A#");
/// assert_eq!(canonical_chord_name("Bbm7"), "A#m7");
/// assert_eq!(canonical_chord_name("Am"), "Am");
/// assert_eq!(canonical_chord_name("G"), "G");
/// ```
#[must_use]
pub fn canonical_chord_name(name: &str) -> String {
    crate::voicings::flat_to_sharp(name).unwrap_or_else(|| name.to_string())
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn diagram(base_fret: u32, frets: Vec<i32>) -> DiagramData {
        DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: frets.len(),
            frets_shown: 5,
            base_fret,
            frets,
            fingers: Vec::new(),
        }
    }

    #[test]
    fn voiced_pitches_decodes_base_fret_offset() {
        // B major barre at fret 2 (x24442 relative): A+2, D+4, G+4, B+3, e+2,
        // i.e. absolute frets 2 4 4 4 3 2 with the low string muted.
        let d = diagram(2, vec![-1, 1, 3, 3, 3, 1]);
        let tuning = [40, 45, 50, 55, 59, 64];
        // base_fret=2: relative 1→abs 2, relative 3→abs 4.
        // A+2=47, D+4=54, G+4=59, B+4=63, e+2=66.
        assert_eq!(d.voiced_pitches(&tuning), vec![47, 54, 59, 63, 66]);
    }

    #[test]
    fn voiced_pitches_skips_muted_and_out_of_range_strings() {
        // Strings beyond the supplied tuning carry no known pitch and are
        // skipped rather than guessed.
        let d = diagram(1, vec![-1, 0, 2, -1, 1, 0, 5]);
        let tuning = [40, 45, 50, 55, 59, 64]; // 6 entries, diagram has 7 frets
        // muted, A open=45, D+2=52, muted, B+1=60, e open=64, (7th string skipped)
        assert_eq!(d.voiced_pitches(&tuning), vec![45, 52, 60, 64]);
    }

    #[test]
    fn voiced_pitches_empty_when_all_muted() {
        let d = diagram(1, vec![-1, -1, -1]);
        assert!(d.voiced_pitches(&[40, 45, 50]).is_empty());
    }

    #[test]
    fn voiced_pitches_does_not_overflow_on_directly_built_extreme_struct() {
        // `base_fret` / `frets` are public, so a hand-built struct could carry
        // absurd values. Saturating arithmetic + the base_fret clamp must keep
        // this from panicking (debug) / wrapping (release); the out-of-range
        // pitches are simply dropped by the 0..=127 filter.
        let d = diagram(u32::MAX, vec![i32::MAX, 0, i32::MIN + 1]);
        let out = d.voiced_pitches(&[i32::MAX, 45, 50]);
        // The only survivable string is the open A (fret 0 → 45); everything
        // else lands outside 0..=127 and is dropped, without overflowing.
        assert_eq!(out, vec![45]);
    }

    #[test]
    fn decompose_title_parenthesised_tensions() {
        let t = decompose_diagram_title("Dmaj7(9,11,13)");
        assert_eq!(t.base, "Dmaj7");
        assert_eq!(t.tensions, vec!["9", "11", "13"]);
    }

    #[test]
    fn decompose_title_extracts_altered_fifth() {
        // The base root `F#` and the `b5` alteration are both typeset.
        let t = decompose_diagram_title("F#m7b5");
        assert_eq!(t.base, "F\u{266F}m7");
        assert_eq!(t.tensions, vec!["\u{266D}5"]);
    }

    #[test]
    fn decompose_title_merges_alteration_and_parens_ascending() {
        // b5 (degree 5) sorts below the parenthesised 9 and 11.
        let t = decompose_diagram_title("F#m7b5(9,11)");
        assert_eq!(t.base, "F\u{266F}m7");
        assert_eq!(t.tensions, vec!["\u{266D}5", "9", "11"]);
    }

    #[test]
    fn decompose_title_sorts_parenthesised_alterations() {
        let t = decompose_diagram_title("C7(b9,#11,13)");
        assert_eq!(t.base, "C7");
        assert_eq!(t.tensions, vec!["\u{266D}9", "\u{266F}11", "13"]);
    }

    #[test]
    fn decompose_title_does_not_split_flat_root() {
        // The "b" in "Bb5" is the root accidental, NOT a b5 alteration — but it
        // is still typeset to a Unicode flat (`Bb5` → `B♭5`).
        let t = decompose_diagram_title("Bb5");
        assert_eq!(t.base, "B\u{266D}5");
        assert!(t.tensions.is_empty());
        // Same for a flat-root quality that genuinely has an altered fifth: the
        // root flat is typeset and the `b5` is extracted and typeset.
        let t = decompose_diagram_title("Bbm7b5");
        assert_eq!(t.base, "B\u{266D}m7");
        assert_eq!(t.tensions, vec!["\u{266D}5"]);
    }

    #[test]
    fn decompose_title_keeps_unaltered_added_tones_inline() {
        // add9 / sus4 / 6 have no accidental prefix — they stay in the base.
        for name in ["Cadd9", "Csus4", "C6", "Am", "G", "C/E"] {
            let t = decompose_diagram_title(name);
            assert_eq!(t.base, name, "{name} should be a single-line title");
            assert!(
                t.tensions.is_empty(),
                "{name} should have no stacked tensions"
            );
        }
    }

    #[test]
    fn decompose_title_degenerate_parens_fall_back() {
        // No chord base before the parens — keep verbatim, single line.
        let t = decompose_diagram_title("(9)");
        assert_eq!(t.base, "(9)");
        assert!(t.tensions.is_empty());
    }

    #[test]
    fn decompose_title_display_override_text_is_untouched() {
        // A `{define} display="A minor"` override is free text, not a chord.
        let t = decompose_diagram_title("A minor");
        assert_eq!(t.base, "A minor");
        assert!(t.tensions.is_empty());
    }

    #[test]
    fn decompose_title_parenthesised_free_text_is_not_split() {
        // Free-form display overrides that merely end in parentheses must NOT
        // be peeled into a stacked tension title (regression guard): the head
        // has a space and/or the parenthesis content is not a tension list.
        for name in [
            "Cmaj7 (no 3rd)",
            "A (live)",
            "G (capo 3)",
            "Dm (intro)",
            "Gm7 (9)", // space in head ⇒ free text, not a chord
        ] {
            let t = decompose_diagram_title(name);
            assert_eq!(t.base, name, "{name} should stay a single-line title");
            assert!(t.tensions.is_empty(), "{name} should not be stacked");
        }
    }

    #[test]
    fn decompose_title_non_note_root_names_are_untouched() {
        for name in ["(9)", "Take 5", "9", ""] {
            let t = decompose_diagram_title(name);
            assert_eq!(t.base, name);
            assert!(t.tensions.is_empty());
        }
    }

    #[test]
    fn is_tension_token_accepts_only_real_tensions() {
        for ok in [
            "9", "11", "13", "b5", "#5", "b9", "#9", "#11", "b13", "6", "4",
        ] {
            assert!(is_tension_token(ok), "{ok} should be a tension token");
        }
        for bad in ["", "b", "#", "no 3rd", "live", "6/9", "add9", "133", "x"] {
            assert!(
                !is_tension_token(bad),
                "{bad} should NOT be a tension token"
            );
        }
    }

    #[test]
    fn render_svg_horizontal_stacks_tensions() {
        let data = DiagramData {
            name: "C7(b9,#11,13)".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 3, 2, 3],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        assert!(svg.contains("chord-diagram-horizontal"));
        assert!(svg.contains(">C7</text>"));
        // Altered tensions are typeset: `b9` → `♭9`, `#11` → `♯11`.
        assert!(svg.contains("class=\"tension\">\u{266D}9</text>"));
        assert!(svg.contains("class=\"tension\">\u{266F}11</text>"));
        assert!(svg.contains("class=\"tension\">13</text>"));
    }

    #[test]
    fn render_keyboard_svg_stacks_tensions() {
        let v = KeyboardVoicing {
            name: "Dmaj7(9,11,13)".to_string(),
            display_name: None,
            keys: vec![62, 66, 69, 73],
            root_key: 62,
        };
        let svg = render_keyboard_svg(&v);
        assert!(svg.contains(">Dmaj7</text>"));
        assert!(svg.contains("class=\"tension\">9</text>"));
        assert!(svg.contains("class=\"tension\">13</text>"));
        // The verbatim long name must not appear as a single title.
        assert!(!svg.contains(">Dmaj7(9,11,13)</text>"));
    }

    #[test]
    fn render_keyboard_svg_single_line_title_unchanged() {
        let v = KeyboardVoicing {
            name: "Am".to_string(),
            display_name: None,
            keys: vec![69, 72, 76],
            root_key: 69,
        };
        let svg = render_keyboard_svg(&v);
        assert!(svg.contains(">Am</text>"));
        assert!(!svg.contains("class=\"tension\""));
    }

    #[test]
    fn render_svg_stacks_tensions_for_long_name() {
        let data = DiagramData {
            name: "Dmaj7(9,11,13)".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, -1, 0, 2, 2, 2],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        // Base drawn once, tensions drawn as small stacked tokens.
        assert!(svg.contains(">Dmaj7</text>"), "base name missing: {svg}");
        assert!(svg.contains("class=\"tension\">9</text>"));
        assert!(svg.contains("class=\"tension\">11</text>"));
        assert!(svg.contains("class=\"tension\">13</text>"));
        // The verbatim one-line title must NOT appear.
        assert!(!svg.contains(">Dmaj7(9,11,13)</text>"));
    }

    #[test]
    fn render_svg_single_line_title_has_no_tension_spans() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(svg.contains(">Am</text>"));
        assert!(!svg.contains("class=\"tension\""));
    }

    #[test]
    fn render_svg_single_line_title_typesets_flat_root() {
        // Regression for the chord-diagram title showing the ASCII `Bb`
        // instead of the engraved `B♭`. The single-line (no-tension) SVG title
        // path must route the name through `unicode_accidentals` just like the
        // inline chord names every other renderer surface typesets.
        let data = DiagramData {
            name: "Bb".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 1, 3, 3, 3, 1],
            fingers: vec![],
        };
        let vertical = render_svg(&data);
        assert!(
            vertical.contains(">B\u{266D}</text>"),
            "vertical title not typeset: {vertical}"
        );
        assert!(
            !vertical.contains(">Bb</text>"),
            "vertical title still shows ASCII flat: {vertical}"
        );
        let horizontal = render_svg_with_orientation(&data, Orientation::Horizontal);
        assert!(
            horizontal.contains(">B\u{266D}</text>"),
            "horizontal title not typeset: {horizontal}"
        );
        assert!(!horizontal.contains(">Bb</text>"));
        // Sharp roots too: `F#` → `F♯`.
        let sharp = DiagramData {
            name: "F#m".to_string(),
            ..data.clone()
        };
        let sharp_svg = render_svg(&sharp);
        assert!(
            sharp_svg.contains(">F\u{266F}m</text>"),
            "sharp title not typeset: {sharp_svg}"
        );
    }

    #[test]
    fn render_keyboard_svg_single_line_title_typesets_flat_root() {
        let v = KeyboardVoicing {
            name: "Bb".to_string(),
            display_name: None,
            keys: vec![70, 74, 77],
            root_key: 70,
        };
        let svg = render_keyboard_svg(&v);
        assert!(
            svg.contains(">B\u{266D}</text>"),
            "keyboard title not typeset: {svg}"
        );
        assert!(!svg.contains(">Bb</text>"));
    }

    #[test]
    fn render_svg_typesets_flat_in_display_override() {
        // A `{define} display=Bb7` override is also typeset, since it flows
        // through the same `title()` → `decompose_diagram_title` path.
        let data = DiagramData {
            name: "BbDom7".to_string(),
            display_name: Some("Bb7".to_string()),
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 1, 3, 1, 3, 1],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(
            svg.contains(">B\u{266D}7</text>"),
            "display override not typeset: {svg}"
        );
    }

    #[test]
    fn render_ascii_typesets_flat_root() {
        let data = DiagramData {
            name: "Bb".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 1, 3, 3, 3, 1],
            fingers: vec![],
        };
        let ascii = render_ascii(&data);
        assert!(
            ascii.starts_with("B\u{266D}\n"),
            "ascii title not typeset: {ascii:?}"
        );
    }

    #[test]
    fn render_svg_stacked_title_clears_glyph_row() {
        // Regression guard against the stacked tensions overlapping the
        // open/muted glyph row. The lowest tension baseline must sit above
        // the open/muted glyphs (which are at nut_y - glyph_offset). We assert
        // the structural invariant indirectly: the diagram is taller than the
        // single-line equivalent, proving the title got its own band.
        let long = DiagramData {
            name: "Dmaj7(9,11,13)".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, -1, 0, 2, 2, 2],
            fingers: vec![],
        };
        let short = DiagramData {
            name: "D".to_string(),
            ..long.clone()
        };
        let h_long = svg_height(&render_svg(&long));
        let h_short = svg_height(&render_svg(&short));
        assert!(
            h_long > h_short,
            "stacked title should make the diagram taller ({h_long} vs {h_short})"
        );
    }

    /// Extract the `height="…"` attribute from a rendered SVG for assertions.
    fn svg_height(svg: &str) -> f32 {
        let start = svg.find("height=\"").expect("svg has height") + "height=\"".len();
        let rest = &svg[start..];
        let end = rest.find('"').unwrap();
        rest[..end].parse().unwrap()
    }

    #[test]
    fn test_render_svg_basic() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
        assert!(svg.contains("Am"));
        // Should have circles for fretted positions
        assert!(svg.contains("<circle"));
        // Should have a muted-string marker (two crossing lines) for the
        // muted 6th string.
        assert!(svg.contains("class=\"muted-string\""));
    }

    #[test]
    fn test_render_svg_barre_chord() {
        let data = DiagramData {
            name: "F".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![1, 1, 2, 3, 3, 1],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(svg.contains(">F<"));
    }

    #[test]
    fn test_render_svg_high_position() {
        let data = DiagramData {
            name: "Bm".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 7,
            frets: vec![-1, 1, 3, 3, 2, 1],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        // The fret-number axis labels the first visible cell with 7
        // (the press-position fret number, no `fr` suffix).
        assert!(svg.contains(">7</text>"));
        assert!(!svg.contains("7fr"));
    }

    #[test]
    fn position_marker_frets_table_lookup() {
        // Guitar (6 strings) — standard western inlay layout.
        assert_eq!(position_marker_frets(6), &[3, 5, 7, 9, 12, 15, 17, 19, 21]);
        // Ukulele (4 strings) — simpler inlay set.
        assert_eq!(position_marker_frets(4), &[3, 5, 7, 10, 12, 15]);
        // Non-standard string counts get no inlays.
        assert!(position_marker_frets(5).is_empty());
        assert!(position_marker_frets(7).is_empty());
        assert!(position_marker_frets(12).is_empty());
        assert!(position_marker_frets(0).is_empty());
    }

    #[test]
    fn test_render_svg_guitar_has_position_markers_for_visible_inlay_frets() {
        // A standard nut-position chord (base_fret=1, 5 visible
        // frets) shows the fret-3 and fret-5 inlay dots.
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(
            svg.contains("class=\"position-marker\""),
            "expected at least one position-marker dot; got: {svg}"
        );
        // No double dot at the nut-position window (fret 12 is
        // out of range).
        let count = svg.matches("class=\"position-marker\"").count();
        // Inlay frets in [1..=5] = 3 and 5 → 2 markers.
        assert_eq!(count, 2);
    }

    #[test]
    fn test_render_svg_guitar_position_markers_offset_by_base_fret() {
        // A barre chord at fret 7 with 5 visible frets sees frets
        // 7, 8, 9, 10, 11 — inlays at 7 and 9.
        let data = DiagramData {
            name: "Bm".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 7,
            frets: vec![1, 1, 1, 1, 1, 1],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        let count = svg.matches("class=\"position-marker\"").count();
        assert_eq!(
            count, 2,
            "expected fret-7 and fret-9 inlays; got svg: {svg}"
        );
    }

    #[test]
    fn test_render_svg_guitar_double_dot_at_octave_fret_12() {
        // A diagram that includes fret 12 should show TWO
        // position-marker dots on that row (double inlay).
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 9, // visible frets 9..=13 include 12
            frets: vec![-1, -1, -1, -1, -1, -1],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        let count = svg.matches("class=\"position-marker\"").count();
        // Inlay frets 9 and 12 are visible. 9 = single dot,
        // 12 = double dot → total 3 dots.
        assert_eq!(
            count, 3,
            "expected 1 single + 2 (double at 12); got svg: {svg}"
        );
    }

    #[test]
    fn test_render_svg_ukulele_position_markers() {
        // Ukulele uses 4 strings — inlay frets are 3, 5, 7, 10,
        // 12, 15. Different from guitar.
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 4,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0, 0, 0, 3],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        let count = svg.matches("class=\"position-marker\"").count();
        // Inlay frets in [1..=5] for ukulele = 3 and 5 → 2 markers.
        assert_eq!(count, 2);
    }

    #[test]
    fn test_from_raw_basic() {
        let data = DiagramData::from_raw("Am", "base-fret 1 frets x 0 2 2 1 0", 6).unwrap();
        assert_eq!(data.name, "Am");
        assert_eq!(data.base_fret, 1);
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
    }

    #[test]
    fn test_from_raw_with_fingers() {
        let data =
            DiagramData::from_raw("C", "base-fret 1 frets x 3 2 0 1 0 fingers 0 3 2 0 1 0", 6)
                .unwrap();
        assert_eq!(data.frets, vec![-1, 3, 2, 0, 1, 0]);
        assert_eq!(data.fingers, vec![0, 3, 2, 0, 1, 0]);
    }

    #[test]
    fn test_from_raw_no_frets() {
        assert!(DiagramData::from_raw("X", "base-fret 1", 6).is_none());
    }

    #[test]
    fn test_from_raw_ukulele() {
        let data = DiagramData::from_raw("C", "frets 0 0 0 3", 4).unwrap();
        assert_eq!(data.strings, 4);
        assert_eq!(data.frets, vec![0, 0, 0, 3]);
    }

    #[test]
    fn test_from_raw_infer_guitar() {
        let data = DiagramData::from_raw_infer("Am", "base-fret 1 frets x 0 2 2 1 0").unwrap();
        assert_eq!(data.strings, 6);
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
    }

    #[test]
    fn test_from_raw_infer_ukulele() {
        let data = DiagramData::from_raw_infer("C", "frets 0 0 0 3").unwrap();
        assert_eq!(data.strings, 4);
        assert_eq!(data.frets, vec![0, 0, 0, 3]);
    }

    #[test]
    fn test_from_raw_infer_banjo() {
        let data = DiagramData::from_raw_infer("G", "frets 0 0 0 0 0").unwrap();
        assert_eq!(data.strings, 5);
        assert_eq!(data.frets, vec![0, 0, 0, 0, 0]);
    }

    #[test]
    fn test_title_returns_display_name_when_set() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: Some("A minor".to_string()),
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        assert_eq!(data.title(), "A minor");
    }

    #[test]
    fn test_title_falls_back_to_name() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        assert_eq!(data.title(), "Am");
    }

    #[test]
    fn test_render_svg_with_display_name() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: Some("A minor".to_string()),
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(svg.contains("A minor"));
        assert!(!svg.contains(">Am<"));
    }

    #[test]
    fn test_from_raw_display_name_is_none() {
        let data = DiagramData::from_raw_infer("Am", "base-fret 1 frets x 0 2 2 1 0").unwrap();
        assert!(data.display_name.is_none());
    }

    // --- Finger number rendering (#473) ---

    #[test]
    fn assign_fingers_matches_conventional_chart_fingerings() {
        // Open strings / muted strings take no finger.
        assert_eq!(assign_fingers(&[0, 0, 0, 0, 0, 0]), vec![0, 0, 0, 0, 0, 0]);
        assert_eq!(assign_fingers(&[-1, -1, -1]), vec![0, 0, 0]);

        // Open C (x 3 2 0 1 0): lowest fret 1 (B string) → index, then up.
        assert_eq!(assign_fingers(&[-1, 3, 2, 0, 1, 0]), vec![0, 3, 2, 0, 1, 0]);

        // Open Am (x 0 2 2 1 0): finger 1 on the B string, 2 and 3 on D/G.
        assert_eq!(assign_fingers(&[-1, 0, 2, 2, 1, 0]), vec![0, 0, 2, 3, 1, 0]);

        // F barre (1 3 3 2 1 1): index barre across the three fret-1 strings
        // → finger 1; the remaining notes take 2/3/4 in ascending fret order.
        assert_eq!(assign_fingers(&[1, 3, 3, 2, 1, 1]), vec![1, 3, 4, 2, 1, 1]);

        // A shared lowest fret WITH an open string sounding gets no barre
        // credit (a barre would mute the open string): each fret-1 string
        // takes its own finger.
        assert_eq!(
            assign_fingers(&[0, 1, 1, 2, -1, -1]),
            vec![0, 1, 2, 3, 0, 0]
        );
    }

    #[test]
    fn assign_fingers_clamps_to_four() {
        // A pathological hand-authored shape needing five distinct fingers
        // (no barre, no open) clamps the overflow at finger 4 rather than
        // emitting a 5.
        let fingers = assign_fingers(&[1, 2, 3, 4, 5]);
        assert_eq!(fingers, vec![1, 2, 3, 4, 4]);
        assert!(fingers.iter().all(|&f| f <= 4));
    }

    #[test]
    fn test_render_svg_with_finger_numbers() {
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: vec![0, 3, 2, 0, 1, 0],
        };
        let svg = render_svg(&data);
        // Fingers 3, 2, 1 should appear as white text inside dots
        assert!(svg.contains("fill=\"white\">3</text>"));
        assert!(svg.contains("fill=\"white\">2</text>"));
        assert!(svg.contains("fill=\"white\">1</text>"));
    }

    #[test]
    fn test_render_svg_zero_finger_not_shown() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![0, 0, 2, 3, 1, 0],
        };
        let svg = render_svg(&data);
        // Finger 0 should NOT appear
        assert!(!svg.contains("fill=\"white\">0</text>"));
        // Non-zero fingers should appear
        assert!(svg.contains("fill=\"white\">2</text>"));
        assert!(svg.contains("fill=\"white\">3</text>"));
        assert!(svg.contains("fill=\"white\">1</text>"));
    }

    #[test]
    fn test_render_svg_no_fingers_no_crash() {
        let data = DiagramData {
            name: "G".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![3, 2, 0, 0, 0, 3],
            fingers: vec![],
        };
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
        assert!(!svg.contains("fill=\"white\""));
    }

    #[test]
    fn test_render_svg_fewer_fingers_than_frets() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![0, 0, 2],
        };
        let svg = render_svg(&data);
        // Should only render finger 2, no crash for missing fingers
        assert!(svg.contains("fill=\"white\">2</text>"));
        assert!(svg.contains("<svg"));
    }

    // --- num_strings validation (#467) ---

    #[test]
    fn test_from_raw_zero_strings_rejected() {
        // Single fret value -> 1 string, below MIN_STRINGS
        assert!(DiagramData::from_raw("X", "frets 0", 0).is_none());
    }

    #[test]
    fn test_from_raw_one_string_rejected() {
        assert!(DiagramData::from_raw("X", "frets 0", 1).is_none());
    }

    #[test]
    fn test_from_raw_two_strings_accepted() {
        let data = DiagramData::from_raw("X", "frets 0 0", 0).unwrap();
        assert_eq!(data.strings, 2);
    }

    #[test]
    fn test_from_raw_twelve_strings_accepted() {
        let data = DiagramData::from_raw("X", "frets 0 0 0 0 0 0 0 0 0 0 0 0", 0).unwrap();
        assert_eq!(data.strings, 12);
    }

    #[test]
    fn test_from_raw_thirteen_strings_rejected() {
        assert!(DiagramData::from_raw("X", "frets 0 0 0 0 0 0 0 0 0 0 0 0 0", 0,).is_none());
    }

    #[test]
    fn test_from_raw_num_strings_forces_too_many() {
        // 6 frets but num_strings=13 -> rejected
        assert!(DiagramData::from_raw("X", "frets 0 0 0 0 0 0", 13).is_none());
    }

    // --- Fret value clamping (#469) ---

    #[test]
    fn test_fret_exceeding_range_moves_the_window() {
        let data = DiagramData::from_raw("X", "base-fret 1 frets 0 12 0 0 0 0", 6).unwrap();
        assert_eq!((data.base_fret, data.frets[1]), (12, 1));
    }

    #[test]
    fn test_fret_at_boundary_not_clamped() {
        let data = DiagramData::from_raw("X", "base-fret 1 frets 0 5 0 0 0 0", 6).unwrap();
        assert_eq!(data.frets[1], 5);
    }

    #[test]
    fn test_fret_within_range_unchanged() {
        let data = DiagramData::from_raw("X", "base-fret 1 frets 0 3 0 0 0 0", 6).unwrap();
        assert_eq!(data.frets[1], 3);
    }

    #[test]
    fn test_muted_and_open_not_clamped() {
        let data = DiagramData::from_raw("X", "frets x 0 1 2 3 4", 6).unwrap();
        assert_eq!(data.frets[0], -1); // muted
        assert_eq!(data.frets[1], 0); // open
    }

    #[test]
    fn test_extreme_fret_value_gets_no_diagram() {
        assert!(DiagramData::from_raw("X", "frets 1000 0 0 0 0 0", 6).is_none());
    }

    // --- Edge case tests (#472) ---

    #[test]
    fn test_seven_string_instrument() {
        let data = DiagramData::from_raw("X", "frets 0 0 0 0 0 0 0", 7).unwrap();
        assert_eq!(data.strings, 7);
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_eight_string_instrument() {
        let data = DiagramData::from_raw("X", "frets 0 0 0 0 0 0 0 0", 8).unwrap();
        assert_eq!(data.strings, 8);
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_twelve_string_renders_without_panic() {
        let data = DiagramData::from_raw("G12", "frets 0 0 0 0 0 0 0 0 0 0 0 0", 12).unwrap();
        let svg = render_svg(&data);
        assert!(svg.contains("G12"));
    }

    #[test]
    fn test_fewer_fingers_than_frets() {
        let data = DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers 0 0 2", 6).unwrap();
        assert_eq!(data.frets.len(), 6);
        assert_eq!(data.fingers.len(), 3);
        // Should render without panic
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_empty_frets_rejected() {
        assert!(DiagramData::from_raw("X", "base-fret 1", 6).is_none());
    }

    #[test]
    fn test_non_numeric_fret_treated_as_muted() {
        let data = DiagramData::from_raw("X", "frets abc 0 0 0 0 0", 6).unwrap();
        // Non-numeric values parsed as -1 (same as 'x')
        assert_eq!(data.frets[0], -1);
    }

    #[test]
    fn test_extreme_base_fret() {
        assert!(DiagramData::from_raw("X", "base-fret 1000 frets 1 2 3 4 5 6", 6).is_none());
        let data = DiagramData::from_raw("X", "base-fret 24 frets 1 2 3 4 5 6", 6).unwrap();
        assert_eq!(data.base_fret, 24);
        let svg = render_svg(&data);
        // The base-fret label dropped the `fr` suffix — bare
        // integer only.
        assert!(svg.contains(">24</text>"));
        assert!(!svg.contains("24fr"));
    }

    #[test]
    fn test_all_muted_strings() {
        let data = DiagramData::from_raw("X", "frets x x x x x x", 6).unwrap();
        assert!(data.frets.iter().all(|&f| f == -1));
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_all_open_strings() {
        let data = DiagramData::from_raw("Open", "frets 0 0 0 0 0 0", 6).unwrap();
        assert!(data.frets.iter().all(|&f| f == 0));
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_format_stops_fret_parsing() {
        // "format" as a standalone token should act as a stop-word,
        // preventing it from being misinterpreted as a fret value.
        let data = DiagramData::from_raw("Am", "base-fret 1 frets x 0 2 2 1 0 format", 6).unwrap();
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
    }

    // --- base-fret stop-word and clamping (#603, #604) ---

    #[test]
    fn test_base_fret_after_frets_is_stop_word() {
        // "base-fret" appearing after "frets" should stop fret parsing,
        // not be treated as a fret value.
        let data = DiagramData::from_raw("Am", "frets x 0 2 2 1 0 base-fret 3", 6).unwrap();
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
        assert_eq!(data.base_fret, 3);
    }

    #[test]
    fn test_base_fret_after_fingers_is_stop_word() {
        // "base-fret" should also stop finger parsing.
        let data =
            DiagramData::from_raw("C", "frets x 3 2 0 1 0 fingers 0 3 2 0 1 0 base-fret 2", 6)
                .unwrap();
        assert_eq!(data.fingers, vec![0, 3, 2, 0, 1, 0]);
        assert_eq!(data.base_fret, 2);
    }

    #[test]
    fn test_format_stops_finger_parsing() {
        // "format" should stop finger parsing.
        let data =
            DiagramData::from_raw("C", "frets x 3 2 0 1 0 fingers 0 3 2 0 1 0 format", 6).unwrap();
        assert_eq!(data.fingers, vec![0, 3, 2, 0, 1, 0]);
    }

    #[test]
    fn test_base_fret_zero_clamped_to_one() {
        let data = DiagramData::from_raw("Am", "base-fret 0 frets x 0 2 2 1 0", 6).unwrap();
        assert_eq!(data.base_fret, 1);
    }

    #[test]
    fn test_base_fret_negative_defaults_to_one() {
        // Negative value fails u32 parse, falls back to unwrap_or(1).
        let data = DiagramData::from_raw("Am", "base-fret -1 frets x 0 2 2 1 0", 6).unwrap();
        assert_eq!(data.base_fret, 1);
    }

    #[test]
    fn test_base_fret_large_value_gets_no_diagram() {
        assert!(DiagramData::from_raw("Am", "base-fret 100 frets x 0 2 2 1 0", 6).is_none());
    }

    // --- render_svg input guard (#606) ---

    #[test]
    fn test_render_svg_zero_strings_returns_empty() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 0,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![],
            fingers: vec![],
        };
        assert!(render_svg(&data).is_empty());
    }

    #[test]
    fn test_render_svg_one_string_returns_empty() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 1,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0],
            fingers: vec![],
        };
        assert!(render_svg(&data).is_empty());
    }

    // --- "frets" stop-word in fingers parser (#616) ---

    #[test]
    fn test_frets_stops_finger_parsing() {
        // "frets" after "fingers" should stop finger parsing. The outer
        // loop then re-enters the "frets" arm for the second batch, so
        // both batches of fret values are accumulated.
        let data =
            DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers 0 0 2 frets x 0 2 2 1 0", 6)
                .unwrap();
        // Only 3 finger values before the second "frets" token.
        assert_eq!(data.fingers, vec![0, 0, 2]);
        // Both frets batches (6 + 6) are accumulated by the outer loop.
        assert_eq!(data.frets.len(), 12);
        // strings is max(num_strings, frets.len()) = max(6, 12) = 12.
        assert_eq!(data.strings, 12);
    }

    #[test]
    fn test_repeated_frets_keyword_not_consumed_as_value() {
        // The "frets" keyword should not be consumed as a fret value.
        // Without the stop-word, "frets" would parse as -1 via unwrap_or.
        let data = DiagramData::from_raw("Am", "frets 1 2 3 frets 4 5 6", 0).unwrap();
        // The outer loop processes both "frets" arms; 3 + 3 = 6 values.
        assert_eq!(data.frets.len(), 6);
        // No -1 value from "frets" being misinterpreted as a fret.
        assert!(!data.frets.contains(&-1));
    }

    // --- from_raw_frets / from_raw_infer_frets tests (#623) ---

    #[test]
    fn test_from_raw_frets_custom_frets_shown() {
        let data =
            DiagramData::from_raw_frets("Am", "base-fret 1 frets x 0 2 2 1 0", 6, 4).unwrap();
        assert_eq!(data.frets_shown, 4);
    }

    #[test]
    fn test_from_raw_infer_frets_custom_frets_shown() {
        let data =
            DiagramData::from_raw_infer_frets("Am", "base-fret 1 frets x 0 2 2 1 0", 3).unwrap();
        assert_eq!(data.frets_shown, 3);
    }

    #[test]
    fn test_from_raw_frets_moves_the_window_for_high_frets() {
        let data =
            DiagramData::from_raw_frets("Am", "base-fret 1 frets 0 5 0 0 0 0", 6, 3).unwrap();
        assert_eq!((data.base_fret, data.frets[1]), (5, 1));
    }

    // --- render_svg frets_shown guard (#625) ---

    #[test]
    fn test_render_svg_zero_frets_shown_returns_empty() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 0,
            base_fret: 1,
            frets: vec![0, 0, 0, 0, 0, 0],
            fingers: vec![],
        };
        assert!(render_svg(&data).is_empty());
    }

    // --- render_svg MAX_STRINGS guard (#658) ---

    #[test]
    fn test_render_svg_exceeding_max_strings_returns_empty() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 13,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0; 13],
            fingers: vec![],
        };
        assert!(render_svg(&data).is_empty());
    }

    #[test]
    fn test_render_svg_at_max_strings_ok() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: MAX_STRINGS,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0; MAX_STRINGS],
            fingers: vec![],
        };
        assert!(!render_svg(&data).is_empty());
    }

    // --- render_svg MAX_FRETS_SHOWN guard (#675) ---

    #[test]
    fn test_render_svg_exceeding_max_frets_shown_returns_empty() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: MAX_FRETS_SHOWN + 1,
            base_fret: 1,
            frets: vec![0; 6],
            fingers: vec![],
        };
        assert!(render_svg(&data).is_empty());
    }

    #[test]
    fn test_render_svg_at_max_frets_shown_ok() {
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: MAX_FRETS_SHOWN,
            base_fret: 1,
            frets: vec![0; 6],
            fingers: vec![],
        };
        assert!(!render_svg(&data).is_empty());
    }

    // --- from_raw_frets clamps frets_shown (#691) ---

    #[test]
    fn test_from_raw_frets_clamps_excessive_frets_shown() {
        // frets_shown > MAX_FRETS_SHOWN should be clamped, not rejected.
        let data = DiagramData::from_raw_frets("Am", "frets x 0 2 2 1 0", 6, 100).unwrap();
        assert_eq!(data.frets_shown, MAX_FRETS_SHOWN);
    }

    #[test]
    fn test_from_raw_frets_clamps_zero_frets_shown() {
        // frets_shown = 0 should be clamped to MIN_FRETS_SHOWN, not rejected.
        let data = DiagramData::from_raw_frets("Am", "frets x 0 1 1 1 0", 6, 0).unwrap();
        assert_eq!(data.frets_shown, MIN_FRETS_SHOWN);
    }

    // --- "fingers" self-referencing stop-word (#647) ---

    #[test]
    fn test_duplicate_fingers_keyword_is_stop_word() {
        // Duplicate "fingers" keyword should stop finger parsing, not be
        // parsed as a finger value.
        let data = DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers 0 0 2 fingers 0 0 2", 6)
            .unwrap();
        // First "fingers" arm collects [0, 0, 2], stops at second "fingers";
        // outer loop re-enters the arm and collects [0, 0, 2] → total 6.
        assert_eq!(data.fingers.len(), 6);
        // No spurious 0 from parsing the keyword.
        assert_eq!(data.fingers, vec![0, 0, 2, 0, 0, 2]);
    }

    #[test]
    fn test_finger_overflow_beyond_u8_max_stops_parsing() {
        // A finger token that does not parse as `u8` (e.g. `256`) stops the
        // `fingers` section instead of silently being mapped to `0`
        // (the "no finger" sentinel). Everything from the invalid token
        // onwards is dropped, so the diagram is returned with an empty
        // `fingers` list — which the renderer treats as "no finger
        // annotations", not "no-finger-on-string" per slot.
        //
        // Regression guard for the silent-fallback behaviour previously
        // captured by `test_finger_overflow_beyond_u8_max_becomes_zero`.
        let data =
            DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers 256 1 2 3 1 0", 6).unwrap();
        assert!(
            data.fingers.is_empty(),
            "invalid finger token must stop parsing, not silently become 0: {:?}",
            data.fingers
        );
    }

    #[test]
    fn test_finger_garbage_token_stops_parsing() {
        // A non-numeric finger token also stops the `fingers` section
        // rather than silently becoming `0`.
        let data =
            DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers abc 1 2 3 1 0", 6).unwrap();
        assert!(
            data.fingers.is_empty(),
            "garbage finger token must stop parsing: {:?}",
            data.fingers
        );
    }

    #[test]
    fn test_valid_fingers_before_invalid_are_kept() {
        // Valid finger numbers before an invalid token are preserved; the
        // parser simply stops at the first parse failure.
        let data =
            DiagramData::from_raw("Am", "frets x 0 2 2 1 0 fingers 0 3 2 abc 1 0", 6).unwrap();
        assert_eq!(data.fingers, vec![0, 3, 2]);
    }

    // --- Negative fret clamping (#648) ---

    #[test]
    fn test_negative_fret_below_minus_one_clamped() {
        let data = DiagramData::from_raw("X", "frets -5 0 2 2 1 0", 6).unwrap();
        // -5 should be treated as -1 (muted)
        assert_eq!(data.frets[0], -1);
    }

    #[test]
    fn test_minus_one_fret_unchanged() {
        let data = DiagramData::from_raw("X", "frets -1 0 2 2 1 0", 6).unwrap();
        assert_eq!(data.frets[0], -1);
    }

    #[test]
    fn test_large_negative_fret_clamped() {
        let data = DiagramData::from_raw("X", "frets -100 0 0 0 0 0", 6).unwrap();
        assert_eq!(data.frets[0], -1);
    }

    // --- Case-insensitive keyword matching (#651) ---

    #[test]
    fn test_mixed_case_keywords() {
        let data =
            DiagramData::from_raw("Am", "Base-Fret 3 Frets x 0 2 2 1 0 Fingers 0 0 2 3 1 0", 6)
                .unwrap();
        assert_eq!(data.base_fret, 3);
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
        assert_eq!(data.fingers, vec![0, 0, 2, 3, 1, 0]);
    }

    #[test]
    fn test_uppercase_keywords() {
        let data =
            DiagramData::from_raw("Am", "BASE-FRET 2 FRETS X 0 2 2 1 0 FINGERS 0 0 2 3 1 0", 6)
                .unwrap();
        assert_eq!(data.base_fret, 2);
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
        assert_eq!(data.fingers, vec![0, 0, 2, 3, 1, 0]);
    }

    #[test]
    fn test_mixed_case_display_stop_word() {
        let data = DiagramData::from_raw("Am", "frets x 0 2 2 1 0 Display", 6).unwrap();
        // "Display" should stop fret parsing (case-insensitive)
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
    }

    #[test]
    fn test_mixed_case_format_stop_word() {
        let data = DiagramData::from_raw("Am", "frets x 0 2 2 1 0 Format", 6).unwrap();
        assert_eq!(data.frets, vec![-1, 0, 2, 2, 1, 0]);
    }

    // --- Fewer fret values than string count (#660) ---

    #[test]
    fn test_fewer_fret_values_than_num_strings() {
        // 3 fret values but num_strings=6 -> strings=6, only 3 have markers
        let data = DiagramData::from_raw("X", "frets 1 2 3", 6).unwrap();
        assert_eq!(data.strings, 6);
        assert_eq!(data.frets.len(), 3);
        // Should render without panic; remaining strings have no markers
        let svg = render_svg(&data);
        assert!(svg.contains("<svg"));
    }

    #[test]
    fn test_fewer_fret_values_inferred() {
        // With from_raw_infer, strings = frets.len()
        let data = DiagramData::from_raw_infer("X", "frets 1 2 3").unwrap();
        assert_eq!(data.strings, 3);
        assert_eq!(data.frets.len(), 3);
    }

    // ---------------------------------------------------------------------------
    // KeyboardVoicing and render_keyboard_svg tests
    // ---------------------------------------------------------------------------

    #[test]
    fn test_render_keyboard_svg_absolute_midi() {
        let v = KeyboardVoicing {
            name: "Cmaj7".to_string(),
            display_name: None,
            keys: vec![60, 64, 67, 71],
            root_key: 60,
        };
        let svg = render_keyboard_svg(&v);
        assert!(svg.contains("<svg"));
        assert!(svg.contains("</svg>"));
        assert!(svg.contains("Cmaj7"));
        assert!(svg.contains("class=\"keyboard-diagram\""));
        // Highlighted keys use blue fill
        assert!(svg.contains("#4a90e2") || svg.contains("#1a5fb4"));
    }

    #[test]
    fn test_render_keyboard_svg_pitch_classes_normalised_to_octave4() {
        // keys 0 3 7 (pitch classes) should be shown in octave 4
        let v = KeyboardVoicing {
            name: "Am".to_string(),
            display_name: None,
            keys: vec![0, 3, 7],
            root_key: 0,
        };
        let svg = render_keyboard_svg(&v);
        assert!(svg.contains("<svg"));
        assert!(svg.contains("Am"));
    }

    #[test]
    fn test_render_keyboard_svg_empty_keys_returns_empty() {
        let v = KeyboardVoicing {
            name: "X".to_string(),
            display_name: None,
            keys: vec![],
            root_key: 60,
        };
        assert_eq!(render_keyboard_svg(&v), "");
    }

    #[test]
    fn test_render_keyboard_svg_display_name_override() {
        let v = KeyboardVoicing {
            name: "Am".to_string(),
            display_name: Some("A minor".to_string()),
            keys: vec![69, 72, 76],
            root_key: 69,
        };
        let svg = render_keyboard_svg(&v);
        assert!(svg.contains("A minor"));
        assert!(!svg.contains(">Am<"));
    }

    #[test]
    fn test_keyboard_voicing_title() {
        let v = KeyboardVoicing {
            name: "G".to_string(),
            display_name: Some("G major".to_string()),
            keys: vec![67, 71, 74],
            root_key: 67,
        };
        assert_eq!(v.title(), "G major");
        let v2 = KeyboardVoicing {
            name: "G".to_string(),
            display_name: None,
            keys: vec![67, 71, 74],
            root_key: 67,
        };
        assert_eq!(v2.title(), "G");
    }

    #[test]
    fn test_resolve_diagrams_instrument_charango() {
        assert_eq!(
            resolve_diagrams_instrument(Some("charango"), "guitar"),
            Some("charango".to_string())
        );
        assert_eq!(
            resolve_diagrams_instrument(Some("Charango"), "ukulele"),
            Some("charango".to_string())
        );
    }

    #[test]
    fn test_resolve_diagrams_instrument_piano() {
        assert_eq!(
            resolve_diagrams_instrument(Some("piano"), "guitar"),
            Some("piano".to_string())
        );
        assert_eq!(
            resolve_diagrams_instrument(Some("keys"), "guitar"),
            Some("piano".to_string())
        );
        assert_eq!(
            resolve_diagrams_instrument(Some("keyboard"), "guitar"),
            Some("piano".to_string())
        );
    }

    // ---------------------------------------------------------------------------
    // normalise_keyboard_keys — public API contract
    // ---------------------------------------------------------------------------

    #[test]
    fn normalise_keyboard_keys_empty_slice_shifts_pitch_class_root() {
        // When keys is empty, all() is vacuously true, so a pitch-class root_key
        // is still shifted to octave 4.  Both current callers guard against
        // empty keys before calling this function, but the contract is
        // machine-checked here so regressions are caught.
        let (keys_out, root_out) = normalise_keyboard_keys(&[], 0);
        assert!(keys_out.is_empty());
        assert_eq!(
            root_out, 60,
            "pitch-class root 0 should be shifted to C4 (60)"
        );

        let (keys_out2, root_out2) = normalise_keyboard_keys(&[], 9);
        assert!(keys_out2.is_empty());
        assert_eq!(
            root_out2, 69,
            "pitch-class root 9 should be shifted to A4 (69)"
        );
    }

    #[test]
    fn normalise_keyboard_keys_empty_slice_absolute_root_unchanged() {
        // A root_key >= 12 is not shifted, even when keys is empty.
        let (keys_out, root_out) = normalise_keyboard_keys(&[], 60);
        assert!(keys_out.is_empty());
        assert_eq!(root_out, 60, "absolute root_key must not be shifted");
    }

    // -----------------------------------------------------------------------
    // Horizontal orientation (#2572)
    // -----------------------------------------------------------------------

    /// Returns the SVG output for an Am open-position chord rendered in
    /// horizontal mode (reader-view — high pitch on top, the only horizontal
    /// layout the project ships).
    fn horizontal_am_svg() -> String {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        render_svg_with_orientation(&data, Orientation::Horizontal)
    }

    #[test]
    fn render_svg_vertical_default_matches_render_svg() {
        // The render_svg() wrapper must produce byte-identical output to an
        // explicit Vertical + default-string-order call. Any drift here means
        // some existing caller would see a behaviour change.
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: vec![0, 3, 2, 0, 1, 0],
        };
        let via_wrapper = render_svg(&data);
        let explicit = render_svg_with_orientation(&data, Orientation::Vertical);
        assert_eq!(via_wrapper, explicit);
    }

    #[test]
    fn horizontal_emits_horizontal_class_marker() {
        let svg = horizontal_am_svg();
        assert!(
            svg.contains("class=\"chord-diagram chord-diagram-horizontal\""),
            "expected horizontal-mode class marker; got: {svg}"
        );
    }

    #[test]
    fn grid_lines_are_filled_rects_widened_for_clean_corners() {
        // The grid is drawn as filled `<rect>`s (not stroked `<line>`s) so
        // perpendicular edges union without the butt-cap notch a stroke leaves
        // at a right-angle corner. The horizontal bars (nut + frets) are
        // widened by `line_stroke` (half at each end) to span the full grid
        // width and cover the outer strings' corners; the strings keep the
        // exact grid height. Regression guard for the corner fix.
        //
        // open_c is 6 strings / 5 frets / base_fret 1, so grid_w = 50 and
        // grid_h = 60; widened bars span 50 + line_stroke(1) = 51 with their
        // left edge at left_margin - line_stroke/2 = 17.5.
        let svg = render_svg_with_orientation(&open_c(), Orientation::Vertical);
        // Nut: widened to 51, thick (height = nut_stroke = 3), top at 25.5.
        assert!(
            svg.contains("<rect x=\"17.5\" y=\"25.5\" width=\"51\" height=\"3\" fill=\"black\"/>"),
            "nut should be a 51-wide filled rect covering both outer corners; got: {svg}"
        );
        // Fret line: widened to grid_w + line_stroke = 51, 1 tall.
        assert!(
            svg.contains("width=\"51\" height=\"1\" fill=\"black\""),
            "fret lines should be widened to grid_w + line_stroke = 51; got: {svg}"
        );
        // String: exact grid height (60), 1 wide — NOT widened.
        assert!(
            svg.contains("width=\"1\" height=\"60\" fill=\"black\""),
            "strings should be 1-wide rects at the exact grid height 60; got: {svg}"
        );
        // The only remaining stroked `<line>`s are the diagonal muted-string
        // markers (open_c mutes the low string), never the axis-aligned grid.
        for line in svg.lines().filter(|l| l.contains("<line")) {
            assert!(
                line.contains("class=\"muted-string\""),
                "the only <line> elements should be muted-string markers; got: {line}"
            );
        }
    }

    #[test]
    fn horizontal_open_position_has_nut_as_vertical_line() {
        // base_fret == 1 ⇒ the nut is the leftmost vertical bar, drawn as a
        // filled rect `nut_stroke` (3) wide. It is centred on x=LEFT_MARGIN
        // (18), so its left edge sits at 18 - 3/2 = 16.5, and it is
        // lengthened by line_stroke/2 at each end (y starts at the horizontal
        // title margin 18.5 - 0.5 = 18). `width="3"` is unique to the nut
        // among the grid rects.
        let svg = horizontal_am_svg();
        assert!(
            svg.contains("<rect x=\"16.5\" y=\"18\" width=\"3\""),
            "expected vertical nut rect centred at LEFT_MARGIN / top_margin_horizontal; got: {svg}"
        );
    }

    #[test]
    fn horizontal_no_nut_line_when_high_position_axis_carries_base_fret() {
        // base_fret > 1 ⇒ no thick nut line; the fret-number axis labels all
        // visible cells, so the base fret (7 here) appears as the first axis
        // label below the grid — not as a standalone label above the first
        // fret cell.
        let data = DiagramData {
            name: "Bm".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 7,
            frets: vec![-1, 1, 3, 3, 2, 1],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        assert!(
            svg.contains(">7</text>"),
            "expected axis label 7 for the first fret cell; got: {svg}"
        );
        // No thick nut bar when starting above fret 1 (`width="3"` is
        // unique to the nut rect among the grid rects).
        assert!(!svg.contains("width=\"3\""));
    }

    #[test]
    fn horizontal_open_and_muted_markers_sit_left_of_nut() {
        // Open / muted markers are centred at x = LEFT_MARGIN - 7 = 11 in
        // horizontal mode (the analogue of the vertical mode's y = nut_y - 7
        // placement above the nut).
        let svg = horizontal_am_svg();
        // Muted 6th string: crossing strokes centred on x=11, so the lines
        // span x1 = 11 - open_radius(4) = 7 to x2 = 15, tagged muted-string.
        assert!(
            svg.contains("x1=\"7\" y1=") && svg.contains("class=\"muted-string\""),
            "expected muted-string crossing strokes centred at x=11; got: {svg}"
        );
        // Open-string circle at cx=11.
        assert!(
            svg.contains("<circle cx=\"11\""),
            "expected open-string circle at cx=11; got: {svg}"
        );
    }

    #[test]
    fn horizontal_reader_view_places_high_string_on_top() {
        // Reader-view (the only horizontal layout): in ChordPro's low-to-high
        // `frets` ordering, index 5 (high E for guitar) sits on row 0 (top).
        // For Am the open 1st string (i=5, fret=0) produces an open-circle on
        // the top row at y = top_margin_horizontal = 18.5.
        let svg = horizontal_am_svg();
        assert!(
            svg.contains("<circle cx=\"11\" cy=\"18.5\""),
            "expected open marker for high E on top row (cy=18.5); got: {svg}"
        );
    }

    #[test]
    fn horizontal_title_band_is_tighter_than_the_vertical_top_margin() {
        // The horizontal layout draws the open/muted glyphs in the LEFT gutter,
        // not above the nut, so its title band only has to clear the chord name.
        // The grid therefore starts at the dedicated `top_margin_horizontal`
        // (18.5 regular), strictly tighter than the vertical `TOP_MARGIN` (27),
        // which additionally budgets for the above-nut glyph row.
        //
        // Regression guard: the horizontal renderer used to reuse the vertical
        // `top_margin`, leaving a tall empty strip between the chord name and
        // the fretboard. The high-pitch open marker on the top row is drawn at
        // `cy = top_margin`, so it pins the grid top directly.
        let svg = horizontal_am_svg();
        let top_open_cy = svg
            .lines()
            .filter(|l| l.contains("<circle") && l.contains("fill=\"none\""))
            .filter_map(|l| {
                let i = l.find("cy=\"")? + 4;
                let j = l[i..].find('"')?;
                l[i..i + j].parse::<f32>().ok()
            })
            .fold(f32::INFINITY, f32::min);
        assert_eq!(
            top_open_cy, 18.5,
            "horizontal grid top should sit at top_margin_horizontal (18.5); got: {svg}"
        );
        assert!(
            top_open_cy < TOP_MARGIN,
            "horizontal title band ({top_open_cy}) must be tighter than the \
             vertical TOP_MARGIN ({TOP_MARGIN})"
        );
    }

    #[test]
    fn horizontal_position_marker_at_centre_row_when_visible() {
        // A C chord at the nut (base_fret = 1, 5 visible frets) shows the
        // fret-3 and fret-5 inlay dots — same as the vertical renderer. The
        // horizontal-mode dots sit at the **centre row** (cy = center_y).
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        let count = svg.matches("class=\"position-marker\"").count();
        // Inlay frets in [1..=5] for guitar = 3 and 5 → 2 markers (same as
        // the vertical-mode count; just placed along the horizontal axis).
        assert_eq!(count, 2);
    }

    #[test]
    fn horizontal_twelfth_fret_double_dot_splits_vertically() {
        // The 12-fret octave inlay must render as TWO dots split along the
        // **vertical** axis in horizontal mode (the geometric mirror of the
        // vertical renderer's horizontal split via cx ± CELL_W * 0.55).
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 9, // visible frets 9..=13 include 12
            frets: vec![-1; 6],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        let count = svg.matches("class=\"position-marker\"").count();
        // Visible inlay frets: 9 (single) + 12 (double) = 3 dots.
        assert_eq!(
            count, 3,
            "expected 1 single + 2 (double at 12); got svg: {svg}"
        );
        // The two octave dots must share an x-coordinate (vertical split)
        // and differ only in y. Look for two dots with the same cx and the
        // characteristic ± string_pitch * 0.55 offset from the centre row.
        // For 6-string guitar in horizontal mode the string axis uses
        // string_pitch = CELL_W = 10:
        //   grid_h = (6 - 1) * 10 = 50; center_y = top_margin_horizontal + 25
        //   = 43.5; 10 * 0.55 = 5.5; so cy1 = 38, cy2 = 49.
        assert!(
            svg.contains("cy=\"38\"") && svg.contains("cy=\"49\""),
            "expected 12-fret double dot at cy=38 / cy=49; got: {svg}"
        );
    }

    #[test]
    fn horizontal_render_ascii_unchanged_across_orientations() {
        // render_ascii has no orientation knob — assert the rustdoc claim
        // ("Orientation has no effect on this output") with byte identity.
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let ascii = render_ascii(&data);
        assert_eq!(ascii, "Am\nx o 2 2 1 o");
    }

    #[test]
    fn horizontal_invalid_strings_returns_empty_like_vertical() {
        // The bounds-check at the top of render_svg_with_orientation must
        // fire for both orientations equally; horizontal mode does not bypass
        // it.
        let data = DiagramData {
            name: "X".to_string(),
            display_name: None,
            strings: 1, // below MIN_STRINGS
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0],
            fingers: vec![],
        };
        assert!(render_svg_with_orientation(&data, Orientation::Horizontal).is_empty());
    }

    #[test]
    fn orientation_default_is_vertical() {
        // The Default for Orientation must stay Vertical so legacy call
        // sites that pass `Orientation::default()` keep their existing
        // behaviour.
        assert_eq!(Orientation::default(), Orientation::Vertical);
    }

    #[test]
    fn horizontal_renderer_honours_display_name_override() {
        // Sister test to `test_render_svg_with_display_name` (vertical).
        // Catches a future refactor that hardcodes `data.name` instead
        // of `data.title()` in the horizontal path.
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: Some("A minor".to_string()),
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        assert!(svg.contains("A minor"));
        assert!(!svg.contains(">Am<"));
    }

    #[test]
    fn horizontal_ukulele_twelfth_fret_double_dot() {
        // Sister to `horizontal_twelfth_fret_double_dot_splits_vertically`
        // for ukulele (4 strings; inlay frets are 3, 5, 7, 10, 12, 15 per
        // `position_marker_frets`). Catches future regressions where the
        // 4-string horizontal path silently loses the double-dot.
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 4,
            frets_shown: 5,
            base_fret: 9, // visible frets 9..=13 include 10 and 12
            frets: vec![-1, -1, -1, -1],
            fingers: vec![],
        };
        let svg = render_svg_with_orientation(&data, Orientation::Horizontal);
        let count = svg.matches("class=\"position-marker\"").count();
        // Visible inlay frets: 10 (single) + 12 (double) = 3 dots.
        assert_eq!(
            count, 3,
            "expected 1 single + 2 (double at 12); got svg: {svg}"
        );
        // For 4-string ukulele in horizontal mode: string_pitch = CELL_W = 10,
        //   grid_h = (4 - 1) * 10 = 30; center_y = top_margin_horizontal + 15
        //   = 33.5; 10 * 0.55 = 5.5; so cy1 = 28, cy2 = 39.
        assert!(
            svg.contains("cy=\"28\"") && svg.contains("cy=\"39\""),
            "expected 12-fret double dot at cy=28 / cy=39; got: {svg}",
        );
    }

    #[test]
    fn render_svg_default_byte_identical_across_chord_shapes() {
        // Stronger backward-compat than the single-chord
        // `render_svg_vertical_default_matches_render_svg` — exercises
        // the muted-X, open-O, and base_fret > 1 label code paths so a
        // future refactor of `render_svg_vertical_inner` cannot silently
        // change any of them without failing.
        let shapes = [
            // Open-position C with fingers.
            DiagramData {
                name: "C".to_string(),
                display_name: None,
                strings: 6,
                frets_shown: 5,
                base_fret: 1,
                frets: vec![-1, 3, 2, 0, 1, 0],
                fingers: vec![0, 3, 2, 0, 1, 0],
            },
            // All-muted (exercises only the X-glyph path).
            DiagramData {
                name: "X".to_string(),
                display_name: None,
                strings: 6,
                frets_shown: 5,
                base_fret: 1,
                frets: vec![-1; 6],
                fingers: vec![],
            },
            // All-open (exercises only the open-circle path).
            DiagramData {
                name: "Open".to_string(),
                display_name: None,
                strings: 6,
                frets_shown: 5,
                base_fret: 1,
                frets: vec![0; 6],
                fingers: vec![],
            },
            // Barre at base_fret > 1 (exercises the bare-fret label path).
            DiagramData {
                name: "Bm".to_string(),
                display_name: None,
                strings: 6,
                frets_shown: 5,
                base_fret: 7,
                frets: vec![-1, 1, 3, 3, 2, 1],
                fingers: vec![],
            },
            // Ukulele (exercises the 4-string branch).
            DiagramData {
                name: "C".to_string(),
                display_name: None,
                strings: 4,
                frets_shown: 5,
                base_fret: 1,
                frets: vec![0, 0, 0, 3],
                fingers: vec![],
            },
        ];
        for data in &shapes {
            let via_wrapper = render_svg(data);
            let explicit = render_svg_with_orientation(data, Orientation::Vertical);
            assert_eq!(
                via_wrapper, explicit,
                "render_svg() drifted from explicit Vertical for shape {:?}",
                data.name,
            );
        }
    }

    #[test]
    fn horizontal_aspect_is_wider_than_tall_vertical_is_taller_than_wide() {
        // The horizontal renderer must use the SVG's wider dimension for
        // the fret axis (otherwise the fretboard reads as a vertical
        // diagram with its labels rearranged rather than a genuinely
        // horizontal layout). Conversely, vertical must stay tall. The
        // explicit `width` / `height` attributes pin the contract — a
        // future change to the pitch constants that breaks the
        // proportion will fail this test before any visual check.
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let extract = |svg: &str, attr: &str| -> f32 {
            let needle = format!("{attr}=\"");
            let i = svg.find(&needle).unwrap() + needle.len();
            let j = svg[i..].find('"').unwrap();
            svg[i..i + j].parse().unwrap()
        };

        let vertical = render_svg_with_orientation(&data, Orientation::Vertical);
        let v_w = extract(&vertical, "width");
        let v_h = extract(&vertical, "height");
        assert!(
            v_h > v_w,
            "vertical SVG must be taller than wide (got width={v_w}, height={v_h})",
        );

        let horizontal = render_svg_with_orientation(&data, Orientation::Horizontal);
        let h_w = extract(&horizontal, "width");
        let h_h = extract(&horizontal, "height");
        assert!(
            h_w > h_h,
            "horizontal SVG must be wider than tall (got width={h_w}, height={h_h})",
        );
    }

    // -----------------------------------------------------------------------
    // Resolver-edge cases (#2572) — bound the to_ascii_lowercase
    // allocation and reject empty strings.
    // -----------------------------------------------------------------------

    #[test]
    fn resolve_orientation_rejects_oversized_input() {
        // A multi-kilobyte string must not pay the to_ascii_lowercase
        // cost; the resolver falls back to vertical without allocating
        // the full buffer.
        let big = "a".repeat(MAX_RESOLVER_INPUT_LEN + 1);
        assert_eq!(resolve_orientation(Some(&big)), Orientation::Vertical);
        assert_eq!(try_parse_orientation_value(Some(&big)), None);
    }

    #[test]
    fn resolve_orientation_accepts_input_at_length_cap() {
        // Boundary check: exactly MAX_RESOLVER_INPUT_LEN bytes is allowed.
        let at_cap = "a".repeat(MAX_RESOLVER_INPUT_LEN);
        assert_eq!(try_parse_orientation_value(Some(&at_cap)), None);
        // "horizontal" (10 bytes) is well under the cap and still parses.
        assert_eq!(
            try_parse_orientation_value(Some("horizontal")),
            Some(OrientationKind::Horizontal),
        );
    }

    #[test]
    fn resolve_orientation_empty_string_is_default() {
        assert_eq!(resolve_orientation(Some("")), Orientation::Vertical);
        assert_eq!(try_parse_orientation_value(Some("")), None);
    }

    // -----------------------------------------------------------------------
    // DiagramsMode resolver edge cases (finding #5a)
    // -----------------------------------------------------------------------

    #[test]
    fn resolve_diagrams_mode_rejects_oversized_input() {
        let big = "a".repeat(MAX_RESOLVER_INPUT_LEN + 1);
        assert_eq!(try_parse_diagrams_mode(Some(&big)), None);
        assert_eq!(resolve_diagrams_mode(Some(&big)), DiagramsMode::Section);
    }

    #[test]
    fn resolve_diagrams_mode_empty_string_falls_back_to_section() {
        assert_eq!(try_parse_diagrams_mode(Some("")), None);
        assert_eq!(resolve_diagrams_mode(Some("")), DiagramsMode::Section);
    }

    // -----------------------------------------------------------------------
    // Compact diagram class coverage in the CORE crate (finding #5b)
    // -----------------------------------------------------------------------

    #[test]
    fn compact_vertical_guitar_carries_compact_class_not_horizontal() {
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let svg = render_svg_with_options(&data, Orientation::Vertical, DiagramSize::Compact);
        assert!(
            svg.contains("chord-diagram-compact"),
            "compact vertical guitar must carry chord-diagram-compact class; got: {svg}"
        );
        assert!(
            !svg.contains("chord-diagram-horizontal"),
            "compact vertical must not carry horizontal class; got: {svg}"
        );
    }

    #[test]
    fn compact_ukulele_carries_compact_class() {
        let data = DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 4,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![0, 0, 0, 3],
            fingers: vec![],
        };
        let svg = render_svg_with_options(&data, Orientation::Vertical, DiagramSize::Compact);
        assert!(
            svg.contains("chord-diagram-compact"),
            "compact ukulele (4-string) must carry chord-diagram-compact class; got: {svg}"
        );
    }

    #[test]
    fn compact_keyboard_carries_compact_class() {
        let v = KeyboardVoicing {
            name: "C".to_string(),
            display_name: None,
            keys: vec![60, 64, 67],
            root_key: 60,
        };
        let svg = render_keyboard_svg_with_size(&v, DiagramSize::Compact);
        assert!(
            svg.contains("keyboard-diagram-compact"),
            "compact keyboard must carry keyboard-diagram-compact class; got: {svg}"
        );
    }

    #[test]
    fn render_svg_with_options_regular_vertical_byte_identical_to_with_orientation() {
        // Back-compat pin: render_svg_with_options(data, Vertical, Regular)
        // must be byte-identical to render_svg_with_orientation(data, Vertical).
        let data = DiagramData {
            name: "Am".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 0, 2, 2, 1, 0],
            fingers: vec![],
        };
        let via_with_orientation = render_svg_with_orientation(&data, Orientation::Vertical);
        let via_with_options =
            render_svg_with_options(&data, Orientation::Vertical, DiagramSize::Regular);
        assert_eq!(
            via_with_orientation, via_with_options,
            "render_svg_with_options(Vertical, Regular) must be byte-identical to \
             render_svg_with_orientation(Vertical)"
        );
    }

    // -----------------------------------------------------------------------
    // Fret-number axis (#2602, #2616) — every visible fret CELL is labelled
    // with the absolute fret number a finger presses there (`base_fret - 1 + j`
    // for cell `j ∈ 1..=frets_shown`), centred on the cell, across both
    // orientations. The open/nut position carries no number.
    // -----------------------------------------------------------------------

    fn open_c() -> DiagramData {
        DiagramData {
            name: "C".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 1,
            frets: vec![-1, 3, 2, 0, 1, 0],
            fingers: vec![],
        }
    }

    #[test]
    fn fret_number_axis_vertical_open_position_labels_press_positions() {
        // base_fret == 1 with 5 visible frets → the five fret CELLS are
        // labelled 1..=5 (press positions). The open/nut carries no number, so
        // there is no `0` and exactly `frets_shown` labels.
        let svg = render_svg_with_orientation(&open_c(), Orientation::Vertical);
        let count = svg.matches("class=\"fret-number\"").count();
        assert_eq!(count, 5, "expected 5 fret-cell labels (1..=5); got: {svg}");
        assert!(
            !svg.contains("class=\"fret-number\">0</text>"),
            "open/nut position must not be labelled 0; got: {svg}"
        );
        for n in 1..=5 {
            assert!(
                svg.contains(&format!("class=\"fret-number\">{n}</text>")),
                "expected fret-number label {n}; got: {svg}"
            );
        }
    }

    #[test]
    fn fret_number_axis_horizontal_open_position_sits_below_grid() {
        // Horizontal axis runs along the bottom of the grid, one label centred
        // in each fret cell (middle-anchored). The open/nut column carries no
        // number.
        let svg = render_svg_with_orientation(&open_c(), Orientation::Horizontal);
        let count = svg.matches("class=\"fret-number\"").count();
        assert_eq!(count, 5, "expected 5 fret-cell labels (1..=5); got: {svg}");
        // The first cell's label (1) is centred at x = LEFT_MARGIN + fret_pitch/2
        // = 18 + 7 = 25, with baseline y = top_margin_horizontal + grid_h +
        // fret_label_font = 18.5 + 50 + 10 = 78.5.
        assert!(
            svg.contains(
                "<text x=\"25\" y=\"78.5\" text-anchor=\"middle\" \
                 font-family=\"sans-serif\" font-size=\"10\" class=\"fret-number\">1</text>"
            ),
            "expected first-cell label 1 centred at x=25 y=78.5; got: {svg}"
        );
    }

    #[test]
    fn fret_number_axis_offset_by_base_fret() {
        // A barre window starting at base_fret 7 labels the frets its CELLS
        // span (the press positions 7..=11) — there is no `6` (that would be
        // the wire behind the window, not a press position). The single legacy
        // base-fret label is gone — the axis subsumes it — so `7` appears
        // exactly once.
        let data = DiagramData {
            name: "Bm".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 7,
            frets: vec![-1, 1, 3, 3, 2, 1],
            fingers: vec![],
        };
        for orientation in [Orientation::Vertical, Orientation::Horizontal] {
            let svg = render_svg_with_orientation(&data, orientation);
            for n in 7..=11 {
                assert!(
                    svg.contains(&format!("class=\"fret-number\">{n}</text>")),
                    "expected fret-number label {n} for {orientation:?}; got: {svg}"
                );
            }
            assert!(
                !svg.contains("class=\"fret-number\">6</text>"),
                "the wire behind the window (6) is not a press position for \
                 {orientation:?}; got: {svg}"
            );
            assert_eq!(
                svg.matches("class=\"fret-number\">7</text>").count(),
                1,
                "base-fret 7 must be labelled exactly once for {orientation:?}; got: {svg}"
            );
        }
    }

    #[test]
    fn compact_diagrams_show_press_position_axis_with_smaller_font() {
        // Inline / hover (compact) diagrams show the same per-cell
        // press-position fret numbers as the regular size (#2618), drawn with
        // the smaller compact `fret_label_font` (6) so they fit the narrow
        // inline layout. The legacy single base-fret label is gone — the axis
        // covers it — and a 2-digit label (base_fret 7 → cells 7..=11) must
        // still render.
        let data = DiagramData {
            name: "Bm".to_string(),
            display_name: None,
            strings: 6,
            frets_shown: 5,
            base_fret: 7,
            frets: vec![-1, 1, 3, 3, 2, 1],
            fingers: vec![],
        };
        for orientation in [Orientation::Vertical, Orientation::Horizontal] {
            let svg = render_svg_with_options(&data, orientation, DiagramSize::Compact);
            assert_eq!(
                svg.matches("class=\"fret-number\"").count(),
                5,
                "compact must draw the per-cell axis (cells 7..=11) for {orientation:?}; got: {svg}"
            );
            for n in 7..=11 {
                assert!(
                    svg.contains(&format!("class=\"fret-number\">{n}</text>")),
                    "compact must label cell {n} for {orientation:?}; got: {svg}"
                );
            }
            assert!(
                svg.contains("font-size=\"6\" class=\"fret-number\""),
                "compact axis must use the smaller fret_label_font (6); got: {svg}"
            );
        }
    }

    #[test]
    fn fret_number_axis_does_not_grow_the_bounding_box() {
        // The axis is laid out inside the existing margins / bottom padding,
        // so adding it must not change either SVG's width or height. These
        // are the regular-layout dimensions for a 6-string, 5-fret diagram
        // (vertical 73x87, horizontal 93x80.5 — horizontal uses the tighter
        // top_margin_horizontal since its open/muted glyphs sit in the left
        // gutter, not above the grid).
        let extract = |svg: &str, attr: &str| -> f32 {
            let needle = format!("{attr}=\"");
            let i = svg.find(&needle).unwrap() + needle.len();
            let j = svg[i..].find('"').unwrap();
            svg[i..i + j].parse().unwrap()
        };
        // Every fret-number label's baseline y must fall inside the declared
        // height, so a future margin/font tweak that pushes a label past the
        // frame fails here rather than only being caught by eye.
        let label_ys = |svg: &str| -> Vec<f32> {
            svg.lines()
                .filter(|l| l.contains("class=\"fret-number\""))
                .map(|l| {
                    let needle = "y=\"";
                    let i = l.find(needle).unwrap() + needle.len();
                    let j = l[i..].find('"').unwrap();
                    l[i..i + j].parse().unwrap()
                })
                .collect()
        };
        let data = open_c();
        let v = render_svg_with_orientation(&data, Orientation::Vertical);
        assert_eq!(extract(&v, "width"), 73.0);
        assert_eq!(extract(&v, "height"), 87.0);
        let v_ys = label_ys(&v);
        assert!(
            v_ys.iter().all(|&y| y <= 87.0),
            "vertical fret-number labels overflow the frame: {v_ys:?}"
        );
        let h = render_svg_with_orientation(&data, Orientation::Horizontal);
        assert_eq!(extract(&h, "width"), 93.0);
        assert_eq!(extract(&h, "height"), 80.5);
        let h_ys = label_ys(&h);
        assert!(
            h_ys.iter().all(|&y| y <= 80.5),
            "horizontal fret-number labels overflow the frame: {h_ys:?}"
        );
        // Compact size: left_margin widened from 9 → 11 to fit 2-digit labels.
        // Verify the compact bounding box is as expected and that every
        // fret-number label baseline stays inside the declared frame.
        let cv = render_svg_with_options(&data, Orientation::Vertical, DiagramSize::Compact);
        assert_eq!(extract(&cv, "width"), 57.0);
        assert_eq!(extract(&cv, "height"), 77.0);
        let cv_ys = label_ys(&cv);
        assert!(
            cv_ys.iter().all(|&y| y <= 77.0),
            "compact vertical fret-number labels overflow the frame: {cv_ys:?}"
        );
        let ch = render_svg_with_options(&data, Orientation::Horizontal, DiagramSize::Compact);
        assert_eq!(extract(&ch, "width"), 67.0);
        assert_eq!(extract(&ch, "height"), 56.5);
        let ch_ys = label_ys(&ch);
        assert!(
            ch_ys.iter().all(|&y| y <= 56.5),
            "compact horizontal fret-number labels overflow the frame: {ch_ys:?}"
        );
    }

    #[test]
    fn render_rejects_out_of_range_base_fret() {
        // `base_fret` is a public field, so a direct caller can supply a
        // value the parser would have clamped. `base_fret == 0` would make
        // the axis emit a `-1` label; an over-MAX value an absurd one. Both
        // must be rejected (empty string) like out-of-range strings /
        // frets_shown, in both orientations and both sizes.
        for bad in [0, MAX_BASE_FRET + 1] {
            let data = DiagramData {
                name: "X".to_string(),
                display_name: None,
                strings: 6,
                frets_shown: 5,
                base_fret: bad,
                frets: vec![-1, 0, 2, 2, 1, 0],
                fingers: vec![],
            };
            for orientation in [Orientation::Vertical, Orientation::Horizontal] {
                for size in [DiagramSize::Regular, DiagramSize::Compact] {
                    assert!(
                        render_svg_with_options(&data, orientation, size).is_empty(),
                        "base_fret={bad} must render empty for {orientation:?}/{size:?}"
                    );
                }
            }
        }
    }
}
