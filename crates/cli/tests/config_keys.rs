use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;

use assert_cmd::Command;
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::rrjson::Value;

const DIAGRAM_SONG: &str = "{diagrams}\n[Am]Hello\n";

struct Case {
    key: &'static str,
    value: &'static str,
    format: &'static str,
    song: String,
}

fn long_song() -> String {
    format!(
        "{{columns: 2}}\n{}",
        "[Am]A line that is long enough to take room on the page\n".repeat(90)
    )
}

fn cases() -> Vec<Case> {
    let case = |key, value, format, song: &str| Case {
        key,
        value,
        format,
        song: song.to_string(),
    };
    vec![
        case("settings.transpose", "2", "text", "[C]La\n"),
        case("settings.strict", "true", "text", "[C]La\n"),
        case("settings.wraplines", "false", "html", "[C]La\n"),
        case("pdf.margins.top", "200", "pdf", &long_song()),
        case("pdf.margins.bottom", "200", "pdf", &long_song()),
        case("pdf.margins.left", "200", "pdf", &long_song()),
        case("pdf.margins.right", "200", "pdf", &long_song()),
        case("diagrams.frets", "8", "html", DIAGRAM_SONG),
        case("diagrams.orientation", "horizontal", "html", DIAGRAM_SONG),
        case("instrument.type", "ukulele", "text", DIAGRAM_SONG),
        case("user.name", "john", "text", "{comment-john: hello}\n"),
    ]
}

const TESTED_IN_CLI_RS: [&str; 3] = [
    "delegates.abc2svg",
    "delegates.lilypond",
    "delegates.musescore",
];

fn render(song: &str, format: &str, args: &[&str]) -> (Vec<u8>, String) {
    let mut file = tempfile::Builder::new().suffix(".cho").tempfile().unwrap();
    file.write_all(song.as_bytes()).unwrap();
    file.flush().unwrap();
    let out = Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--no-default-configs", "--format", format])
        .args(args)
        .arg(file.path())
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();
    assert!(out.status.success(), "{args:?}: {stderr}");
    (out.stdout, stderr)
}

fn documented_keys() -> BTreeSet<String> {
    let guide = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/configuration.md");
    let guide = std::fs::read_to_string(guide).unwrap();
    let start = guide.find("## Configuration Sections").unwrap();
    let end = guide.find("## Song-Level Configuration Overrides").unwrap();
    guide[start..end]
        .lines()
        .filter_map(|line| line.strip_prefix("| `"))
        .filter_map(|rest| rest.split('`').next())
        .map(str::to_string)
        .collect()
}

fn leaf_keys(prefix: &str, value: &Value, keys: &mut Vec<String>) {
    match value {
        Value::Object(entries) => {
            for (name, child) in entries {
                let path = if prefix.is_empty() {
                    name.clone()
                } else {
                    format!("{prefix}.{name}")
                };
                leaf_keys(&path, child, keys);
            }
        }
        _ => keys.push(prefix.to_string()),
    }
}

#[test]
fn each_documented_key_changes_the_output_or_the_warnings() {
    let inert: Vec<&str> = cases()
        .iter()
        .filter(|case| {
            let define = format!("{}={}", case.key, case.value);
            render(&case.song, case.format, &[])
                == render(&case.song, case.format, &["--define", &define])
        })
        .map(|case| case.key)
        .collect();
    assert!(inert.is_empty(), "keys with no effect: {inert:?}");
}

#[test]
fn the_guide_lists_exactly_the_keys_that_are_tested() {
    let tested: BTreeSet<String> = cases()
        .iter()
        .map(|case| case.key)
        .chain(TESTED_IN_CLI_RS)
        .map(str::to_string)
        .collect();
    assert_eq!(documented_keys(), tested);
}

#[test]
fn every_default_and_preset_key_is_in_the_guide() {
    let documented = documented_keys();
    let mut keys = Vec::new();
    leaf_keys("", Config::defaults().as_value(), &mut keys);
    for preset in ["guitar", "ukulele", "charango"] {
        leaf_keys("", Config::preset(preset).unwrap().as_value(), &mut keys);
    }
    let undocumented: Vec<&String> = keys.iter().filter(|k| !documented.contains(*k)).collect();
    assert!(undocumented.is_empty(), "undocumented: {undocumented:?}");
}

#[test]
fn choosing_the_ukulele_draws_the_ukulele_diagrams() {
    for format in ["text", "html", "pdf"] {
        let named = render("{diagrams: ukulele}\n[Am]Hello\n", format, &[]).0;
        let guitar = render(DIAGRAM_SONG, format, &[]).0;
        assert_ne!(named, guitar, "{format}");
        for args in [["--instrument", "ukulele"], ["--config", "ukulele"]] {
            let chosen = render(DIAGRAM_SONG, format, &args).0;
            assert_eq!(chosen, named, "{format} {args:?}");
        }
    }
}

#[test]
fn an_instrument_named_by_the_song_wins_over_the_chosen_one() {
    let song = "{diagrams: guitar}\n[Am]Hello\n";
    let plain = render(song, "text", &[]).0;
    let chosen = render(song, "text", &["--instrument", "ukulele"]).0;
    assert_eq!(chosen, plain);
}
