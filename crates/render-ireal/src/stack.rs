//! Several charts in one SVG document.

use chordsketch_ireal::IrealSong;

use crate::fit::Fonts;
use crate::page::{PAGE_HEIGHT, PAGE_WIDTH};
use crate::{RenderOptions, XML_DECLARATION, render_svg, write_chart};

/// Renders `songs` as one SVG document.
///
/// One song gives exactly what [`render_svg`] gives. Several are stacked top
/// to bottom in the given order, each a nested `<svg>` element of the page
/// size, so the result has a single root element.
#[must_use]
pub fn render_svg_stack(songs: &[IrealSong], options: &RenderOptions) -> String {
    if let [song] = songs {
        return render_svg(song, options);
    }
    let page_height = u64::from(PAGE_HEIGHT.unsigned_abs());
    let height = page_height * songs.len() as u64;
    let mut out = String::from(XML_DECLARATION);
    out.push_str(&format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{PAGE_WIDTH}\" \
height=\"{height}\" viewBox=\"0 0 {PAGE_WIDTH} {height}\">\n"
    ));
    for (index, song) in songs.iter().enumerate() {
        write_chart(
            &mut out,
            song,
            Some(page_height * index as u64),
            Fonts::Viewer,
        );
    }
    out.push_str("</svg>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_single_song_is_rendered_as_render_svg_renders_it() {
        let song = IrealSong::new();
        let options = RenderOptions::default();
        assert_eq!(
            render_svg_stack(std::slice::from_ref(&song), &options),
            render_svg(&song, &options)
        );
    }

    #[test]
    fn several_songs_are_nested_one_below_the_other_in_one_root() {
        let songs = [IrealSong::new(), IrealSong::new()];
        let svg = render_svg_stack(&songs, &RenderOptions::default());
        let height = PAGE_HEIGHT * 2;
        assert!(svg.starts_with(&format!(
            "{XML_DECLARATION}<svg xmlns=\"http://www.w3.org/2000/svg\" \
width=\"{PAGE_WIDTH}\" height=\"{height}\""
        )));
        assert_eq!(svg.matches("<?xml").count(), 1);
        assert!(svg.contains("y=\"0\" "));
        assert!(svg.contains(&format!("y=\"{PAGE_HEIGHT}\" ")));
        assert!(svg.ends_with("</svg>\n</svg>\n"));
    }
}
