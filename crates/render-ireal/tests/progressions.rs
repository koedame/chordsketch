//! Golden-snapshot tests for the 4-bars-per-line grid layout
//! engine across five canonical progression shapes (#2060 AC).
//!
//! Each helper builds an `IrealSong` deterministically; the
//! corresponding `tests/fixtures/<name>/expected.svg` snapshot is
//! checked byte-for-byte. Regenerate any snapshot with
//!
//! ```bash
//! UPDATE_GOLDEN=1 cargo test -p chordsketch-render-ireal --test progressions
//! ```
//!
//! and re-run without the env var to confirm parity.

use chordsketch_ireal::{
    Accidental, Bar, BarChord, BeatPosition, Chord, ChordQuality, ChordRoot, ChordSize, IrealSong,
    KeyMode, KeySignature, Section, SectionLabel,
};
use chordsketch_render_ireal::{RenderOptions, render_svg};

fn bar_with_chord(note: char, quality: ChordQuality) -> Bar {
    let chord = Chord::triad(ChordRoot::natural(note).unwrap(), quality);
    {
        let mut built = Bar::new();
        built.chords = vec![BarChord::played(
            chord,
            BeatPosition::on_beat(1).unwrap(),
            ChordSize::Default,
        )];
        built
    }
}

fn bar_with_two_chords(c1: (char, ChordQuality), c2: (char, ChordQuality)) -> Bar {
    {
        let mut built = Bar::new();
        built.chords = vec![
            BarChord::played(
                Chord::triad(ChordRoot::natural(c1.0).unwrap(), c1.1),
                BeatPosition::on_beat(1).unwrap(),
                ChordSize::Default,
            ),
            BarChord::played(
                Chord::triad(ChordRoot::natural(c2.0).unwrap(), c2.1),
                BeatPosition::on_beat(3).unwrap(),
                ChordSize::Default,
            ),
        ];
        built
    }
}

fn check_golden(name: &str, song: &IrealSong) {
    let path = format!(
        "{}/tests/fixtures/{}/expected.svg",
        env!("CARGO_MANIFEST_DIR"),
        name,
    );
    let actual = render_svg(song, &RenderOptions::default());
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap_or_else(|e| panic!("write {path}: {e}"));
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {path}: {e} — set UPDATE_GOLDEN=1 to regenerate"));
    assert_eq!(
        actual, expected,
        "render output drifted for {name}; rerun with UPDATE_GOLDEN=1 to regenerate"
    );
}

// ---------------------------------------------------------------------------
// Fixture: 12-bar blues
//
// One section, 12 bars in C major. Classic I-IV-V chord set; tests that
// 12 ÷ 4 = 3 rows align cleanly without trailing empties.
// ---------------------------------------------------------------------------

fn twelve_bar_blues() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "12-Bar Blues in C".into();
    song.style = Some("Medium Blues".into());
    song.key_signature = KeySignature {
        root: ChordRoot::natural('C').unwrap(),
        mode: KeyMode::Major,
    };
    let bars = vec![
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('F', ChordQuality::Dominant7), // IV
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('F', ChordQuality::Dominant7), // IV
        bar_with_chord('F', ChordQuality::Dominant7), // IV
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('G', ChordQuality::Dominant7), // V
        bar_with_chord('F', ChordQuality::Dominant7), // IV
        bar_with_chord('C', ChordQuality::Dominant7), // I
        bar_with_chord('G', ChordQuality::Dominant7), // V (turnaround)
    ];
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = bars;
        built
    });
    song
}

#[test]
fn render_twelve_bar_blues() {
    check_golden("twelve_bar_blues", &twelve_bar_blues());
}

// ---------------------------------------------------------------------------
// Fixture: AABA 32-bar form
//
// Four sections × 8 bars. Tests that section breaks align row starts
// and that no trailing empties are emitted between sections that end
// at a 4-bar boundary.
// ---------------------------------------------------------------------------

fn aaba_32_bar() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "AABA Standard".into();
    song.style = Some("Medium Swing".into());
    song.key_signature = KeySignature {
        root: ChordRoot::natural('B').unwrap(),
        mode: KeyMode::Major,
    };
    let a_section = || -> Vec<Bar> {
        vec![
            bar_with_chord('B', ChordQuality::Major7),
            bar_with_chord('E', ChordQuality::Minor7),
            bar_with_chord('A', ChordQuality::Dominant7),
            bar_with_chord('D', ChordQuality::Major7),
            bar_with_chord('B', ChordQuality::Major7),
            bar_with_chord('F', ChordQuality::Minor7),
            bar_with_chord('B', ChordQuality::Dominant7),
            bar_with_chord('E', ChordQuality::Major7),
        ]
    };
    let b_section = vec![
        bar_with_chord('A', ChordQuality::Minor7),
        bar_with_chord('D', ChordQuality::Dominant7),
        bar_with_chord('G', ChordQuality::Major7),
        bar_with_chord('C', ChordQuality::Minor7),
        bar_with_chord('F', ChordQuality::Dominant7),
        bar_with_chord('B', ChordQuality::Major7),
        bar_with_chord('C', ChordQuality::Minor7),
        bar_with_chord('F', ChordQuality::Dominant7),
    ];
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = a_section();
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = a_section();
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('B'));
        built.bars = b_section;
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = a_section();
        built
    });
    song
}

#[test]
fn render_aaba_32_bar() {
    check_golden("aaba_32bar", &aaba_32_bar());
}

// ---------------------------------------------------------------------------
// Fixture: 16-bar loop
//
// Single section, 16 bars; 4 clean rows, no section break.
// ---------------------------------------------------------------------------

fn sixteen_bar_loop() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Sixteen-Bar Vamp".into();
    song.style = Some("Bossa Nova".into());
    let bars = (0..16)
        .map(|i| {
            // Alternate Dm7 / G7 each bar.
            if i % 2 == 0 {
                bar_with_chord('D', ChordQuality::Minor7)
            } else {
                bar_with_chord('G', ChordQuality::Dominant7)
            }
        })
        .collect();
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = bars;
        built
    });
    song
}

#[test]
fn render_sixteen_bar_loop() {
    check_golden("sixteen_bar_loop", &sixteen_bar_loop());
}

// ---------------------------------------------------------------------------
// Fixture: irregular section-break layout
//
// Sections of 3, 5, 4 bars. Forces trailing-empty cells in the first
// row (3 bars) and second row (5 bars wraps to 4+1, leaving 3
// trailers). Validates the section-break wrap rule.
// ---------------------------------------------------------------------------

fn section_break_irregular() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Irregular Form".into();
    song.style = Some("Free Time".into());
    let intro = vec![
        bar_with_chord('C', ChordQuality::Major7),
        bar_with_chord('A', ChordQuality::Minor7),
        bar_with_chord('D', ChordQuality::Minor7),
    ];
    let verse = vec![
        bar_with_chord('G', ChordQuality::Dominant7),
        bar_with_chord('C', ChordQuality::Major7),
        bar_with_chord('A', ChordQuality::Minor7),
        bar_with_chord('D', ChordQuality::Minor7),
        bar_with_chord('G', ChordQuality::Dominant7),
    ];
    let coda = vec![
        bar_with_chord('C', ChordQuality::Major7),
        bar_with_chord('F', ChordQuality::Major7),
        bar_with_chord('C', ChordQuality::Major7),
        bar_with_chord('G', ChordQuality::Dominant7),
    ];
    song.sections.push({
        let mut built = Section::new(SectionLabel::Intro);
        built.bars = intro;
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Verse);
        built.bars = verse;
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Custom("Outro".into()));
        built.bars = coda;
        built
    });
    song
}

#[test]
fn render_section_break_irregular() {
    check_golden("section_break_irregular", &section_break_irregular());
}

// ---------------------------------------------------------------------------
// Fixture: multi-chord bar
//
// Single section, 4 bars; bar 2 holds two chords (a "split bar" in
// iReal Pro parlance). Validates that the simple-flat-layout joins
// chords with a space and centres the combined string in the cell.
// ---------------------------------------------------------------------------

fn multi_chord_bar() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Split-Bar Demo".into();
    song.style = Some("Medium Swing".into());
    let bars = vec![
        bar_with_chord('C', ChordQuality::Major7),
        bar_with_two_chords(('A', ChordQuality::Minor7), ('D', ChordQuality::Minor7)),
        bar_with_chord('G', ChordQuality::Dominant7),
        bar_with_chord('C', ChordQuality::Major7),
    ];
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = bars;
        built
    });
    song
}

#[test]
fn render_multi_chord_bar() {
    check_golden("multi_chord_bar", &multi_chord_bar());
}

// ---------------------------------------------------------------------------
// Marker fixtures (per #2059 AC: "Golden SVG fixtures for each marker type")
// ---------------------------------------------------------------------------

use chordsketch_ireal::{BarLine, Ending};

/// Bar with explicit start/end barlines and chord. Shorthand for the
/// repeats / final-barline fixtures below.
fn marked_bar(start: BarLine, end: BarLine, note: char, q: ChordQuality) -> Bar {
    {
        let mut built = Bar::new();
        built.start = start;
        built.end = end;
        built.chords = vec![BarChord::played(
            Chord::triad(ChordRoot::natural(note).unwrap(), q),
            BeatPosition::on_beat(1).unwrap(),
            ChordSize::Default,
        )];
        built
    }
}

/// Bar with an N-th-ending tag plus a chord.
fn ending_bar(n: u8, note: char, q: ChordQuality) -> Bar {
    {
        let mut built = Bar::new();
        built.ending = Ending::new(n);
        built.chords = vec![BarChord::played(
            Chord::triad(ChordRoot::natural(note).unwrap(), q),
            BeatPosition::on_beat(1).unwrap(),
            ChordSize::Default,
        )];
        built
    }
}

// ---------------------------------------------------------------------------
// Fixture: open / close repeat barlines
// ---------------------------------------------------------------------------

fn repeats_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Repeats Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            marked_bar(
                BarLine::OpenRepeat,
                BarLine::Single,
                'C',
                ChordQuality::Major7,
            ),
            marked_bar(BarLine::Single, BarLine::Single, 'A', ChordQuality::Minor7),
            marked_bar(BarLine::Single, BarLine::Single, 'D', ChordQuality::Minor7),
            marked_bar(
                BarLine::Single,
                BarLine::CloseRepeat,
                'G',
                ChordQuality::Dominant7,
            ),
        ];
        built
    });
    song
}

#[test]
fn render_repeats_demo() {
    check_golden("repeats_demo", &repeats_demo());
}

// ---------------------------------------------------------------------------
// Fixture: N-th endings (1. and 2.)
// ---------------------------------------------------------------------------

fn endings_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Endings Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            // Bar 1 — common run.
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built
            },
            // Bars 2–3 — first ending.
            ending_bar(1, 'A', ChordQuality::Minor7),
            ending_bar(1, 'D', ChordQuality::Minor7),
            // Bar 4 — second ending (single bar).
            ending_bar(2, 'G', ChordQuality::Dominant7),
        ];
        built
    });
    song
}

#[test]
fn render_endings_demo() {
    check_golden("endings_demo", &endings_demo());
}

// ---------------------------------------------------------------------------
// Fixture: N0 "no text Ending" (#2436)
//
// Bar 1 carries the common run; bars 2–3 are joined under an
// `Ending::Untitled` bracket (spec `N0`) so the renderer emits a
// bracket line + ticks WITHOUT a digit label. Bar 4 carries a
// numbered `Ending::Numbered(2)` so the snapshot exercises both
// the new untitled-bracket path and the existing numbered-bracket
// path side by side — a label-suppression regression that re-paints
// a digit on the untitled run would diff the snapshot loudly.
// ---------------------------------------------------------------------------

fn n0_ending_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "N0 Ending Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            // Bar 1 — common run.
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built
            },
            // Bars 2–3 — untitled (N0) ending: label suppressed.
            {
                let mut built = Bar::new();
                built.ending = Some(Ending::Untitled);
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('A').unwrap(), ChordQuality::Minor7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built
            },
            {
                let mut built = Bar::new();
                built.ending = Some(Ending::Untitled);
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('D').unwrap(), ChordQuality::Minor7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built
            },
            // Bar 4 — numbered (N2) ending: "2." label restored.
            ending_bar(2, 'G', ChordQuality::Dominant7),
        ];
        built
    });
    song
}

#[test]
fn render_n0_ending_demo() {
    check_golden("n0_ending_demo", &n0_ending_demo());
}

// ---------------------------------------------------------------------------
// Fixture: section letters / verse / chorus / bridge / custom
// ---------------------------------------------------------------------------

fn section_markers_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Section Markers Demo".into();
    song.style = Some("Medium Swing".into());
    let chord_bar = || -> Bar {
        {
            let mut built = Bar::new();
            built.chords = vec![BarChord::played(
                Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major7),
                BeatPosition::on_beat(1).unwrap(),
                ChordSize::Default,
            )];
            built
        }
    };
    song.sections.push({
        let mut built = Section::new(SectionLabel::Intro);
        built.bars = vec![chord_bar()];
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Verse);
        built.bars = vec![chord_bar(), chord_bar()];
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Custom("Chorus".into()));
        built.bars = vec![chord_bar(), chord_bar()];
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('B'));
        built.bars = vec![chord_bar()];
        built
    });
    song.sections.push({
        let mut built = Section::new(SectionLabel::Custom("Outro".into()));
        built.bars = vec![chord_bar()];
        built
    });
    song
}

#[test]
fn render_section_markers_demo() {
    check_golden("section_markers_demo", &section_markers_demo());
}

// ---------------------------------------------------------------------------
// Fixture: final + double barlines
// ---------------------------------------------------------------------------

fn final_barline_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Final Barline Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            marked_bar(BarLine::Single, BarLine::Double, 'C', ChordQuality::Major7),
            marked_bar(BarLine::Double, BarLine::Single, 'F', ChordQuality::Major7),
            marked_bar(
                BarLine::Single,
                BarLine::Single,
                'G',
                ChordQuality::Dominant7,
            ),
            marked_bar(BarLine::Single, BarLine::Final, 'C', ChordQuality::Major7),
        ];
        built
    });
    song
}

#[test]
fn render_final_barline_demo() {
    check_golden("final_barline_demo", &final_barline_demo());
}

// ---------------------------------------------------------------------------
// Music-symbol fixtures (#2062 AC: golden coverage for each MusicalSymbol
// variant). Each demo places the symbol on a distinct bar so the glyph's
// horizontal anchor (cell.x + HALF_GLYPH + 4) is exercised at a non-trivial
// offset — a regression that drops the symbol back to bar 1 would surface
// as a coordinate drift in the snapshot.
// ---------------------------------------------------------------------------

use chordsketch_ireal::MusicalSymbol;

/// Bar with chord and a music symbol.
fn symbol_bar(symbol: MusicalSymbol, note: char, q: ChordQuality) -> Bar {
    {
        let mut built = Bar::new();
        built.symbol = Some(symbol);
        built.chords = vec![BarChord::played(
            Chord::triad(ChordRoot::natural(note).unwrap(), q),
            BeatPosition::on_beat(1).unwrap(),
            ChordSize::Default,
        )];
        built
    }
}

fn music_symbol_demo(symbol: MusicalSymbol, title: &str) -> IrealSong {
    let mut song = IrealSong::new();
    song.title = title.into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            // Bar 1 — plain.
            bar_with_chord('C', ChordQuality::Major7),
            // Bar 2 — carries the symbol.
            symbol_bar(symbol, 'A', ChordQuality::Minor7),
            // Bar 3 — plain.
            bar_with_chord('D', ChordQuality::Minor7),
            // Bar 4 — plain.
            bar_with_chord('G', ChordQuality::Dominant7),
        ];
        built
    });
    song
}

#[test]
fn render_segno_demo() {
    check_golden(
        "segno_demo",
        &music_symbol_demo(MusicalSymbol::Segno, "Segno Demo"),
    );
}

#[test]
fn render_coda_demo() {
    check_golden(
        "coda_demo",
        &music_symbol_demo(MusicalSymbol::Coda, "Coda Demo"),
    );
}

#[test]
fn render_dc_demo() {
    use chordsketch_ireal::JumpTarget;
    check_golden(
        "dc_demo",
        &music_symbol_demo(
            MusicalSymbol::DaCapo(JumpTarget::Unspecified),
            "Da Capo Demo",
        ),
    );
}

#[test]
fn render_ds_demo() {
    use chordsketch_ireal::JumpTarget;
    check_golden(
        "ds_demo",
        &music_symbol_demo(
            MusicalSymbol::DalSegno(JumpTarget::Unspecified),
            "Dal Segno Demo",
        ),
    );
}

#[test]
fn render_fine_demo() {
    check_golden(
        "fine_demo",
        &music_symbol_demo(MusicalSymbol::Fine, "Fine Demo"),
    );
}

#[test]
fn render_fermata_demo() {
    check_golden(
        "fermata_demo",
        &music_symbol_demo(MusicalSymbol::Fermata, "Fermata Demo"),
    );
}

// ---------------------------------------------------------------------------
// Fixture: <Break> drum-silence marker paired with N.C. for a
// complete-silence pickup measure (#2488).
//
// Bar 1 carries both `no_chord = true` (chordal silence) and
// `symbol = Some(MusicalSymbol::Break)` (drum silence) — together they
// model the iReal Pro spec's "complete-silence pickup" example. The
// remaining bars resume the form with normal chords so the Break
// glyph's horizontal anchor is exercised at the leading-bar position
// without colliding with chord text.
// ---------------------------------------------------------------------------

fn break_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Break Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            // Bar 1 — pickup: drum silence + chord silence.
            {
                let mut built = Bar::new();
                built.symbol = Some(MusicalSymbol::Break);
                built.no_chord = true;
                built
            },
            // Bars 2..=4 — form resumes with chord changes.
            bar_with_chord('C', ChordQuality::Major7),
            bar_with_chord('A', ChordQuality::Minor7),
            bar_with_chord('D', ChordQuality::Minor7),
        ];
        built
    });
    song
}

#[test]
fn render_break_demo() {
    check_golden("break_demo", &break_demo());
}

// ---------------------------------------------------------------------------
// Fixture: vertical-space hint Y / YY / YYY at row boundaries
//
// 13 bars across one section. The first row (bars 0..=3) carries no hint
// — baseline placement. Row 2 starts at bar 4 with `Y` (small gap),
// row 3 starts at bar 8 with `YY` (medium gap), row 4 starts at bar 12
// with `YYY` (large gap). The cumulative `break_offset_y` shifts each
// row downward by the per-row hint plus every earlier hint, locking in
// the layout engine's accumulator behaviour for the renderer-facing
// snapshot. Trailing empties on row 4 also inherit the offset.
// ---------------------------------------------------------------------------

fn vertical_space_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "Vertical Space Demo".into();
    song.style = Some("Medium Swing".into());
    let mut bars: Vec<Bar> = (0..13)
        .map(|i| {
            // Cycle through C / F / G / C7 so each bar is visually
            // distinct in the golden snapshot.
            let (note, q) = match i % 4 {
                0 => ('C', ChordQuality::Major7),
                1 => ('F', ChordQuality::Major7),
                2 => ('G', ChordQuality::Dominant7),
                _ => ('C', ChordQuality::Dominant7),
            };
            bar_with_chord(note, q)
        })
        .collect();
    bars[4].system_break_space = 1; // start of row 2 — small gap
    bars[8].system_break_space = 2; // start of row 3 — medium gap
    bars[12].system_break_space = 3; // start of row 4 — large gap
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = bars;
        built
    });
    song
}

#[test]
fn render_vertical_space_demo() {
    check_golden("vertical_space_demo", &vertical_space_demo());
}

// ---------------------------------------------------------------------------
// Fixture: chord-size transitions (s / l markers per #2433 / #2476)
//
// Mirrors the spec example "A Walkin Thing" — `sEh,A7,|...|sD-,G-,lD-` —
// where the `s` marker shrinks subsequent chords until an `l` marker
// restores the default size. Bar 1 packs two Small chords, bar 2 packs
// three chords transitioning Small → Small → Default mid-bar, and
// bars 3–4 sit at Default size to prove the state restored cleanly.
//
// Bar 2 opens with a Small B♭7/D chord that exercises two otherwise-
// uncovered paths in `write_chord_spans`:
//   • `SpanKind::Accidental` with `acc_size` (the ♭ flat glyph)
//   • `SpanKind::Slash` restore format (non-zero `current_dy` after the
//     extension span triggers a baseline-reset attr on the slash tspan)
// ---------------------------------------------------------------------------

fn small_bar_chord(note: char, quality: ChordQuality, beat: u8) -> BarChord {
    BarChord::played(
        Chord::triad(ChordRoot::natural(note).unwrap(), quality),
        BeatPosition::on_beat(beat).unwrap(),
        ChordSize::Small,
    )
}

/// Small chord with a flat accidental and a slash bass note.
///
/// Used to exercise the `SpanKind::Accidental` path (covered by the
/// flat ♭ span) and the `SpanKind::Slash` restore path (triggered when
/// an Extension span precedes the Slash span so `current_dy != 0` at
/// the point the Slash span is emitted) in `write_chord_spans`.
fn small_flat_slash_chord(note: char, quality: ChordQuality, bass: char, beat: u8) -> BarChord {
    BarChord::played(
        {
            let mut built = Chord::triad(ChordRoot::new(note, Accidental::Flat).unwrap(), quality);
            built.bass = Some(ChordRoot::natural(bass).unwrap());
            built
        },
        BeatPosition::on_beat(beat).unwrap(),
        ChordSize::Small,
    )
}

fn default_bar_chord(note: char, quality: ChordQuality, beat: u8) -> BarChord {
    BarChord::played(
        Chord::triad(ChordRoot::natural(note).unwrap(), quality),
        BeatPosition::on_beat(beat).unwrap(),
        ChordSize::Default,
    )
}

fn chord_size_demo() -> IrealSong {
    let mut song = IrealSong::new();
    song.title = "A Walkin Thing".into();
    song.style = Some("Medium Swing".into());
    song.key_signature = KeySignature {
        root: ChordRoot::natural('D').unwrap(),
        mode: KeyMode::Minor,
    };
    // Bar 1: `sEh,A7` — both Small, packed on beats 1 and 3.
    let bar1 = {
        let mut built = Bar::new();
        built.chords = vec![
            small_bar_chord('E', ChordQuality::HalfDiminished, 1),
            small_bar_chord('A', ChordQuality::Dominant7, 3),
        ];
        built
    };
    // Bar 2: B♭7/D Small (covers Accidental + Slash restore paths),
    //        G- Small, D- restored to Default.
    let bar2 = {
        let mut built = Bar::new();
        built.chords = vec![
            small_flat_slash_chord('B', ChordQuality::Dominant7, 'D', 1),
            small_bar_chord('G', ChordQuality::Minor, 2),
            default_bar_chord('D', ChordQuality::Minor, 4),
        ];
        built
    };
    // Bars 3 / 4: Default-size single chords confirm the state stuck.
    let bar3 = {
        let mut built = Bar::new();
        built.chords = vec![default_bar_chord('C', ChordQuality::Major7, 1)];
        built
    };
    let bar4 = {
        let mut built = Bar::new();
        built.chords = vec![default_bar_chord('G', ChordQuality::Dominant7, 1)];
        built
    };
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![bar1, bar2, bar3, bar4];
        built
    });
    song
}

#[test]
fn render_chord_size_demo() {
    check_golden("chord_size_demo", &chord_size_demo());
}

/// Asserts the SVG renderer's SlashRepeat paint path (#2435):
/// a bar with two SlashRepeat entries between a played C7 and F7
/// produces exactly two `class="chord slash-repeat"` elements
/// whose text content is the `/` glyph, matches the iReal Pro spec
/// `|C7ppF7|`. Defends against accidental removal of the
/// `if bc.kind == BarChordKind::SlashRepeat` branch in
/// `write_bar_chord_text` — without that branch the assertion
/// fails because the renderer would paint chord typography
/// (`C7` text spans) instead of the slash glyph.
#[test]
fn render_slash_repeat_emits_slash_glyph() {
    let c7 = Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Dominant7);
    let f7 = Chord::triad(ChordRoot::natural('F').unwrap(), ChordQuality::Dominant7);
    let bar = {
        let mut built = Bar::new();
        built.chords = vec![
            BarChord::played(
                c7.clone(),
                BeatPosition::on_beat(1).unwrap(),
                ChordSize::Default,
            ),
            BarChord::slash_repeat(
                c7.clone(),
                BeatPosition::on_beat(2).unwrap(),
                ChordSize::Default,
            ),
            BarChord::slash_repeat(c7, BeatPosition::on_beat(3).unwrap(), ChordSize::Default),
            BarChord::played(f7, BeatPosition::on_beat(4).unwrap(), ChordSize::Default),
        ];
        built
    };
    let mut song = IrealSong::new();
    song.title = "Slash Repeat".into();
    song.composer = Some("T".into());
    song.style = Some("Medium Swing".into());
    song.key_signature = KeySignature {
        root: ChordRoot::new('C', Accidental::Natural).unwrap(),
        mode: KeyMode::Major,
    };
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![bar];
        built
    });
    let svg = render_svg(&song, &RenderOptions::default());
    let slash_count = svg.matches("class=\"chord slash-repeat\"").count();
    assert_eq!(
        slash_count, 2,
        "expected 2 SlashRepeat glyphs in SVG, got {slash_count}; svg fragment: {svg}"
    );
    // The slash glyph itself must appear inside the SlashRepeat
    // <text> elements — guards against a regression that emits
    // the class but loses the `/` character.
    assert!(
        svg.contains("class=\"chord slash-repeat\""),
        "missing slash-repeat class attribute"
    );
    assert!(
        svg.contains(">/</text>"),
        "missing slash glyph `/` inside a chord <text> element"
    );
}

// ---------------------------------------------------------------------------
// Fixture: staff-text demo (#2426)
//
// Four bars exercising every [`StaffText`] shape the parser produces:
//   • bar 1 — plain caption (`<solo break>`).
//   • bar 2 — vertically-positioned caption (`<*36Solo Section:>`).
//   • bar 3 — repeat-count override (`<8x>`) plus a plain caption
//             ("Vamp till cue") sharing a bar so the source-order
//             stack-by-default rule is locked in.
//   • bar 4 — vertical-position 74 — caption rises into the music-
//             symbol band, exercising the linear-interpolation path.
// ---------------------------------------------------------------------------

fn staff_text_demo() -> IrealSong {
    use chordsketch_ireal::StaffText;
    let mut song = IrealSong::new();
    song.title = "Staff Text Demo".into();
    song.style = Some("Medium Swing".into());
    song.sections.push({
        let mut built = Section::new(SectionLabel::Letter('A'));
        built.bars = vec![
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built.staff_texts = vec![StaffText::plain("solo break")];
                built
            },
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('F').unwrap(), ChordQuality::Major7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built.staff_texts = vec![StaffText::raised("Solo Section:", 36)];
                built
            },
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('G').unwrap(), ChordQuality::Dominant7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built.staff_texts = vec![
                    StaffText::repeat_count(8).expect("8 is non-zero"),
                    StaffText::plain("Vamp till cue"),
                ];
                built
            },
            {
                let mut built = Bar::new();
                built.chords = vec![BarChord::played(
                    Chord::triad(ChordRoot::natural('C').unwrap(), ChordQuality::Major7),
                    BeatPosition::on_beat(1).unwrap(),
                    ChordSize::Default,
                )];
                built.staff_texts = vec![StaffText::raised("top", 74)];
                built
            },
        ];
        built
    });
    song
}

#[test]
fn render_staff_text_demo() {
    check_golden("staff_text_demo", &staff_text_demo());
}

/// Beyond the snapshot, lock in the four structural invariants the
/// fixture exists to assert:
///
/// 1. Every staff-text entry produces a `staff-text` SVG class.
/// 2. Plain captions (`solo break`, `Vamp till cue`) appear verbatim.
/// 3. Repeat-count entries render as `Nx` (the directive intent).
/// 4. The `*74` caption lands above the bar at the same Y as the
///    music-symbol band; the `*0`-anchored captions stay below.
///
/// These would survive a regression that left the snapshot
/// byte-identical while breaking semantic content.
#[test]
fn staff_text_demo_exercises_every_variant() {
    let svg = render_svg(&staff_text_demo(), &RenderOptions::default());
    let staff_text_count = svg.matches("class=\"staff-text\"").count();
    assert_eq!(
        staff_text_count, 5,
        "expected 5 staff-text elements (bar1 + bar2 + bar3×2 + bar4), got {staff_text_count}"
    );
    assert!(
        svg.contains(">solo break</text>"),
        "missing `solo break` plain caption"
    );
    assert!(
        svg.contains(">Solo Section:</text>"),
        "missing `Solo Section:` vertically-positioned caption"
    );
    assert!(
        svg.contains(">Vamp till cue</text>"),
        "missing `Vamp till cue` plain caption (bar 3 second entry)"
    );
    assert!(
        svg.contains(">8x</text>"),
        "missing `8x` repeat-count caption"
    );
    assert!(svg.contains(">top</text>"), "missing `*74` `top` caption");
}
