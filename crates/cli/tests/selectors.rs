//! Selector filtering gives the same result from the text, HTML and PDF
//! renderers and from the CLI: a source with selectors renders exactly like
//! the source a reader would get by dropping what does not apply.

use assert_cmd::Command;
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::{RenderOptions, parse, parse_multi_lenient};
use std::io::Write;
use tempfile::NamedTempFile;

const SOURCE: &str = r#"{title: Selectors}
{title-guitar: For guitar}
{title-piano: For piano}
{define-guitar: Am display="gAm"}
{define-piano: Am display="pAm"}
{comment-piano: PianoComment}
{ci-piano: PianoItalic}
{comment_box-piano: PianoBox}
{highlight-piano: PianoHighlight}
{comment-guitar: GuitarComment}
{comment-piano!: NotPiano}
{start_of_chorus-piano}
[Am]PianoChorus
{comment: PianoChorusNote}
{end_of_chorus}
{start_of_chorus-guitar}
[Am]GuitarChorus
{end_of_chorus}
{chorus}
"#;

/// [`SOURCE`] as a guitarist sees it. Ignored lines become `#` comments, so
/// that both sources have the same line numbers.
const FOR_GUITAR: &str = r#"{title: Selectors}
{title: For guitar}
#
{define: Am display="gAm"}
#
#
#
#
#
{comment: GuitarComment}
{comment: NotPiano}
#
#
#
#
{start_of_chorus}
[Am]GuitarChorus
{end_of_chorus}
{chorus}
"#;

const FOR_PIANO: &str = r#"{title: Selectors}
#
{title: For piano}
#
{define: Am display="pAm"}
{comment: PianoComment}
{ci: PianoItalic}
{comment_box: PianoBox}
{highlight: PianoHighlight}
#
#
{start_of_chorus}
[Am]PianoChorus
{comment: PianoChorusNote}
{end_of_chorus}
#
#
#
{chorus}
"#;

const PIANO_CONFIG: &str = r#"{"instrument": {"type": "piano"}}"#;
const PIANO_OVERRIDE: &str = "{+config.instrument.type: piano}\n";

struct Case {
    name: &'static str,
    source: String,
    expected: String,
    config: Option<&'static str>,
}

fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "nothing configured",
            source: SOURCE.to_string(),
            expected: FOR_GUITAR.to_string(),
            config: None,
        },
        Case {
            name: "instrument configured",
            source: SOURCE.to_string(),
            expected: FOR_PIANO.to_string(),
            config: Some(PIANO_CONFIG),
        },
        Case {
            name: "instrument set by the song",
            source: format!("{PIANO_OVERRIDE}{SOURCE}"),
            expected: format!("{PIANO_OVERRIDE}{FOR_PIANO}"),
            config: None,
        },
    ]
}

fn options_of(spec: Option<&str>) -> RenderOptions {
    RenderOptions::new().with_config(Config::preset_or_inline(spec).unwrap())
}

#[test]
fn when_a_song_has_selectors_the_text_renderer_applies_them() {
    for case in cases() {
        let options = options_of(case.config);
        let render = |source: &str| {
            chordsketch_render_text::render_songs(&[parse(source).unwrap()], &options).output
        };
        assert_eq!(
            render(&case.source),
            render(&case.expected),
            "{}",
            case.name
        );
    }
}

#[test]
fn when_a_song_has_selectors_the_html_renderer_applies_them() {
    for case in cases() {
        let options = options_of(case.config);
        let songs = |source: &str| [parse(source).unwrap()];
        let document =
            |source: &str| chordsketch_render_html::render_songs(&songs(source), &options).output;
        let body = |source: &str| {
            chordsketch_render_html::render_songs_body(&songs(source), &options).output
        };
        assert_eq!(
            document(&case.source),
            document(&case.expected),
            "{}",
            case.name
        );
        assert_eq!(body(&case.source), body(&case.expected), "{}", case.name);
    }
}

#[test]
fn when_a_song_has_selectors_the_pdf_renderer_applies_them() {
    for case in cases() {
        let options = options_of(case.config);
        let render = |source: &str| {
            chordsketch_render_pdf::render_songs(&[parse(source).unwrap()], &options).output
        };
        assert!(
            render(&case.source) == render(&case.expected),
            "{}",
            case.name
        );
    }
}

#[test]
fn when_one_song_of_several_overrides_the_instrument_only_it_is_affected() {
    let both = |first: &str, second: &str| {
        parse_multi_lenient(&format!("{first}{{new_song}}\n{second}"))
            .results
            .into_iter()
            .map(|result| result.song)
            .collect::<Vec<_>>()
    };
    let source = both(&format!("{PIANO_OVERRIDE}{SOURCE}"), SOURCE);
    let expected = both(&format!("{PIANO_OVERRIDE}{FOR_PIANO}"), FOR_GUITAR);
    let options = RenderOptions::new();
    assert_eq!(
        chordsketch_render_text::render_songs(&source, &options).output,
        chordsketch_render_text::render_songs(&expected, &options).output
    );
    assert_eq!(
        chordsketch_render_html::render_songs(&source, &options).output,
        chordsketch_render_html::render_songs(&expected, &options).output
    );
    assert!(
        chordsketch_render_pdf::render_songs(&source, &options).output
            == chordsketch_render_pdf::render_songs(&expected, &options).output
    );
}

fn cli_output(source: &str, format: &str, config: Option<&str>) -> Vec<u8> {
    let mut file = NamedTempFile::new().unwrap();
    file.write_all(source.as_bytes()).unwrap();
    let mut command = Command::cargo_bin("chordsketch").unwrap();
    command.args(["--no-default-configs", "-f", format]);
    let config_file = config.map(|config| {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(config.as_bytes()).unwrap();
        file
    });
    if let Some(file) = &config_file {
        command.arg("--config").arg(file.path());
    }
    command
        .arg(file.path())
        .assert()
        .success()
        .get_output()
        .stdout
        .clone()
}

#[test]
fn when_a_song_has_selectors_the_cli_applies_them() {
    for case in cases() {
        for format in ["text", "html", "pdf"] {
            assert!(
                cli_output(&case.source, format, case.config)
                    == cli_output(&case.expected, format, case.config),
                "{} ({format})",
                case.name
            );
        }
    }
}
