use super::test_support::render_song_with_transpose;
use super::*;

#[test]
fn configured_transpose_renders_like_the_same_transpose_argument() {
    let song = chordsketch_chordpro::parse("{key: C}\n[C]La").unwrap();
    let configured = Config::defaults()
        .with_define("settings.transpose=2")
        .unwrap();
    assert_eq!(
        render_song_with_transpose(&song, 0, &configured),
        render_song_with_transpose(&song, 2, &Config::defaults())
    );
}

#[test]
fn configured_transpose_moves_the_diagram_titles_with_the_chords() {
    let song = chordsketch_chordpro::parse("{diagrams}\n[C]La [G]la").unwrap();
    let configured = Config::defaults()
        .with_define("settings.transpose=1")
        .unwrap();
    assert_eq!(
        render_song_with_transpose(&song, 0, &configured),
        render_song_with_transpose(&song, 1, &Config::defaults())
    );
}
