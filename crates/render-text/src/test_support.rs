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
    let mut warnings = Vec::new();
    let output = super::render_song_impl(song, transpose, config, &mut warnings);
    RenderResult::with_warnings(output, warnings)
}
