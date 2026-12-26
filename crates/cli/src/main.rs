//! ChordPro command-line tool.
//!
//! Parses `.cho` / `.chordpro` files and renders them to text, HTML, or PDF.
//! Also provides `chordsketch fmt` for formatting ChordPro source files.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;

use chordsketch_chordpro::input_limit::MAX_INPUT_BYTES;
use tempfile::NamedTempFile;

mod exit;
mod input;
mod output;

use exit::{Failure, exit_code};
use input::{InputFormat, RenderInput, is_ireal, read_file_clamped, read_stdin_clamped};
use output::{Content, write_bytes, write_failure, write_text};

/// Input limit of the `convert` subcommand: the MusicXML converter's own
/// ceiling, since a converted file may be MusicXML (its documents are far
/// larger than a ChordPro source).
const CONVERT_MAX_INPUT_BYTES: usize = chordsketch_convert_musicxml::MAX_INPUT_BYTES;

/// Minimal JSON string escape for the `--warnings-json` output stream.
///
/// Escapes the characters mandated by RFC 8259 §7: `"`, `\`, and the
/// control range U+0000–U+001F (tab/LF/CR via their shorthand, the rest
/// via `\uXXXX`). `serde_json` is reachable from this crate (the `mcp`
/// subcommand pulls it in through `chordsketch-mcp`), but building a
/// `Value` to serialize two string fields on the warning path buys
/// nothing over this.
fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// Emit a single warning to stderr, honouring the `--warnings-json` flag.
///
/// When the flag is set, the warning is emitted as a single JSONL object
/// `{"source":"...","message":"..."}`. Otherwise the human-readable
/// `warning: ...` form is used (matching the pre-#1827 behaviour).
fn emit_warning(as_json: bool, source: &str, message: &str) {
    if as_json {
        eprintln!(
            "{{\"source\":\"{source}\",\"message\":\"{message}\"}}",
            source = json_escape(source),
            message = json_escape(message),
        );
    } else {
        eprintln!("warning: {message}");
    }
}

use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::Shell;

/// ChordPro file processor — parse and render ChordPro songs.
#[derive(Parser)]
#[command(name = "chordsketch", version, about)]
#[command(args_conflicts_with_subcommands = true)]
struct Cli {
    /// Subcommand (e.g. `fmt`).
    #[command(subcommand)]
    command: Option<Commands>,

    /// Input files: ChordPro, or iReal Pro (also an `irealb://` URL).
    #[arg(required = false)]
    files: Vec<String>,

    /// Generate shell completions and print to stdout.
    #[arg(long, value_name = "SHELL", exclusive = true)]
    completions: Option<Shell>,

    /// Write output to a file instead of stdout (`-` is stdout).
    ///
    /// An extension that names another kind of output is an error: `-o
    /// song.pdf` needs `--format pdf`.
    #[arg(short, long)]
    output: Option<String>,

    /// Output format of ChordPro input. Defaults to `text`. iReal Pro input
    /// is always rendered as SVG.
    #[arg(short, long)]
    format: Option<Format>,

    /// Transpose all chords by N semitones (positive = up, negative = down).
    /// Defaults to 0.
    #[arg(short, long, allow_negative_numbers = true)]
    transpose: Option<i8>,

    /// Load a custom configuration file or preset name (may be specified multiple times).
    ///
    /// Paths are treated as trusted input — the file is read without path restrictions.
    /// Do not pass untrusted paths when invoking chordpro programmatically.
    #[arg(short = 'c', long = "config")]
    configs: Vec<String>,

    /// Set a config value at runtime (highest precedence). Format: key=value.
    #[arg(short = 'D', long = "define")]
    defines: Vec<String>,

    /// Skip loading system, user, and project config files.
    /// Only built-in defaults are used as the base. --config and --define still apply.
    #[arg(long = "no-default-configs")]
    no_default_configs: bool,

    /// Set the active instrument for selector filtering.
    ///
    /// Directives with a selector suffix (e.g., `{textfont-piano: Courier}`)
    /// are kept only when the selector matches the active instrument or user.
    /// Equivalent to `--define instrument.type=<INSTRUMENT>`, which also
    /// takes a name that is not listed here.
    #[arg(long, value_parser = INSTRUMENTS, ignore_case = true)]
    instrument: Option<String>,

    /// Emit render / config warnings as JSONL on stderr instead of the
    /// default `warning: …` lines. Each warning becomes a single-line
    /// JSON object `{"source": "...", "message": "..."}` so programmatic
    /// consumers can aggregate or suppress warnings without scraping.
    /// (#1827)
    #[arg(long = "warnings-json")]
    warnings_json: bool,

    /// Input format. `auto` (the default) detects each argument:
    /// inline `irealb://` / `irealbook://` URLs, files whose path
    /// ends in `.irealb` / `.irealbook` (case-insensitive), and
    /// files whose content starts with the same prefix are iReal Pro
    /// input; the rest are ChordPro. Use `chordpro` or `ireal` to
    /// force it.
    ///
    /// iReal Pro input is rendered as one SVG document. It cannot be
    /// mixed with ChordPro input, and only `--from` and `--output`
    /// apply to it.
    #[arg(long = "from", default_value = "auto")]
    input_format: InputFormat,
}

/// Available subcommands.
#[derive(Subcommand)]
enum Commands {
    /// Serve the Model Context Protocol over stdin/stdout.
    ///
    /// Exposes ChordPro render / parse / validate / format / chord-diagram
    /// operations as MCP tools an AI assistant can call. The process speaks
    /// JSON-RPC on stdout and runs until the client disconnects, so it is
    /// meant to be launched by an MCP client rather than run by hand:
    ///
    ///   {"mcpServers": {"chordsketch": {"command": "chordsketch",
    ///                                   "args": ["mcp"]}}}
    ///
    /// See docs/sdk/tasks/mcp.md for the tool list and client setup.
    Mcp,

    /// Format ChordPro source files.
    ///
    /// Normalize directive names, spacing, chord spelling, and blank lines.
    /// A file with a parse error is reported and left as it is.
    /// Use '-' as a file name to read from stdin and write to stdout.
    /// With --check the files are not modified; exits 1 if any needs formatting.
    Fmt {
        /// Files to format. Use '-' to read from stdin and write to stdout.
        #[arg(required = true)]
        files: Vec<String>,

        /// Check only — do not modify files. Exit 1 if any file is not formatted.
        #[arg(long)]
        check: bool,
    },

    /// Convert between ChordPro and other music notation formats.
    ///
    /// Import: reads plain-text, ABC notation (`.abc`), or MusicXML (`.xml`)
    /// files and converts them to ChordPro (`.cho`) format.
    ///
    /// Export: reads ChordPro files and converts them to MusicXML (`.xml`)
    /// using `--to musicxml`.
    ///
    /// Auto-detection is used by default for import.  Pass `--from plaintext`,
    /// `--from abc`, or `--from musicxml` to force a specific input format.
    Convert {
        /// Input file(s) to convert. Use '-' to read from stdin.
        #[arg(required = true)]
        files: Vec<String>,

        /// Input format. `auto` detects the format automatically;
        /// `plaintext` forces plain chord+lyrics conversion;
        /// `abc` forces ABC notation conversion;
        /// `musicxml` forces MusicXML import.
        #[arg(long, default_value = "auto", conflicts_with = "to")]
        from: ConvertFrom,

        /// Output format for export. `musicxml` converts ChordPro → MusicXML.
        /// When omitted, the output is ChordPro (`.cho`) format.
        #[arg(long)]
        to: Option<ConvertTo>,

        /// Write output to a file instead of stdout (`-` is stdout).
        #[arg(short, long)]
        output: Option<String>,

        /// Emit warnings as JSONL on stderr instead of the default
        /// `warning: …` lines. Same format as the render mode's
        /// `--warnings-json`.
        #[arg(long = "warnings-json", conflicts_with = "to")]
        warnings_json: bool,
    },
}

/// Input format for the `convert` subcommand.
#[derive(Clone, Debug, clap::ValueEnum)]
enum ConvertFrom {
    /// Automatically detect the input format from file extension and content.
    Auto,
    /// Force plain chord+lyrics conversion.
    Plaintext,
    /// Force ABC notation conversion.
    Abc,
    /// Force MusicXML import.
    Musicxml,
}

/// Output format for the `convert --to` flag.
#[derive(Clone, Debug, clap::ValueEnum)]
enum ConvertTo {
    /// Export to MusicXML 4.0.
    Musicxml,
}

/// Supported output formats.
#[derive(Clone, Debug, clap::ValueEnum)]
enum Format {
    /// Plain text with chords above lyrics.
    Text,
    /// Self-contained HTML5 document.
    Html,
    /// PDF document (A4, Helvetica).
    Pdf,
}

/// The names `--instrument` accepts.
const INSTRUMENTS: [&str; 7] = [
    "guitar", "ukulele", "uke", "charango", "piano", "keyboard", "keys",
];

fn main() -> ExitCode {
    let cli = Cli::parse();

    // Dispatch subcommands.
    if let Some(Commands::Mcp) = cli.command {
        return run_mcp();
    }
    if let Some(Commands::Fmt { files, check }) = cli.command {
        return run_fmt(&files, check);
    }
    if let Some(Commands::Convert {
        files,
        from,
        to,
        output,
        warnings_json,
    }) = cli.command
    {
        return run_convert(&files, from, to, output.as_deref(), warnings_json);
    }

    // Render mode: require at least one file (unless generating completions).
    if cli.files.is_empty() && cli.completions.is_none() {
        // Reuse clap's own error formatting for a consistent user experience.
        let mut cmd = Cli::command();
        cmd.error(
            clap::error::ErrorKind::MissingRequiredArgument,
            "<FILES> required for render mode",
        )
        .exit();
    }

    if let Some(shell) = cli.completions {
        let mut script = Vec::new();
        clap_complete::generate(shell, &mut Cli::command(), "chordsketch", &mut script);
        if let Err(e) = write_bytes(None, &script) {
            eprintln!("error: {e}");
            return Failure::Io.into();
        }
        return ExitCode::SUCCESS;
    }

    // `chordsketch -o out.cho convert song.cho` would otherwise render a
    // file named `convert` and write the result before noticing.
    if let Some(name) = cli.files.iter().find(|f| is_subcommand_name(f)) {
        return usage_error(&format!(
            "`{name}` is a subcommand and must come before its options; \
             write `./{name}` to render a file of that name"
        ));
    }

    let output_path = output::target(cli.output.clone());
    let inputs: Vec<RenderInput<'_>> = cli
        .files
        .iter()
        .map(|arg| RenderInput::read(arg, cli.input_format))
        .collect();
    let ireal = inputs.iter().find(|i| i.is_ireal == Some(true));
    let chordpro = inputs.iter().find(|i| i.is_ireal == Some(false));
    if let Some(ireal) = ireal {
        if let Some(chordpro) = chordpro {
            return usage_error(&format!(
                "iReal Pro and ChordPro input cannot be rendered in one run: \
                 {} is iReal Pro, {} is ChordPro",
                ireal.label(),
                chordpro.label()
            ));
        }
        let given = chordpro_only_options(&cli);
        if !given.is_empty() {
            return usage_error(&format!(
                "{} cannot be used with iReal Pro input, which is rendered as SVG",
                given.join(", ")
            ));
        }
        if let Err(message) = output::check_name(output_path.as_deref(), Content::Svg) {
            return usage_error(&message);
        }
        return run_ireal_render(&inputs, output_path.as_deref());
    }

    let format = cli.format.clone().unwrap_or(Format::Text);
    let written = match format {
        Format::Text => Content::Text,
        Format::Html => Content::Html,
        Format::Pdf => Content::Pdf,
    };
    if let Err(message) = output::check_name(output_path.as_deref(), written) {
        return usage_error(&message);
    }

    // Derive project directory from the first input file for project-level config.
    let project_dir = cli
        .files
        .first()
        .and_then(|f| Path::new(f).parent())
        .and_then(|p| p.to_str())
        .map(|s| s.to_string());

    // Build configuration: defaults → system → user → project → custom config files → defines
    let mut config = if cli.no_default_configs {
        chordsketch_chordpro::config::Config::defaults()
    } else {
        let result = chordsketch_chordpro::config::Config::load(project_dir.as_deref(), None);
        for warning in &result.warnings {
            emit_warning(cli.warnings_json, "config", warning);
        }
        result.config
    };

    // Apply --config files/presets in order (preset names resolved first)
    for config_name in &cli.configs {
        match chordsketch_chordpro::config::Config::resolve(config_name) {
            Ok(result) => {
                for warning in &result.warnings {
                    emit_warning(
                        cli.warnings_json,
                        "config",
                        &format!("{config_name}: {warning}"),
                    );
                }
                config = config.merge(result.config);
            }
            Err(e) => {
                eprintln!("error: {e}");
                return Failure::Config.into();
            }
        }
    }

    if let Err(message) = check_config_transpose(&config) {
        eprintln!("error: {message}");
        return Failure::Config.into();
    }

    // Apply --instrument shorthand before --define so that --define can override.
    if let Some(ref instrument) = cli.instrument {
        config = config
            .with_define(&format!("instrument.type={instrument}"))
            .expect("instrument.type define is valid");
    }

    // Apply --define overrides (highest precedence)
    for define in &cli.defines {
        match config.with_define(define) {
            Ok(updated) => config = updated,
            Err(e) => {
                eprintln!("error: invalid --define: {define} ({e})");
                return Failure::Usage.into();
            }
        }
    }

    if let Err(message) = check_config_transpose(&config) {
        eprintln!("error: invalid --define: {message}");
        return Failure::Usage.into();
    }

    // Combine CLI --transpose with settings.transpose from config.
    // CLI flag takes additive precedence: final = config + CLI.
    let config_transpose_f64 = config
        .get_path("settings.transpose")
        .as_f64()
        .unwrap_or(0.0);
    let config_transpose =
        if config_transpose_f64 < f64::from(i8::MIN) || config_transpose_f64 > f64::from(i8::MAX) {
            let clamped = config_transpose_f64.clamp(f64::from(i8::MIN), f64::from(i8::MAX)) as i8;
            emit_warning(
                cli.warnings_json,
                "transpose",
                &format!(
                    "settings.transpose value {} is out of i8 range, clamped to {}",
                    config_transpose_f64, clamped
                ),
            );
            clamped
        } else {
            config_transpose_f64 as i8
        };
    let cli_transpose = cli.transpose.unwrap_or(0);
    let combined =
        chordsketch_chordpro::transpose::combine_transpose(config_transpose, cli_transpose);
    if combined.saturated {
        emit_warning(
            cli.warnings_json,
            "transpose",
            &format!(
                "transpose offset {} + {} exceeds i8 range, clamped to {}",
                config_transpose, cli_transpose, combined.offset
            ),
        );
    }
    let effective_transpose = combined.offset;

    let mut all_songs: Vec<chordsketch_chordpro::ast::Song> = Vec::new();
    // The exit code is that of the first failure reported; later inputs are
    // still processed so every problem is printed in one run.
    let mut first_failure: Option<Failure> = None;

    for RenderInput { arg, content, .. } in &inputs {
        let input = match content {
            Ok(content) => content,
            Err(e) => {
                eprintln!("error: {arg}: {}", e.message);
                first_failure.get_or_insert(e.failure);
                continue;
            }
        };

        let result = chordsketch_chordpro::parse_multi_lenient(input);
        if report_parse_errors(arg, &result) {
            first_failure.get_or_insert(Failure::Data);
        }
        all_songs.extend(result.results.into_iter().map(|r| r.song));
    }

    // Apply selector filtering if an instrument or user is configured.
    let selector_ctx = chordsketch_chordpro::selector::SelectorContext::from_config(&config);
    if selector_ctx.instrument.is_some() || selector_ctx.user.is_some() {
        all_songs = all_songs
            .iter()
            .map(|song| selector_ctx.filter_song(song))
            .collect();
    }

    /// Output produced by a renderer.
    enum Output {
        Text(String),
        Binary(Vec<u8>),
    }

    let output = match format {
        Format::Pdf => {
            let result = chordsketch_render_pdf::render_songs_with_warnings(
                &all_songs,
                effective_transpose,
                &config,
            );
            for w in &result.warnings {
                emit_warning(cli.warnings_json, "render", w);
            }
            Output::Binary(result.output)
        }
        Format::Text => {
            let result = chordsketch_render_text::render_songs_with_warnings(
                &all_songs,
                effective_transpose,
                &config,
            );
            for w in &result.warnings {
                emit_warning(cli.warnings_json, "render", w);
            }
            Output::Text(result.output)
        }
        Format::Html => {
            let result = chordsketch_render_html::render_songs_with_warnings(
                &all_songs,
                effective_transpose,
                &config,
            );
            for w in &result.warnings {
                emit_warning(cli.warnings_json, "render", w);
            }
            Output::Text(result.output)
        }
    };

    let is_empty = match &output {
        Output::Text(s) => s.is_empty(),
        Output::Binary(b) => b.is_empty(),
    };
    if first_failure.is_some() && is_empty {
        return exit_code(first_failure);
    }

    let output_path = output_path.as_deref();
    let write_result = match &output {
        Output::Binary(bytes) => write_bytes(output_path, bytes),
        Output::Text(text) => write_text(output_path, text),
    };

    if let Err(e) = write_result {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(output_path));
    }

    exit_code(first_failure)
}

/// Prints a command-line error found after parsing and returns its code.
fn usage_error(message: &str) -> ExitCode {
    eprintln!("error: {message}");
    Failure::Usage.into()
}

/// Whether `name` is one of the subcommands (`help` included).
fn is_subcommand_name(name: &str) -> bool {
    name == "help"
        || Cli::command()
            .get_subcommands()
            .any(|c| c.get_name() == name)
}

/// The options on the command line that only ChordPro input reads.
fn chordpro_only_options(cli: &Cli) -> Vec<&'static str> {
    [
        (cli.format.is_some(), "--format"),
        (cli.transpose.is_some(), "--transpose"),
        (!cli.configs.is_empty(), "--config"),
        (!cli.defines.is_empty(), "--define"),
        (cli.no_default_configs, "--no-default-configs"),
        (cli.instrument.is_some(), "--instrument"),
        (cli.warnings_json, "--warnings-json"),
    ]
    .into_iter()
    .filter_map(|(given, name)| given.then_some(name))
    .collect()
}

/// Fails when `settings.transpose` is set to something that is not a whole
/// number of semitones.
fn check_config_transpose(config: &chordsketch_chordpro::config::Config) -> Result<(), String> {
    use chordsketch_chordpro::rrjson::Value;

    match config.get_path("settings.transpose") {
        Value::Null => Ok(()),
        Value::Number(n) if n.fract() == 0.0 => Ok(()),
        _ => Err("settings.transpose must be a whole number of semitones".to_string()),
    }
}

/// Prints every parse error of `result` and returns whether there was one.
fn report_parse_errors(label: &str, result: &chordsketch_chordpro::MultiParseResult) -> bool {
    let mut failed = false;
    for parse_result in &result.results {
        for e in &parse_result.errors {
            eprintln!(
                "error: {label}: parse error at line {} column {}: {}",
                e.line(),
                e.column(),
                e.message
            );
            failed = true;
        }
    }
    failed
}

/// Renders iReal Pro inputs to a single SVG document.
///
/// Each input is parsed via `chordsketch_ireal::parse_collection`. One
/// chart is written as `chordsketch_render_ireal::render_svg` returns it;
/// several (from several inputs or a collection) are stacked top to bottom
/// inside one SVG document, in argument order.
///
/// `output` is the `--output` path, or `None` for stdout.
fn run_ireal_render(inputs: &[RenderInput<'_>], output: Option<&str>) -> ExitCode {
    let mut songs = Vec::new();
    let mut first_failure: Option<Failure> = None;
    for RenderInput { arg, content, .. } in inputs {
        let content = match content {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {arg}: {}", e.message);
                first_failure.get_or_insert(e.failure);
                continue;
            }
        };
        // A file without the URL goes to the parser as it is, which says
        // what is missing.
        let url = input::ireal_url(content).unwrap_or_else(|| content.trim());
        match chordsketch_ireal::parse_collection(url) {
            Ok((parsed, _name)) => songs.extend(parsed),
            Err(e) => {
                eprintln!("error: {arg}: {e}");
                first_failure.get_or_insert(Failure::Data);
            }
        }
    }
    if songs.is_empty() {
        return exit_code(first_failure);
    }
    let svg = chordsketch_render_ireal::internal::render_svg_stack(
        &songs,
        &chordsketch_render_ireal::RenderOptions::default(),
    );
    if let Err(e) = write_text(output, &svg) {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(output));
    }
    exit_code(first_failure)
}

/// Run the `mcp` subcommand: serve the Model Context Protocol over
/// stdin/stdout until the client disconnects.
///
/// The transport owns stdout, so nothing here may print to it — the
/// failure path writes to stderr only.
///
/// # Exit codes
///
/// * `0` — the client disconnected cleanly.
/// * [`Failure::Protocol`] — the handshake did not complete.
/// * [`Failure::Software`] — the server could not start, or stopped
///   abnormally.
fn run_mcp() -> ExitCode {
    use chordsketch_mcp::ServeError;

    match chordsketch_mcp::serve_stdio() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            match e {
                ServeError::Handshake(_) => Failure::Protocol,
                // `Runtime` and `Task` today; the enum is non-exhaustive,
                // and any other way for the server to fail is the server's
                // own failure rather than the peer's.
                _ => Failure::Software,
            }
            .into()
        }
    }
}

/// Run the `fmt` subcommand with pre-parsed arguments.
///
/// A file that is not ChordPro (a parse error, iReal Pro input) is reported
/// and neither rewritten nor echoed.
///
/// # Exit codes
///
/// * `0` — all files are formatted (or `--check` found nothing to change).
/// * The code of the first failure, if there was one. An
///   error takes precedence over [`Failure::Unformatted`], so that code
///   always means every file was checked.
/// * [`Failure::Unformatted`] — at least one file needs formatting
///   (`--check` mode).
fn run_fmt(files: &[String], check: bool) -> ExitCode {
    let options = chordsketch_chordpro::FormatOptions::default();
    let mut first_failure: Option<Failure> = None;
    let mut needs_format = false;

    for file in files {
        if file == "-" {
            // stdin → stdout (always, regardless of --check).
            let input = match read_stdin_clamped(MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: reading stdin: {}", e.message);
                    first_failure.get_or_insert(e.failure);
                    continue;
                }
            };
            if let Err(failure) = check_formattable("<stdin>", "-", &input) {
                first_failure.get_or_insert(failure);
                continue;
            }
            let formatted = chordsketch_chordpro::format_chordpro(&input, &options);
            if check {
                if formatted != input {
                    eprintln!("error: <stdin> is not formatted");
                    needs_format = true;
                }
            } else if let Err(e) = write_text(None, &formatted) {
                eprintln!("error: writing stdout: {e}");
                first_failure.get_or_insert(Failure::Io);
            }
        } else {
            let input = match read_file_clamped(file, MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {file}: {}", e.message);
                    first_failure.get_or_insert(e.failure);
                    continue;
                }
            };
            if let Err(failure) = check_formattable(file, file, &input) {
                first_failure.get_or_insert(failure);
                continue;
            }
            let formatted = chordsketch_chordpro::format_chordpro(&input, &options);
            if check {
                if formatted != input {
                    eprintln!("error: {file}: not formatted");
                    needs_format = true;
                }
            } else if formatted != input
                && let Err(e) = write_formatted_atomic(file, &formatted)
            {
                eprintln!("error: {file}: {e}");
                first_failure.get_or_insert(Failure::CantCreate);
            }
        }
    }

    exit_code(first_failure.or(needs_format.then_some(Failure::Unformatted)))
}

/// Run the `convert` subcommand.
///
/// For import (no `--to` flag): reads each file, auto-detects or
/// force-converts to ChordPro format, then writes the output to
/// `output_path` (or stdout). Multiple files are concatenated with
/// `{new_song}` separators.
///
/// For export (`--to musicxml`): reads ChordPro files and converts them
/// to MusicXML 4.0. Only a single input file holding a single song is
/// supported for export. An input with a parse error is exported as far as
/// it was read, and reported.
///
/// # Exit codes
///
/// * `0` — all files converted successfully.
/// * Otherwise the code of the first failure reported: an input that could
///   not be read, one that could not be converted or whose format could not
///   be detected ([`Failure::Data`]), or an output that could not be
///   written.
fn run_convert(
    files: &[String],
    from: ConvertFrom,
    to: Option<ConvertTo>,
    output_path: Option<&str>,
    warnings_json: bool,
) -> ExitCode {
    use chordsketch_chordpro::{
        InputFormat as Detected, convert_abc, convert_plain_text, detect_format,
        parse_multi_lenient, song_to_chordpro,
    };
    use chordsketch_convert_musicxml::{from_musicxml, to_musicxml};

    let output_path = output::target(output_path.map(str::to_owned));
    let output_path = output_path.as_deref();
    let written = match to {
        Some(ConvertTo::Musicxml) => Content::MusicXml,
        None => Content::ChordPro,
    };
    if let Err(message) = output::check_name(output_path, written) {
        return usage_error(&message);
    }

    // --- Export path: ChordPro → MusicXML -----------------------------------
    if let Some(ConvertTo::Musicxml) = to {
        if files.len() > 1 {
            eprintln!("error: --to musicxml supports only a single input file");
            return Failure::Usage.into();
        }
        let file = &files[0];
        let input = if file == "-" {
            match read_stdin_clamped(MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: reading stdin: {}", e.message);
                    return e.failure.into();
                }
            }
        } else {
            match read_file_clamped(file, MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {file}: {}", e.message);
                    return e.failure.into();
                }
            }
        };
        let label = if file == "-" {
            "<stdin>"
        } else {
            file.as_str()
        };
        if is_ireal(file, &input) {
            eprintln!("error: {label}: iReal Pro input cannot be converted");
            return Failure::Data.into();
        }
        let result = parse_multi_lenient(&input);
        let mut first_failure = report_parse_errors(label, &result).then_some(Failure::Data);
        // Blank stretches around `{new_song}` are not songs.
        let mut songs: Vec<_> = result
            .results
            .iter()
            .map(|r| &r.song)
            .filter(|song| {
                song.lines
                    .iter()
                    .any(|line| !matches!(line, chordsketch_chordpro::ast::Line::Empty))
            })
            .collect();
        if songs.len() > 1 {
            eprintln!(
                "error: {label}: holds {} songs; --to musicxml writes one song",
                songs.len()
            );
            return Failure::Data.into();
        }
        let empty = chordsketch_chordpro::ast::Song::new();
        let xml = to_musicxml(songs.pop().unwrap_or(&empty));
        if let Err(e) = write_text(output_path, &xml) {
            eprintln!("error: {e}");
            first_failure.get_or_insert(write_failure(output_path));
        }
        return exit_code(first_failure);
    }

    // --- Import path: other formats → ChordPro ------------------------------
    let mut first_failure: Option<Failure> = None;
    let mut converted: Vec<String> = Vec::new();

    for file in files {
        let input = if file == "-" {
            match read_stdin_clamped(CONVERT_MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: reading stdin: {}", e.message);
                    first_failure.get_or_insert(e.failure);
                    continue;
                }
            }
        } else {
            match read_file_clamped(file, CONVERT_MAX_INPUT_BYTES) {
                Ok(s) => s,
                Err(e) => {
                    eprintln!("error: {file}: {}", e.message);
                    first_failure.get_or_insert(e.failure);
                    continue;
                }
            }
        };

        let label = if file == "-" {
            "<stdin>"
        } else {
            file.as_str()
        };
        if matches!(from, ConvertFrom::Auto) && is_ireal(file, &input) {
            eprintln!("error: {label}: iReal Pro input cannot be converted");
            first_failure.get_or_insert(Failure::Data);
            continue;
        }

        // Determine which conversion to apply.
        enum Action {
            Plaintext,
            Abc,
            MusicXml,
            Passthrough,
            Skip,
        }

        let action = match from {
            ConvertFrom::Plaintext => Action::Plaintext,
            ConvertFrom::Abc => Action::Abc,
            ConvertFrom::Musicxml => Action::MusicXml,
            ConvertFrom::Auto => {
                // Check file extension first
                let ext = Path::new(file.as_str())
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(str::to_ascii_lowercase);
                if ext.as_deref() == Some("xml") || ext.as_deref() == Some("musicxml") {
                    Action::MusicXml
                } else {
                    let fmt = detect_format(&input);
                    match fmt {
                        Detected::PlainChordLyrics => Action::Plaintext,
                        Detected::Abc => Action::Abc,
                        Detected::ChordPro => Action::Passthrough,
                        Detected::Unknown => Action::Skip,
                    }
                }
            }
        };

        match action {
            Action::Plaintext => {
                converted.push(song_to_chordpro(&convert_plain_text(&input)));
            }
            Action::Abc => converted.push(convert_abc(&input)),
            Action::MusicXml => match from_musicxml(&input) {
                Ok(song) => converted.push(song_to_chordpro(&song)),
                Err(e) => {
                    eprintln!("error: {label}: {e}");
                    first_failure.get_or_insert(Failure::Data);
                }
            },
            // Already ChordPro — pass through unchanged.
            Action::Passthrough => converted.push(input),
            Action::Skip => {
                let message = format!(
                    "{label}: format could not be detected; \
                     use --from plaintext, --from abc, or --from musicxml to force conversion"
                );
                if warnings_json {
                    emit_warning(true, "convert", &message);
                } else {
                    eprintln!("error: {message}");
                }
                first_failure.get_or_insert(Failure::Data);
            }
        }
    }

    let mut combined = String::new();
    for song in converted {
        if !combined.is_empty() {
            // An input that does not end with a newline would otherwise
            // share its last line with the separator.
            if !combined.ends_with('\n') {
                combined.push('\n');
            }
            combined.push_str("{new_song}\n");
        }
        combined.push_str(&song);
    }

    if combined.is_empty() && first_failure.is_some() {
        return exit_code(first_failure);
    }

    if let Err(e) = write_text(output_path, &combined) {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(output_path));
    }

    exit_code(first_failure)
}

/// Fails, having said why, when `input` is not ChordPro that `fmt` can
/// rewrite without losing or inventing something.
fn check_formattable(label: &str, path: &str, input: &str) -> Result<(), Failure> {
    if is_ireal(path, input) {
        eprintln!("error: {label}: iReal Pro input is not ChordPro");
        return Err(Failure::Data);
    }
    let result = chordsketch_chordpro::parse_multi_lenient(input);
    if report_parse_errors(label, &result) {
        return Err(Failure::Data);
    }
    Ok(())
}

/// Write `content` to `path` atomically: write to a temp file in the same
/// directory, then rename over `path`. On POSIX, `rename(2)` is atomic on the
/// same filesystem, so the original file is never left partially written.
///
/// File permissions are preserved without a TOCTOU window: the original file's
/// mode is applied to the temp file *before* `persist()` (rename). Because
/// `rename(2)` transfers the source inode, the resulting file already has the
/// correct permissions the instant it becomes visible at `path`.
///
/// A symbolic link is resolved first, so the file it points to is rewritten
/// and the link itself is kept.
fn write_formatted_atomic(path: &str, content: &str) -> io::Result<()> {
    let path = fs::canonicalize(path)?;
    let parent = path.parent().unwrap_or(Path::new("."));
    // Capture original permissions before any write.
    let orig_perms = fs::metadata(&path).ok().map(|m| m.permissions());
    let mut tmp = NamedTempFile::new_in(parent)?;
    tmp.write_all(content.as_bytes())?;
    // Apply the original file's mode to the temp file *before* the rename so
    // there is no window where the file is visible on disk with 0o600.
    if let Some(ref perms) = orig_perms {
        tmp.as_file().set_permissions(perms.clone())?;
    }
    tmp.persist(&path).map_err(io::Error::other)?;
    Ok(())
}
