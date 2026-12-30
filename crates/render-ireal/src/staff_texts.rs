//! Staff-text rendering (#2426).
//!
//! Each [`StaffText`] attached to a [`chordsketch_ireal::Bar`] is painted as
//! an italic serif `<text>` run below its row, or above it when the iReal Pro
//! `*XY` raise (00 below the system, 74 above it) is nearer the top. Rows are
//! spaced by [`crate::annotations`] so that neither reaches a neighbour.
//!
//! `<Nx>` repeat-count entries render as italic `"Nx"` so the
//! directive intent stays visible — they have no `vertical_position`
//! per spec and always sit below the bar.

use crate::annotations::{NOTE_FONT_SIZE, NOTE_LINE_HEIGHT, is_raised, note_body, place_above};
use crate::fit::{Fonts, narrow_attr, width_attr};
use crate::layout::Layout;
use crate::metrics::{Face, text_width};
use crate::svg;
use chordsketch_ireal::IrealSong;

/// SVG y-distance from the bar's bottom edge to the first note baseline
/// below it.
const BELOW_OFFSET: i32 = 10;

/// SVG y-distance from the bar's top edge to the baseline of a raised note.
/// Matches the baseline of the text directives in `music_symbols.rs`.
const ABOVE_ANCHOR_GAP: i32 = 10;

/// Horizontal inset from the cell's left edge. Keeps a note below the bar
/// clear of any barline overlay at the cell boundary.
const TEXT_LEFT_INSET: i32 = 4;

/// Paints every [`StaffText`] entry attached to every bar in
/// `song`. Bars with no staff text produce no output.
///
/// Notes below a bar stack downward in source order; raised notes follow one
/// another to the right, after whatever else sits above the bar. A note too
/// wide for its bar is narrowed.
#[must_use]
pub(crate) fn render_staff_texts(song: &IrealSong, layout: &Layout, fonts: Fonts) -> String {
    let mut out = String::new();
    for (cell, above) in layout.bars.iter().zip(place_above(song, layout)) {
        // Stale `BarCoord` for a bar that no longer exists in the AST:
        // share the defensive-skip pattern with `music_symbols.rs` so a
        // hand-rolled `Layout` cannot panic the renderer.
        let Some(bar) = song
            .sections
            .get(cell.section_index)
            .and_then(|s| s.bars.get(cell.bar_index_in_section))
        else {
            continue;
        };
        let mut stack_y = below_baseline_y(cell.y, cell.height);
        let mut raised_x = above.note_x;
        for note in &bar.staff_texts {
            let Some(body) = note_body(note) else {
                continue;
            };
            let natural = text_width(&body, Face::Note, NOTE_FONT_SIZE);
            let (x, baseline_y, scale) = if is_raised(note) {
                let x = raised_x;
                raised_x += (natural * above.text_scale).ceil() as i32 + TEXT_LEFT_INSET;
                (x, cell.y - ABOVE_ANCHOR_GAP, above.text_scale)
            } else {
                let y = stack_y;
                stack_y += NOTE_LINE_HEIGHT;
                let room = (cell.width - 2 * TEXT_LEFT_INSET) as f32;
                let scale = if natural > room {
                    (room / natural * 100.0).floor().max(1.0) / 100.0
                } else {
                    1.0
                };
                (cell.x + TEXT_LEFT_INSET, y, scale)
            };
            // `<` / `>` cannot survive into the body via the URL
            // round trip (the serializer strips them), but
            // defensively XML-escape so a hand-constructed AST
            // carrying raw `<`/`>`/`&`/`"`/`'` cannot corrupt the
            // SVG output stream.
            let escaped = svg::escape_xml(&body);
            let transform = narrow_attr(x, scale);
            let width_attr = width_attr(fonts, natural);
            out.push_str(&format!(
                "    <text x=\"{x}\" y=\"{baseline_y}\" font-family=\"serif\" \
font-size=\"{NOTE_FONT_SIZE}\" \
font-style=\"italic\" class=\"staff-text\"{width_attr}{transform}>{escaped}</text>\n",
            ));
        }
    }
    out
}

/// SVG y of the first baseline below a bar.
fn below_baseline_y(cell_y: i32, cell_height: i32) -> i32 {
    cell_y + cell_height + BELOW_OFFSET
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compute_layout;
    use chordsketch_ireal::{Bar, IrealSong, Section, SectionLabel, StaffText};

    fn bar_with_staff_texts(entries: Vec<StaffText>) -> Bar {
        {
            let mut built = Bar::new();
            built.staff_texts = entries;
            built
        }
    }

    fn section(label: char, bars: Vec<Bar>) -> Section {
        {
            let mut built = Section::new(SectionLabel::Letter(label));
            built.bars = bars;
            built
        }
    }

    #[test]
    fn empty_staff_texts_emit_no_output() {
        let mut song = IrealSong::new();
        song.sections.push(section('A', vec![Bar::new()]));
        let layout = compute_layout(&song);
        assert!(render_staff_texts(&song, &layout, Fonts::Bundled).is_empty());
    }

    #[test]
    fn plain_text_renders_class_staff_text() {
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![StaffText::plain("solo break")])],
        ));
        let layout = compute_layout(&song);
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        assert!(
            svg.contains("class=\"staff-text\""),
            "expected staff-text class, got {svg:?}"
        );
        assert!(
            svg.contains("solo break"),
            "expected caption body, got {svg:?}"
        );
    }

    #[test]
    fn repeat_count_renders_nx() {
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![
                StaffText::repeat_count(8).expect("8 is non-zero"),
            ])],
        ));
        let layout = compute_layout(&song);
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        assert!(
            svg.contains(">8x<"),
            "expected `8x` rendered between `<text>` tags, got {svg:?}"
        );
    }

    #[test]
    fn multi_byte_utf8_body_round_trips_to_svg() {
        // `さくら` (3 chars × 3 bytes each = 9 bytes) must survive
        // intact into the SVG output. Regression guard for any
        // future renderer change that byte-slices the body.
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![StaffText::plain("さくら")])],
        ));
        let layout = compute_layout(&song);
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        assert!(
            svg.contains(">さくら</text>"),
            "expected `さくら` in SVG output, got {svg:?}"
        );
    }

    #[test]
    fn xml_special_chars_in_body_are_escaped() {
        // The URL serializer strips `<` / `>` from staff-text
        // bodies, so the parser-built AST never carries them. A
        // hand-constructed AST (per the public-field contract on
        // `Bar::staff_texts`) MAY carry them, and the renderer
        // MUST escape so the SVG output stays well-formed XML.
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![StaffText::plain("a & b < c")])],
        ));
        let layout = compute_layout(&song);
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        assert!(
            svg.contains(">a &amp; b &lt; c</text>"),
            "expected XML-escaped body, got {svg:?}"
        );
    }

    #[test]
    fn vertical_position_zero_paints_below_default_baseline() {
        // pos=0 must paint at the same Y as the default
        // (None / RepeatCount) anchor — both are "below the system".
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![
                StaffText::raised("at zero", 0),
                StaffText::plain("default"),
            ])],
        ));
        let layout = compute_layout(&song);
        let cell = &layout.bars[0];
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        let default_y = below_baseline_y(cell.y, cell.height);
        assert!(
            svg.contains(&format!("y=\"{default_y}\"")),
            "default-anchored entry must paint at the below-baseline Y, got {svg:?}"
        );
    }

    #[test]
    fn vertical_position_74_paints_above_the_bar() {
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![StaffText::raised("solo", 74)])],
        ));
        let layout = compute_layout(&song);
        let cell = &layout.bars[0];
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        let above_y = cell.y - ABOVE_ANCHOR_GAP;
        assert!(
            svg.contains(&format!("y=\"{above_y}\"")),
            "`*74` caption must paint above the bar at the music-symbol band, got {svg:?}"
        );
    }

    #[test]
    fn stacked_default_entries_advance_the_y_stack() {
        // Two default-positioned captions must paint at distinct y
        // coordinates so the source order remains visible.
        let mut song = IrealSong::new();
        song.sections.push(section(
            'A',
            vec![bar_with_staff_texts(vec![
                StaffText::plain("first"),
                StaffText::plain("second"),
            ])],
        ));
        let layout = compute_layout(&song);
        let svg = render_staff_texts(&song, &layout, Fonts::Bundled);
        let cell = &layout.bars[0];
        let first_y = below_baseline_y(cell.y, cell.height);
        let second_y = first_y + NOTE_LINE_HEIGHT;
        assert!(svg.contains(&format!("y=\"{first_y}\"")));
        assert!(svg.contains(&format!("y=\"{second_y}\"")));
    }
}
