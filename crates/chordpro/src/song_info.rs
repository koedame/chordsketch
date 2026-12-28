//! The song information the text and PDF renderers print under the title.

use crate::ast::Metadata;

/// Returns the `(label, value)` pairs printed under the title and subtitles,
/// in print order.
///
/// These are the fields the HTML renderer shows in its song header. Fields
/// that are absent or blank are left out, and a field declared several times
/// (`{artist}`, `{composer}`, ...) is joined with `", "`. `{key}`, `{tempo}`
/// and `{time}` are not listed: they are printed where they occur in the song.
/// `{tag}`, `{sorttitle}`, `{sortartist}` and custom `{meta}` keys are not
/// printed by any renderer.
#[must_use]
pub fn song_info(metadata: &Metadata) -> Vec<(&'static str, String)> {
    let list = |values: &[String]| {
        values
            .iter()
            .map(String::as_str)
            .filter(|v| !v.trim().is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let single = |value: &Option<String>| value.clone().unwrap_or_default();

    [
        ("Artist", list(&metadata.artists)),
        ("Composer", list(&metadata.composers)),
        ("Lyricist", list(&metadata.lyricists)),
        ("Arranger", list(&metadata.arrangers)),
        ("Capo", single(&metadata.capo)),
        ("Duration", single(&metadata.duration)),
        ("Album", single(&metadata.album)),
        ("Year", single(&metadata.year)),
        ("Copyright", single(&metadata.copyright)),
    ]
    .into_iter()
    .filter(|(_, value)| !value.trim().is_empty())
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_every_field_in_print_order() {
        let song = crate::parse(
            "{copyright: C}\n{year: 2020}\n{album: Al}\n{duration: 3:45}\n{capo: 2}\n\
             {arranger: R}\n{lyricist: L}\n{composer: M}\n{artist: A}\n{meta: artist B}",
        )
        .unwrap();
        assert_eq!(
            song_info(&song.metadata),
            [
                ("Artist", "A, B"),
                ("Composer", "M"),
                ("Lyricist", "L"),
                ("Arranger", "R"),
                ("Capo", "2"),
                ("Duration", "3:45"),
                ("Album", "Al"),
                ("Year", "2020"),
                ("Copyright", "C"),
            ]
            .map(|(label, value)| (label, value.to_string()))
        );
    }

    #[test]
    fn leaves_out_absent_and_blank_fields() {
        let song = crate::parse("{title: T}\n{artist:  }\n{capo:}\n{tag: rock}").unwrap();
        assert!(song_info(&song.metadata).is_empty());
    }
}
