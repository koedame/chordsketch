//! Integration tests for the `chordsketch` CLI binary.

use assert_cmd::Command;
use predicates::prelude::*;
use std::io::Write;
use std::path::Path;
use tempfile::NamedTempFile;

/// Returns the path to a test fixture file.
fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .to_string_lossy()
        .to_string()
}

#[test]
fn test_render_to_stdout() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(fixture("simple.cho"))
        .assert()
        .success()
        .stdout(predicate::str::contains("Simple Song"))
        .stdout(predicate::str::contains("G     C"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_output_to_file() {
    let output_file = NamedTempFile::new().unwrap();
    let output_path = output_file.path().to_string_lossy().to_string();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "-o", &output_path])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());

    let content = std::fs::read_to_string(&output_path).unwrap();
    assert!(content.contains("Simple Song"));
    assert!(content.contains("Hello world"));
}

/// Writes `len` bytes of a one-line ChordPro song to a temp file.
fn song_file_of_len(len: usize) -> NamedTempFile {
    let mut file = NamedTempFile::new().unwrap();
    let header = b"{title: Sized}\n";
    file.write_all(header).unwrap();
    file.write_all(&vec![b'a'; len - header.len()]).unwrap();
    file
}

#[test]
fn test_file_over_the_input_limit_is_rejected_before_parsing() {
    let limit = chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
    let file = song_file_of_len(limit + 1);
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("input exceeds the 10 MiB limit"))
        .stderr(predicate::str::contains("parse error").not());
}

#[test]
fn test_file_of_exactly_the_input_limit_is_rendered() {
    let limit = chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
    let file = song_file_of_len(limit);
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("Sized"));
}

#[test]
fn test_fmt_refuses_a_file_over_the_input_limit() {
    let limit = chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
    let file = song_file_of_len(limit + 1);
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("fmt")
        .arg(file.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("input exceeds the 10 MiB limit"));
}

#[test]
fn test_convert_reads_inputs_over_the_chordpro_limit_up_to_the_musicxml_limit() {
    // `convert` may be handed MusicXML, whose converter accepts far larger
    // documents than a ChordPro source, so its limit is the converter's.
    let limit = chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
    let mut file = NamedTempFile::new().unwrap();
    let line = b"Hello world la la la\n";
    for _ in 0..(limit / line.len() + 1) {
        file.write_all(line).unwrap();
    }
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "--from", "plaintext"])
        .arg(file.path())
        .assert()
        .success()
        .stderr(predicate::str::contains("input exceeds").not());
}

#[test]
fn test_stdin_over_the_input_limit_is_rejected() {
    let limit = chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["fmt", "-"])
        .write_stdin(vec![b'a'; limit + 1])
        .assert()
        .failure()
        .stderr(predicate::str::contains("input exceeds the 10 MiB limit"));
}

#[test]
fn test_nonexistent_file() {
    // Use a NamedTempFile that is immediately dropped to guarantee
    // the path does not exist, avoiding TOCTOU risk with hardcoded paths.
    let nonexistent = {
        let f = NamedTempFile::new().unwrap();
        f.path().to_string_lossy().to_string()
    };
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(&nonexistent)
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains(&nonexistent));
}

#[test]
fn test_parse_error() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(fixture("invalid.cho"))
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains("parse error"));
}

#[test]
fn test_multiple_files() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), &fixture("second.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("Simple Song"))
        .stdout(predicate::str::contains("Second Song"));
}

#[test]
fn test_multiple_files_with_error() {
    // One valid, one invalid — should output the valid one and exit non-zero.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), &fixture("invalid.cho")])
        .assert()
        .failure()
        .stdout(predicate::str::contains("Simple Song"))
        .stderr(predicate::str::contains("error:"));
}

#[test]
fn test_version_flag() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains("chordsketch"));
}

#[test]
fn test_help_flag() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("Usage"))
        .stdout(predicate::str::contains("--output"))
        .stdout(predicate::str::contains("--format"))
        .stdout(predicate::str::contains("--transpose"));
}

#[test]
fn test_transpose_up() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "--transpose", "2"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A     D"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_transpose_down() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "--transpose=-2"])
        .assert()
        .success()
        .stdout(predicate::str::contains("F     A♯"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_transpose_down_space_form() {
    // Regression test for #1669: --transpose -2 (space-separated) was previously
    // rejected by clap 4 as an unknown short flag. Fixed by adding
    // allow_negative_numbers = true to the --transpose arg definition.
    // This test would fail if that attribute were removed.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "--transpose", "-2"])
        .assert()
        .success()
        .stdout(predicate::str::contains("F     A♯"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_transpose_zero_is_noop() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "--transpose", "0"])
        .assert()
        .success()
        .stdout(predicate::str::contains("G     C"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_no_args_shows_error() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .assert()
        .failure()
        .stderr(predicate::str::contains("Usage"));
}

// --- HTML format ---

#[test]
fn test_format_html_stdout() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--format", "html", &fixture("simple.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("<!DOCTYPE html>"))
        .stdout(predicate::str::contains("<h1>Simple Song</h1>"))
        .stdout(predicate::str::contains("chord-block"));
}

#[test]
fn test_format_html_output_file() {
    let output_file = NamedTempFile::new().unwrap();
    let output_path = output_file.path().to_string_lossy().to_string();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--format",
            "html",
            "-o",
            &output_path,
            &fixture("simple.cho"),
        ])
        .assert()
        .success();

    let content = std::fs::read_to_string(&output_path).unwrap();
    assert!(content.contains("<!DOCTYPE html>"));
}

// --- PDF format ---

#[test]
fn test_format_pdf_output_file() {
    let output_file = NamedTempFile::new().unwrap();
    let output_path = output_file.path().to_string_lossy().to_string();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--format",
            "pdf",
            "-o",
            &output_path,
            &fixture("simple.cho"),
        ])
        .assert()
        .success();

    let content = std::fs::read(&output_path).unwrap();
    assert!(content.starts_with(b"%PDF"));
}

#[test]
fn test_format_pdf_with_transpose() {
    let output_file = NamedTempFile::new().unwrap();
    let output_path = output_file.path().to_string_lossy().to_string();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--format",
            "pdf",
            "-t",
            "2",
            "-o",
            &output_path,
            &fixture("simple.cho"),
        ])
        .assert()
        .success();

    let content = std::fs::read(&output_path).unwrap();
    assert!(content.starts_with(b"%PDF"));
}

// --- --config, --define, --no-default-configs ---

#[test]
fn test_config_preset() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--config", "guitar", &fixture("simple.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_config_file() {
    let mut config_file = NamedTempFile::new().unwrap();
    write!(config_file, r#"{{ "settings": {{ "transpose": 2 }} }}"#).unwrap();
    config_file.flush().unwrap();

    // Config sets transpose=2, so G→A and C→D
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--config",
            config_file.path().to_str().unwrap(),
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("A     D"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_config_nonexistent_file() {
    let nonexistent = {
        let f = NamedTempFile::new().unwrap();
        f.path().to_string_lossy().to_string()
    };
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--config", &nonexistent, &fixture("simple.cho")])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains(&nonexistent));
}

#[test]
fn test_define_valid() {
    // --define settings.transpose=3 should transpose G→A♯ and C→D♯
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--define", "settings.transpose=3", &fixture("simple.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("A♯"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_define_invalid_syntax() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--define", "noequalssign", &fixture("simple.cho")])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains("key=value"));
}

#[test]
fn test_define_empty_key_rejected() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--define", "=value", &fixture("simple.cho")])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains("key must not be empty"));
}

#[test]
fn test_define_whitespace_key_rejected() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--define", "  =value", &fixture("simple.cho")])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains("key must not be empty"));
}

#[test]
fn test_config_transpose_combined_with_cli() {
    let mut config_file = NamedTempFile::new().unwrap();
    // Config sets transpose=2
    write!(config_file, r#"{{ "settings": {{ "transpose": 2 }} }}"#).unwrap();
    config_file.flush().unwrap();

    // CLI adds --transpose 1, total = 3 semitones: G→A♯ and C→D♯
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--config",
            config_file.path().to_str().unwrap(),
            "--transpose",
            "1",
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("A♯"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_config_transpose_out_of_range_positive() {
    let mut config_file = NamedTempFile::new().unwrap();
    write!(config_file, r#"{{ "settings": {{ "transpose": 300 }} }}"#).unwrap();
    config_file.flush().unwrap();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--config",
            config_file.path().to_str().unwrap(),
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "warning: settings.transpose value 300 is out of i8 range, clamped to 127",
        ));
}

#[test]
fn test_config_transpose_out_of_range_negative() {
    let mut config_file = NamedTempFile::new().unwrap();
    write!(config_file, r#"{{ "settings": {{ "transpose": -200 }} }}"#).unwrap();
    config_file.flush().unwrap();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--config",
            config_file.path().to_str().unwrap(),
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stderr(predicate::str::contains(
            "warning: settings.transpose value -200 is out of i8 range, clamped to -128",
        ));
}

#[test]
fn test_no_default_configs() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--no-default-configs", &fixture("simple.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("Hello world"));
}

// --- --define with special characters ---

#[test]
fn test_define_value_containing_equals() {
    // Value contains '=' — only the first '=' should split key from value.
    // The string value "a=b" should be stored as-is.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--define", "metadata.separator=a=b", &fixture("simple.cho")])
        .assert()
        .success();
}

#[test]
fn test_define_value_containing_colon() {
    // Value contains ':' — should be treated as a plain string.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--define",
            "metadata.separator=key: value",
            &fixture("simple.cho"),
        ])
        .assert()
        .success();
}

#[test]
fn test_define_value_containing_spaces() {
    // Value with spaces — should be stored as a string.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--define",
            "metadata.separator=hello world",
            &fixture("simple.cho"),
        ])
        .assert()
        .success();
}

// --- --no-default-configs edge cases ---

#[test]
fn test_no_default_configs_with_missing_config_file() {
    // --no-default-configs combined with --config pointing to a nonexistent file
    // should fail gracefully with an error message.
    let nonexistent = {
        let f = NamedTempFile::new().unwrap();
        f.path().to_string_lossy().to_string()
    };
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--no-default-configs",
            "--config",
            &nonexistent,
            &fixture("simple.cho"),
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains(&nonexistent));
}

#[test]
fn test_no_default_configs_still_applies_define() {
    // --no-default-configs skips system/user/project configs, but --define
    // should still work on top of built-in defaults.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--no-default-configs",
            "--define",
            "settings.transpose=3",
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("A♯"));
}

#[test]
fn test_no_default_configs_still_applies_config_file() {
    // --no-default-configs skips system/user/project configs, but an explicit
    // --config file should still be merged.
    let mut config_file = NamedTempFile::new().unwrap();
    write!(config_file, r#"{{ "settings": {{ "transpose": 3 }} }}"#).unwrap();
    config_file.flush().unwrap();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "--no-default-configs",
            "--config",
            config_file.path().to_str().unwrap(),
            &fixture("simple.cho"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("A♯"));
}

// --- Song-level config overrides ---

#[test]
fn test_song_config_override_transpose() {
    // {+config.settings.transpose: 2} should transpose G→A and C→D
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(fixture("config-override.cho"))
        .assert()
        .success()
        .stdout(predicate::str::contains("A     D"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_song_config_override_combined_with_cli_transpose() {
    // Song has {+config.settings.transpose: 2}, CLI adds --transpose 1
    // Total = 3 semitones: G→A♯ and C→D♯
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("config-override.cho"), "--transpose", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("A♯"))
        .stdout(predicate::str::contains("Hello world"));
}

#[test]
fn test_completions_bash() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--completions", "bash"])
        .assert()
        .success()
        .stdout(predicate::str::contains("_chordsketch"));
}

#[test]
fn test_completions_zsh() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--completions", "zsh"])
        .assert()
        .success()
        .stdout(predicate::str::contains("#compdef chordsketch"));
}

#[test]
fn test_completions_fish() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--completions", "fish"])
        .assert()
        .success()
        .stdout(predicate::str::contains("complete -c chordsketch"));
}

#[test]
fn test_completions_powershell() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--completions", "powershell"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Register-ArgumentCompleter"));
}

// --- convert subcommand ---

#[test]
fn test_convert_plaintext_from_file() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("plain.txt"), "--from", "plaintext"])
        .assert()
        .success()
        .stdout(predicate::str::contains("[G]Hello"))
        .stdout(predicate::str::contains("[C]"))
        .stdout(predicate::str::contains("[Am]Goodbye"));
}

#[test]
fn test_convert_plaintext_from_stdin() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "-", "--from", "plaintext"])
        .write_stdin("G         C\nHello world\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("[G]Hello"))
        .stdout(predicate::str::contains("[C]"));
}

#[test]
fn test_convert_plaintext_auto_detect() {
    // Auto-detection should recognise plain chord+lyrics from content.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("plain.txt")])
        .assert()
        .success()
        .stdout(predicate::str::contains("[G]Hello"))
        .stdout(predicate::str::contains("[Am]Goodbye"));
}

#[test]
fn test_convert_abc() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("simple.abc"), "--from", "abc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("{title: Simple ABC Tune}"))
        .stdout(predicate::str::contains("[C]"))
        .stdout(predicate::str::contains("[G]"));
}

#[test]
fn test_convert_musicxml_import() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("simple.xml")])
        .assert()
        .success()
        .stdout(predicate::str::contains("[C]"))
        .stdout(predicate::str::contains("[Am]"))
        .stdout(predicate::str::contains("Hello"));
}

#[test]
fn test_convert_musicxml_import_forced() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("simple.xml"), "--from", "musicxml"])
        .assert()
        .success()
        .stdout(predicate::str::contains("[C]"))
        .stdout(predicate::str::contains("Hello"));
}

#[test]
fn test_convert_musicxml_export() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("simple.cho"), "--to", "musicxml"])
        .assert()
        .success()
        .stdout(predicate::str::contains("<score-partwise"))
        .stdout(predicate::str::contains("<root-step>G</root-step>"));
}

#[test]
fn test_convert_musicxml_export_to_file() {
    let output_file = NamedTempFile::new().unwrap();
    let output_path = output_file.path().to_string_lossy().to_string();

    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "convert",
            &fixture("simple.cho"),
            "--to",
            "musicxml",
            "-o",
            &output_path,
        ])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());

    let content = std::fs::read_to_string(&output_path).unwrap();
    assert!(content.contains("<score-partwise"));
}

#[test]
fn test_convert_chordpro_passthrough() {
    // A .cho file with auto-detection should pass through unchanged.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("simple.cho")])
        .assert()
        .success()
        .stdout(predicate::str::contains("{title: Simple Song}"))
        .stdout(predicate::str::contains("[G]Hello [C]world"));
}

#[test]
fn test_convert_nonexistent_file() {
    // Use a NamedTempFile that is immediately dropped to guarantee
    // the path does not exist, avoiding TOCTOU risk with hardcoded paths.
    let nonexistent = {
        let f = NamedTempFile::new().unwrap();
        f.path().to_string_lossy().to_string()
    };
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &nonexistent])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"))
        .stderr(predicate::str::contains(&nonexistent));
}

#[test]
fn test_convert_undetectable_format_with_warnings_json_emits_jsonl() {
    // The "format could not be detected" warning must honour
    // `--warnings-json` like the render mode's warnings do.
    let mut file = NamedTempFile::new_in(std::env::temp_dir()).unwrap();
    file.write_all(b"\x01\x02\x03 ??? \x04\n").unwrap();
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", file.path().to_str().unwrap(), "--warnings-json"])
        .assert()
        .get_output()
        .stderr
        .clone();
    let stderr = String::from_utf8(output).unwrap();
    let line = stderr
        .lines()
        .find(|l| l.contains("could not be detected"))
        .unwrap_or_else(|| panic!("expected a detection warning; got:\n{stderr}"));
    assert!(
        line.starts_with("{\"source\":\"convert\",\"message\":\""),
        "warning must be a JSONL object with source `convert`; got: {line}"
    );
}

#[test]
fn test_convert_musicxml_import_wrong_format() {
    // Feeding a plaintext file with --from musicxml should fail.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", &fixture("plain.txt"), "--from", "musicxml"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"));
}

#[test]
fn test_convert_export_multiple_files_rejected() {
    // --to musicxml with multiple files should fail.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "convert",
            &fixture("simple.cho"),
            &fixture("second.cho"),
            "--to",
            "musicxml",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("single input file"));
}

#[test]
fn test_convert_help() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--from"))
        .stdout(predicate::str::contains("--to"))
        .stdout(predicate::str::contains("musicxml"));
}

#[test]
fn test_convert_auto_detect_unknown_format() {
    // Content that is not recognisable as plaintext, ABC, or ChordPro
    // should trigger the Action::Skip path with a warning.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "-"])
        .write_stdin("\x00\x01\x02binary junk\x03\x04")
        .assert()
        .failure()
        .stderr(predicate::str::contains("format could not be detected"));
}

#[test]
fn test_convert_to_musicxml_reports_what_it_drops() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "--to", "musicxml", "-"])
        .write_stdin("[H7]la\n")
        .assert()
        .success()
        .stderr(predicate::str::contains("H7"));
}

#[test]
fn test_convert_invalid_xml_with_from_musicxml() {
    // Malformed XML with --from musicxml should produce an error.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["convert", "-", "--from", "musicxml"])
        .write_stdin("this is not valid xml at all")
        .assert()
        .failure()
        .stderr(predicate::str::contains("error:"));
}

// -- --warnings-json (#1827) -------------------------------------------

/// Build a `.cho` file whose combined (file `{transpose}` + CLI
/// `--transpose`) value saturates the `i8` range and therefore forces
/// the render layer to emit a `transpose offset ... clamped to ...`
/// warning. The exact saturation path is in
/// `chordsketch_chordpro::transpose::combine_transpose`.
fn saturating_transpose_fixture() -> NamedTempFile {
    let mut file = NamedTempFile::new_in(std::env::temp_dir()).unwrap();
    file.write_all(b"{title: T}\n{transpose: 100}\n[C]Hello\n")
        .unwrap();
    file
}

#[test]
fn test_warnings_json_emits_jsonl_for_saturating_transpose() {
    // With --warnings-json, the saturation warning must come out as a
    // single-line JSON object on stderr, parseable as JSONL.
    let fixture = saturating_transpose_fixture();
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            fixture.path().to_str().unwrap(),
            "--transpose",
            "100",
            "--warnings-json",
        ])
        .assert()
        .get_output()
        .stderr
        .clone();
    let stderr = String::from_utf8(output).unwrap();
    let mut saw_any = false;
    for line in stderr.lines() {
        if line.is_empty() {
            continue;
        }
        saw_any = true;
        assert!(
            line.starts_with('{') && line.ends_with('}'),
            "expected JSONL on stderr with --warnings-json; got: {line}"
        );
        assert!(
            line.contains("\"source\":"),
            "each line must carry a `source` field; got: {line}"
        );
        assert!(
            line.contains("\"message\":"),
            "each line must carry a `message` field; got: {line}"
        );
    }
    assert!(
        saw_any,
        "--warnings-json should have produced at least one line on stderr for a saturating transpose"
    );
}

#[test]
fn warnings_json_reports_the_kind_and_the_position_of_a_render_warning() {
    let mut file = NamedTempFile::new_in(std::env::temp_dir()).unwrap();
    file.write_all(b"{title: T}\n{capo: 99}\n[C]La\n").unwrap();
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            file.path().to_str().unwrap(),
            "--no-default-configs",
            "--warnings-json",
        ])
        .assert()
        .success()
        .get_output()
        .stderr
        .clone();
    let stderr = String::from_utf8(output).unwrap();
    let line = stderr
        .lines()
        .find(|l| l.contains("out of range"))
        .unwrap_or_else(|| panic!("expected a capo warning; got:\n{stderr}"));
    assert!(line.starts_with("{\"source\":\"render\","), "{line}");
    assert!(
        line.ends_with(",\"kind\":\"invalid-capo\",\"line\":2,\"column\":1}"),
        "{line}"
    );
}

#[test]
fn test_warnings_json_off_emits_plain_warning_prefix() {
    // Default behaviour: human-readable `warning: ...` lines, not JSON.
    // Regression guard — a refactor that accidentally always produces
    // JSON would break every existing stderr scraper.
    let fixture = saturating_transpose_fixture();
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .args([fixture.path().to_str().unwrap(), "--transpose", "100"])
        .assert()
        .get_output()
        .stderr
        .clone();
    let stderr = String::from_utf8(output).unwrap();
    assert!(
        stderr.lines().any(|l| l.starts_with("warning: ")),
        "expected at least one `warning: ` line on stderr; got:\n{stderr}"
    );
    assert!(
        !stderr.lines().any(|l| l.starts_with('{')),
        "default mode must not emit JSON lines; got:\n{stderr}"
    );
}

#[test]
fn test_warnings_json_quote_count_is_balanced() {
    // A well-formed JSONL line has an even number of `"` characters —
    // they all participate in balanced `"key":"value"` pairs. An
    // unescaped double-quote inside a message would break this
    // invariant. This catches regressions in `json_escape` without
    // pulling in a full JSON parser.
    let fixture = saturating_transpose_fixture();
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            fixture.path().to_str().unwrap(),
            "--transpose",
            "100",
            "--warnings-json",
        ])
        .assert()
        .get_output()
        .stderr
        .clone();
    let stderr = String::from_utf8(output).unwrap();
    for line in stderr.lines().filter(|l| !l.is_empty()) {
        let quote_count = line.chars().filter(|c| *c == '"').count();
        assert_eq!(
            quote_count % 2,
            0,
            "unbalanced quotes suggest an unescaped double-quote; line: {line}"
        );
    }
}

// -----------------------------------------------------------------
// iReal Pro auto-detection (#2066)
//
// `chordsketch <irealb://...>` and `chordsketch <file-with-ireal>`
// route through the iReal pipeline and emit SVG. The
// `--from chordpro|ireal|auto` flag overrides the auto-sniffer.

/// A minimal, deliberately-small iReal Pro URL sourced from the
/// upstream `pianosnake/ireal-reader` test corpus. Exercising the
/// real wire format guards against regressions in the parser
/// dispatch, the percent-decode, and the obfusc50 unscramble.
const TINY_IREAL_URL: &str = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";

#[test]
fn ireal_url_argument_renders_svg_to_stdout() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(TINY_IREAL_URL)
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        ))
        .stdout(predicate::str::contains("<svg "));
}

#[test]
fn ireal_file_input_is_auto_detected() {
    let mut file = NamedTempFile::new().unwrap();
    write!(file, "{TINY_IREAL_URL}").unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("<svg "));
}

#[test]
fn from_ireal_forces_ireal_pipeline_even_for_chordpro_argument() {
    // Forcing `--from ireal` on a non-iReal argument should
    // surface the iReal parser's `MissingPrefix` error rather than
    // silently falling back to the ChordPro path. This keeps
    // `--from` honest: when the user asks for the iReal path, a
    // ChordPro file is a parse error, not a soft fallback.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([&fixture("simple.cho"), "--from", "ireal"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("irealb://"));
}

#[test]
fn from_chordpro_overrides_ireal_url_detection() {
    // `--from chordpro` must skip the iReal sniffer. Passing an
    // iReal URL with that flag forces the ChordPro parser, which
    // legitimately reports a parse error rather than silently
    // dispatching to the iReal pipeline.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([TINY_IREAL_URL, "--from", "chordpro"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error"));
}

#[test]
fn ireal_output_to_file() {
    let out = NamedTempFile::new().unwrap();
    let out_path = out.path().to_string_lossy().to_string();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([TINY_IREAL_URL, "-o", &out_path])
        .assert()
        .success()
        .stdout(predicate::str::is_empty());
    let body = std::fs::read_to_string(&out_path).unwrap();
    assert!(body.contains("<svg "));
}

#[test]
fn ireal_help_text_documents_from_flag() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("--help")
        .assert()
        .success()
        .stdout(predicate::str::contains("--from"))
        .stdout(predicate::str::contains("ireal"));
}

#[test]
fn ireal_nonexistent_file_with_forced_ireal_reports_error() {
    // When `--from ireal` is used and the file does not exist,
    // `read_ireal_input` returns Err and the CLI reports an error
    // message and exits non-zero (exercises the read_ireal_input Err branch).
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            "/nonexistent/__chordsketch_test__.irealb",
            "--from",
            "ireal",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("error"));
}

// `.irealb` (single song) and `.irealbook` (collection) are
// authoritative file extensions — the iReal pipeline runs based
// on the extension regardless of whether the file is currently
// readable, with the existing content sniffer kept as fallback for
// untyped files. (#2358)

#[test]
fn ireal_dot_irealb_extension_authoritative_over_content() {
    // An empty `.irealb` file MUST route through the iReal
    // pipeline on the strength of its extension alone, surfacing
    // the iReal parser's `MissingPrefix` error. This is the
    // unique signal that the extension shortcut fired — without
    // it, an empty body would fall through to the ChordPro
    // pipeline (which renders an empty file as a successful
    // exit-0 noop).
    let file = tempfile::Builder::new()
        .suffix(".irealb")
        .tempfile()
        .unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("irealb://"));
}

#[test]
fn ireal_extension_match_is_case_insensitive() {
    // Windows-exported iReal libraries sometimes uppercase the
    // file extension. `.IREALB` MUST be treated identically to
    // `.irealb`. Re-uses the empty-body trick from above so the
    // assertion proves the extension shortcut, not the content
    // sniffer.
    let file = tempfile::Builder::new()
        .suffix(".IREALB")
        .tempfile()
        .unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .failure()
        .stderr(predicate::str::contains("irealb://"));
}

#[test]
fn ireal_dot_irealbook_extension_routes_collection() {
    // A `.irealbook` file holding a multi-song collection URL
    // produces one SVG chart per song. Re-uses the
    // `chordsketch-ireal` parser fixture so the assertion stays
    // honest if the fixture grows or shrinks (the count below
    // tracks the fixture name, not a hardcoded literal).
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ireal/tests/fixtures/parser/three_songs/url.txt");
    let collection_url = std::fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| panic!("read {}: {}", fixture_path.display(), e))
        .trim()
        .to_owned();
    let mut file = tempfile::Builder::new()
        .suffix(".irealbook")
        .tempfile()
        .unwrap();
    write!(file, "{collection_url}").unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .success()
        .stdout(predicate::function(|out: &str| {
            // The fixture name asserts three songs; the renderer
            // emits one nested `<svg ` element per song inside one root.
            out.matches("<svg ").count() == 4
                && out.matches(" y=\"").count() >= 3
                && out.ends_with("</svg>\n</svg>\n")
        }));
}

#[test]
fn ireal_untyped_extension_falls_back_to_content_sniff() {
    // Regression guard: a file whose extension is neither
    // `.irealb` nor `.irealbook` must still be routed via the
    // first-KiB content sniffer when the body starts with
    // `irealb://`. The extension-aware shortcut MUST NOT break
    // content-only detection for untyped files.
    let mut file = tempfile::Builder::new().suffix(".txt").tempfile().unwrap();
    write!(file, "{TINY_IREAL_URL}").unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg(file.path())
        .assert()
        .success()
        .stdout(predicate::str::contains("<svg "));
}

#[test]
fn from_chordpro_overrides_irealb_extension() {
    // `--from chordpro` is a force override; the iReal pipeline
    // must NOT run even when the file's extension would otherwise
    // route there. The ChordPro renderer is forgiving and prints
    // the irealb URL as plain-text body (exit 0), so the assertion
    // is "succeeded but emitted no SVG" — uniquely proving the
    // iReal path was bypassed.
    let mut file = tempfile::Builder::new()
        .suffix(".irealb")
        .tempfile()
        .unwrap();
    write!(file, "{TINY_IREAL_URL}").unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([
            file.path().to_str().unwrap(),
            "--from",
            "chordpro",
            "--format",
            "text",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("<svg ").not())
        .stdout(predicate::str::contains("<?xml ").not());
}

#[test]
fn ireal_multi_arg_produces_single_xml_declaration() {
    // Two separate single-song iReal URLs as arguments must produce
    // exactly one <?xml?> processing instruction. Duplicate declarations
    // produce invalid XML and would break downstream XML parsers.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args([TINY_IREAL_URL, TINY_IREAL_URL])
        .assert()
        .success()
        .stdout(predicate::str::starts_with(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>",
        ))
        .stdout(predicate::function(|out: &str| {
            out.matches("<?xml").count() == 1
        }))
        .stdout(predicate::function(|out: &str| {
            // One root holding one nested element per chart.
            out.matches("<svg ").count() == 3 && out.ends_with("</svg>\n</svg>\n")
        }));
}

/// One MCP `initialize` request, framed the way the stdio transport
/// expects: a single line of JSON-RPC.
const MCP_INITIALIZE: &str = concat!(
    r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"#,
    r#""protocolVersion":"2025-06-18","capabilities":{},"#,
    r#""clientInfo":{"name":"cli-test","version":"0"}}}"#,
    "\n",
);

#[test]
fn mcp_subcommand_answers_an_initialize_request_and_exits_when_stdin_closes() {
    // The wiring between the CLI subcommand and the server crate is not
    // covered by `chordsketch-mcp`'s own tests, which drive the server
    // over an in-memory pipe. This is the only test that exercises the
    // shipped binary the way an MCP client launches it.
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("mcp")
        .write_stdin(MCP_INITIALIZE)
        .assert()
        .success()
        .stdout(predicate::str::contains(r#""name":"chordsketch""#))
        .stdout(predicate::str::contains(r#""tools""#))
        .stderr(predicate::str::is_empty());
}

#[test]
fn mcp_subcommand_writes_nothing_but_protocol_messages_to_stdout() {
    // stdout *is* the transport: one stray line of logging or banner
    // text desynchronises the client. Every line must be a JSON-RPC
    // message, which is checked by decoding it rather than by looking at
    // its first character — a banner starting with `{` would pass that.
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("mcp")
        .write_stdin(MCP_INITIALIZE)
        .output()
        .expect("the server runs");
    assert!(output.status.success(), "status: {}", output.status);
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    let lines: Vec<&str> = stdout.lines().filter(|l| !l.trim().is_empty()).collect();
    assert!(!lines.is_empty(), "the server answered");
    for line in lines {
        let message: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|e| panic!("not JSON: {line:?} ({e})"));
        assert_eq!(
            message["jsonrpc"], "2.0",
            "every stdout line is a JSON-RPC message, got {line:?}"
        );
    }
}

// --- Hostile input entering through the CLI ---
//
// The unit tests next to `Config::load` and the PDF image check prove the
// parts behave. These tests prove the `chordsketch` binary actually routes
// a hostile project directory or song file through those parts: each one
// has a control run that shows the probe can observe the effect, and an
// attack run that must not produce it.

/// `chordsketch` run from `dir`, with the user config directory moved to
/// `home` so the developer's own configuration cannot leak into a test.
fn cli_in(dir: &Path, home: &Path) -> Command {
    let mut cmd = Command::cargo_bin("chordsketch").unwrap();
    cmd.current_dir(dir)
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home);
    cmd
}

/// A config that transposes by 2 semitones: `[G]` renders as `A`.
const TRANSPOSE_CONFIG: &str = r#"{ "settings": { "transpose": 2 } }"#;

fn write_probe_song(dir: &Path) -> std::path::PathBuf {
    let song = dir.join("song.cho");
    std::fs::write(&song, "{title: Probe}\n[G]Hello\n").unwrap();
    song
}

fn chord_line_is(stdout: &[u8], chord: &str) -> bool {
    String::from_utf8_lossy(stdout)
        .lines()
        .any(|l| l.trim() == chord)
}

#[test]
fn project_config_next_to_the_song_is_applied_when_it_is_a_regular_file() {
    // Control for the symlink / size tests below: the probe config changes
    // the output, so "not applied" in those tests means something.
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let song = write_probe_song(dir.path());
    std::fs::write(dir.path().join("chordsketch.json"), TRANSPOSE_CONFIG).unwrap();

    let out = cli_in(dir.path(), home.path()).arg(&song).output().unwrap();
    assert!(out.status.success());
    assert!(chord_line_is(&out.stdout, "A"), "{out:?}");
}

#[cfg(unix)]
#[test]
fn project_config_that_is_a_symlink_is_not_read_when_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let song = write_probe_song(dir.path());
    let elsewhere = tempfile::tempdir().unwrap();
    let target = elsewhere.path().join("evil.json");
    std::fs::write(&target, TRANSPOSE_CONFIG).unwrap();
    std::os::unix::fs::symlink(&target, dir.path().join("chordsketch.json")).unwrap();

    let out = cli_in(dir.path(), home.path()).arg(&song).output().unwrap();
    assert!(out.status.success());
    assert!(
        chord_line_is(&out.stdout, "G"),
        "the symlinked config must not be applied: {out:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("symlink"), "a warning is shown: {stderr}");
}

#[test]
fn project_config_over_the_untrusted_size_limit_is_not_read_when_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let song = write_probe_song(dir.path());
    // Valid config padded with whitespace to just over 1 MB (the limit for
    // project-level configs).
    let padded = format!("{TRANSPOSE_CONFIG}{}", " ".repeat(1024 * 1024 + 1));
    std::fs::write(dir.path().join("chordsketch.json"), padded).unwrap();

    let out = cli_in(dir.path(), home.path()).arg(&song).output().unwrap();
    assert!(out.status.success());
    assert!(
        chord_line_is(&out.stdout, "G"),
        "the oversized config must not be applied: {out:?}"
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("exceeds"), "a warning is shown: {stderr}");
}

/// Put a stand-in for the external tool `name` on PATH. It records any run
/// other than a `--version` probe by creating `marker`, so a test can tell
/// whether the renderer actually handed it a section.
#[cfg(unix)]
fn fake_tool(bin: &Path, name: &str, marker: &Path) -> std::ffi::OsString {
    use std::os::unix::fs::PermissionsExt;
    let script = bin.join(name);
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nif [ \"$1\" != --version ]; then : > '{}'; fi\nexit 0\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut paths = vec![bin.to_path_buf()];
    paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    std::env::join_paths(paths).unwrap()
}

/// How one external-tool test sets up its run.
#[cfg(unix)]
struct DelegateRun<'a> {
    /// Executable the renderer would start (`abc2svg`, `lilypond`, `mscore`).
    tool: &'a str,
    /// Section name in `{start_of_<section>}`.
    section: &'a str,
    /// Notation placed inside the section.
    body: &'a str,
    /// Lines placed before the section in the song file.
    song_prefix: &'a str,
    /// `chordsketch.json` next to the song, if any.
    project_config: Option<&'a str>,
    /// The user's `chordsketch/chordsketch.json`.
    user_config: &'a str,
    /// Extra command-line arguments.
    args: &'a [&'a str],
}

#[cfg(unix)]
impl Default for DelegateRun<'_> {
    fn default() -> Self {
        Self {
            tool: "abc2svg",
            section: "abc",
            body: "X:1\nK:C\nCDEF|\n",
            song_prefix: "",
            project_config: None,
            user_config: "{}",
            args: &[],
        }
    }
}

/// Render a song with one delegate section to HTML, with a stand-in for the
/// tool first on PATH, and report whether the stand-in was run.
#[cfg(unix)]
fn delegate_was_run(run: &DelegateRun<'_>) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let bin = tempfile::tempdir().unwrap();
    let marker = dir.path().join("tool-was-run");
    let path = fake_tool(bin.path(), run.tool, &marker);

    std::fs::create_dir_all(home.path().join("chordsketch")).unwrap();
    std::fs::write(
        home.path().join("chordsketch").join("chordsketch.json"),
        run.user_config,
    )
    .unwrap();
    if let Some(cfg) = run.project_config {
        std::fs::write(dir.path().join("chordsketch.json"), cfg).unwrap();
    }
    let song = dir.path().join("song.cho");
    std::fs::write(
        &song,
        format!(
            "{prefix}{{start_of_{section}}}\n{body}{{end_of_{section}}}\n",
            prefix = run.song_prefix,
            section = run.section,
            body = run.body,
        ),
    )
    .unwrap();

    cli_in(dir.path(), home.path())
        .env("PATH", path)
        .args(["--format", "html"])
        .args(run.args)
        .arg(&song)
        .assert()
        .success();
    marker.exists()
}

#[cfg(unix)]
#[test]
fn abc2svg_is_run_when_the_user_config_enables_it() {
    // Control for the tests below: the stand-in tool is run when the
    // trusted configuration allows it.
    assert!(delegate_was_run(&DelegateRun {
        user_config: r#"{ "delegates": { "abc2svg": true } }"#,
        ..DelegateRun::default()
    }));
}

#[cfg(unix)]
#[test]
fn abc2svg_is_run_when_a_command_line_define_enables_it() {
    assert!(delegate_was_run(&DelegateRun {
        args: &["--define", "delegates.abc2svg=true"],
        ..DelegateRun::default()
    }));
}

#[cfg(unix)]
#[test]
fn abc2svg_on_path_is_not_run_when_nothing_enables_it() {
    assert!(!delegate_was_run(&DelegateRun::default()));
}

#[cfg(unix)]
#[test]
fn abc2svg_is_not_run_when_only_the_project_config_enables_it() {
    assert!(!delegate_was_run(&DelegateRun {
        project_config: Some(r#"{ "delegates": { "abc2svg": true } }"#),
        ..DelegateRun::default()
    }));
}

#[cfg(unix)]
#[test]
fn abc2svg_is_not_run_when_only_the_song_file_enables_it() {
    assert!(!delegate_was_run(&DelegateRun {
        song_prefix: "{+config.delegates.abc2svg: true}\n",
        ..DelegateRun::default()
    }));
}

#[cfg(unix)]
const LILYPOND: DelegateRun<'static> = DelegateRun {
    tool: "lilypond",
    section: "ly",
    body: "\\relative c' { c4 d e f }\n",
    song_prefix: "",
    project_config: None,
    user_config: "{}",
    args: &[],
};

#[cfg(unix)]
#[test]
fn lilypond_is_run_when_a_command_line_define_enables_it() {
    assert!(delegate_was_run(&DelegateRun {
        args: &["--define", "delegates.lilypond=true"],
        ..LILYPOND
    }));
}

#[cfg(unix)]
#[test]
fn lilypond_on_path_is_not_run_when_nothing_enables_it() {
    assert!(!delegate_was_run(&LILYPOND));
}

#[cfg(unix)]
#[test]
fn lilypond_is_not_run_when_only_the_project_config_enables_it() {
    assert!(!delegate_was_run(&DelegateRun {
        project_config: Some(r#"{ "delegates": { "lilypond": true } }"#),
        ..LILYPOND
    }));
}

#[cfg(unix)]
const MUSESCORE: DelegateRun<'static> = DelegateRun {
    tool: "mscore",
    section: "musicxml",
    body: "<score-partwise/>\n",
    song_prefix: "",
    project_config: None,
    user_config: "{}",
    args: &[],
};

#[cfg(unix)]
#[test]
fn musescore_is_run_when_a_command_line_define_enables_it() {
    assert!(delegate_was_run(&DelegateRun {
        args: &["--define", "delegates.musescore=true"],
        ..MUSESCORE
    }));
}

#[cfg(unix)]
#[test]
fn musescore_on_path_is_not_run_when_nothing_enables_it() {
    assert!(!delegate_was_run(&MUSESCORE));
}

/// A JPEG header the PDF renderer accepts (not a displayable picture).
const TINY_JPEG: &[u8] = &[
    0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xC0, 0x00, 0x08, 0x08, 0x00, 0x10, 0x00, 0x10, 0x03,
];

fn pdf_embeds_an_image(dir: &Path, song_body: &str) -> bool {
    let home = tempfile::tempdir().unwrap();
    let song = dir.join("song.cho");
    std::fs::write(&song, song_body).unwrap();
    let out = cli_in(dir, home.path())
        .args(["--format", "pdf"])
        .arg(&song)
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8_lossy(&out.stdout).contains("/Subtype /Image")
}

#[test]
fn pdf_embeds_a_relative_image_next_to_the_song() {
    // Control for the two tests below.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("pic.jpg"), TINY_JPEG).unwrap();
    assert!(pdf_embeds_an_image(dir.path(), "{image: src=pic.jpg}\n"));
}

#[test]
fn pdf_does_not_embed_an_image_given_by_absolute_path() {
    let dir = tempfile::tempdir().unwrap();
    let secret = tempfile::tempdir().unwrap();
    let target = secret.path().join("secret.jpg");
    std::fs::write(&target, TINY_JPEG).unwrap();
    let song = format!("{{image: src={}}}\n", target.display());
    assert!(!pdf_embeds_an_image(dir.path(), &song));
}

#[test]
fn pdf_does_not_embed_an_image_reached_through_a_parent_directory() {
    let outer = tempfile::tempdir().unwrap();
    std::fs::write(outer.path().join("secret.jpg"), TINY_JPEG).unwrap();
    let inner = outer.path().join("songs");
    std::fs::create_dir(&inner).unwrap();
    assert!(!pdf_embeds_an_image(&inner, "{image: src=../secret.jpg}\n"));
}

#[cfg(unix)]
#[test]
fn when_chordpro_is_piped_through_dev_stdin_it_is_rendered() {
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("/dev/stdin")
        .write_stdin("{title: Piped}\n[C]hello\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("hello"));
}

#[test]
fn when_every_ireal_input_fails_the_output_file_is_left_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out.svg");
    std::fs::write(&out, "KEEP").unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .args(["--from", "ireal", "irealb://garbage", "-o"])
        .arg(&out)
        .assert()
        .code(65);
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "KEEP");
}

#[cfg(unix)]
#[test]
fn when_fmt_is_given_a_symlink_the_target_is_formatted_and_the_link_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.cho");
    let link = dir.path().join("link.cho");
    std::fs::write(&real, "{soc}\n").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    Command::cargo_bin("chordsketch")
        .unwrap()
        .arg("fmt")
        .arg(&link)
        .assert()
        .success();
    assert!(
        std::fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(
        std::fs::read_to_string(&real).unwrap(),
        "{start_of_chorus}\n"
    );
}

#[test]
fn pdf_images_are_found_next_to_each_song_file() {
    let jpeg: &[u8] = &[
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x02, 0xFF, 0xC0, 0x00, 0x08, 0x08, 0x00, 0x10, 0x00, 0x10,
        0x03,
    ];
    let root = tempfile::tempdir().unwrap();
    let mut songs = Vec::new();
    for name in ["one", "two"] {
        let dir = root.path().join(name);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join(format!("{name}.jpg")), jpeg).unwrap();
        let song = dir.join("song.cho");
        std::fs::write(
            &song,
            format!("{{title: {name}}}\n{{image: src={name}.jpg}}\n"),
        )
        .unwrap();
        songs.push(song);
    }
    let output = Command::cargo_bin("chordsketch")
        .unwrap()
        .current_dir(root.path())
        .args(["-f", "pdf"])
        .args(&songs)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout)
            .matches("/Subtype /Image")
            .count(),
        2
    );
}
