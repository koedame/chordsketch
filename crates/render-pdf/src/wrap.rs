//! Line breaking for chord-over-lyrics text.

use crate::{Font, drawn_width};

const CHORD_GAP: f32 = 2.0;
const NO_LINE_START: &str =
    "、。，．・？！：；）］｝」』】〉》ゝゞ々ーぁぃぅぇぉっゃゅょゎァィゥェォッャュョヮヵヶ";
const NO_LINE_END: &str = "（［｛「『【〈《";

/// A stretch of lyrics drawn in one font.
pub(crate) struct Run {
    pub(crate) text: String,
    pub(crate) font: Font,
}

/// A chord and the lyrics that start under it.
pub(crate) struct Segment {
    pub(crate) chord: Option<String>,
    pub(crate) runs: Vec<Run>,
}

/// One output line; every `x` is relative to the left edge.
#[derive(Default)]
pub(crate) struct Row {
    pub(crate) chords: Vec<(f32, String)>,
    pub(crate) lyrics: Vec<(f32, String, Font)>,
}

pub(crate) struct Metrics {
    pub(crate) lyrics_size: f32,
    pub(crate) chord_size: f32,
    pub(crate) width: f32,
}

#[derive(Clone)]
struct Atom {
    segment: usize,
    chord: Option<String>,
    text: String,
    font: Font,
}

fn is_cjk(c: char) -> bool {
    matches!(u32::from(c), 0x2E80..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x2_0000..=0x3_FFFF)
}

fn can_break_between(before: char, after: char) -> bool {
    if after.is_whitespace() {
        return false;
    }
    if before.is_whitespace() {
        return true;
    }
    (is_cjk(before) || is_cjk(after))
        && !NO_LINE_START.contains(after)
        && !NO_LINE_END.contains(before)
}

/// Groups the segments into words: the stretches that must stay on one line.
fn words(segments: &[Segment]) -> Vec<Vec<Atom>> {
    let mut words: Vec<Vec<Atom>> = Vec::new();
    let mut word: Vec<Atom> = Vec::new();
    let mut previous: Option<char> = None;
    for (index, segment) in segments.iter().enumerate() {
        let mut chord = segment.chord.clone();
        for run in &segment.runs {
            for c in run.text.chars() {
                let breaks = previous.is_some_and(|p| can_break_between(p, c));
                if breaks && !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                previous = Some(c);
                match word.last_mut() {
                    Some(atom)
                        if atom.segment == index && atom.font == run.font && chord.is_none() =>
                    {
                        atom.text.push(c);
                    }
                    _ => word.push(Atom {
                        segment: index,
                        chord: chord.take(),
                        text: c.to_string(),
                        font: run.font,
                    }),
                }
            }
        }
        if let Some(chord) = chord {
            if !word.is_empty() && previous.is_none_or(char::is_whitespace) {
                words.push(std::mem::take(&mut word));
            }
            word.push(Atom {
                segment: index,
                chord: Some(chord),
                text: String::new(),
                font: Font::Helvetica,
            });
            words.push(std::mem::take(&mut word));
            previous = None;
        }
    }
    if !word.is_empty() {
        words.push(word);
    }
    words
}

#[derive(Clone, Copy, Default)]
struct Cursor {
    x: f32,
    chord_end: f32,
    segment: Option<usize>,
}

struct Placement {
    chord_x: Option<f32>,
    text_x: f32,
}

impl Cursor {
    /// Places `atom` and returns the right edge of its visible ink.
    fn place(&mut self, atom: &Atom, metrics: &Metrics) -> (Placement, f32) {
        if self.segment != Some(atom.segment) {
            self.x = self.x.max(self.chord_end);
            self.segment = Some(atom.segment);
        }
        let mut edge: f32 = 0.0;
        let chord_x = atom.chord.as_ref().map(|chord| {
            let width = drawn_width(chord, Font::HelveticaBold, metrics.chord_size);
            edge = self.x + width;
            self.chord_end = self.x + width + CHORD_GAP;
            self.x
        });
        let text_x = self.x;
        let visible = atom.text.trim_end();
        if !visible.is_empty() {
            edge = edge.max(text_x + drawn_width(visible, atom.font, metrics.lyrics_size));
        }
        self.x += drawn_width(&atom.text, atom.font, metrics.lyrics_size);
        (Placement { chord_x, text_x }, edge)
    }

    fn fits(mut self, word: &[Atom], metrics: &Metrics) -> bool {
        // A column with no width at all cannot be wrapped into.
        metrics.width <= 0.0
            || word
                .iter()
                .all(|atom| self.place(atom, metrics).1 <= metrics.width + 0.001)
    }
}

#[derive(Default)]
struct Builder {
    rows: Vec<Row>,
    row: Row,
    cursor: Cursor,
    last_text: Option<(usize, Font)>,
}

impl Builder {
    fn is_row_empty(&self) -> bool {
        self.row.chords.is_empty() && self.row.lyrics.is_empty()
    }

    fn break_row(&mut self) {
        self.rows.push(std::mem::take(&mut self.row));
        self.cursor = Cursor::default();
        self.last_text = None;
    }

    fn push(&mut self, atom: &Atom, metrics: &Metrics) {
        let (placement, _) = self.cursor.place(atom, metrics);
        if let (Some(x), Some(chord)) = (placement.chord_x, &atom.chord) {
            self.row.chords.push((x, chord.clone()));
        }
        if atom.text.is_empty() {
            return;
        }
        let key = (atom.segment, atom.font);
        match self.row.lyrics.last_mut() {
            Some((_, text, _)) if self.last_text == Some(key) => text.push_str(&atom.text),
            _ => self
                .row
                .lyrics
                .push((placement.text_x, atom.text.clone(), atom.font)),
        }
        self.last_text = Some(key);
    }
}

fn characters(word: &[Atom]) -> impl Iterator<Item = Atom> + '_ {
    word.iter().flat_map(|atom| {
        let mut chord = atom.chord.clone();
        let mut pieces: Vec<Atom> = atom
            .text
            .chars()
            .map(|c| Atom {
                segment: atom.segment,
                chord: chord.take(),
                text: c.to_string(),
                font: atom.font,
            })
            .collect();
        if pieces.is_empty() {
            pieces.push(atom.clone());
        }
        pieces
    })
}

/// Lays the segments out in rows no wider than `metrics.width`, breaking
/// between words; a word is split only when it is wider than a whole row.
/// There is always at least one row.
pub(crate) fn wrap(segments: &[Segment], metrics: &Metrics) -> Vec<Row> {
    let mut builder = Builder::default();
    for word in words(segments) {
        if !builder.cursor.fits(&word, metrics) && !builder.is_row_empty() {
            builder.break_row();
        }
        if builder.cursor.fits(&word, metrics) {
            for atom in &word {
                builder.push(atom, metrics);
            }
            continue;
        }
        for piece in characters(&word) {
            if !builder.cursor.fits(std::slice::from_ref(&piece), metrics)
                && !builder.is_row_empty()
            {
                builder.break_row();
            }
            builder.push(&piece, metrics);
        }
    }
    if !builder.is_row_empty() || builder.rows.is_empty() {
        builder.break_row();
    }
    builder.rows
}

/// Wraps a single run of text in one font.
pub(crate) fn wrap_text(text: &str, font: Font, size: f32, width: f32) -> Vec<String> {
    let segment = Segment {
        chord: None,
        runs: vec![Run {
            text: text.to_string(),
            font,
        }],
    };
    let metrics = Metrics {
        lyrics_size: size,
        chord_size: size,
        width,
    };
    wrap(&[segment], &metrics)
        .into_iter()
        .map(|row| row.lyrics.into_iter().map(|(_, text, _)| text).collect())
        .collect()
}
