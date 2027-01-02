use chordsketch_ireal::{Bar, Ending, IrealSong, MusicalSymbol, SectionLabel, StaffText};

use crate::layout::{BarCoord, Layout};
use crate::markers;
use crate::metrics::{Face, text_width};
use crate::page::{GRID_TOP, PAGE_HEIGHT, SECTION_MARKER_SIZE};

pub(crate) const NOTE_FONT_SIZE: i32 = 11;
pub(crate) const ENDING_LABEL_FONT_SIZE: i32 = 10;
pub(crate) const SECTION_LABEL_FONT_SIZE: i32 = 11;
pub(crate) const GLYPH_SIZE: i32 = 18;

const INSET: i32 = 4;
const GAP: i32 = 4;

const BRACKET_HEIGHT: i32 = 5;
const ENDING_LABEL_HEIGHT: i32 = 14;
const MARKER_HEIGHT: i32 = SECTION_MARKER_SIZE + 1;
const NOTE_HEIGHT: i32 = 20;
const GLYPH_HEIGHT: i32 = 29;

pub(crate) const NOTE_LINE_HEIGHT: i32 = 12;
const FIRST_NOTE_DEPTH: i32 = 14;

const SPARE_ABOVE_GRID: i32 = 6;
const PAGE_FOOT: i32 = 8;
const MIN_PAGE_SCALE: f32 = 0.6;

#[derive(Debug, Clone, Copy)]
pub(crate) struct Above {
    pub bracket_x: i32,
    pub ending_label_x: i32,
    pub symbol_x: i32,
    pub note_x: i32,
    pub text_scale: f32,
}

fn bar<'a>(song: &'a IrealSong, cell: &BarCoord) -> Option<&'a Bar> {
    song.sections
        .get(cell.section_index)
        .and_then(|s| s.bars.get(cell.bar_index_in_section))
}

pub(crate) fn note_body(note: &StaffText) -> Option<String> {
    match note {
        StaffText::Text { text, .. } => Some(text.clone()),
        StaffText::RepeatCount(n) => Some(format!("{n}x", n = n.get())),
        _ => None,
    }
}

pub(crate) fn is_raised(note: &StaffText) -> bool {
    matches!(
        note,
        StaffText::Text {
            vertical_position: Some(position),
            ..
        } if *position >= StaffText::MAX_VERTICAL_POSITION / 2
    )
}

pub(crate) fn section_marker_width(label: &SectionLabel) -> i32 {
    let text = markers::format_section_label(label);
    let text_width = text_width(&text, Face::Chord, SECTION_LABEL_FONT_SIZE).ceil() as i32;
    SECTION_MARKER_SIZE.max(text_width + 6)
}

pub(crate) fn place_above(song: &IrealSong, layout: &Layout) -> Vec<Above> {
    let runs = markers::ending_runs(song, layout);
    let mut previous_section = None;
    layout
        .bars
        .iter()
        .enumerate()
        .map(|(index, cell)| {
            let mut x = cell.x + INSET;
            let marker = (previous_section != Some(cell.section_index))
                .then(|| song.sections.get(cell.section_index))
                .flatten()
                .map(|section| {
                    let width = section_marker_width(&section.label);
                    (cell.x - SECTION_MARKER_SIZE / 2, width)
                });
            previous_section = Some(cell.section_index);
            let mut bracket_x = cell.x;
            if let Some((left, width)) = marker {
                bracket_x = left + width + 2;
                x = bracket_x + 1;
            }
            let ending_label_x = x.max(bracket_x + INSET);
            let starts_run = runs.iter().find(|run| run.first == index);
            if let Some(number) = starts_run.and_then(|run| run.ending.number()) {
                let label = format!("{number}.");
                let width = text_width(&label, Face::Label, ENDING_LABEL_FONT_SIZE).ceil() as i32;
                x = ending_label_x + width + GAP;
            }
            let bar = bar(song, cell);
            let symbol_x = x;
            let mut glyph_width = 0;
            let mut text_widths = 0.0;
            let mut texts = 0;
            match bar.and_then(|b| b.symbol) {
                Some(MusicalSymbol::Segno | MusicalSymbol::Coda | MusicalSymbol::Fermata) => {
                    glyph_width = GLYPH_SIZE + GAP;
                }
                Some(symbol) => {
                    if let Some(text) = symbol.canonical_text() {
                        text_widths += text_width(&text, Face::Note, NOTE_FONT_SIZE);
                        texts += 1;
                    }
                }
                None => {}
            }
            for note in bar.iter().flat_map(|b| &b.staff_texts) {
                if let Some(body) = note_body(note).filter(|_| is_raised(note)) {
                    text_widths += text_width(&body, Face::Note, NOTE_FONT_SIZE);
                    texts += 1;
                }
            }
            let room =
                (cell.x + cell.width - 2 - x - glyph_width - GAP * (texts - 1).max(0)).max(1);
            let text_scale = if text_widths > room as f32 {
                (room as f32 / text_widths * 100.0).floor().max(1.0) / 100.0
            } else {
                1.0
            };
            let note_x = if glyph_width > 0 {
                symbol_x + glyph_width
            } else {
                match bar.and_then(|b| b.symbol).and_then(|s| s.canonical_text()) {
                    Some(text) => {
                        let width = text_width(&text, Face::Note, NOTE_FONT_SIZE) * text_scale;
                        symbol_x + width.ceil() as i32 + GAP
                    }
                    None => symbol_x,
                }
            };
            Above {
                bracket_x,
                ending_label_x,
                symbol_x,
                note_x,
                text_scale,
            }
        })
        .collect()
}

fn bar_room(bar: Option<&Bar>, starts_section: bool) -> (i32, i32) {
    let mut above = if starts_section { MARKER_HEIGHT } else { 0 };
    let Some(bar) = bar else {
        return (above, 0);
    };
    if let Some(ending) = bar.ending {
        above = above.max(match ending {
            Ending::Untitled => BRACKET_HEIGHT,
            _ => ENDING_LABEL_HEIGHT,
        });
    }
    above = above.max(match bar.symbol {
        Some(MusicalSymbol::Segno | MusicalSymbol::Coda | MusicalSymbol::Fermata) => GLYPH_HEIGHT,
        Some(symbol) if symbol.canonical_text().is_some() => NOTE_HEIGHT,
        _ => 0,
    });
    let mut lines = 0;
    for note in bar.staff_texts.iter().filter(|n| note_body(n).is_some()) {
        if is_raised(note) {
            above = above.max(NOTE_HEIGHT);
        } else {
            lines += 1;
        }
    }
    let below = if lines > 0 {
        FIRST_NOTE_DEPTH + (lines - 1) * NOTE_LINE_HEIGHT
    } else {
        0
    };
    (above, below)
}

pub(crate) fn make_room(song: &IrealSong, layout: &mut Layout) {
    let mut previous_section = None;
    let mut shift = 0i32;
    let mut below_previous_row = 0;
    let mut start = 0;
    while start < layout.bars.len() {
        let row_y = layout.bars[start].y;
        let mut end = start;
        let (mut above, mut below) = (0, 0);
        while end < layout.bars.len() && layout.bars[end].y == row_y {
            let cell = &layout.bars[end];
            let starts_section = previous_section != Some(cell.section_index);
            previous_section = Some(cell.section_index);
            let (a, b) = bar_room(bar(song, cell), starts_section);
            above = above.max(a);
            below = below.max(b);
            end += 1;
        }
        if start == 0 {
            above = (above - SPARE_ABOVE_GRID).max(0);
        }
        shift = shift.saturating_add(above + below_previous_row);
        for cell in &mut layout.bars[start..end] {
            cell.y = cell.y.saturating_add(shift);
        }
        below_previous_row = below;
        start = end;
    }
}

pub(crate) fn page_scale(song: &IrealSong, layout: &Layout) -> f32 {
    let bottom = layout
        .bars
        .iter()
        .map(|cell| {
            let (_, below) = bar_room(bar(song, cell), false);
            cell.y.saturating_add(cell.height + below)
        })
        .max()
        .unwrap_or(GRID_TOP);
    let limit = PAGE_HEIGHT - PAGE_FOOT;
    if bottom <= limit {
        return 1.0;
    }
    let scale = (limit - GRID_TOP) as f32 / (bottom - GRID_TOP) as f32;
    ((scale * 1000.0).floor() / 1000.0).max(MIN_PAGE_SCALE)
}
