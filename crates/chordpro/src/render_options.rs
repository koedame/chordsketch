//! The options every renderer takes and the one error a render can end in.

use std::fmt;
use std::path::PathBuf;

use crate::config::Config;

/// How the text, HTML and PDF renderers draw a song.
///
/// The instrument and the user that selectors such as `{comment-piano: ...}`
/// are matched against are the `instrument.type` and `user.name` keys of
/// [`config`](Self::config).
///
/// ```
/// use chordsketch_chordpro::RenderOptions;
/// use chordsketch_chordpro::config::Config;
///
/// let config = Config::defaults().with_define("instrument.type=piano").unwrap();
/// let options = RenderOptions::new().with_transpose(2).with_config(config);
/// assert_eq!(options.transpose, 2);
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct RenderOptions {
    /// Semitones added to `settings.transpose` and to the `{transpose}`
    /// directives of each song.
    pub transpose: i8,
    /// The configuration, before the `{+config.*}` overrides of each song.
    pub config: Config,
    /// The folders that relative `{image}` sources are read from, read by the
    /// PDF renderer only.
    ///
    /// `image_dirs[i]` belongs to the `i`-th song given to `render_songs`.
    /// `render` takes the first one as the folder of its source and uses it
    /// for every song in it. A song without one reads its images relative to
    /// the working directory. Absolute sources and `..` are refused either
    /// way.
    pub image_dirs: Vec<PathBuf>,
}

impl RenderOptions {
    /// No transposition, the default configuration and no image folders.
    #[must_use]
    pub fn new() -> Self {
        Self {
            transpose: 0,
            config: Config::defaults(),
            image_dirs: Vec::new(),
        }
    }

    /// Sets [`transpose`](Self::transpose).
    #[must_use]
    pub fn with_transpose(mut self, semitones: i8) -> Self {
        self.transpose = semitones;
        self
    }

    /// Sets [`config`](Self::config).
    #[must_use]
    pub fn with_config(mut self, config: Config) -> Self {
        self.config = config;
        self
    }

    /// Sets [`image_dirs`](Self::image_dirs).
    #[must_use]
    pub fn with_image_dirs(mut self, image_dirs: impl IntoIterator<Item = PathBuf>) -> Self {
        self.image_dirs = image_dirs.into_iter().collect();
        self
    }
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self::new()
    }
}

/// Why a renderer produced no output at all.
///
/// A source with lines the parser cannot read is not an error: it renders
/// without them and the warnings name each one (see
/// [`RenderResult::has_parse_errors`](crate::RenderResult::has_parse_errors)).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum RenderError {
    /// The source is larger than
    /// [`MAX_INPUT_BYTES`](crate::input_limit::MAX_INPUT_BYTES).
    #[non_exhaustive]
    InputTooLarge {
        /// Size of the source, in bytes.
        size: usize,
        /// The limit it exceeds, in bytes.
        limit: usize,
    },
}

impl fmt::Display for RenderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InputTooLarge { size, limit } => write!(
                f,
                "input size ({size} bytes) exceeds maximum ({limit} bytes)"
            ),
        }
    }
}

impl std::error::Error for RenderError {}
