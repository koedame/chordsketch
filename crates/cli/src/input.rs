//! Reading inputs, and telling iReal Pro input from the rest.
//!
//! Every input is read once and classified from what was read, so a pipe,
//! a FIFO or `/dev/stdin` is treated the same way as a regular file.

use std::fs;
use std::io;
use std::path::Path;

use chordsketch_chordpro::input_limit::{
    MAX_INPUT_BYTES, ReadLimitedError, read_to_string_limited,
};

use crate::exit::Failure;

/// An input that could not be read: the message to print and the kind of
/// failure it is.
pub(crate) struct ReadError {
    pub(crate) failure: Failure,
    pub(crate) message: String,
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
pub(crate) fn read_file_clamped(path: &str, limit: usize) -> Result<String, ReadError> {
    let file = fs::File::open(path).map_err(|e| ReadError {
        failure: Failure::NoInput,
        message: e.to_string(),
    })?;
    read_to_string_limited(file, limit).map_err(|e| ReadError::new(&e, Failure::NoInput))
}

/// Reads stdin into a [`String`], rejecting streams that exceed `limit`
/// bytes.
#[must_use = "I/O errors from reading stdin must be handled"]
pub(crate) fn read_stdin_clamped(limit: usize) -> Result<String, ReadError> {
    read_to_string_limited(io::stdin(), limit).map_err(|e| ReadError::new(&e, Failure::Io))
}

/// The `irealb://` / `irealbook://` URL that `text` is, without the
/// byte-order mark and the whitespace around it, or `None` when `text`
/// does not start with one.
pub(crate) fn ireal_url(text: &str) -> Option<&str> {
    let text = text.trim_start_matches('\u{feff}').trim();
    (text.starts_with("irealb://") || text.starts_with("irealbook://")).then_some(text)
}

/// Returns `true` if `path`'s file extension matches the iReal
/// convention — `.irealb` (single song) or `.irealbook` (collection),
/// case-insensitive so a Windows-exported `FOO.IREALB` matches.
///
/// `Path::extension` returns only the final extension component, so
/// `foo.irealb.txt` is left to its content.
fn has_ireal_extension(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("irealb") || ext.eq_ignore_ascii_case("irealbook")
        })
}

/// Whether `content`, read from `path`, is iReal Pro input.
pub(crate) fn is_ireal(path: &str, content: &str) -> bool {
    has_ireal_extension(path) || ireal_url(content).is_some()
}

/// Input-format detection for the `render` mode (`--from`).
///
/// Auto-detection treats an argument as iReal Pro when it is an inline
/// `irealb://` / `irealbook://` URL, when its path ends in `.irealb` /
/// `.irealbook` (case-insensitive), or when its content starts with one of
/// those URL schemes. Anything else is ChordPro.
///
/// The flag forces detection — useful when a piece of ChordPro
/// happens to start with an `irealb://`-shaped URL inside lyrics,
/// or when an iReal export is stored with a non-standard extension.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum InputFormat {
    /// Detect from each argument (URL prefix, extension or content).
    #[default]
    Auto,
    /// Force ChordPro parsing.
    Chordpro,
    /// Force iReal Pro `irealb://` URL parsing.
    Ireal,
}

/// One argument of the `render` mode, read and classified.
pub(crate) struct RenderInput<'a> {
    /// The argument as given.
    pub(crate) arg: &'a str,
    pub(crate) content: Result<String, ReadError>,
    /// `None` when the input could not be read and neither its name nor
    /// `--from` says what it is.
    pub(crate) is_ireal: Option<bool>,
}

impl<'a> RenderInput<'a> {
    pub(crate) fn read(arg: &'a str, from: InputFormat) -> Self {
        // An inline URL is its own content; `--from chordpro` makes every
        // argument a path.
        if from != InputFormat::Chordpro && ireal_url(arg).is_some() {
            return Self {
                arg,
                content: Ok(arg.to_owned()),
                is_ireal: Some(true),
            };
        }
        let content = read_file_clamped(arg, MAX_INPUT_BYTES);
        let is_ireal = match from {
            InputFormat::Chordpro => Some(false),
            InputFormat::Ireal => Some(true),
            InputFormat::Auto if has_ireal_extension(arg) => Some(true),
            InputFormat::Auto => content.as_ref().ok().map(|c| ireal_url(c).is_some()),
        };
        Self {
            arg,
            content,
            is_ireal,
        }
    }

    /// How to name this argument in a message: an inline URL is too long to
    /// repeat.
    pub(crate) fn label(&self) -> &str {
        if ireal_url(self.arg).is_some() {
            "the irealb:// URL"
        } else {
            self.arg
        }
    }
}
