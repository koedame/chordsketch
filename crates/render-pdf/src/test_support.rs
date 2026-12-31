use chordsketch_chordpro::RenderResult;
use chordsketch_chordpro::ast::Song;
use chordsketch_chordpro::config::Config;

pub(crate) fn render_song(song: &Song) -> Vec<u8> {
    render_song_with_transpose(song, 0, &Config::defaults())
}

pub(crate) fn render_song_with_transpose(song: &Song, transpose: i8, config: &Config) -> Vec<u8> {
    render_song_with_warnings(song, transpose, config).output
}

pub(crate) fn render_song_with_warnings(
    song: &Song,
    transpose: i8,
    config: &Config,
) -> RenderResult<Vec<u8>> {
    super::render_one_song(song, transpose, config, None)
}
