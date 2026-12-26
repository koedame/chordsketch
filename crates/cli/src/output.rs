//! Where the output goes, and whether the named file fits what is written.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use crate::exit::Failure;

/// A kind of output, as a file extension names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Content {
    Text,
    Html,
    Pdf,
    Svg,
    ChordPro,
    MusicXml,
    /// `.mxl`. No command writes it.
    CompressedMusicXml,
}

impl Content {
    /// The kind `path`'s extension names, or `None` for an extension that
    /// names none of them.
    fn named_by(path: &str) -> Option<Self> {
        let extension = Path::new(path).extension()?.to_str()?;
        Some(match extension.to_ascii_lowercase().as_str() {
            "txt" => Self::Text,
            "html" | "htm" => Self::Html,
            "pdf" => Self::Pdf,
            "svg" => Self::Svg,
            "cho" | "chopro" | "chordpro" => Self::ChordPro,
            "xml" | "musicxml" => Self::MusicXml,
            "mxl" => Self::CompressedMusicXml,
            _ => return None,
        })
    }

    const fn name(self) -> &'static str {
        match self {
            Self::Text => "plain text",
            Self::Html => "HTML",
            Self::Pdf => "PDF",
            Self::Svg => "SVG",
            Self::ChordPro => "ChordPro",
            Self::MusicXml => "MusicXML",
            Self::CompressedMusicXml => "compressed MusicXML",
        }
    }
}

/// The file `-o` names, or `None` for stdout (`-o -` or no `-o`).
pub(crate) fn target(output: Option<String>) -> Option<String> {
    output.filter(|path| path != "-")
}

/// Fails with the message to print when the extension of `path` names a
/// different kind of output than the one about to be `written`.
pub(crate) fn check_name(path: Option<&str>, written: Content) -> Result<(), String> {
    let Some(path) = path else {
        return Ok(());
    };
    match Content::named_by(path) {
        None => Ok(()),
        Some(named) if named == written => Ok(()),
        // ChordPro is plain text.
        Some(Content::Text) if written == Content::ChordPro => Ok(()),
        Some(named) => Err(format!(
            "`{path}` is named as {}, but the output is {}",
            named.name(),
            written.name()
        )),
    }
}

/// Write text output to a file, or to stdout when `path` is `None`.
pub(crate) fn write_text(path: Option<&str>, content: &str) -> io::Result<()> {
    write_bytes(path, content.as_bytes())
}

/// Write binary output to a file, or to stdout when `path` is `None`.
///
/// A reader that closes stdout early (`| head`) is not a failure.
pub(crate) fn write_bytes(path: Option<&str>, content: &[u8]) -> io::Result<()> {
    match path {
        Some(path) => fs::write(path, content),
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            // Stdout is line-buffered: without the flush, a failure to write
            // the part after the last newline would only happen at process
            // exit, where it is ignored.
            match handle.write_all(content).and_then(|()| handle.flush()) {
                Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                result => result,
            }
        }
    }
}

/// The kind of failure a failed [`write_bytes`] / [`write_text`] to `path`
/// is: a named output file that could not be written, or stdout.
pub(crate) fn write_failure(path: Option<&str>) -> Failure {
    match path {
        Some(_) => Failure::CantCreate,
        None => Failure::Io,
    }
}
