use chordsketch_chordpro::RenderResult;
use chordsketch_chordpro::ast::Song;
use chordsketch_chordpro::config::Config;

pub(crate) fn render(input: &str) -> String {
    render_song(&chordsketch_chordpro::parse(input).expect("the source should parse"))
}

pub(crate) fn render_song(song: &Song) -> String {
    render_song_with_transpose(song, 0, &Config::defaults())
}

pub(crate) fn render_song_with_transpose(song: &Song, transpose: i8, config: &Config) -> String {
    render_song_with_warnings(song, transpose, config).output
}

pub(crate) fn render_song_with_warnings(
    song: &Song,
    transpose: i8,
    config: &Config,
) -> RenderResult<String> {
    super::render_song_document(song, transpose, config)
}

pub(crate) fn render_song_body(song: &Song) -> String {
    let mut html = String::new();
    super::render_song_body_into(song, 0, &Config::defaults(), &mut html, &mut Vec::new());
    html
}
