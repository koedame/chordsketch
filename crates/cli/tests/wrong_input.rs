//! Input and options the CLI cannot honour are errors, not silently ignored.

use assert_cmd::Command;
use predicates::prelude::*;
use std::path::PathBuf;
use tempfile::TempDir;

const IREAL_URL: &str = "irealb://%54=%66==%41%66%72%6F=%43==%31%72%33%34%4C%62%4B%63%75%37,%37%47,%2D%20%3E%43,%44,%37%42,%2D%23%46,%47%7C,%37%44,%41%2D,%45,%2D%45%7C,%37%42,%2D%23%46,%45%2D,%7C%44%3C%34%33%54%7C%43,%44%2D%37,%7C%46,%47%37,%43%20%7C%20==%31%34%30=%33";

fn chordsketch() -> Command {
    let mut command = Command::cargo_bin("chordsketch").unwrap();
    command.arg("--no-default-configs");
    command
}

/// The binary without any leading option, for subcommands and iReal input.
fn bare() -> Command {
    Command::cargo_bin("chordsketch").unwrap()
}

fn file(dir: &TempDir, name: &str, content: &str) -> PathBuf {
    let path = dir.path().join(name);
    std::fs::write(&path, content).unwrap();
    path
}

// --- iReal Pro input ---

#[test]
fn an_option_only_chordpro_reads_is_rejected_for_ireal_input() {
    for option in [
        &["--format", "pdf"][..],
        &["--format", "text"],
        &["--transpose", "3"],
        &["--transpose", "0"],
        &["--config", "guitar"],
        &["--define", "settings.transpose=1"],
        &["--no-default-configs"],
        &["--instrument", "piano"],
        &["--warnings-json"],
    ] {
        bare()
            .args(option)
            .arg(IREAL_URL)
            .assert()
            .code(2)
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains(option[0]));
    }
}

#[test]
fn ireal_and_chordpro_inputs_in_one_run_exit_2_without_output() {
    let dir = TempDir::new().unwrap();
    let ireal = file(&dir, "s.irealb", IREAL_URL);
    let chordpro = file(&dir, "a.cho", "[C]a\n");
    for inputs in [[&ireal, &chordpro], [&chordpro, &ireal]] {
        bare()
            .args(inputs)
            .assert()
            .code(2)
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains("cannot be rendered in one run"));
    }
}

#[test]
fn a_missing_file_next_to_ireal_input_exits_66_and_the_chart_is_written() {
    bare()
        .args([IREAL_URL, "/nonexistent/__missing__.cho"])
        .assert()
        .code(66)
        .stdout(predicate::str::contains("<svg "));
}

#[cfg(unix)]
#[test]
fn ireal_input_from_a_pipe_is_detected() {
    bare()
        .arg("/dev/stdin")
        .write_stdin(IREAL_URL)
        .assert()
        .success()
        .stdout(predicate::str::contains("<svg "));
}

#[test]
fn ireal_input_with_a_byte_order_mark_is_detected() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "chart.txt", &format!("\u{feff}{IREAL_URL}"));
    bare()
        .arg(path)
        .assert()
        .success()
        .stdout(predicate::str::contains("<svg "));
}

#[test]
fn fmt_leaves_an_ireal_file_as_it_is() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "s.irealb", IREAL_URL);
    bare().arg("fmt").arg(&path).assert().code(65);
    assert_eq!(std::fs::read_to_string(&path).unwrap(), IREAL_URL);
}

#[test]
fn convert_rejects_ireal_input_in_both_directions() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "s.irealb", IREAL_URL);
    for direction in [&[][..], &["--to", "musicxml"]] {
        bare()
            .arg("convert")
            .args(direction)
            .arg(&path)
            .assert()
            .code(65)
            .stdout(predicate::str::is_empty())
            .stderr(predicate::str::contains(
                "iReal Pro input cannot be converted",
            ));
    }
}

// --- parse errors ---

#[test]
fn fmt_reports_a_parse_error_and_does_not_rewrite_the_file() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "bad.cho", "{t:x}\n[C x\n");
    for check in [&["--check"][..], &[]] {
        bare()
            .arg("fmt")
            .args(check)
            .arg(&path)
            .assert()
            .code(65)
            .stderr(predicate::str::contains("parse error"));
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{t:x}\n[C x\n");
}

#[test]
fn convert_to_musicxml_with_a_parse_error_exits_65() {
    bare()
        .args(["convert", "--to", "musicxml", "-"])
        .write_stdin("{title: B}\n[C x\n")
        .assert()
        .code(65)
        .stderr(predicate::str::contains("parse error"));
}

#[test]
fn convert_to_musicxml_with_two_songs_exits_65_without_output() {
    bare()
        .args(["convert", "--to", "musicxml", "-"])
        .write_stdin("{title: One}\n[C]a\n{new_song}\n{title: Two}\n[D]b\n")
        .assert()
        .code(65)
        .stdout(predicate::str::is_empty())
        .stderr(predicate::str::contains("holds 2 songs"));
}

#[test]
fn convert_to_musicxml_accepts_a_song_after_a_leading_new_song() {
    bare()
        .args(["convert", "--to", "musicxml", "-"])
        .write_stdin("{new_song}\n{title: Only}\n[C]a\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("Only"));
}

#[test]
fn convert_to_musicxml_rejects_the_import_format() {
    bare()
        .args(["convert", "--to", "musicxml", "--from", "abc", "-"])
        .write_stdin("[C]a\n")
        .assert()
        .code(2);
}

#[test]
fn convert_to_musicxml_reports_what_it_drops_as_json_on_request() {
    bare()
        .args(["convert", "--to", "musicxml", "--warnings-json", "-"])
        .write_stdin("{comment: hi}\n[C]a\n")
        .assert()
        .success()
        .stderr(predicate::str::starts_with("{\"source\":\"convert\""));
}

#[test]
fn convert_reports_an_undetectable_format_as_an_error() {
    bare()
        .args(["convert", "-"])
        .write_stdin("zzz\n")
        .assert()
        .code(65)
        .stderr(predicate::str::starts_with("error: "));
}

#[test]
fn convert_separates_inputs_that_do_not_end_with_a_newline() {
    let dir = TempDir::new().unwrap();
    let a = file(&dir, "a.cho", "{title: A}\n[C]x");
    let b = file(&dir, "b.cho", "{title: B}\n[D]y");
    bare()
        .arg("convert")
        .args([a, b])
        .assert()
        .success()
        .stdout("{title: A}\n[C]x\n{new_song}\n{title: B}\n[D]y");
}

// --- options ---

#[test]
fn an_unknown_instrument_exits_2() {
    for name in ["nonsense", ""] {
        chordsketch()
            .args(["--instrument", name, "-"])
            .assert()
            .code(2);
    }
}

#[test]
fn a_listed_instrument_is_accepted_in_any_case() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "a.cho", "[C]a\n");
    for name in ["Guitar", "uke", "keys"] {
        chordsketch()
            .args(["--instrument", name])
            .arg(&path)
            .assert()
            .success();
    }
}

#[test]
fn a_transpose_define_that_is_not_a_whole_number_exits_2() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "a.cho", "[C]a\n");
    for value in ["abc", "1.5", "\"2\""] {
        chordsketch()
            .args(["--define", &format!("settings.transpose={value}")])
            .arg(&path)
            .assert()
            .code(2)
            .stderr(predicate::str::contains("whole number"));
    }
}

#[test]
fn a_transpose_in_a_config_file_that_is_not_a_number_exits_78() {
    let dir = TempDir::new().unwrap();
    let config = file(&dir, "c.json", "{ settings: { transpose: \"abc\" } }");
    let path = file(&dir, "a.cho", "[C]a\n");
    chordsketch()
        .arg("--config")
        .arg(config)
        .arg(path)
        .assert()
        .code(78);
}

// --- output ---

#[test]
fn an_output_name_of_another_format_exits_2_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "a.cho", "[C]a\n");
    for (format, name) in [
        ("text", "s.pdf"),
        ("pdf", "s.html"),
        ("html", "s.txt"),
        ("text", "s.cho"),
    ] {
        let out = dir.path().join(name);
        chordsketch()
            .args(["--format", format, "--output"])
            .arg(&out)
            .arg(&path)
            .assert()
            .code(2);
        assert!(!out.exists(), "{name} was written");
    }
    bare()
        .args([IREAL_URL, "--output"])
        .arg(dir.path().join("s.pdf"))
        .assert()
        .code(2);
    bare()
        .arg("convert")
        .arg(&path)
        .arg("--output")
        .arg(dir.path().join("s.xml"))
        .assert()
        .code(2);
}

#[test]
fn output_dash_is_stdout() {
    let dir = TempDir::new().unwrap();
    let path = file(&dir, "a.cho", "[C]a\n");
    for args in [&[][..], &["convert"]] {
        bare()
            .current_dir(dir.path())
            .args(args)
            .arg(&path)
            .args(["-o", "-"])
            .assert()
            .success()
            .stdout(predicate::str::contains("a"));
        assert!(!dir.path().join("-").exists());
    }
}

#[test]
fn a_subcommand_after_an_option_exits_2_and_writes_nothing() {
    let dir = TempDir::new().unwrap();
    file(&dir, "a.cho", "[C]a\n");
    for name in ["convert", "fmt", "mcp", "help"] {
        bare()
            .current_dir(dir.path())
            .args(["-o", "z.cho", name, "a.cho"])
            .assert()
            .code(2)
            .stderr(predicate::str::contains("subcommand"));
        assert!(!dir.path().join("z.cho").exists());
    }
}

#[test]
fn completions_with_another_argument_exits_2() {
    for extra in [&["a.cho"][..], &["--output", "x"]] {
        bare()
            .args(["--completions", "bash"])
            .args(extra)
            .assert()
            .code(2);
    }
}

#[cfg(unix)]
#[test]
fn a_reader_that_closes_stdout_early_is_not_a_failure() {
    use std::io::Read;
    use std::process::{Command as Process, Stdio};

    let dir = TempDir::new().unwrap();
    // Far more than a pipe buffers, so the write meets the closed end.
    let path = file(&dir, "big.cho", &"[C]line of lyrics\n".repeat(100_000));
    let mut child = Process::new(assert_cmd::cargo::cargo_bin("chordsketch"))
        .arg("--no-default-configs")
        .arg(&path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    stdout.read_exact(&mut [0_u8; 1]).unwrap();
    drop(stdout);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
}
