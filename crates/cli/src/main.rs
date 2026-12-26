//! ChordPro command-line tool.
//!
//! Parses `.cho` / `.chordpro` files and renders them to text, HTML, or PDF.
//! Also provides `chordsketch fmt` for formatting ChordPro source files.

use chordsketch_chordpro::warning::{Warning, WarningKind};
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use chordsketch_chordpro::input_limit::{
    MAX_INPUT_BYTES, ReadLimitedError, read_to_string_limited,
};
use tempfile::NamedTempFile;

mod exit;

use exit::{Failure, exit_code};

/// Input limit of the `convert` subcommand: the MusicXML converter's own
/// ceiling, since a converted file may be MusicXML (its documents are far
/// larger than a ChordPro source).
const CONVERT_MAX_INPUT_BYTES: usize = chordsketch_convert_musicxml::MAX_INPUT_BYTES;

/// An input that could not be read: the message to print and the kind of
/// failure it is.
struct ReadError {
    failure: Failure,
    message: String,
}

impl ReadError {
    /// Classifies a failed read. An input that is over the size limit or is
    /// not UTF-8 was read but is not usable data; any other error means the
    /// source itself could not be read, which is `unreadable`.
    fn new(error: &ReadLimitedError, unreadable: Failure) -> Self {
        let failure = match error {
            ReadLimitedError::TooLarge { .. } => Failure::Data,
            ReadLimitedError::Io(e) if e.kind() == io::ErrorKind::InvalidData => Failure::Data,
            // Every other error — an I/O error today; the enum is
            // non-exhaustive — means the source did not yield its bytes.
            _ => unreadable,
        };
        Self {
            failure,
            message: error.to_string(),
        }
    }
}

/// Reads `path` into a [`String`], failing if the file is larger than
/// `limit` bytes or if any I/O error occurs.
#[must_use = "I/O errors from reading the file must be handled"]
fn read_file_clamped(path: &str, limit: usize) -> Result<String, ReadError> {
    let file = fs::File::open(path).map_err(|e| ReadError {
        failure: Failure::NoInput,
        message: e.to_string(),
    })?;
    read_to_string_limited(file, limit).map_err(|e| ReadError::new(&e, Failure::NoInput))
}

/// Reads stdin into a [`String`], rejecting streams that exceed `limit`
/// bytes.
#[must_use = "I/O errors from reading stdin must be handled"]
fn read_stdin_clamped(limit: usize) -> Result<String, ReadError> {
    read_to_string_limited(io::stdin(), limit).map_err(|e| ReadError::new(&e, Failure::Io))
}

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
/// `{"source":"...","message":"...","kind":"...","line":1,"column":1}`. Otherwise the human-readable
/// `warning: ...` form is used (matching the pre-#1827 behaviour).
fn emit_warning(as_json: bool, source: &str, warning: &Warning) {
    if as_json {
        eprintln!("{}", warning_json(source, warning));
    } else {
        eprintln!("warning: {warning}");
    }
}

fn warning_json(source: &str, warning: &Warning) -> String {
    let position = warning.position.map_or_else(String::new, |p| {
        format!(",\"line\":{},\"column\":{}", p.line, p.column)
    });
    format!(
        "{{\"source\":\"{source}\",\"message\":\"{message}\",\"kind\":\"{kind}\"{position}}}",
        source = json_escape(source),
        message = json_escape(&warning.message),
        kind = warning.kind,
    )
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

    /// Input ChordPro file(s) to process.
    #[arg(required = false)]
    files: Vec<String>,

    /// Generate shell completions and print to stdout.
    #[arg(long, value_name = "SHELL")]
    completions: Option<Shell>,

    /// Write output to a file instead of stdout.
    #[arg(short, long)]
    output: Option<String>,

    /// Output format.
    #[arg(short, long, default_value = "text")]
    format: Format,

    /// Transpose all chords by N semitones (positive = up, negative = down).
    #[arg(short, long, default_value = "0", allow_negative_numbers = true)]
    transpose: i8,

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
    /// Equivalent to `--define instrument.type=<INSTRUMENT>`.
    #[arg(long)]
    instrument: Option<String>,

    /// Emit render / config warnings as JSONL on stderr instead of the
    /// default `warning: …` lines. Each warning becomes a single-line
    /// JSON object `{"source", "message", "kind", "line"?, "column"?}` so programmatic
    /// consumers can aggregate or suppress warnings without scraping.
    /// (#1827)
    #[arg(long = "warnings-json")]
    warnings_json: bool,

    /// Input format. `auto` (the default) sniffs each argument:
    /// inline `irealb://` / `irealbook://` URLs, files whose path
    /// ends in `.irealb` / `.irealbook` (case-insensitive), and
    /// files whose first non-whitespace bytes match the same
    /// prefix all route through the iReal Pro renderer (#2066,
    /// #2358). Use `chordpro` or `ireal` to force detection.
    ///
    /// When the input is iReal, the output is always SVG; the
    /// `--format text|html|pdf` flag (which selects the ChordPro
    /// output format) is ignored.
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
        #[arg(long, default_value = "auto")]
        from: ConvertFrom,

        /// Output format for export. `musicxml` converts ChordPro → MusicXML.
        /// When omitted, the output is ChordPro (`.cho`) format.
        #[arg(long)]
        to: Option<ConvertTo>,

        /// Write output to a file instead of stdout.
        #[arg(short, long)]
        output: Option<String>,

        /// Emit warnings as JSONL on stderr instead of the default
        /// `warning: …` lines. Same format as the render mode's
        /// `--warnings-json`.
        #[arg(long = "warnings-json")]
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

/// Input-format detection for the `render` mode.
///
/// Auto-detection checks each argument in order: (1) a string that
/// starts with `irealb://` / `irealbook://` is an inline iReal URL;
/// (2) a file whose path ends in `.irealb` / `.irealbook`
/// (case-insensitive) is routed through the iReal pipeline on the
/// strength of its extension; (3) for all other files, the first KiB
/// of content is sniffed for the same URL prefix. Anything that does
/// not match any of these three checks is treated as ChordPro source.
///
/// The flag forces detection — useful when a piece of ChordPro
/// happens to start with an `irealb://`-shaped URL inside lyrics,
/// or when an iReal export is stored with a non-standard extension.
#[derive(Clone, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
enum InputFormat {
    /// Detect from the first bytes of each argument (URL prefix
    /// or file content).
    #[default]
    Auto,
    /// Force ChordPro parsing.
    Chordpro,
    /// Force iReal Pro `irealb://` URL parsing.
    Ireal,
}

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
        let mut cmd = Cli::command();
        clap_complete::generate(shell, &mut cmd, "chordsketch", &mut io::stdout());
        return ExitCode::SUCCESS;
    }

    // Format dispatch: route iReal Pro `irealb://` URLs and
    // `*.irealb` / `*.cho`-with-iReal-prefix files through the
    // iReal pipeline (#2066). The detection runs before the
    // ChordPro config / parser flow so a single iReal argument
    // does not pull the project-level config-load path.
    if should_route_to_ireal(&cli.input_format, &cli.files) {
        return run_ireal_render(&cli.files, cli.output.as_deref());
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
                    let mut named = warning.clone();
                    named.message = format!("{config_name}: {warning}");
                    emit_warning(cli.warnings_json, "config", &named);
                }
                config = config.merge(result.config);
            }
            Err(e) => {
                eprintln!("error: {e}");
                return Failure::Config.into();
            }
        }
    }

    // Apply --instrument shorthand before --define so that --define can override.
    // Empty/whitespace-only values are ignored — they would silently remove all
    // selector-bearing directives since no selector matches the empty string.
    if let Some(ref instrument) = cli.instrument
        && !instrument.trim().is_empty()
    {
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
                &Warning::new(
                    WarningKind::TransposeClamped,
                    format!(
                        "settings.transpose value {} is out of i8 range, clamped to {}",
                        config_transpose_f64, clamped
                    ),
                ),
            );
            clamped
        } else {
            config_transpose_f64 as i8
        };
    let combined =
        chordsketch_chordpro::transpose::combine_transpose(config_transpose, cli.transpose);
    if combined.saturated {
        emit_warning(
            cli.warnings_json,
            "transpose",
            &Warning::new(
                WarningKind::TransposeClamped,
                format!(
                    "transpose offset {} + {} exceeds i8 range, clamped to {}",
                    config_transpose, cli.transpose, combined.offset
                ),
            ),
        );
    }
    let effective_transpose = combined.offset;

    let mut all_songs: Vec<chordsketch_chordpro::ast::Song> = Vec::new();
    // The exit code is that of the first failure reported; later inputs are
    // still processed so every problem is printed in one run.
    let mut first_failure: Option<Failure> = None;

    for path in &cli.files {
        let input = match read_file_clamped(path, MAX_INPUT_BYTES) {
            Ok(content) => content,
            Err(e) => {
                eprintln!("error: {path}: {}", e.message);
                first_failure.get_or_insert(e.failure);
                continue;
            }
        };

        let result = chordsketch_chordpro::parse_multi_lenient(&input);
        for parse_result in &result.results {
            for e in &parse_result.errors {
                eprintln!(
                    "error: {path}: parse error at line {} column {}: {}",
                    e.line(),
                    e.column(),
                    e.message
                );
                first_failure.get_or_insert(Failure::Data);
            }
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

    let output = match cli.format {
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

    let write_result = match &output {
        Output::Binary(bytes) => write_bytes(&cli.output, bytes),
        Output::Text(text) => write_text(&cli.output, text),
    };

    if let Err(e) = write_result {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(&cli.output));
    }

    exit_code(first_failure)
}

/// Returns `true` if every argument in `files` should be routed
/// through the iReal pipeline.
///
/// `--from chordpro` / `--from ireal` short-circuit detection.
/// On `auto` we call `sniff_is_ireal` for each argument, which
/// checks (in order): inline URL prefix → file extension →
/// first-KiB content sniff. A mix of iReal and ChordPro arguments
/// returns `false` here; the per-file dispatch below errors with a
/// clear message rather than silently choosing one path.
fn should_route_to_ireal(input_format: &InputFormat, files: &[String]) -> bool {
    match input_format {
        InputFormat::Chordpro => false,
        InputFormat::Ireal => true,
        InputFormat::Auto => files.iter().all(|f| sniff_is_ireal(f)),
    }
}

/// Returns `true` if `path`'s file extension matches the iReal
/// convention — `.irealb` (single song) or `.irealbook` (collection),
/// case-insensitive so a Windows-exported `FOO.IREALB` matches.
///
/// `Path::extension` returns only the final extension component, so
/// `foo.irealb.txt` returns the `txt` extension and is NOT classified
/// as iReal — the file's content sniffer is the canonical fallback for
/// such untyped or compound-suffix names.
fn ireal_extension(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("irealb") || ext.eq_ignore_ascii_case("irealbook")
        })
}

/// Returns `true` if the argument is — or names a file whose body
/// begins with — an `irealb://` / `irealbook://` URL.
///
/// Detection order:
///
/// 1. Inline URL — a string starting with `irealb://` /
///    `irealbook://` is iReal regardless of how it would resolve as
///    a file path.
/// 2. File extension — `.irealb` / `.irealbook` (case-insensitive)
///    is authoritative on every OS; the body is parsed by the iReal
///    pipeline whether or not the file is currently readable, so
///    typo-ed paths still surface a clear iReal-side error rather
///    than being silently routed through the ChordPro parser.
/// 3. Content sniff — for untyped regular files (no recognised
///    extension), reads at most the first KiB and matches the same
///    prefix as step 1. An adversarial caller cannot force a multi-GiB
///    read just to make the detection decision. A pipe, FIFO or
///    `/dev/stdin` is not sniffed: what the sniff reads from it would be
///    missing when the input is read for rendering, so such an input is
///    ChordPro unless `--from ireal` says otherwise.
fn sniff_is_ireal(arg: &str) -> bool {
    let trimmed = arg.trim_start();
    if trimmed.starts_with("irealb://") || trimmed.starts_with("irealbook://") {
        return true;
    }
    if ireal_extension(arg) {
        return true;
    }
    // Fall back to reading the file's first KiB. Errors during
    // sniff fall back to "not iReal" so we don't pre-empt the
    // ChordPro path's own error reporting.
    if !fs::metadata(arg).is_ok_and(|m| m.is_file()) {
        return false;
    }
    let Ok(mut file) = fs::File::open(arg) else {
        return false;
    };
    let mut head = [0_u8; 1024];
    let Ok(n) = file.read(&mut head) else {
        return false;
    };
    let head = &head[..n];
    let Ok(text) = std::str::from_utf8(head) else {
        return false;
    };
    let trimmed = text.trim_start();
    trimmed.starts_with("irealb://") || trimmed.starts_with("irealbook://")
}

/// Renders a list of iReal Pro inputs to a single SVG document.
///
/// Each argument is parsed via `chordsketch_ireal::parse_collection`
/// and every contained song is rendered with
/// `chordsketch_render_ireal::render_svg`. The rendered SVG bodies
/// are concatenated; multi-song / multi-file inputs produce one
/// SVG per chart, in argument order.
///
/// `output` is the `--output` path (or `None` for stdout). Output
/// is always SVG when the iReal pipeline runs — the
/// `--format text|html|pdf` flag is documented as ignored.
fn run_ireal_render(files: &[String], output: Option<&str>) -> ExitCode {
    let mut combined = String::new();
    let mut first_failure: Option<Failure> = None;
    // Track whether the first SVG has been emitted so we can strip the XML
    // processing instruction from subsequent charts. Each `render_svg` call
    // produces a complete SVG document (including `<?xml version="1.0"...?>`);
    // concatenating multiple declarations would produce invalid XML. Keeping
    // exactly one declaration at the top makes the combined output a single
    // well-formed XML stream where each chart after the first is a valid SVG
    // fragment (the declaration is optional per XML spec §2.8).
    let mut first_svg = true;
    for arg in files {
        let url = match read_ireal_input(arg) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: {arg}: {}", e.message);
                first_failure.get_or_insert(e.failure);
                continue;
            }
        };
        let songs = match chordsketch_ireal::parse_collection(&url) {
            Ok((s, _name)) => s,
            Err(e) => {
                eprintln!("error: {arg}: {e}");
                first_failure.get_or_insert(Failure::Data);
                continue;
            }
        };
        for song in &songs {
            let svg = chordsketch_render_ireal::render_svg(
                song,
                &chordsketch_render_ireal::RenderOptions::default(),
            );
            if first_svg {
                first_svg = false;
                combined.push_str(&svg);
            } else {
                // Strip the XML processing instruction from subsequent charts.
                let stripped = svg
                    .strip_prefix("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n")
                    .unwrap_or(&svg);
                combined.push_str(stripped);
            }
        }
    }
    if first_svg && first_failure.is_some() {
        return exit_code(first_failure);
    }
    let output = output.map(str::to_owned);
    if let Err(e) = write_text(&output, &combined) {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(&output));
    }
    exit_code(first_failure)
}

/// Reads an iReal input — either a URL string passed inline or a
/// file containing such a URL.
fn read_ireal_input(arg: &str) -> Result<String, ReadError> {
    let trimmed_arg = arg.trim_start();
    if trimmed_arg.starts_with("irealb://") || trimmed_arg.starts_with("irealbook://") {
        return Ok(trimmed_arg.to_owned());
    }
    read_file_clamped(arg, MAX_INPUT_BYTES).map(|s| s.trim().to_owned())
}

/// Write text output to a file or stdout.
fn write_text(path: &Option<String>, content: &str) -> io::Result<()> {
    write_bytes(path, content.as_bytes())
}

/// Write binary output to a file or stdout.
fn write_bytes(path: &Option<String>, content: &[u8]) -> io::Result<()> {
    match path {
        Some(path) => fs::write(path, content),
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            handle.write_all(content)?;
            // Stdout is line-buffered: without the flush, a failure to write
            // the part after the last newline would only happen at process
            // exit, where it is ignored.
            handle.flush()
        }
    }
}

/// The kind of failure a failed [`write_bytes`] / [`write_text`] to `path`
/// is: a named output file that could not be written, or stdout.
fn write_failure(path: &Option<String>) -> Failure {
    match path {
        Some(_) => Failure::CantCreate,
        None => Failure::Io,
    }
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
/// # Exit codes
///
/// * `0` — all files are formatted (or `--check` found nothing to change).
/// * The code of the first read or write failure, if there was one. An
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
            let formatted = chordsketch_chordpro::format_chordpro(&input, &options);
            if check {
                if formatted != input {
                    eprintln!("error: <stdin> is not formatted");
                    needs_format = true;
                }
            } else if let Err(e) = write_text(&None, &formatted) {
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
/// to MusicXML 4.0. Only a single input file is supported for export.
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
        InputFormat, convert_abc, convert_plain_text, detect_format, parse_lenient,
        song_to_chordpro,
    };
    use chordsketch_convert_musicxml::{from_musicxml, to_musicxml};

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
        let result = parse_lenient(&input);
        let xml = to_musicxml(&result.song);
        let output = output_path.map(str::to_string);
        if let Err(e) = write_text(&output, &xml) {
            eprintln!("error: {e}");
            return write_failure(&output).into();
        }
        return ExitCode::SUCCESS;
    }

    // --- Import path: other formats → ChordPro ------------------------------
    let mut first_failure: Option<Failure> = None;
    let mut combined = String::new();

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
                        InputFormat::PlainChordLyrics => Action::Plaintext,
                        InputFormat::Abc => Action::Abc,
                        InputFormat::ChordPro => Action::Passthrough,
                        InputFormat::Unknown => Action::Skip,
                    }
                }
            }
        };

        match action {
            Action::Plaintext => {
                if !combined.is_empty() {
                    combined.push_str("{new_song}\n");
                }
                let song = convert_plain_text(&input);
                combined.push_str(&song_to_chordpro(&song));
            }
            Action::Abc => {
                if !combined.is_empty() {
                    combined.push_str("{new_song}\n");
                }
                combined.push_str(&convert_abc(&input));
            }
            Action::MusicXml => {
                if !combined.is_empty() {
                    combined.push_str("{new_song}\n");
                }
                match from_musicxml(&input) {
                    Ok(song) => combined.push_str(&song_to_chordpro(&song)),
                    Err(e) => {
                        let label = if file == "-" {
                            "<stdin>"
                        } else {
                            file.as_str()
                        };
                        eprintln!("error: {label}: {e}");
                        first_failure.get_or_insert(Failure::Data);
                    }
                }
            }
            Action::Passthrough => {
                // Already ChordPro — pass through unchanged.
                if !combined.is_empty() {
                    combined.push_str("{new_song}\n");
                }
                combined.push_str(&input);
            }
            Action::Skip => {
                let label = if file == "-" {
                    "<stdin>"
                } else {
                    file.as_str()
                };
                emit_warning(
                    warnings_json,
                    "convert",
                    &Warning::new(
                        WarningKind::UnknownFormat,
                        format!(
                            "{label}: format could not be detected; \
                             use --from plaintext, --from abc, or --from musicxml to force conversion"
                        ),
                    ),
                );
                first_failure.get_or_insert(Failure::Data);
            }
        }
    }

    if combined.is_empty() && first_failure.is_some() {
        return exit_code(first_failure);
    }

    let output = output_path.map(str::to_string);
    if let Err(e) = write_text(&output, &combined) {
        eprintln!("error: {e}");
        first_failure.get_or_insert(write_failure(&output));
    }

    exit_code(first_failure)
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
