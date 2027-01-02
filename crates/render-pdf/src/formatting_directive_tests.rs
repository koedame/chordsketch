use super::test_support::{render_song, render_song_with_warnings};
use super::*;

#[test]
fn test_textsize_directive_changes_font_size() {
    let input = "{textsize: 14}\nHello world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // The PDF should use 14pt for lyrics text
    assert!(content.contains("14"));
    assert!(content.contains("Hello world"));
}

#[test]
fn test_chordsize_directive_changes_chord_size() {
    let input = "{chordsize: 16}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(content.contains("Am"));
}

#[test]
fn test_formatting_directive_produces_valid_pdf() {
    let input = "{textsize: 14}\n{chordsize: 12}\n[Am]Hello <b>bold</b> world";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    assert!(bytes.starts_with(b"%PDF"));
}

#[test]
fn test_textsize_clamped_to_max() {
    let input = "{textsize: 99999}\nHello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Font size must be clamped to MAX_FONT_SIZE (200), not 99999.
    assert!(!content.contains("99999"));
    assert!(content.contains("200"));
}

#[test]
fn test_textsize_clamped_to_min() {
    let input = "{textsize: -5}\nHello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    // Negative size must be clamped to MIN_FONT_SIZE (0.5).
    assert!(content.contains("0.5"));
}

#[test]
fn test_nan_textsize_is_ignored_like_any_non_numeric_size() {
    let song = chordsketch_chordpro::parse("{textsize: NaN}\nHello").unwrap();
    let default = render_song(&chordsketch_chordpro::parse("Hello").unwrap());
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(!content.contains("NaN"), "NaN must not reach the page");
    assert_eq!(
        content.matches(" Tf").count(),
        String::from_utf8_lossy(&default).matches(" Tf").count(),
        "a NaN size leaves the default font size in force"
    );
}

#[test]
fn test_chordsize_clamped_to_max() {
    let input = "{chordsize: 500}\n[Am]Hello";
    let song = chordsketch_chordpro::parse(input).unwrap();
    let bytes = render_song(&song);
    let content = String::from_utf8_lossy(&bytes);
    assert!(!content.contains("500"));
    assert!(content.contains("200"));
}

fn text_runs(input: &str) -> Vec<(String, String, String)> {
    let song = chordsketch_chordpro::parse(input).unwrap();
    let content = String::from_utf8_lossy(&render_song(&song)).into_owned();
    let mut runs = Vec::new();
    let (mut colour, mut size) = (String::new(), String::new());
    for line in content.lines() {
        if line == "BT" {
            colour.clear();
        } else if let Some(rgb) = line.strip_suffix(" rg") {
            colour = rgb.to_string();
        } else if let Some(font) = line.strip_suffix(" Tf") {
            size = font
                .split_once(' ')
                .map(|(_, s)| s.to_string())
                .unwrap_or_default();
        } else if let Some(text) = line.strip_suffix(") Tj") {
            let text = text.trim_start_matches('(').to_string();
            runs.push((text, size.clone(), colour.clone()));
        }
    }
    runs
}

fn run_of(input: &str, text: &str) -> (String, String) {
    text_runs(input)
        .into_iter()
        .find(|(t, _, _)| t == text)
        .map(|(_, size, colour)| (size, colour))
        .unwrap_or_else(|| panic!("no text run {text:?} in {input:?}"))
}

fn styled(size: &str, colour: &str) -> (String, String) {
    (size.to_string(), colour.to_string())
}

#[test]
fn test_each_element_takes_its_own_size_and_colour() {
    let red = "1 0 0";
    for (input, text) in [
        (
            "{title: Song}\n{titlesize: 30}\n{titlecolour: red}\nla",
            "Song",
        ),
        (
            "{chorussize: 30}\n{choruscolour: red}\n{soc}\nla\n{eoc}",
            "la",
        ),
        ("{tabsize: 30}\n{tabcolour: red}\n{sot}\nla\n{eot}", "la"),
        ("{gridsize: 30}\n{gridcolour: red}\n{sog}\nla\n{eog}", "la"),
        (
            "{labelsize: 30}\n{labelcolour: red}\n{sov: Verse 1}\nla\n{eov}",
            "Verse: Verse 1",
        ),
        ("{chordsize: 30}\n{chordcolour: red}\n[Am]la", "Am"),
        ("{textsize: 30}\n{textcolour: red}\n{comment: note}", "note"),
        (
            "{textsize: 30}\n{textcolour: red}\n{comment_box: note}",
            "note",
        ),
    ] {
        assert_eq!(run_of(input, text), styled("30", red), "{input:?}");
    }
}

#[test]
fn test_section_style_falls_back_to_text_style_per_property() {
    let input = "{textsize: 20}\n{textcolour: blue}\n{tabcolour: red}\n{sot}\ntab\n{eot}\nplain";
    assert_eq!(run_of(input, "tab"), styled("20", "1 0 0"));
    assert_eq!(run_of(input, "plain"), styled("20", "0 0 1"));
}

#[test]
fn test_section_style_does_not_reach_outside_the_section() {
    let input = "{choruscolour: red}\n{soc}\nin\n{eoc}\nout";
    assert_eq!(run_of(input, "out"), styled("11", ""));
}

#[test]
fn test_chorus_recall_keeps_directives_set_inside_the_chorus() {
    let input = "{soc}\n{textcolour: red}\nla\n{eoc}\n{chorus}\nafter";
    let colours: Vec<String> = text_runs(input)
        .into_iter()
        .filter(|(text, _, _)| text == "la")
        .map(|(_, _, colour)| colour)
        .collect();
    assert_eq!(colours, ["1 0 0", "1 0 0"]);
    assert_eq!(run_of(input, "after"), styled("11", ""));
}

#[test]
fn test_hex_and_named_colours_are_parsed() {
    for (value, expected) in [
        ("#f00", Some((1.0, 0.0, 0.0))),
        ("#0000FF", Some((0.0, 0.0, 1.0))),
        ("White", Some((1.0, 1.0, 1.0))),
        ("#12345", None),
        ("#+ff", None),
        ("rgb(1,2,3)", None),
    ] {
        assert_eq!(parse_colour(value), expected, "{value:?}");
    }
}

#[test]
fn test_unrecognised_colour_warns_and_draws_black() {
    let song = chordsketch_chordpro::parse("{textcolour: blurple}\nla").unwrap();
    let result = render_song_with_warnings(&song, 0, &Config::defaults());
    assert!(
        result
            .warnings
            .iter()
            .any(|w| w.message.contains("blurple")),
        "{:?}",
        result.warnings
    );
    assert_eq!(run_of("{textcolour: blurple}\nla", "la"), styled("11", ""));
}

fn baselines(input: &str) -> Vec<(String, f32)> {
    let song = chordsketch_chordpro::parse(input).unwrap();
    let content = String::from_utf8_lossy(&render_song(&song)).into_owned();
    let mut y = 0.0;
    let mut out = Vec::new();
    for line in content.lines() {
        if let Some(position) = line.strip_suffix(" Td") {
            y = position.split(' ').nth(1).unwrap().parse().unwrap();
        } else if let Some(text) = line.strip_suffix(") Tj") {
            out.push((text.trim_start_matches('(').to_string(), y));
        }
    }
    out
}

#[test]
fn test_enlarged_text_does_not_overlap_the_line_above_it() {
    for (input, above, below, size) in [
        ("small\n{textsize: 30}\nbig", "small", "big", 30.0),
        ("[Am]big", "Am", "big", 11.0),
        ("{textsize: 30}\n[Am]big", "Am", "big", 30.0),
        ("{chordsize: 30}\nsmall\n[Am]la", "small", "Am", 30.0),
        ("{chorussize: 30}\n{soc}\nbig\n{eoc}", "Chorus", "big", 30.0),
        (
            "small\n{labelsize: 30}\n{soc}\nla\n{eoc}",
            "small",
            "Chorus",
            30.0,
        ),
        (
            "small\n{textsize: 30}\n{comment: big}",
            "small",
            "big",
            30.0,
        ),
    ] {
        let lines = baselines(input);
        let y = |text: &str| lines.iter().find(|(t, _)| t == text).unwrap().1;
        assert!(
            y(above) - y(below) >= size * CAP_HEIGHT,
            "{input:?}: {above} at {}, {below} at {}",
            y(above),
            y(below)
        );
    }
}
