//! Parser that transforms a token stream into a ChordPro AST.
//!
//! The parser accepts the flat token sequence produced by [`crate::Lexer`] and
//! builds a [`Song`] AST. Each source line is classified as a directive, a
//! lyrics line (with optional inline chord annotations), an empty line, or a
//! comment (from `{comment}`, `{comment_italic}`, `{comment_box}` directives,
//! or file-level `#` comment lines).
//!
//! # Directive Classification
//!
//! Directives are classified into typed variants via [`DirectiveKind`]. The
//! parser resolves short aliases (e.g., `t` → `title`, `soc` →
//! `start_of_chorus`) and normalizes names to their canonical lowercase form.
//! Metadata directives automatically populate the [`Song::metadata`] fields.
//!
//! # Convenience Function
//!
//! The [`parse`] function combines lexing and parsing into a single step:
//!
//! ```
//! use chordsketch_chordpro::parse;
//!
//! let song = parse("{title: Hello}\n[Am]World").unwrap();
//! assert_eq!(song.metadata.title.as_deref(), Some("Hello"));
//! assert_eq!(song.lines.len(), 2);
//! ```
//!
//! # Error Handling
//!
//! The parser returns [`ParseError`] when the token stream contains structural
//! problems such as unclosed directives, unclosed chords, or empty directives.

use crate::ast::{
    Chord, Directive, DirectiveKind, ImageAttributes, Line, LyricsLine, LyricsSegment, Song,
};
use crate::inline_markup;
use crate::lexer::Lexer;
use crate::notation::NotationKind;
use crate::token::{Position, Span, Token, TokenKind};

// ---------------------------------------------------------------------------
// ParseError
// ---------------------------------------------------------------------------

/// An error encountered during parsing.
///
/// Each error carries a human-readable message and the [`Span`] in the source
/// text where the problem was detected.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParseError {
    /// A description of what went wrong.
    pub message: String,
    /// The location in the source text where the error was detected.
    pub span: Span,
}

impl ParseError {
    /// Creates a new `ParseError` with the given message and span.
    fn new(message: impl Into<String>, span: Span) -> Self {
        Self {
            message: message.into(),
            span,
        }
    }

    /// Returns the 1-based line number where the error was detected.
    #[must_use]
    pub fn line(&self) -> usize {
        self.span.start.line
    }

    /// Returns the 1-based column number where the error was detected.
    #[must_use]
    pub fn column(&self) -> usize {
        self.span.start.column
    }
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "parse error at line {}, column {}: {}",
            self.span.start.line, self.span.start.column, self.message
        )
    }
}

impl std::error::Error for ParseError {}

// ---------------------------------------------------------------------------
// ParseResult
// ---------------------------------------------------------------------------

/// The result of a lenient parse, containing a partial AST and any errors.
///
/// When using [`parse_lenient`], the parser
/// recovers from errors by skipping problematic lines and continuing.
/// The `song` field contains all successfully parsed lines, and `errors`
/// contains all problems encountered.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse_lenient;
///
/// let result = parse_lenient("{title: Test}\n[Am\nHello world");
/// assert_eq!(result.song.metadata.title.as_deref(), Some("Test"));
/// assert_eq!(result.errors.len(), 1); // unclosed chord on line 2
/// assert_eq!(result.song.lines.len(), 2); // title directive + lyrics (error line skipped)
/// ```
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ParseResult {
    /// The partial AST with all successfully parsed lines.
    pub song: Song,
    /// All errors encountered during parsing.
    pub errors: Vec<ParseError>,
    /// The 1-based line of the input on which the song starts.
    pub(crate) first_line: usize,
    /// For each line that was left out of the AST, the index into
    /// `song.lines` where it stood, in ascending order.
    pub(crate) skipped_lines: Vec<usize>,
}

impl ParseResult {
    /// Returns `true` if no errors were encountered.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.errors.is_empty()
    }

    /// Returns `true` if any errors were encountered.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Parser
// ---------------------------------------------------------------------------

/// A parser that transforms a token stream into a [`Song`] AST.
///
/// The parser is created from a `Vec<Token>` (typically produced by
/// `Lexer::tokenize`) and consumes tokens one at a time, building up the
/// AST line by line.
pub struct Parser {
    /// The token stream to consume.
    tokens: Vec<Token>,
    /// Current index into `tokens`.
    pos: usize,
    /// When inside a verbatim section (tab, grid, ABC, Lilypond, SVG, textblock),
    /// this holds the end-directive name that will close the section.
    /// Lines inside verbatim sections are treated as plain text (no chord parsing).
    verbatim_end: Option<String>,
    /// Physical lines folded into the current logical line by a trailing `\`.
    joined_lines: usize,
    /// Tokens before this index have already been searched for continuations.
    joined_until: usize,
    /// Notation end names known not to appear in the rest of the input.
    never_ended: Vec<String>,
}

impl Parser {
    /// Creates a new parser for the given token stream.
    ///
    /// Prefer [`Parser::try_new`] when the token vector may come from
    /// untrusted or indirect sources — it returns `Err` instead of
    /// panicking on an empty vector.
    ///
    /// # Panics
    ///
    /// Panics if `tokens` is empty. The lexer always appends an
    /// [`Eof`](crate::token::TokenKind::Eof) token, so a well-formed
    /// token stream is never empty, and reaching this panic indicates
    /// a caller bug rather than a user-facing input error.
    #[must_use]
    pub fn new(tokens: Vec<Token>) -> Self {
        Self::try_new(tokens).expect("token list must contain at least an Eof token")
    }

    /// Creates a new parser for the given token stream, returning an
    /// error if the stream is empty.
    ///
    /// This is the non-panicking counterpart of [`Parser::new`]. The
    /// lexer always appends an [`Eof`](crate::token::TokenKind::Eof)
    /// token, so a well-formed token stream is never empty; this entry
    /// point surfaces the violation as a `ParseError` instead of a panic,
    /// so callers that construct token vectors by hand (e.g. LSP or
    /// fuzzing harnesses) can recover without aborting.
    ///
    /// # Errors
    ///
    /// Returns a `ParseError` located at line 1, column 1 if `tokens`
    /// is empty.
    #[must_use = "callers must handle the empty-token error"]
    pub fn try_new(tokens: Vec<Token>) -> Result<Self, ParseError> {
        if tokens.is_empty() {
            return Err(ParseError::new(
                "empty token list — expected at least an Eof token",
                Span::new(Position::new(1, 1), Position::new(1, 1)),
            ));
        }
        Ok(Self {
            tokens,
            pos: 0,
            verbatim_end: None,
            joined_lines: 0,
            joined_until: 0,
            never_ended: Vec::new(),
        })
    }

    /// Parses the token stream and returns a [`Song`] AST.
    ///
    /// Metadata directives (`{title}`, `{artist}`, etc.) automatically
    /// populate [`Song::metadata`]. Comment directives are converted to
    /// [`Line::Comment`] with the appropriate [`CommentStyle`].
    ///
    /// Returns a [`ParseError`] on the first structural problem encountered
    /// (e.g., unclosed directives or chords). Use [`parse_lenient`] to
    /// collect all errors and obtain a partial AST.
    #[must_use = "callers must handle the parse result"]
    pub fn parse(mut self) -> Result<Song, ParseError> {
        let mut song = Song::new();

        while !self.is_at_end() {
            let line = self.parse_line()?;

            // If this is a metadata directive without a selector, populate
            // the Song's metadata. Selector-bearing directives are deferred
            // to filter_song(), which re-derives metadata after filtering.
            if let Line::Directive(ref directive) = line
                && directive.selector.is_none()
            {
                Self::populate_metadata(&mut song.metadata, directive);
            }

            song.lines.push(line);
            self.push_joined_placeholders(&mut song);
        }

        song.apply_define_displays();
        Ok(song)
    }

    /// Parses the token stream leniently, collecting errors.
    ///
    /// Unlike [`parse`], this method does not stop at the first error.
    /// When a line cannot be parsed, the error is recorded and the parser
    /// skips to the next line to continue. The returned [`ParseResult`]
    /// contains the partial AST (all successfully parsed lines) and a
    /// list of the errors encountered. It stops collecting errors after
    /// `max_errors` have been recorded; `0` disables the limit.
    #[must_use = "callers must handle the parse result"]
    pub fn parse_lenient_limited(mut self, max_errors: usize) -> ParseResult {
        let mut song = Song::new();
        let mut errors = Vec::new();
        let mut skipped_lines = Vec::new();

        while !self.is_at_end() {
            match self.parse_line() {
                Ok(line) => {
                    if let Line::Directive(ref directive) = line
                        && directive.selector.is_none()
                    {
                        Self::populate_metadata(&mut song.metadata, directive);
                    }
                    song.lines.push(line);
                    self.push_joined_placeholders(&mut song);
                }
                Err(e) => {
                    if max_errors == 0 || errors.len() < max_errors {
                        errors.push(e);
                    }
                    // Skip to the next line to recover.
                    skipped_lines.push(song.lines.len());
                    self.skip_to_next_line();
                    self.push_joined_placeholders(&mut song);
                }
            }
        }

        song.apply_define_displays();
        ParseResult {
            song,
            errors,
            first_line: 1,
            skipped_lines,
        }
    }

    /// Advances past all tokens until the next Newline or Eof,
    /// then consumes the Newline if present. Used for error recovery.
    fn skip_to_next_line(&mut self) {
        while !self.is_at_end() {
            if self.peek_kind() == &TokenKind::Newline {
                self.advance();
                return;
            }
            self.advance();
        }
    }

    // -- Metadata population ------------------------------------------------

    /// Maximum number of entries per multi-value metadata field (e.g.,
    /// subtitles, artists). Entries beyond this limit are silently dropped
    /// to prevent resource exhaustion from maliciously crafted input.
    const MAX_METADATA_ENTRIES: usize = 1000;

    /// Push a value onto a multi-value metadata field if the cap has not
    /// been reached.
    fn push_if_under_cap<T>(vec: &mut Vec<T>, value: T) {
        if vec.len() < Self::MAX_METADATA_ENTRIES {
            vec.push(value);
        }
    }

    /// Populate metadata fields from a directive's kind and value.
    ///
    /// This is called during parsing for unselectored directives, and again
    /// by [`SelectorContext::filter_song`](crate::selector::SelectorContext::filter_song)
    /// after filtering to re-derive metadata from matching selector-bearing directives.
    pub fn populate_metadata(metadata: &mut crate::ast::Metadata, directive: &Directive) {
        let value = match directive.value.as_deref() {
            Some(v) => v.to_string(),
            None => return, // Metadata directives without values are no-ops.
        };

        match directive.kind {
            DirectiveKind::Title => {
                metadata.title = Some(value);
            }
            DirectiveKind::Subtitle => {
                Self::push_if_under_cap(&mut metadata.subtitles, value);
            }
            DirectiveKind::Artist => {
                Self::push_if_under_cap(&mut metadata.artists, value);
            }
            DirectiveKind::Composer => {
                Self::push_if_under_cap(&mut metadata.composers, value);
            }
            DirectiveKind::Lyricist => {
                Self::push_if_under_cap(&mut metadata.lyricists, value);
            }
            DirectiveKind::Album => {
                metadata.album = Some(value);
            }
            DirectiveKind::Year => {
                metadata.year = Some(value);
            }
            DirectiveKind::Key => {
                Self::push_if_under_cap(&mut metadata.keys, value.clone());
                metadata.key = Some(value);
            }
            DirectiveKind::Tempo => {
                Self::push_if_under_cap(&mut metadata.tempos, value.clone());
                metadata.tempo = Some(value);
            }
            DirectiveKind::Time => {
                Self::push_if_under_cap(&mut metadata.times, value.clone());
                metadata.time = Some(value);
            }
            DirectiveKind::Capo => {
                metadata.capo = Some(value);
            }
            DirectiveKind::SortTitle => {
                metadata.sort_title = Some(value);
            }
            DirectiveKind::SortArtist => {
                metadata.sort_artist = Some(value);
            }
            DirectiveKind::Arranger => {
                Self::push_if_under_cap(&mut metadata.arrangers, value);
            }
            DirectiveKind::Copyright => {
                metadata.copyright = Some(value);
            }
            DirectiveKind::Duration => {
                metadata.duration = Some(value);
            }
            DirectiveKind::Tag => {
                Self::push_if_under_cap(&mut metadata.tags, value);
            }
            DirectiveKind::Meta(ref key) => match key.to_ascii_lowercase().as_str() {
                "title" | "t" => metadata.title = Some(value),
                "subtitle" | "st" => Self::push_if_under_cap(&mut metadata.subtitles, value),
                "artist" => Self::push_if_under_cap(&mut metadata.artists, value),
                "composer" => Self::push_if_under_cap(&mut metadata.composers, value),
                "lyricist" => Self::push_if_under_cap(&mut metadata.lyricists, value),
                "album" => metadata.album = Some(value),
                "year" => metadata.year = Some(value),
                "key" => {
                    Self::push_if_under_cap(&mut metadata.keys, value.clone());
                    metadata.key = Some(value);
                }
                "tempo" => {
                    Self::push_if_under_cap(&mut metadata.tempos, value.clone());
                    metadata.tempo = Some(value);
                }
                "time" => {
                    Self::push_if_under_cap(&mut metadata.times, value.clone());
                    metadata.time = Some(value);
                }
                "capo" => metadata.capo = Some(value),
                "sorttitle" => metadata.sort_title = Some(value),
                "sortartist" => metadata.sort_artist = Some(value),
                "arranger" => Self::push_if_under_cap(&mut metadata.arrangers, value),
                "copyright" => metadata.copyright = Some(value),
                "duration" => metadata.duration = Some(value),
                "tag" => Self::push_if_under_cap(&mut metadata.tags, value),
                _ => Self::push_if_under_cap(&mut metadata.custom, (key.clone(), value)),
            },
            DirectiveKind::Unknown(ref name) => {
                Self::push_if_under_cap(&mut metadata.custom, (name.clone(), value));
            }
            _ => {}
        }
    }

    fn push_joined_placeholders(&mut self, song: &mut Song) {
        let joined = core::mem::take(&mut self.joined_lines);
        song.lines
            .extend((0..joined).map(|_| Line::SourceComment(String::new())));
    }

    // -- Token navigation ---------------------------------------------------

    /// Returns `true` when all meaningful tokens have been consumed.
    fn is_at_end(&self) -> bool {
        self.pos >= self.tokens.len() || self.peek_kind() == &TokenKind::Eof
    }

    /// Returns a reference to the current token's kind without advancing.
    fn peek_kind(&self) -> &TokenKind {
        self.tokens
            .get(self.pos)
            .map(|t| &t.kind)
            .unwrap_or(&TokenKind::Eof)
    }

    /// Returns a reference to the current token without advancing.
    fn peek(&self) -> &Token {
        // SAFETY: the caller ensures we are not past the end. The last token
        // is always Eof, so indexing is safe as long as `pos < tokens.len()`.
        &self.tokens[self.pos]
    }

    /// Advances past the current token and returns it.
    fn advance(&mut self) -> &Token {
        let tok = &self.tokens[self.pos];
        self.pos += 1;
        tok
    }

    // -- Line parsing -------------------------------------------------------

    /// Parses a single line (up to and including the next Newline or Eof).
    fn parse_line(&mut self) -> Result<Line, ParseError> {
        let in_verbatim = self.verbatim_end.is_some();

        self.skip_directive_indent();
        if !in_verbatim {
            self.join_continued_line();
        }

        match self.peek_kind() {
            // An empty line: just a Newline token.
            TokenKind::Newline => {
                self.advance();
                Ok(Line::Empty)
            }
            // A directive line: starts with `{`.
            TokenKind::DirectiveOpen => {
                // Inside a verbatim section: only the matching end directive
                // is parsed; everything else is verbatim text.
                if in_verbatim && !self.is_verbatim_end_ahead() {
                    return self.parse_verbatim_line();
                }
                let line = self.parse_directive_line()?;
                // Track verbatim section state.
                if let Line::Directive(ref d) = line {
                    if let Some(end_name) = Self::verbatim_end_for(&d.kind) {
                        // An unclosed notation block would take the rest of
                        // the song with it, so its lines stay ordinary ones.
                        if NotationKind::from_start_directive(&d.kind).is_none()
                            || self.is_end_ahead(&end_name)
                        {
                            self.verbatim_end = Some(end_name);
                        }
                    } else if d.kind.is_section_end() && in_verbatim {
                        self.verbatim_end = None;
                    }
                }
                Ok(line)
            }
            // Inside a verbatim section: treat as plain text (no chord parsing).
            _ if in_verbatim => self.parse_verbatim_line(),
            // File-level `#` comment: first text token starts with `#` at
            // column 1 (no leading whitespace). The ChordPro spec says "a line
            // starting with `#`", which means `#` must be the first character.
            TokenKind::Text(t) if t.starts_with('#') => self.parse_source_comment_line(),
            // Anything else: a lyrics line.
            _ => self.parse_lyrics_line(),
        }
    }

    /// Skips the whitespace before an indented directive. A line that does
    /// not end in `}` is left alone, so an indented `{` stays a lyric.
    fn skip_directive_indent(&mut self) {
        let is_indent = matches!(
            self.peek_kind(),
            TokenKind::Text(t) if t.chars().all(char::is_whitespace)
        );
        let at_line_start = self.pos == 0 || self.tokens[self.pos - 1].kind == TokenKind::Newline;
        if !is_indent || !at_line_start {
            return;
        }
        let rest = &self.tokens[self.pos + 1..];
        let line_len = rest
            .iter()
            .position(|t| matches!(t.kind, TokenKind::Newline | TokenKind::Eof))
            .unwrap_or(rest.len());
        let line = &rest[..line_len];
        let opens = line
            .first()
            .is_some_and(|t| t.kind == TokenKind::DirectiveOpen);
        let closes = line
            .iter()
            .rev()
            .find(|t| !matches!(&t.kind, TokenKind::Text(x) if x.trim().is_empty()))
            .is_some_and(|t| t.kind == TokenKind::DirectiveClose);
        if !opens || !closes {
            return;
        }
        self.pos += 1;
        if self.verbatim_end.is_some() && !self.is_verbatim_end_ahead() {
            self.pos -= 1;
        }
    }

    /// Joins the physical lines of a logical line: a trailing `\` continues
    /// the line, and the next line's leading whitespace is dropped.
    fn join_continued_line(&mut self) {
        self.join_line_tokens();
        while matches!(self.peek_kind(), TokenKind::Text(t) if t.is_empty()) {
            self.pos += 1;
        }
    }

    fn join_line_tokens(&mut self) {
        if self.pos < self.joined_until {
            return;
        }
        let mut i = self.pos;
        while i + 1 < self.tokens.len() {
            if self.tokens[i].kind == TokenKind::Newline {
                break;
            }
            if self.tokens[i + 1].kind == TokenKind::Newline
                && let TokenKind::Text(text) = &mut self.tokens[i].kind
                && text.ends_with('\\')
            {
                text.pop();
                self.tokens[i + 1].kind = TokenKind::Text(String::new());
                self.joined_lines += 1;
                if let Some(Token {
                    kind: TokenKind::Text(next),
                    ..
                }) = self.tokens.get_mut(i + 2)
                {
                    let trimmed = next.trim_start().len();
                    next.drain(..next.len() - trimmed);
                }
            }
            i += 1;
        }
        self.joined_until = i;
    }

    /// Returns the end-directive name for section types that use verbatim
    /// content (tab, grid, ABC, Lilypond, SVG, textblock). Returns `None` for
    /// sections that parse chords normally (chorus, verse, bridge, custom).
    pub(crate) fn verbatim_end_for(kind: &DirectiveKind) -> Option<String> {
        match kind {
            DirectiveKind::StartOfTab => Some("end_of_tab".to_string()),
            DirectiveKind::StartOfGrid => Some("end_of_grid".to_string()),
            DirectiveKind::StartOfAbc => Some("end_of_abc".to_string()),
            DirectiveKind::StartOfLy => Some("end_of_ly".to_string()),
            DirectiveKind::StartOfSvg => Some("end_of_svg".to_string()),
            DirectiveKind::StartOfTextblock => Some("end_of_textblock".to_string()),
            DirectiveKind::StartOfMusicxml => Some("end_of_musicxml".to_string()),
            _ => None,
        }
    }

    /// Returns `true` when a line further on ends the section before another
    /// one of the same kind starts.
    fn is_end_ahead(&mut self, end_name: &str) -> bool {
        if self.never_ended.iter().any(|name| name == end_name) {
            return false;
        }
        let start_name = end_name.replacen("end", "start", 1);
        let mut at_line_start = true;
        for pair in self.tokens[self.pos..].windows(2) {
            if at_line_start
                && pair[0].kind == TokenKind::DirectiveOpen
                && let TokenKind::Text(text) = &pair[1].kind
            {
                let name = text.trim();
                if name.eq_ignore_ascii_case(end_name) {
                    return true;
                }
                if name.eq_ignore_ascii_case(&start_name) {
                    return false;
                }
            }
            at_line_start = pair[0].kind == TokenKind::Newline;
        }
        self.never_ended.push(end_name.to_string());
        false
    }

    /// Peeks ahead to check if the current `{` starts the end directive
    /// that closes the current verbatim section. This allows the parser
    /// to exit verbatim mode.
    ///
    /// Only checks the next token after `DirectiveOpen` for the directive
    /// name text; the full directive structure (including `DirectiveClose`)
    /// is validated later by `parse_directive_line`.
    fn is_verbatim_end_ahead(&self) -> bool {
        if let Some(ref end_name) = self.verbatim_end
            && self.pos + 1 < self.tokens.len()
            && let TokenKind::Text(ref text) = self.tokens[self.pos + 1].kind
        {
            let name = text
                .trim()
                .split(char::is_whitespace)
                .next()
                .unwrap_or_default();
            let (kind, _) = DirectiveKind::resolve_with_selector(name);
            return kind.full_canonical_name() == *end_name;
        }
        false
    }

    /// Parses a verbatim text line (used inside tab, grid, and delegate environment sections).
    ///
    /// All tokens until the next Newline/Eof are collected as plain text,
    /// with no chord bracket interpretation. The result is a lyrics line
    /// with a single text-only segment.
    fn parse_verbatim_line(&mut self) -> Result<Line, ParseError> {
        let start = self.peek().span.start;
        let text = self.collect_raw_line();

        // Consume the newline.
        if self.peek_kind() == &TokenKind::Newline {
            self.advance();
        }

        if text.is_empty() {
            Ok(Line::Empty)
        } else {
            let mut segment = LyricsSegment::text_only(text);
            segment.position = Some(start);
            Ok(Line::Lyrics(LyricsLine {
                segments: vec![segment],
            }))
        }
    }

    /// Parses a file-level `#` comment line into [`Line::SourceComment`].
    ///
    /// The leading `#` is stripped; one immediately-following space is also
    /// stripped so that `# My comment` produces `"My comment"` rather than
    /// `" My comment"`. Inline chord brackets and directive delimiters are
    /// consumed as literal characters (they lose their structural meaning inside
    /// a source comment).
    fn parse_source_comment_line(&mut self) -> Result<Line, ParseError> {
        let raw = self.collect_raw_line();

        // Consume the trailing newline.
        if self.peek_kind() == &TokenKind::Newline {
            self.advance();
        }

        // The dispatch guard in `parse_line` (`t.starts_with('#')`) guarantees
        // `raw` starts with `#` today. Use `unwrap_or` rather than `expect` so
        // that a future caller re-using this function without that guard
        // degrades to treating the whole line as the comment body instead of
        // panicking on otherwise valid input. The `debug_assert!` surfaces a
        // contract violation loudly in debug builds while still allowing the
        // release-build fallback above.
        debug_assert!(
            raw.starts_with('#'),
            "parse_source_comment_line called without '#' prefix"
        );
        let after_hash = raw.strip_prefix('#').unwrap_or(raw.as_str());
        let text = after_hash.strip_prefix(' ').unwrap_or(after_hash);

        Ok(Line::SourceComment(text.to_string()))
    }

    /// Collects all tokens on the current line (up to but not including the
    /// trailing `Newline` or `Eof`) into a `String`, mapping structural tokens
    /// (`[`, `]`, `{`, `}`, `:`) back to their literal characters.
    ///
    /// Does **not** consume the trailing `Newline`; the caller is responsible
    /// for advancing past it.
    fn collect_raw_line(&mut self) -> String {
        let mut raw = String::new();
        loop {
            match self.peek_kind() {
                TokenKind::Newline | TokenKind::Eof => break,
                TokenKind::Text(t) => {
                    raw.push_str(t);
                    self.advance();
                }
                TokenKind::ChordOpen => {
                    raw.push('[');
                    self.advance();
                }
                TokenKind::ChordClose => {
                    raw.push(']');
                    self.advance();
                }
                TokenKind::DirectiveOpen => {
                    raw.push('{');
                    self.advance();
                }
                TokenKind::DirectiveClose => {
                    raw.push('}');
                    self.advance();
                }
                TokenKind::Colon => {
                    raw.push(':');
                    self.advance();
                }
            }
        }
        raw
    }

    // -- Directive parsing --------------------------------------------------

    /// Parses a directive line: `{name}` or `{name: value}`.
    ///
    /// After parsing the directive itself, consumes the trailing Newline (or
    /// verifies Eof). Comment directives (`comment`, `comment_italic`,
    /// `comment_box`) are converted to [`Line::Comment`].
    fn parse_directive_line(&mut self) -> Result<Line, ParseError> {
        let open_span = self.peek().span;
        let position = Some(open_span.start);
        self.advance(); // consume DirectiveOpen

        // Collect the directive name.
        let name = self.parse_directive_name(&open_span)?;

        // Check for a colon (indicates a value follows).
        let value = if self.peek_kind() == &TokenKind::Colon {
            self.advance(); // consume Colon
            Some(self.parse_directive_value())
        } else {
            None
        };

        // Expect the closing brace.
        if self.peek_kind() != &TokenKind::DirectiveClose {
            let span = self.peek().span;
            return Err(ParseError::new("unclosed directive: expected `}`", span));
        }
        self.advance();
        self.skip_trailing_whitespace();

        // Consume trailing newline if present.
        if self.peek_kind() == &TokenKind::Newline {
            self.advance();
        }

        // Trim whitespace from name and value.
        let raw_name = name.trim().to_string();
        let mut value = value.map(|v| v.trim().to_string());

        // Inline attribute form (`{start_of_grid shape="..."}`).
        // The ChordPro spec lets directives carry attributes via
        // whitespace separation when no `:` is present —
        // `{start_of_grid shape="L+MxB+R"}` is the documented
        // grid-shape syntax, and `{image src="..." width=64}` is
        // sometimes written without the colon too.
        //
        // Splitting at the first whitespace recovers the
        // attribute portion as the directive's `value`, but only
        // when the prefix is a SPECIFIC named directive (e.g.
        // `start_of_grid`). Custom-section directives
        // (`start_of_foo bar` → `StartOfSection("foo bar")`)
        // intentionally keep the whitespace in the name so
        // legacy tests asserting "section-foo-bar" still pass.
        let name = match raw_name.find(|c: char| c.is_whitespace()) {
            Some(idx) => {
                let prefix = &raw_name[..idx];
                let attrs = raw_name[idx..].trim().to_string();
                let (prefix_kind, _) = DirectiveKind::resolve_with_selector(prefix);
                let is_attribute_bearing = !matches!(
                    prefix_kind,
                    DirectiveKind::Unknown(_)
                        | DirectiveKind::StartOfSection(_)
                        | DirectiveKind::EndOfSection(_)
                );
                if is_attribute_bearing && !attrs.is_empty() {
                    // Only fold inline attrs into the value when
                    // the caller didn't supply an explicit
                    // `:`-prefixed value (that path stays
                    // authoritative).
                    if value.is_none() {
                        value = Some(attrs);
                    }
                    prefix.to_string()
                } else {
                    raw_name
                }
            }
            None => raw_name,
        };

        // Classify the directive, detecting any selector suffix.
        let (kind, selector) = DirectiveKind::resolve_with_selector(&name);

        // Comment directives without a selector → Line::Comment with appropriate style.
        // Comment directives WITH a selector are kept as Line::Directive so
        // the selector information is preserved for downstream filtering.
        if let Some(style) = kind.comment_style()
            && selector.is_none()
        {
            let text = value.unwrap_or_default();
            return Ok(Line::Comment(style, text));
        }

        // Meta directive: split value into key + remaining value.
        if matches!(kind, DirectiveKind::Meta(_)) {
            if let Some(ref val) = value {
                let trimmed = val.trim();
                if let Some(pos) = trimmed.find(|c: char| c.is_whitespace()) {
                    let meta_key = trimmed[..pos].to_string();
                    let meta_value = trimmed[pos..].trim().to_string();
                    let kind = DirectiveKind::Meta(meta_key.clone());
                    let directive = Directive {
                        name: "meta".to_string(),
                        value: if meta_value.is_empty() {
                            None
                        } else {
                            Some(meta_value)
                        },
                        kind,
                        selector,
                        position,
                    };
                    return Ok(Line::Directive(directive));
                } else if !trimmed.is_empty() {
                    // Only a key, no value
                    let meta_key = trimmed.to_string();
                    let kind = DirectiveKind::Meta(meta_key);
                    let directive = Directive {
                        name: "meta".to_string(),
                        value: None,
                        kind,
                        selector,
                        position,
                    };
                    return Ok(Line::Directive(directive));
                }
            }
            // {meta} without value — treat as unknown
            let directive = Directive {
                name: "meta".to_string(),
                value: None,
                kind: DirectiveKind::Unknown("meta".to_string()),
                selector,
                position,
            };
            return Ok(Line::Directive(directive));
        }

        // Image directive: parse key=value attributes from the value string.
        if kind.is_image() {
            let attrs = match &value {
                Some(v) => parse_image_attributes(v),
                None => ImageAttributes::default(),
            };
            let kind = DirectiveKind::Image(Box::new(attrs));
            let canonical = kind.canonical_name().to_string();
            let directive = Directive {
                name: canonical,
                value,
                kind,
                selector,
                position,
            };
            return Ok(Line::Directive(directive));
        }

        // Build the directive with canonical name, kind, and optional selector.
        let canonical = kind.full_canonical_name();
        let directive = Directive {
            name: canonical,
            value,
            kind,
            selector,
            position,
        };

        Ok(Line::Directive(directive))
    }

    fn skip_trailing_whitespace(&mut self) {
        let blank = matches!(
            self.peek_kind(),
            TokenKind::Text(t) if t.chars().all(char::is_whitespace)
        );
        let ends_line = matches!(
            self.tokens.get(self.pos + 1).map(|t| &t.kind),
            None | Some(TokenKind::Newline | TokenKind::Eof)
        );
        if blank && ends_line {
            self.pos += 1;
        }
    }

    /// Parses the directive name (text between `{` and either `:` or `}`).
    fn parse_directive_name(&mut self, open_span: &Span) -> Result<String, ParseError> {
        let mut name = String::new();

        loop {
            match self.peek_kind() {
                TokenKind::Text(text) => {
                    name.push_str(text);
                    self.advance();
                }
                TokenKind::Colon | TokenKind::DirectiveClose => break,
                TokenKind::Eof | TokenKind::Newline => {
                    return Err(ParseError::new(
                        "unclosed directive: expected `}`",
                        *open_span,
                    ));
                }
                _ => {
                    // Unexpected token inside directive name (e.g., ChordOpen).
                    let tok = self.peek();
                    return Err(ParseError::new(
                        format!("unexpected {:?} in directive name", tok.kind),
                        tok.span,
                    ));
                }
            }
        }

        if name.trim().is_empty() {
            return Err(ParseError::new("empty directive name", *open_span));
        }

        Ok(name)
    }

    /// Parses the directive value: everything between `:` and the `}` that
    /// closes the directive. Braces inside the value (`%{title}`) pair up;
    /// when one is left open, the last `}` on the line closes the directive.
    fn parse_directive_value(&mut self) -> String {
        let end = self.directive_value_end();
        let mut value = String::new();
        while self.pos < end {
            match self.peek_kind() {
                TokenKind::Text(text) => value.push_str(text),
                TokenKind::DirectiveOpen => value.push('{'),
                TokenKind::DirectiveClose => value.push('}'),
                TokenKind::ChordOpen => value.push('['),
                TokenKind::ChordClose => value.push(']'),
                TokenKind::Colon => value.push(':'),
                TokenKind::Newline | TokenKind::Eof => break,
            }
            self.pos += 1;
        }
        value
    }

    /// Index of the token that ends the directive value starting at `pos`.
    fn directive_value_end(&self) -> usize {
        let mut depth = 0_usize;
        let mut last_close = None;
        let mut i = self.pos;
        while let Some(token) = self.tokens.get(i) {
            match token.kind {
                TokenKind::Newline | TokenKind::Eof => break,
                TokenKind::DirectiveOpen => depth += 1,
                TokenKind::DirectiveClose => {
                    if depth == 0 {
                        return i;
                    }
                    depth -= 1;
                    last_close = Some(i);
                }
                _ => {}
            }
            i += 1;
        }
        last_close.unwrap_or(i)
    }

    // -- Lyrics line parsing ------------------------------------------------

    /// Parses a lyrics line containing text and optional chord annotations.
    ///
    /// The line is split into [`LyricsSegment`]s, each consisting of an
    /// optional chord followed by lyric text.
    fn parse_lyrics_line(&mut self) -> Result<Line, ParseError> {
        let line_start = self.peek().span.start;
        let mut segments: Vec<LyricsSegment> = Vec::new();
        let mut current_chord: Option<Chord> = None;
        // 0-based UTF-16 source column of `current_chord`'s `[` bracket,
        // captured from the lexer so it survives the escape-stripping the
        // text run undergoes (a chord after `\[` would otherwise be
        // mis-columned — #2634). Flushed onto the segment alongside the chord.
        let mut current_chord_at: Option<(usize, Position)> = None;
        let mut current_text = String::new();

        loop {
            match self.peek_kind() {
                TokenKind::Newline | TokenKind::Eof => {
                    break;
                }
                TokenKind::ChordOpen => {
                    // Flush the current segment before starting a new chord.
                    if current_chord.is_some() || !current_text.is_empty() {
                        segments.push(Self::build_segment(
                            current_chord.take(),
                            core::mem::take(&mut current_text),
                            current_chord_at.take(),
                            line_start,
                        ));
                    }

                    let (chord, column, position) = self.parse_chord()?;
                    current_chord = Some(chord);
                    current_chord_at = Some((column, position));
                }
                TokenKind::Text(text) => {
                    current_text.push_str(text);
                    self.advance();
                }
                TokenKind::DirectiveOpen => {
                    // A directive starting mid-line is unexpected in well-formed
                    // ChordPro, but we handle it gracefully by treating it as
                    // the start of a directive line. First, flush the current
                    // lyrics if any, then break and let the directive be parsed
                    // on a subsequent call.
                    //
                    // However, per the task spec, directives always start at the
                    // beginning of a line. If we see one mid-line, it is likely
                    // a stray `{`. Treat the rest as text.
                    current_text.push('{');
                    self.advance();
                }
                TokenKind::DirectiveClose => {
                    // A stray `}` outside a directive — include as literal text.
                    current_text.push('}');
                    self.advance();
                }
                TokenKind::ChordClose => {
                    // A stray `]` outside a chord — include as literal text.
                    current_text.push(']');
                    self.advance();
                }
                TokenKind::Colon => {
                    // Outside a directive, colons are text. The lexer only emits
                    // Colon inside directives, so this shouldn't normally occur
                    // here, but handle defensively.
                    current_text.push(':');
                    self.advance();
                }
            }
        }

        // Flush the last segment.
        if current_chord.is_some() || !current_text.is_empty() {
            segments.push(Self::build_segment(
                current_chord,
                current_text,
                current_chord_at,
                line_start,
            ));
        }

        // Consume the trailing newline if present.
        if self.peek_kind() == &TokenKind::Newline {
            self.advance();
        }

        if segments.is_empty() {
            Ok(Line::Empty)
        } else {
            // Parse inline markup for each segment's text.
            let segments = segments
                .into_iter()
                .map(Self::apply_inline_markup)
                .collect();
            Ok(Line::Lyrics(LyricsLine { segments }))
        }
    }

    /// Builds a lyrics segment, attaching the chord's 0-based UTF-16 source
    /// column when the segment carries a chord. The position is the chord's
    /// `[`, or the start of the line for the text before the first chord.
    ///
    /// `chord_at` is `Some` only when `chord` is `Some` — the two are
    /// flushed together in [`Parser::parse_lyrics_line`]. A text-only segment
    /// keeps `source_column` as `None`.
    fn build_segment(
        chord: Option<Chord>,
        text: String,
        chord_at: Option<(usize, Position)>,
        line_start: Position,
    ) -> LyricsSegment {
        // A source column is meaningful only for a chord-bearing segment (it
        // points at the chord's `[`). `Option::and` ties the column to the
        // chord's presence in one expression — it keeps `chord_at` when a
        // chord is present and drops it otherwise — so no separate guard branch
        // is needed.
        let chord_at = chord.as_ref().and(chord_at);
        let mut segment = LyricsSegment::new(chord, text);
        segment.source_column = chord_at.map(|(column, _)| column);
        segment.position = Some(chord_at.map_or(line_start, |(_, position)| position));
        segment
    }

    /// Applies inline markup parsing to a lyrics segment.
    ///
    /// If the segment's text contains inline markup tags, the `spans` field is
    /// populated with the parsed span tree and the `text` field is updated to
    /// contain only the plain text (markup tags stripped). If no markup is found,
    /// the segment is returned unchanged.
    fn apply_inline_markup(mut segment: LyricsSegment) -> LyricsSegment {
        if inline_markup::has_inline_markup(&segment.text) {
            let spans = inline_markup::parse_inline_markup(&segment.text);
            if !spans.is_empty() {
                // Update text to be the plain-text version (tags stripped)
                segment.text = inline_markup::spans_to_plain_text(&spans);
                segment.spans = spans;
            }
        }
        segment
    }

    /// Parses a chord annotation: `[` text `]`.
    ///
    /// The opening bracket has already been peeked; this method consumes it,
    /// the chord text, and the closing bracket.
    ///
    /// Returns the parsed chord together with the 0-based UTF-16 source column
    /// of its opening `[` (see [`LyricsSegment::source_column`]). The column
    /// is read straight from the lexer token, so it accounts for escaped
    /// specials earlier on the line that the post-lex text run has dropped
    /// (#2634).
    fn parse_chord(&mut self) -> Result<(Chord, usize, Position), ParseError> {
        let open_token = self.peek();
        let open_span = open_token.span;
        let open_column = open_token.utf16_col;
        self.advance(); // consume ChordOpen

        let mut name = String::new();

        loop {
            match self.peek_kind() {
                TokenKind::Text(text) => {
                    name.push_str(text);
                    self.advance();
                }
                TokenKind::ChordClose => {
                    self.advance(); // consume ChordClose
                    break;
                }
                TokenKind::Newline | TokenKind::Eof => {
                    return Err(ParseError::new("unclosed chord: expected `]`", open_span));
                }
                _ => {
                    // Unexpected token inside a chord (e.g., DirectiveOpen).
                    let tok = self.peek();
                    return Err(ParseError::new(
                        format!("unexpected {:?} inside chord", tok.kind),
                        tok.span,
                    ));
                }
            }
        }

        Ok((Chord::new(name), open_column, open_span.start))
    }
}

// ---------------------------------------------------------------------------
// Convenience function
// ---------------------------------------------------------------------------

/// Parses a ChordPro source string into a [`Song`] AST.
///
/// This is a convenience function that runs the lexer and parser in sequence.
/// Metadata directives populate [`Song::metadata`] automatically.
///
/// # Errors
///
/// Returns a [`ParseError`] if the input contains structural problems.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse;
///
/// let song = parse("{title: Hello World}\n[Am]La la la").unwrap();
/// assert_eq!(song.metadata.title.as_deref(), Some("Hello World"));
/// assert_eq!(song.lines.len(), 2);
/// ```
#[must_use = "callers must handle the parse error"]
pub fn parse(input: &str) -> Result<Song, ParseError> {
    parse_with_options(input, &ParseOptions::default())
}

/// Options that control parser behavior.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ParseOptions {
    /// Maximum input size in bytes. Inputs exceeding this limit are rejected
    /// with a [`ParseError`] before lexing begins. Set to `0` to disable.
    ///
    /// Default: [`MAX_INPUT_BYTES`](crate::input_limit::MAX_INPUT_BYTES) (10 MiB).
    pub max_input_size: usize,

    /// Maximum number of errors to collect in lenient parsing mode.
    /// Once this limit is reached, additional errors are silently discarded
    /// to prevent unbounded memory growth from highly malformed input.
    /// Set to `0` to disable the limit.
    ///
    /// Default: 1000.
    pub max_errors: usize,
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self {
            max_input_size: crate::input_limit::MAX_INPUT_BYTES,
            max_errors: 1000,
        }
    }
}

/// Parses a ChordPro source string into a [`Song`] AST with custom options.
///
/// See [`parse`] for details. This variant allows configuring parser behavior
/// via [`ParseOptions`].
///
/// # Errors
///
/// Returns a [`ParseError`] if the input exceeds the configured size limit
/// or contains structural problems.
#[must_use = "callers must handle the parse error"]
pub fn parse_with_options(input: &str, options: &ParseOptions) -> Result<Song, ParseError> {
    if options.max_input_size > 0 && input.len() > options.max_input_size {
        return Err(ParseError::new(
            format!(
                "input size ({} bytes) exceeds maximum ({} bytes)",
                input.len(),
                options.max_input_size
            ),
            Span::new(
                crate::token::Position::new(1, 1),
                crate::token::Position::new(1, 1),
            ),
        ));
    }
    let tokens = Lexer::new(input).tokenize();
    Parser::new(tokens).parse()
}

/// Parses a ChordPro source string leniently, collecting all errors.
///
/// Unlike [`parse`], this function does not fail on the first error.
/// It returns a [`ParseResult`] containing the partial AST and all
/// errors encountered. The size limit from [`ParseOptions::default`]
/// is enforced.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse_lenient;
///
/// let result = parse_lenient("{title: Test}\n{bad\n[G]Hello");
/// assert!(result.has_errors());
/// assert_eq!(result.song.metadata.title.as_deref(), Some("Test"));
/// // The valid lyrics line was still parsed.
/// assert!(result.song.lines.len() >= 2);
/// ```
#[must_use]
pub fn parse_lenient(input: &str) -> ParseResult {
    parse_lenient_with_options(input, &ParseOptions::default())
}

/// Parses a ChordPro source string leniently with custom options.
///
/// See [`parse_lenient`] for details.
#[must_use]
pub fn parse_lenient_with_options(input: &str, options: &ParseOptions) -> ParseResult {
    if options.max_input_size > 0 && input.len() > options.max_input_size {
        return ParseResult {
            song: Song::new(),
            errors: vec![ParseError::new(
                format!(
                    "input size ({} bytes) exceeds maximum ({} bytes)",
                    input.len(),
                    options.max_input_size
                ),
                Span::new(
                    crate::token::Position::new(1, 1),
                    crate::token::Position::new(1, 1),
                ),
            )],
            first_line: 1,
            skipped_lines: Vec::new(),
        };
    }
    let tokens = Lexer::new(input).tokenize();
    Parser::new(tokens).parse_lenient_limited(options.max_errors)
}

// ---------------------------------------------------------------------------
// Multi-song result
// ---------------------------------------------------------------------------

/// The result of a lenient multi-song parse.
///
/// When using [`parse_multi_lenient`], the parser splits the input at `{new_song}`
/// boundaries and parses each segment independently. Each entry in `results`
/// contains the lenient parse result for one song segment.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MultiParseResult {
    /// The parsed songs, one per segment between `{new_song}` boundaries.
    /// Each entry is the lenient parse result for that song segment.
    pub results: Vec<ParseResult>,
}

impl MultiParseResult {
    /// Consumes the result and returns its songs, one per segment, in
    /// order. The list is never empty: an empty input is one empty song.
    #[must_use]
    pub fn into_songs(self) -> Vec<Song> {
        self.results.into_iter().map(|r| r.song).collect()
    }

    /// Returns every song of the parse, borrowed, one per segment (a
    /// segment with errors still yields its partial song).
    #[must_use]
    pub fn songs(&self) -> Vec<&Song> {
        self.results.iter().map(|r| &r.song).collect()
    }

    /// Returns `true` if no errors were encountered in any song.
    #[must_use]
    pub fn is_ok(&self) -> bool {
        self.results.iter().all(|r| r.is_ok())
    }

    /// Returns `true` if any errors were encountered in any song.
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.results.iter().any(|r| r.has_errors())
    }

    /// Returns all errors from all songs.
    #[must_use]
    pub fn all_errors(&self) -> Vec<&ParseError> {
        self.results.iter().flat_map(|r| r.errors.iter()).collect()
    }
}

// ---------------------------------------------------------------------------
// Multi-song convenience functions
// ---------------------------------------------------------------------------

/// Checks whether a trimmed line is a `{new_song}` or `{ns}` directive.
fn is_new_song_line(trimmed: &str) -> bool {
    // Match patterns like {new_song}, { new_song }, {ns}, { ns },
    // {new_song: value}, { ns : tag }, case-insensitive.
    if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
        return false;
    }
    let inner = trimmed[1..trimmed.len() - 1].trim().to_ascii_lowercase();
    // Strip optional colon and value (e.g., "new_song: tag" → "new_song").
    let name = match inner.find(':') {
        Some(pos) => inner[..pos].trim_end(),
        None => inner.as_str(),
    };
    name == "new_song" || name == "ns"
}

/// The text of one song in a multi-song input.
#[derive(Debug, PartialEq)]
struct SongSegment<'a> {
    text: &'a str,
    /// The 1-based line of the input on which `text` starts, counted the way
    /// [`Lexer`] counts lines.
    first_line: usize,
}

impl SongSegment<'_> {
    fn tokenize(&self) -> Vec<Token> {
        Lexer::new(self.text)
            .starting_at_line(self.first_line)
            .tokenize()
    }
}

/// Splits input text at `{new_song}` / `{ns}` directive boundaries.
///
/// Returns one segment per song. If the input contains no `{new_song}`
/// directives, returns a single segment containing the entire input.
fn split_at_new_song(input: &str) -> Vec<SongSegment<'_>> {
    let mut segments = Vec::new();
    let mut seg_start = 0;
    let mut seg_first_line = 1;
    let mut line_number = 1;
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut pos = 0;

    while pos < len {
        let line_start = pos;
        // Advance to end of line content (stop at \r or \n).
        while pos < len && bytes[pos] != b'\r' && bytes[pos] != b'\n' {
            pos += 1;
        }
        let line_end = pos;
        // Consume line terminator: \r\n, \n, or bare \r.
        let after_newline = if pos < len && bytes[pos] == b'\r' {
            if pos + 1 < len && bytes[pos + 1] == b'\n' {
                pos + 2
            } else {
                pos + 1 // bare \r
            }
        } else if pos < len && bytes[pos] == b'\n' {
            pos + 1
        } else {
            pos
        };
        pos = after_newline;
        if input[line_end..after_newline].ends_with('\n') {
            line_number += 1;
        }

        let line = &input[line_start..line_end];
        let trimmed = line.trim();
        if is_new_song_line(trimmed) {
            segments.push(SongSegment {
                text: &input[seg_start..line_start],
                first_line: seg_first_line,
            });
            seg_start = after_newline;
            seg_first_line = line_number;
        }
    }

    segments.push(SongSegment {
        text: &input[seg_start..],
        first_line: seg_first_line,
    });
    segments
}

/// Parses a multi-song ChordPro source string, splitting at `{new_song}` / `{ns}`
/// boundaries and parsing each segment as an independent [`Song`].
///
/// If the input contains no `{new_song}` directives, the result is a single-element
/// vector containing the entire input parsed as one song.
///
/// # Errors
///
/// Returns a [`ParseError`] if any song segment contains structural problems.
/// On error, parsing stops at the first problematic segment.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse_multi;
///
/// let input = "{title: Song One}\nLyrics one\n{new_song}\n{title: Song Two}\nLyrics two";
/// let songs = parse_multi(input).unwrap();
/// assert_eq!(songs.len(), 2);
/// assert_eq!(songs[0].metadata.title.as_deref(), Some("Song One"));
/// assert_eq!(songs[1].metadata.title.as_deref(), Some("Song Two"));
/// ```
#[must_use = "callers must handle the parse error"]
pub fn parse_multi(input: &str) -> Result<Vec<Song>, ParseError> {
    parse_multi_with_options(input, &ParseOptions::default())
}

/// Parses a multi-song ChordPro source string with custom options.
///
/// See [`parse_multi`] for details. This variant allows configuring parser
/// behavior via [`ParseOptions`]. The size limit applies to the entire input,
/// not individual song segments.
///
/// # Errors
///
/// Returns a [`ParseError`] if the input exceeds the configured size limit
/// or any song segment contains structural problems.
#[must_use = "callers must handle the parse error"]
pub fn parse_multi_with_options(
    input: &str,
    options: &ParseOptions,
) -> Result<Vec<Song>, ParseError> {
    if options.max_input_size > 0 && input.len() > options.max_input_size {
        return Err(ParseError::new(
            format!(
                "input size ({} bytes) exceeds maximum ({} bytes)",
                input.len(),
                options.max_input_size
            ),
            Span::new(
                crate::token::Position::new(1, 1),
                crate::token::Position::new(1, 1),
            ),
        ));
    }

    let segments = split_at_new_song(input);
    let mut songs = Vec::with_capacity(segments.len());

    for segment in segments {
        let song = Parser::new(segment.tokenize()).parse()?;
        songs.push(song);
    }

    Ok(songs)
}

/// Parses a multi-song ChordPro source string leniently, collecting all errors.
///
/// Unlike [`parse_multi`], this function does not fail on the first error.
/// Each song segment is parsed independently with [`parse_lenient`], and all
/// errors are collected. The size limit from [`ParseOptions::default`] is
/// enforced on the entire input.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::parse_multi_lenient;
///
/// let input = "{title: Song One}\n[Am\n{new_song}\n{title: Song Two}\n[G]Hello";
/// let result = parse_multi_lenient(input);
/// assert_eq!(result.results.len(), 2);
/// assert!(result.results[0].has_errors()); // unclosed chord
/// assert!(result.results[1].is_ok());
/// ```
#[must_use]
pub fn parse_multi_lenient(input: &str) -> MultiParseResult {
    parse_multi_lenient_with_options(input, &ParseOptions::default())
}

/// Parses a multi-song ChordPro source string leniently with custom options.
///
/// See [`parse_multi_lenient`] for details.
#[must_use]
pub fn parse_multi_lenient_with_options(input: &str, options: &ParseOptions) -> MultiParseResult {
    if options.max_input_size > 0 && input.len() > options.max_input_size {
        return MultiParseResult {
            results: vec![ParseResult {
                song: Song::new(),
                errors: vec![ParseError::new(
                    format!(
                        "input size ({} bytes) exceeds maximum ({} bytes)",
                        input.len(),
                        options.max_input_size
                    ),
                    Span::new(
                        crate::token::Position::new(1, 1),
                        crate::token::Position::new(1, 1),
                    ),
                )],
                first_line: 1,
                skipped_lines: Vec::new(),
            }],
        };
    }

    let segments = split_at_new_song(input);
    let results: Vec<ParseResult> = segments
        .into_iter()
        .map(|segment| {
            let mut result =
                Parser::new(segment.tokenize()).parse_lenient_limited(options.max_errors);
            result.first_line = segment.first_line;
            result
        })
        .collect();

    MultiParseResult { results }
}

// ---------------------------------------------------------------------------
// Image attribute parsing
// ---------------------------------------------------------------------------

/// Maximum byte length for the `src` attribute value.
const IMAGE_SRC_MAX_BYTES: usize = 4096;

/// Maximum byte length for other image attribute values.
const IMAGE_ATTR_MAX_BYTES: usize = 1024;

/// Truncates a string to the given maximum byte length at a valid UTF-8
/// character boundary.
fn truncate_string(s: String, max_bytes: usize) -> String {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].to_string()
}

/// Parses the value string of an `{image}` directive into [`ImageAttributes`].
///
/// The value string is expected to contain `key=value` pairs separated by
/// whitespace. Quoted values (e.g., `title="Album Cover"`) are supported.
/// Unknown keys are silently ignored.
#[must_use]
pub fn parse_image_attributes(input: &str) -> ImageAttributes {
    let mut attrs = ImageAttributes::default();
    if let Some(src) = leading_bare_token(input) {
        attrs.src = truncate_string(src.to_string(), IMAGE_SRC_MAX_BYTES);
    }
    let pairs = split_key_value_pairs(input);

    for (key, value) in pairs {
        match key.to_ascii_lowercase().as_str() {
            "src" => attrs.src = truncate_string(value, IMAGE_SRC_MAX_BYTES),
            "width" => attrs.width = Some(truncate_string(value, IMAGE_ATTR_MAX_BYTES)),
            "height" => attrs.height = Some(truncate_string(value, IMAGE_ATTR_MAX_BYTES)),
            "scale" => attrs.scale = Some(truncate_string(value, IMAGE_ATTR_MAX_BYTES)),
            "title" => attrs.title = Some(truncate_string(value, IMAGE_ATTR_MAX_BYTES)),
            "anchor" => attrs.anchor = Some(truncate_string(value, IMAGE_ATTR_MAX_BYTES)),
            _ => {
                // Unknown attributes are silently ignored per spec.
            }
        }
    }

    attrs
}

/// The first token of an `{image}` value when it is not a `key=value` pair:
/// the source, written without `src=`.
fn leading_bare_token(input: &str) -> Option<&str> {
    let input = input.trim_start();
    if let Some(quoted) = input.strip_prefix('"') {
        return quoted.split_once('"').map(|(token, _)| token);
    }
    let token = input.split_ascii_whitespace().next()?;
    (!token.contains('=')).then_some(token)
}

/// Splits an input string into `(key, value)` pairs from `key=value` tokens.
///
/// Handles both unquoted values (`key=value`) and quoted values
/// (`key="value with spaces"`). Tokens without an `=` sign are ignored.
fn split_key_value_pairs(input: &str) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        // Skip whitespace.
        while i < len && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= len {
            break;
        }

        // Read key (up to '=' or whitespace).
        let key_start = i;
        while i < len && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key = &input[key_start..i];

        if i >= len || bytes[i] != b'=' {
            // No '=' found — skip this token.
            // Advance past any non-whitespace to avoid infinite loop.
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }

        // Skip '='.
        i += 1;

        // Read value (possibly quoted).
        let value = if i < len && bytes[i] == b'"' {
            // Quoted value: read until closing '"'.
            i += 1; // skip opening quote
            let val_start = i;
            while i < len && bytes[i] != b'"' {
                i += 1;
            }
            let val = &input[val_start..i];
            if i < len {
                i += 1; // skip closing quote
            }
            val
        } else {
            // Unquoted value: read until whitespace.
            let val_start = i;
            while i < len && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &input[val_start..i]
        };

        if !key.is_empty() {
            pairs.push((key.to_string(), value.to_string()));
        }
    }

    pairs
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{
        Chord, CommentStyle, Directive, DirectiveKind, Line, LyricsLine, LyricsSegment,
    };

    // -- Helper -------------------------------------------------------------

    /// Parses the input and returns the lines, panicking on error.
    fn lines(input: &str) -> Vec<Line> {
        parse(input).expect("parse failed").lines
    }

    // -- Input size limits (#60) -----------------------------------------------

    #[test]
    fn input_within_limit_succeeds() {
        let opts = ParseOptions {
            max_input_size: 100,
            ..Default::default()
        };
        let result = parse_with_options("{title: Test}", &opts);
        assert!(result.is_ok());
    }

    #[test]
    fn input_exceeding_limit_fails() {
        let opts = ParseOptions {
            max_input_size: 10,
            ..Default::default()
        };
        let result = parse_with_options("{title: This is too long}", &opts);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("exceeds maximum"));
    }

    #[test]
    fn zero_limit_disables_check() {
        let opts = ParseOptions {
            max_input_size: 0,
            ..Default::default()
        };
        let result = parse_with_options("{title: Any size is fine}", &opts);
        assert!(result.is_ok());
    }

    #[test]
    fn default_limit_is_10mb() {
        let opts = ParseOptions::default();
        assert_eq!(opts.max_input_size, 10 * 1024 * 1024);
        assert_eq!(opts.max_errors, 1000);
    }

    // -- Empty input --------------------------------------------------------

    #[test]
    fn empty_input() {
        let song = parse("").unwrap();
        assert!(song.lines.is_empty());
    }

    // -- Empty lines --------------------------------------------------------

    #[test]
    fn single_empty_line() {
        let result = lines("\n");
        assert_eq!(result, vec![Line::Empty]);
    }

    #[test]
    fn multiple_empty_lines() {
        let result = lines("\n\n\n");
        assert_eq!(result, vec![Line::Empty, Line::Empty, Line::Empty]);
    }

    // -- Plain text (lyrics without chords) ---------------------------------

    #[test]
    fn plain_text_line() {
        let result = lines("Hello world");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::text_only("Hello world")],
            })]
        );
    }

    #[test]
    fn multiple_plain_text_lines() {
        let result = lines("Line one\nLine two");
        assert_eq!(
            result,
            vec![
                Line::Lyrics(LyricsLine {
                    segments: vec![LyricsSegment::text_only("Line one")],
                }),
                Line::Lyrics(LyricsLine {
                    segments: vec![LyricsSegment::text_only("Line two")],
                }),
            ]
        );
    }

    // -- Chord annotations --------------------------------------------------

    #[test]
    fn single_chord_with_text() {
        let result = lines("[Am]Hello");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::new(Some(Chord::new("Am")), "Hello")],
            })]
        );
    }

    #[test]
    fn multiple_chords_with_text() {
        let result = lines("[Am]Hello [G]world");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::new(Some(Chord::new("Am")), "Hello "),
                    LyricsSegment::new(Some(Chord::new("G")), "world"),
                ],
            })]
        );
    }

    // -- Chord source columns (#2634) --------------------------------------

    /// Collect `(chord_name, source_column)` for every chord-bearing segment
    /// on the first lyrics line of `input`.
    fn chord_columns(input: &str) -> Vec<(String, Option<usize>)> {
        let first = lines(input).into_iter().next().expect("at least one line");
        let Line::Lyrics(line) = first else {
            panic!("expected a lyrics line, got {first:?}");
        };
        line.segments
            .iter()
            .filter_map(|s| s.chord.as_ref().map(|c| (c.name.clone(), s.source_column)))
            .collect()
    }

    #[test]
    fn chord_source_columns_track_plain_line() {
        // No escapes: the column equals the index of each `[`. `[Am]` (4 cols)
        // + `Hello ` (6 cols) puts `[G]` at column 10.
        let input = "[Am]Hello [G]world";
        assert_eq!(input.find("[G]"), Some(10), "fixture sanity");
        assert_eq!(
            chord_columns(input),
            vec![("Am".to_string(), Some(0)), ("G".to_string(), Some(10))],
        );
    }

    #[test]
    fn chord_source_column_survives_escaped_special() {
        // Regression for #2634: the lyrics run `do\[re` is six source columns
        // wide (`d o \ [ r e`) but lexes to the five-character text `do[re`.
        // A column reconstructed from post-lex text would place `[Am]` at 5;
        // the authoritative lexer column is 6 — the real index of `[`.
        let line = "do\\[re[Am]mi";
        assert_eq!(
            line.find("[Am]"),
            Some(6),
            "fixture sanity: `[Am]` at col 6"
        );
        assert_eq!(chord_columns(line), vec![("Am".to_string(), Some(6))],);
    }

    #[test]
    fn chord_source_column_counts_multiple_escapes() {
        // Two escaped opens before the chord: `\[\[` is four columns, the
        // chord `[C]` therefore starts at column 4.
        let line = "\\[\\[[C]x";
        assert_eq!(line.find("[C]"), Some(4));
        assert_eq!(chord_columns(line), vec![("C".to_string(), Some(4))]);
    }

    #[test]
    fn chord_source_column_is_utf16_for_astral_lyrics() {
        // The column is counted in UTF-16 code units, not chars, so the JS
        // chord editor can splice the source with `String.prototype.slice`.
        // `🎸` is one char but two UTF-16 code units, so the `[Am]` after it
        // sits at UTF-16 column 2 (not char column 1).
        let line = "🎸[Am]hi";
        assert_eq!(chord_columns(line), vec![("Am".to_string(), Some(2))]);
    }

    #[test]
    fn chord_source_column_tracks_per_line() {
        // The column resets per line (lexer resets on newline), so the chord
        // on line two is measured from that line's start, not cumulatively.
        let first = lines("foo[Am]\nba\\[r[G]z");
        let Line::Lyrics(line2) = &first[1] else {
            panic!("expected lyrics on line 2");
        };
        let cols: Vec<_> = line2
            .segments
            .iter()
            .filter_map(|s| s.chord.as_ref().map(|c| (c.name.clone(), s.source_column)))
            .collect();
        // `ba\[r` is five source columns (`b a \ [ r`) → `[G]` at column 5.
        assert_eq!(cols, vec![("G".to_string(), Some(5))]);
    }

    #[test]
    fn text_only_segment_has_no_source_column() {
        let result = lines("just lyrics");
        let Line::Lyrics(line) = &result[0] else {
            panic!("expected lyrics");
        };
        assert_eq!(line.segments[0].source_column, None);
    }

    #[test]
    fn source_column_excluded_from_segment_equality() {
        // Two segments differing only in `source_column` compare equal: the
        // field is positional provenance, not semantic content. This is what
        // keeps the golden/equality tests above stable.
        let a = LyricsSegment::new(Some(Chord::new("Am")), "Hi");
        let b = LyricsSegment::new(Some(Chord::new("Am")), "Hi").with_source_column(7);
        assert_eq!(a, b);
        assert_eq!(b.source_column, Some(7));
    }

    #[test]
    fn chord_only_no_text() {
        let result = lines("[Am]");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::chord_only(Chord::new("Am"))],
            })]
        );
    }

    #[test]
    fn consecutive_chords_no_text_between() {
        let result = lines("[Am][G]");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::chord_only(Chord::new("Am")),
                    LyricsSegment::chord_only(Chord::new("G")),
                ],
            })]
        );
    }

    #[test]
    fn text_before_first_chord() {
        let result = lines("Hello [Am]world");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::text_only("Hello "),
                    LyricsSegment::new(Some(Chord::new("Am")), "world"),
                ],
            })]
        );
    }

    #[test]
    fn chord_at_end_of_line() {
        let result = lines("Hello [Am]");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::text_only("Hello "),
                    LyricsSegment::chord_only(Chord::new("Am")),
                ],
            })]
        );
    }

    #[test]
    fn empty_chord_name() {
        // An empty chord `[]` is valid — chord name is an empty string.
        let result = lines("[]text");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::new(Some(Chord::new("")), "text")],
            })]
        );
    }

    // -- Directives ---------------------------------------------------------

    #[test]
    fn directive_with_value() {
        let result = lines("{title: My Song}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive::with_value("title", "My Song"))],
        );
    }

    #[test]
    fn directive_without_value() {
        let result = lines("{start_of_chorus}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive::name_only("start_of_chorus"))],
        );
    }

    #[test]
    fn directive_value_trimmed() {
        let result = lines("{title:  Hello World  }");
        assert_eq!(
            result,
            vec![Line::Directive(Directive::with_value(
                "title",
                "Hello World"
            ))],
        );
    }

    #[test]
    fn directive_name_trimmed() {
        let result = lines("{  title  : value}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive::with_value("title", "value"))],
        );
    }

    #[test]
    fn directive_with_colon_in_value() {
        // The lexer emits multiple Colon tokens; the parser joins extra colons.
        let result = lines("{comment: time 10:30}");
        // This is the `comment` directive, so it becomes Line::Comment.
        assert_eq!(
            result,
            vec![Line::Comment(
                CommentStyle::Normal,
                "time 10:30".to_string()
            )]
        );
    }

    #[test]
    fn directive_followed_by_lyrics() {
        let result = lines("{title: Test}\n[Am]Hello");
        assert_eq!(
            result,
            vec![
                Line::Directive(Directive::with_value("title", "Test")),
                Line::Lyrics(LyricsLine {
                    segments: vec![LyricsSegment::new(Some(Chord::new("Am")), "Hello")],
                }),
            ]
        );
    }

    // -- Comment directive --------------------------------------------------

    #[test]
    fn comment_directive_full_name() {
        let result = lines("{comment: This is a comment}");
        assert_eq!(
            result,
            vec![Line::Comment(
                CommentStyle::Normal,
                "This is a comment".to_string()
            )],
        );
    }

    #[test]
    fn comment_directive_short_name() {
        let result = lines("{c: Short comment}");
        assert_eq!(
            result,
            vec![Line::Comment(
                CommentStyle::Normal,
                "Short comment".to_string()
            )],
        );
    }

    #[test]
    fn comment_directive_no_value() {
        let result = lines("{comment}");
        assert_eq!(
            result,
            vec![Line::Comment(CommentStyle::Normal, String::new())]
        );
    }

    #[test]
    fn comment_italic_directive() {
        let result = lines("{comment_italic: Softly}");
        assert_eq!(
            result,
            vec![Line::Comment(CommentStyle::Italic, "Softly".to_string())],
        );
    }

    #[test]
    fn comment_italic_short_name() {
        let result = lines("{ci: Softly}");
        assert_eq!(
            result,
            vec![Line::Comment(CommentStyle::Italic, "Softly".to_string())],
        );
    }

    #[test]
    fn comment_box_directive() {
        let result = lines("{comment_box: Important}");
        assert_eq!(
            result,
            vec![Line::Comment(CommentStyle::Boxed, "Important".to_string())],
        );
    }

    #[test]
    fn comment_box_short_name() {
        let result = lines("{cb: Important}");
        assert_eq!(
            result,
            vec![Line::Comment(CommentStyle::Boxed, "Important".to_string())],
        );
    }

    // -- File-level `#` comment lines --------------------------------------

    #[test]
    fn hash_comment_basic() {
        let result = lines("# This is a comment");
        assert_eq!(
            result,
            vec![Line::SourceComment("This is a comment".to_string())],
        );
    }

    #[test]
    fn hash_comment_no_space_after_hash() {
        // `#text` (no space) — hash is stripped but no space to remove.
        let result = lines("#no space");
        assert_eq!(result, vec![Line::SourceComment("no space".to_string())],);
    }

    #[test]
    fn hash_comment_standalone_hash() {
        // A bare `#` produces an empty comment text.
        let result = lines("#");
        assert_eq!(result, vec![Line::SourceComment("".to_string())],);
    }

    #[test]
    fn hash_comment_mixed_with_directives() {
        // `#` comment before and after a directive — both become Comment(Normal).
        let result = lines("# First\n{title: My Song}\n# Second");
        assert_eq!(
            result,
            vec![
                Line::SourceComment("First".to_string()),
                Line::Directive(Directive::with_value("title", "My Song")),
                Line::SourceComment("Second".to_string()),
            ],
        );
    }

    #[test]
    fn hash_comment_indented_is_lyrics_not_comment() {
        // `  # text` (leading spaces) — NOT a comment; treated as a lyrics line
        // because the ChordPro spec requires `#` at column 1.
        let result = lines("  # indented");
        assert!(
            matches!(result[..], [Line::Lyrics(_)]),
            "expected Lyrics, got {result:?}"
        );
    }

    // Release-only: in debug builds the `debug_assert!` added for #2096 fires
    // on this contract violation. The release fallback (treating the whole
    // line as the comment body) is still live, so this test locks it in on
    // release profiles. Regression guard for #2082 (a future caller could
    // re-use this method without the `t.starts_with('#')` gate).
    #[cfg(not(debug_assertions))]
    #[test]
    fn parse_source_comment_line_is_resilient_to_missing_hash_prefix() {
        let tokens = Lexer::new("no hash prefix\n").tokenize();
        let mut parser = Parser::new(tokens);
        let line = parser
            .parse_hash_comment_line()
            .expect("parse_hash_comment_line returned Err unexpectedly");
        assert_eq!(
            line,
            Line::Comment(CommentStyle::Normal, "no hash prefix".to_string()),
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    #[should_panic(expected = "parse_source_comment_line called without '#' prefix")]
    fn parse_source_comment_line_debug_asserts_missing_hash_prefix() {
        // Counterpart to the release-only resilience test above: debug builds
        // must surface the contract violation loudly via `debug_assert!`.
        let tokens = Lexer::new("no hash prefix\n").tokenize();
        let mut parser = Parser::new(tokens);
        let _ = parser.parse_source_comment_line();
    }

    // -- Directive classification -------------------------------------------

    #[test]
    fn directive_short_alias_title() {
        let result = lines("{t: My Song}");
        let expected = Directive::with_value("title", "My Song");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_short_alias_subtitle() {
        let result = lines("{st: Alternate}");
        let expected = Directive::with_value("subtitle", "Alternate");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_short_alias_soc() {
        let result = lines("{soc}");
        let expected = Directive::name_only("start_of_chorus");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_short_alias_eoc() {
        let result = lines("{eoc}");
        let expected = Directive::name_only("end_of_chorus");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_case_insensitive() {
        let result = lines("{TITLE: Upper}");
        let expected = Directive::with_value("title", "Upper");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_mixed_case() {
        let result = lines("{Start_Of_Chorus}");
        let expected = Directive::name_only("start_of_chorus");
        assert_eq!(result, vec![Line::Directive(expected)]);
    }

    #[test]
    fn directive_unknown_preserved() {
        let result = lines("{my_custom: value}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive {
                name: "my_custom".to_string(),
                value: Some("value".to_string()),
                kind: DirectiveKind::Unknown("my_custom".to_string()),
                selector: None,
                position: None,
            })],
        );
    }

    #[test]
    fn directive_kind_on_parsed_directive() {
        let song = parse("{title: Test}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Title);
            assert_eq!(d.name, "title");
        } else {
            panic!("expected directive");
        }
    }

    // -- Environment directives (all variants) ------------------------------

    #[test]
    fn environment_directives_long_form() {
        let cases = vec![
            (
                "{start_of_chorus}",
                "start_of_chorus",
                DirectiveKind::StartOfChorus,
            ),
            (
                "{end_of_chorus}",
                "end_of_chorus",
                DirectiveKind::EndOfChorus,
            ),
            (
                "{start_of_verse}",
                "start_of_verse",
                DirectiveKind::StartOfVerse,
            ),
            ("{end_of_verse}", "end_of_verse", DirectiveKind::EndOfVerse),
            (
                "{start_of_bridge}",
                "start_of_bridge",
                DirectiveKind::StartOfBridge,
            ),
            (
                "{end_of_bridge}",
                "end_of_bridge",
                DirectiveKind::EndOfBridge,
            ),
            ("{start_of_tab}", "start_of_tab", DirectiveKind::StartOfTab),
            ("{end_of_tab}", "end_of_tab", DirectiveKind::EndOfTab),
        ];

        for (input, expected_name, expected_kind) in cases {
            let result = lines(input);
            if let Line::Directive(ref d) = result[0] {
                assert_eq!(d.name, expected_name, "failed for input: {input}");
                assert_eq!(d.kind, expected_kind, "failed for input: {input}");
            } else {
                panic!("expected directive for input: {input}");
            }
        }
    }

    #[test]
    fn environment_directives_short_form() {
        let cases = vec![
            ("{soc}", "start_of_chorus", DirectiveKind::StartOfChorus),
            ("{eoc}", "end_of_chorus", DirectiveKind::EndOfChorus),
            ("{sov}", "start_of_verse", DirectiveKind::StartOfVerse),
            ("{eov}", "end_of_verse", DirectiveKind::EndOfVerse),
            ("{sob}", "start_of_bridge", DirectiveKind::StartOfBridge),
            ("{eob}", "end_of_bridge", DirectiveKind::EndOfBridge),
            ("{sot}", "start_of_tab", DirectiveKind::StartOfTab),
            ("{eot}", "end_of_tab", DirectiveKind::EndOfTab),
        ];

        for (input, expected_name, expected_kind) in cases {
            let result = lines(input);
            if let Line::Directive(ref d) = result[0] {
                assert_eq!(d.name, expected_name, "failed for input: {input}");
                assert_eq!(d.kind, expected_kind, "failed for input: {input}");
            } else {
                panic!("expected directive for input: {input}");
            }
        }
    }

    // -- Metadata population ------------------------------------------------

    #[test]
    fn metadata_title_populated() {
        let song = parse("{title: Amazing Grace}").unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("Amazing Grace"));
    }

    #[test]
    fn metadata_title_via_short_alias() {
        let song = parse("{t: Amazing Grace}").unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("Amazing Grace"));
    }

    #[test]
    fn metadata_subtitle_populated() {
        let song = parse("{subtitle: How sweet}\n{st: The sound}").unwrap();
        assert_eq!(song.metadata.subtitles, vec!["How sweet", "The sound"]);
    }

    #[test]
    fn metadata_artist_populated() {
        let song = parse("{artist: John Newton}").unwrap();
        assert_eq!(song.metadata.artists, vec!["John Newton"]);
    }

    #[test]
    fn metadata_multiple_artists() {
        let song = parse("{artist: John}\n{artist: Jane}").unwrap();
        assert_eq!(song.metadata.artists, vec!["John", "Jane"]);
    }

    #[test]
    fn metadata_composer_populated() {
        let song = parse("{composer: Bach}").unwrap();
        assert_eq!(song.metadata.composers, vec!["Bach"]);
    }

    #[test]
    fn metadata_lyricist_populated() {
        let song = parse("{lyricist: Someone}").unwrap();
        assert_eq!(song.metadata.lyricists, vec!["Someone"]);
    }

    #[test]
    fn metadata_album_populated() {
        let song = parse("{album: Greatest Hits}").unwrap();
        assert_eq!(song.metadata.album.as_deref(), Some("Greatest Hits"));
    }

    #[test]
    fn metadata_year_populated() {
        let song = parse("{year: 1779}").unwrap();
        assert_eq!(song.metadata.year.as_deref(), Some("1779"));
    }

    #[test]
    fn metadata_key_populated() {
        let song = parse("{key: G}").unwrap();
        assert_eq!(song.metadata.key.as_deref(), Some("G"));
    }

    #[test]
    fn metadata_tempo_populated() {
        let song = parse("{tempo: 120}").unwrap();
        assert_eq!(song.metadata.tempo.as_deref(), Some("120"));
    }

    #[test]
    fn metadata_time_populated() {
        let song = parse("{time: 3/4}").unwrap();
        assert_eq!(song.metadata.time.as_deref(), Some("3/4"));
    }

    #[test]
    fn metadata_capo_populated() {
        let song = parse("{capo: 2}").unwrap();
        assert_eq!(song.metadata.capo.as_deref(), Some("2"));
    }

    /// Spec: `{key}` is `[Nx] [Pos]` — multiple declarations
    /// accumulate. The plural `keys` Vec is the authoritative list;
    /// the singular `key` field keeps the last-wins value for
    /// backward-compat callers.
    #[test]
    fn metadata_keys_accumulate_multi_value() {
        let song = parse("{key: G}\n[G]hi\n{key: D}\n[D]ho").unwrap();
        assert_eq!(song.metadata.keys, vec!["G".to_string(), "D".to_string()]);
        assert_eq!(song.metadata.key.as_deref(), Some("D"));
    }

    #[test]
    fn metadata_tempos_accumulate_multi_value() {
        let song = parse("{tempo: 120}\n[G]a\n{tempo: 140}\n[D]b").unwrap();
        assert_eq!(
            song.metadata.tempos,
            vec!["120".to_string(), "140".to_string()]
        );
        assert_eq!(song.metadata.tempo.as_deref(), Some("140"));
    }

    #[test]
    fn metadata_times_accumulate_multi_value() {
        let song = parse("{time: 4/4}\n[G]a\n{time: 6/8}\n[D]b").unwrap();
        assert_eq!(
            song.metadata.times,
            vec!["4/4".to_string(), "6/8".to_string()]
        );
        assert_eq!(song.metadata.time.as_deref(), Some("6/8"));
    }

    /// `{meta: <key> <value>}` long-form must populate the same
    /// plural Vec as the dedicated directives.
    #[test]
    fn metadata_keys_accumulate_via_meta_long_form() {
        let song = parse("{meta: key G}\n{meta: key D}").unwrap();
        assert_eq!(song.metadata.keys, vec!["G".to_string(), "D".to_string()]);
    }

    #[test]
    fn metadata_case_insensitive() {
        let song = parse("{TITLE: Upper Case}").unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("Upper Case"));
    }

    #[test]
    fn metadata_not_populated_without_value() {
        let song = parse("{title}").unwrap();
        assert_eq!(song.metadata.title, None);
    }

    #[test]
    fn metadata_all_fields_populated() {
        let input = "\
{title: My Song}
{subtitle: A Sub}
{artist: An Artist}
{composer: A Composer}
{lyricist: A Lyricist}
{album: An Album}
{year: 2024}
{key: Am}
{tempo: 100}
{time: 4/4}
{capo: 3}";

        let song = parse(input).unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("My Song"));
        assert_eq!(song.metadata.subtitles, vec!["A Sub"]);
        assert_eq!(song.metadata.artists, vec!["An Artist"]);
        assert_eq!(song.metadata.composers, vec!["A Composer"]);
        assert_eq!(song.metadata.lyricists, vec!["A Lyricist"]);
        assert_eq!(song.metadata.album.as_deref(), Some("An Album"));
        assert_eq!(song.metadata.year.as_deref(), Some("2024"));
        assert_eq!(song.metadata.key.as_deref(), Some("Am"));
        assert_eq!(song.metadata.tempo.as_deref(), Some("100"));
        assert_eq!(song.metadata.time.as_deref(), Some("4/4"));
        assert_eq!(song.metadata.capo.as_deref(), Some("3"));
    }

    #[test]
    fn metadata_custom_populated_for_unknown_directive() {
        let song = parse("{x_my_custom: some value}").unwrap();
        assert_eq!(
            song.metadata.custom,
            vec![("x_my_custom".to_string(), "some value".to_string())]
        );
    }

    #[test]
    fn metadata_custom_multiple_unknown_directives() {
        let song = parse("{x_one: first}\n{x_two: second}").unwrap();
        assert_eq!(
            song.metadata.custom,
            vec![
                ("x_one".to_string(), "first".to_string()),
                ("x_two".to_string(), "second".to_string()),
            ]
        );
    }

    #[test]
    fn metadata_custom_not_populated_without_value() {
        let song = parse("{x_no_value}").unwrap();
        assert!(song.metadata.custom.is_empty());
    }

    #[test]
    fn metadata_custom_coexists_with_standard_metadata() {
        let input = "{title: My Song}\n{x_custom: custom value}";
        let song = parse(input).unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("My Song"));
        assert_eq!(
            song.metadata.custom,
            vec![("x_custom".to_string(), "custom value".to_string())]
        );
    }

    // -- Error cases --------------------------------------------------------

    #[test]
    fn unclosed_directive() {
        let err = parse("{title: oops").unwrap_err();
        assert!(
            err.message.contains("unclosed directive"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn unclosed_chord() {
        let err = parse("[Am").unwrap_err();
        assert!(
            err.message.contains("unclosed chord"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn empty_directive_name() {
        let err = parse("{}").unwrap_err();
        assert!(
            err.message.contains("empty directive name"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn empty_directive_with_colon() {
        let err = parse("{: value}").unwrap_err();
        assert!(
            err.message.contains("empty directive name"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn unclosed_chord_at_newline() {
        let err = parse("[Am\ntext").unwrap_err();
        assert!(
            err.message.contains("unclosed chord"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn parse_error_display() {
        let err = parse("{title: no close").unwrap_err();
        let msg = format!("{err}");
        assert!(msg.contains("parse error at line"));
        assert!(msg.contains("unclosed directive"));
    }

    // -- Mixed content / integration ----------------------------------------

    #[test]
    fn full_song() {
        let input = "\
{title: Amazing Grace}
{artist: John Newton}

[G]Amazing [G7]grace, how [C]sweet the [G]sound
[G]That saved a [Em]wretch like [D]me";

        let song = parse(input).unwrap();
        assert_eq!(song.lines.len(), 5);

        // Metadata populated
        assert_eq!(song.metadata.title.as_deref(), Some("Amazing Grace"));
        assert_eq!(song.metadata.artists, vec!["John Newton"]);

        // First line: title directive
        assert_eq!(
            song.lines[0],
            Line::Directive(Directive::with_value("title", "Amazing Grace")),
        );

        // Second line: artist directive
        assert_eq!(
            song.lines[1],
            Line::Directive(Directive::with_value("artist", "John Newton")),
        );

        // Third line: empty
        assert_eq!(song.lines[2], Line::Empty);

        // Fourth line: lyrics with chords
        if let Line::Lyrics(ref lyrics) = song.lines[3] {
            assert_eq!(lyrics.text(), "Amazing grace, how sweet the sound");
            assert!(lyrics.has_chords());
            assert_eq!(lyrics.segments.len(), 4);
            assert_eq!(lyrics.segments[0].chord.as_ref().unwrap().name, "G");
            assert_eq!(lyrics.segments[0].text, "Amazing ");
            assert_eq!(lyrics.segments[1].chord.as_ref().unwrap().name, "G7");
            assert_eq!(lyrics.segments[1].text, "grace, how ");
            assert_eq!(lyrics.segments[2].chord.as_ref().unwrap().name, "C");
            assert_eq!(lyrics.segments[2].text, "sweet the ");
            assert_eq!(lyrics.segments[3].chord.as_ref().unwrap().name, "G");
            assert_eq!(lyrics.segments[3].text, "sound");
        } else {
            panic!("expected Line::Lyrics for line 4");
        }

        // Fifth line: lyrics with chords
        if let Line::Lyrics(ref lyrics) = song.lines[4] {
            assert_eq!(lyrics.text(), "That saved a wretch like me");
            assert_eq!(lyrics.segments.len(), 3);
        } else {
            panic!("expected Line::Lyrics for line 5");
        }
    }

    #[test]
    fn song_with_sections() {
        let input = "\
{start_of_chorus}
[C]La la [G]la
{end_of_chorus}";

        let song = parse(input).unwrap();
        assert_eq!(song.lines.len(), 3);
        assert!(matches!(song.lines[0], Line::Directive(_)));
        assert!(matches!(song.lines[1], Line::Lyrics(_)));
        assert!(matches!(song.lines[2], Line::Directive(_)));
    }

    #[test]
    fn song_with_comments_and_empty_lines() {
        let input = "\
{title: Test}
{comment: Intro}

[Am]Hello
";

        let song = parse(input).unwrap();
        assert_eq!(song.lines.len(), 4);
        assert_eq!(
            song.lines[0],
            Line::Directive(Directive::with_value("title", "Test"))
        );
        assert_eq!(
            song.lines[1],
            Line::Comment(CommentStyle::Normal, "Intro".to_string())
        );
        assert_eq!(song.lines[2], Line::Empty);
        assert!(matches!(song.lines[3], Line::Lyrics(_)));
    }

    #[test]
    fn crlf_line_endings() {
        let input = "{title: Test}\r\n[Am]Hello\r\n";
        let song = parse(input).unwrap();
        assert_eq!(song.lines.len(), 2);
        assert_eq!(
            song.lines[0],
            Line::Directive(Directive::with_value("title", "Test")),
        );
        assert!(matches!(song.lines[1], Line::Lyrics(_)));
    }

    #[test]
    fn stray_close_brace_in_lyrics() {
        // A stray `}` outside a directive is treated as literal text.
        let result = lines("hello } world");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::text_only("hello } world")],
            })]
        );
    }

    #[test]
    fn stray_close_bracket_in_lyrics() {
        // A stray `]` outside a chord is treated as literal text.
        let result = lines("hello ] world");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::text_only("hello ] world")],
            })]
        );
    }

    #[test]
    fn unicode_in_chords_and_lyrics() {
        let result = lines("[Am]こんにちは [G]世界");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::new(Some(Chord::new("Am")), "こんにちは "),
                    LyricsSegment::new(Some(Chord::new("G")), "世界"),
                ],
            })]
        );
    }

    #[test]
    fn multiple_colons_in_directive_value() {
        // Extra colons after the first are treated as part of the value.
        // When the directive is "meta", it is parsed as a Meta directive.
        // Since "key:value:extra" has no whitespace, the whole string
        // becomes the meta key with no value.
        let result = lines("{meta: key:value:extra}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive {
                name: "meta".to_string(),
                value: None,
                kind: DirectiveKind::Meta("key:value:extra".to_string()),
                selector: None,
                position: None,
            })],
        );

        // For non-meta directives, extra colons remain in the value.
        let result = lines("{custom_dir: key:value:extra}");
        assert_eq!(
            result,
            vec![Line::Directive(Directive {
                name: "custom_dir".to_string(),
                value: Some("key:value:extra".to_string()),
                kind: DirectiveKind::Unknown("custom_dir".to_string()),
                selector: None,
                position: None,
            })],
        );
    }

    #[test]
    fn directive_only_whitespace_name() {
        let err = parse("{   }").unwrap_err();
        assert!(
            err.message.contains("empty directive name"),
            "error message was: {}",
            err.message
        );
    }

    #[test]
    fn directive_with_brackets_in_value() {
        // Brackets inside a directive value are included literally.
        let result = lines("{comment: play [Am] here}");
        assert_eq!(
            result,
            vec![Line::Comment(
                CommentStyle::Normal,
                "play [Am] here".to_string()
            )],
        );
    }

    #[test]
    fn chord_line_with_spaces() {
        let result = lines("[Am]  [G]  [C]");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![
                    LyricsSegment::new(Some(Chord::new("Am")), "  "),
                    LyricsSegment::new(Some(Chord::new("G")), "  "),
                    LyricsSegment::chord_only(Chord::new("C")),
                ],
            })]
        );
    }

    #[test]
    fn trailing_newline_produces_empty_line() {
        let result = lines("text\n");
        assert_eq!(
            result,
            vec![Line::Lyrics(LyricsLine {
                segments: vec![LyricsSegment::text_only("text")],
            })]
        );
    }

    #[test]
    fn parser_struct_directly() {
        // Test using Parser::new directly with tokens.
        let tokens = Lexer::new("[C]Hello").tokenize();
        let song = Parser::new(tokens).parse().unwrap();
        assert_eq!(song.lines.len(), 1);
    }

    // -- Full song with all directive types ---------------------------------

    #[test]
    fn full_song_with_all_directive_types() {
        let input = "\
{t: Amazing Grace}
{st: A Hymn}
{artist: John Newton}
{key: G}
{tempo: 80}
{time: 3/4}
{capo: 2}
{comment: Verse 1}
{ci: Play softly}
{cb: Key change ahead}
{soc}
[G]Amazing [G7]grace
{eoc}";

        let song = parse(input).unwrap();

        // Metadata checks
        assert_eq!(song.metadata.title.as_deref(), Some("Amazing Grace"));
        assert_eq!(song.metadata.subtitles, vec!["A Hymn"]);
        assert_eq!(song.metadata.artists, vec!["John Newton"]);
        assert_eq!(song.metadata.key.as_deref(), Some("G"));
        assert_eq!(song.metadata.tempo.as_deref(), Some("80"));
        assert_eq!(song.metadata.time.as_deref(), Some("3/4"));
        assert_eq!(song.metadata.capo.as_deref(), Some("2"));

        // Line type checks
        assert_eq!(song.lines.len(), 13);
        assert!(matches!(song.lines[0], Line::Directive(_))); // title
        assert!(matches!(song.lines[1], Line::Directive(_))); // subtitle
        assert!(matches!(song.lines[2], Line::Directive(_))); // artist
        assert!(matches!(song.lines[3], Line::Directive(_))); // key
        assert!(matches!(song.lines[4], Line::Directive(_))); // tempo
        assert!(matches!(song.lines[5], Line::Directive(_))); // time
        assert!(matches!(song.lines[6], Line::Directive(_))); // capo
        assert_eq!(
            song.lines[7],
            Line::Comment(CommentStyle::Normal, "Verse 1".to_string())
        );
        assert_eq!(
            song.lines[8],
            Line::Comment(CommentStyle::Italic, "Play softly".to_string())
        );
        assert_eq!(
            song.lines[9],
            Line::Comment(CommentStyle::Boxed, "Key change ahead".to_string())
        );
        // soc
        if let Line::Directive(ref d) = song.lines[10] {
            assert_eq!(d.kind, DirectiveKind::StartOfChorus);
            assert_eq!(d.name, "start_of_chorus");
        } else {
            panic!("expected directive");
        }
        assert!(matches!(song.lines[11], Line::Lyrics(_))); // lyrics
        // eoc
        if let Line::Directive(ref d) = song.lines[12] {
            assert_eq!(d.kind, DirectiveKind::EndOfChorus);
            assert_eq!(d.name, "end_of_chorus");
        } else {
            panic!("expected directive");
        }
    }

    // -- Error diagnostics (issue #25) --------------------------------------

    #[test]
    fn parse_error_implements_std_error() {
        let err = parse("[Am").unwrap_err();
        // Verify that ParseError can be used as a std::error::Error trait object.
        let _: &dyn std::error::Error = &err;
    }

    #[test]
    fn parse_error_source_is_none() {
        let err = parse("[Am").unwrap_err();
        let err_ref: &dyn std::error::Error = &err;
        assert!(err_ref.source().is_none());
    }

    #[test]
    fn parse_error_line_column_accessors() {
        let err = parse("[Am").unwrap_err();
        assert_eq!(err.line(), 1);
        assert_eq!(err.column(), 1);
    }

    #[test]
    fn unclosed_chord_error_location() {
        let err = parse("[Am").unwrap_err();
        assert!(err.message.contains("unclosed chord"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn unclosed_chord_on_second_line() {
        let err = parse("Hello\n[Am").unwrap_err();
        assert!(err.message.contains("unclosed chord"));
        assert_eq!(err.span.start.line, 2);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn unclosed_chord_mid_line() {
        let err = parse("text [Am").unwrap_err();
        assert!(err.message.contains("unclosed chord"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 6);
    }

    #[test]
    fn unclosed_directive_error_location() {
        let err = parse("{title: oops").unwrap_err();
        assert!(err.message.contains("unclosed directive"));
        // Span points to EOF where the closing brace was expected.
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 13);
    }

    #[test]
    fn unclosed_directive_on_third_line() {
        let err = parse("line one\nline two\n{title: oops").unwrap_err();
        assert!(err.message.contains("unclosed directive"));
        // Span points to EOF where the closing brace was expected.
        assert_eq!(err.span.start.line, 3);
        assert_eq!(err.span.start.column, 13);
    }

    #[test]
    fn empty_directive_error_location() {
        let err = parse("{}").unwrap_err();
        assert!(err.message.contains("empty directive name"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn empty_directive_with_colon_error_location() {
        let err = parse("{: value}").unwrap_err();
        assert!(err.message.contains("empty directive name"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn error_display_format_with_line_column() {
        let err = parse("first line\n{title: no close").unwrap_err();
        let msg = format!("{err}");
        // The error reports the position where the closing brace was expected.
        assert!(
            msg.starts_with("parse error at line 2, column 17:"),
            "unexpected display format: {msg}"
        );
    }

    #[test]
    fn unclosed_chord_at_end_of_line_error_location() {
        // [Am at end followed by newline — error points to the opening bracket
        let err = parse("[Am\nmore text").unwrap_err();
        assert!(err.message.contains("unclosed chord"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn unclosed_directive_at_eof_error_location() {
        let err = parse("{title").unwrap_err();
        assert!(err.message.contains("unclosed directive"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn whitespace_only_directive_name_error_location() {
        let err = parse("{   : value}").unwrap_err();
        assert!(err.message.contains("empty directive name"));
        assert_eq!(err.span.start.line, 1);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn error_after_valid_content() {
        // Valid content followed by an error on a later line
        let input = "{title: Test}\n[Am]Hello\n[G";
        let err = parse(input).unwrap_err();
        assert!(err.message.contains("unclosed chord"));
        assert_eq!(err.span.start.line, 3);
        assert_eq!(err.span.start.column, 1);
    }

    #[test]
    fn multiple_errors_first_is_reported() {
        // Parser stops at first error — verify it's the correct one.
        let err = parse("{title\n{another").unwrap_err();
        assert!(err.message.contains("unclosed directive"));
        assert_eq!(err.span.start.line, 1);
    }

    // --- Tab verbatim (#59) ---

    #[test]
    fn tab_content_is_verbatim() {
        // Brackets inside tab should NOT be parsed as chords.
        let song = parse("{start_of_tab}\ne|---[0]---|\n{end_of_tab}").unwrap();
        // Line 0: start_of_tab directive
        // Line 1: verbatim text line
        // Line 2: end_of_tab directive
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments.len(), 1);
            assert!(l.segments[0].chord.is_none());
            assert_eq!(l.segments[0].text, "e|---[0]---|");
        } else {
            panic!("expected lyrics line for tab content");
        }
    }

    #[test]
    fn tab_content_preserves_braces() {
        let song = parse("{sot}\n{some text}\n{eot}").unwrap();
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments[0].text, "{some text}");
        } else {
            panic!("expected lyrics line for tab content");
        }
    }

    #[test]
    fn chords_parsed_after_tab_ends() {
        // After end_of_tab, chord parsing should resume.
        let song = parse("{sot}\ne|---|\n{eot}\n[Am]Hello").unwrap();
        // Line 3 should be a lyrics line with a chord.
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "Am");
        } else {
            panic!("expected lyrics line with chord after tab section");
        }
    }

    // --- Grid verbatim (#107) ---

    #[test]
    fn grid_content_is_verbatim() {
        // Brackets inside grid should NOT be parsed as chords.
        let song = parse("{start_of_grid}\n| [Am] . | [C] . |\n{end_of_grid}").unwrap();
        // Line 0: start_of_grid directive
        // Line 1: verbatim text line
        // Line 2: end_of_grid directive
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments.len(), 1);
            assert!(l.segments[0].chord.is_none());
            assert_eq!(l.segments[0].text, "| [Am] . | [C] . |");
        } else {
            panic!("expected lyrics line for grid content");
        }
    }

    #[test]
    fn grid_content_preserves_braces() {
        let song = parse("{sog}\n{some text}\n{eog}").unwrap();
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments[0].text, "{some text}");
        } else {
            panic!("expected lyrics line for grid content");
        }
    }

    #[test]
    fn chords_parsed_after_grid_ends() {
        // After end_of_grid, chord parsing should resume.
        let song = parse("{sog}\n| Am . |\n{eog}\n[Am]Hello").unwrap();
        // Line 3 should be a lyrics line with a chord.
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "Am");
        } else {
            panic!("expected lyrics line with chord after grid section");
        }
    }

    #[test]
    fn grid_inline_attribute_form_extracts_shape() {
        // `{start_of_grid shape="1+4x2+4"}` should resolve to
        // the StartOfGrid kind (NOT a custom-section), with the
        // attribute payload preserved in `value` for the
        // renderer to consume.
        let song = parse(r#"{start_of_grid shape="1+4x2+4"}\n| Am . |\n{end_of_grid}"#)
            .unwrap_or_else(|e| panic!("parse failed: {e:?}"));
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfGrid);
            assert_eq!(d.name, "start_of_grid");
            assert_eq!(d.value.as_deref(), Some(r#"shape="1+4x2+4""#));
        } else {
            panic!("expected start_of_grid directive");
        }
    }

    #[test]
    fn grid_inline_label_and_shape_attributes() {
        // Both attributes ride along in `value`; the renderers
        // pull them out with `extract_grid_label` / `GridShape::parse`.
        let song =
            parse(r#"{start_of_grid shape="4x4" label="Intro"}\n| G . |\n{end_of_grid}"#).unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfGrid);
            assert!(d.value.as_deref().unwrap().contains(r#"label="Intro""#));
        } else {
            panic!("expected start_of_grid directive");
        }
    }

    #[test]
    fn custom_section_with_space_preserves_whole_name() {
        // `{start_of_foo bar}` is a custom section "foo bar"
        // (per the legacy contract) — the inline-attribute
        // split MUST NOT fire because the prefix `start_of_foo`
        // resolves to `StartOfSection("foo")`, which is
        // excluded from the split eligibility list.
        let song = parse("{start_of_foo bar}\ntext\n{end_of_foo bar}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfSection("foo bar".to_string()));
            assert_eq!(d.value, None);
        } else {
            panic!("expected StartOfSection");
        }
    }

    #[test]
    fn explicit_colon_value_wins_over_inline_attrs() {
        // If the directive has a `:`-prefixed value, that value
        // is authoritative; inline attrs after the directive name
        // are folded into the name itself (not duplicated into
        // value). Spec edge case.
        let song = parse(r#"{start_of_grid shape="4x4": Verse}\n| G |\n{end_of_grid}"#).unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfGrid);
            // The explicit `:`-prefixed value `Verse` should win.
            assert_eq!(d.value.as_deref(), Some("Verse"));
        } else {
            panic!("expected start_of_grid directive");
        }
    }

    #[test]
    fn grid_short_aliases_sog_eog() {
        let song = parse("{sog}\n| Am |\n{eog}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfGrid);
            assert_eq!(d.name, "start_of_grid");
        } else {
            panic!("expected start_of_grid directive");
        }
        if let Line::Directive(ref d) = song.lines[2] {
            assert_eq!(d.kind, DirectiveKind::EndOfGrid);
            assert_eq!(d.name, "end_of_grid");
        } else {
            panic!("expected end_of_grid directive");
        }
    }

    #[test]
    fn grid_with_label() {
        let song = parse("{start_of_grid: Intro}\n| Am . | C . |\n{end_of_grid}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfGrid);
            assert_eq!(d.value.as_deref(), Some("Intro"));
        } else {
            panic!("expected start_of_grid directive with label");
        }
    }

    // --- Define directive (#37) ---

    #[test]
    fn define_directive_parsed() {
        let song = parse("{define: Asus4 base-fret 1 frets x 0 2 2 3 0}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Define);
            assert_eq!(d.name, "define");
            assert_eq!(
                d.value.as_deref(),
                Some("Asus4 base-fret 1 frets x 0 2 2 3 0")
            );
        } else {
            panic!("expected define directive");
        }
    }

    #[test]
    fn chord_directive_parsed() {
        let song = parse("{chord: Asus4}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::ChordDirective);
            assert_eq!(d.value.as_deref(), Some("Asus4"));
        } else {
            panic!("expected chord directive");
        }
    }

    #[test]
    fn page_control_directives_long_form() {
        let song = parse("{new_page}\n{new_physical_page}\n{column_break}\n{columns: 2}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::NewPage);
            assert_eq!(d.name, "new_page");
            assert!(d.value.is_none());
        } else {
            panic!("expected new_page directive");
        }
        if let Line::Directive(ref d) = song.lines[1] {
            assert_eq!(d.kind, DirectiveKind::NewPhysicalPage);
            assert_eq!(d.name, "new_physical_page");
            assert!(d.value.is_none());
        } else {
            panic!("expected new_physical_page directive");
        }
        if let Line::Directive(ref d) = song.lines[2] {
            assert_eq!(d.kind, DirectiveKind::ColumnBreak);
            assert_eq!(d.name, "column_break");
            assert!(d.value.is_none());
        } else {
            panic!("expected column_break directive");
        }
        if let Line::Directive(ref d) = song.lines[3] {
            assert_eq!(d.kind, DirectiveKind::Columns);
            assert_eq!(d.name, "columns");
            assert_eq!(d.value.as_deref(), Some("2"));
        } else {
            panic!("expected columns directive");
        }
    }

    #[test]
    fn page_control_directives_short_form() {
        let song = parse("{np}\n{npp}\n{colb}\n{col: 3}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::NewPage);
            assert_eq!(d.name, "new_page");
        } else {
            panic!("expected new_page directive");
        }
        if let Line::Directive(ref d) = song.lines[1] {
            assert_eq!(d.kind, DirectiveKind::NewPhysicalPage);
            assert_eq!(d.name, "new_physical_page");
        } else {
            panic!("expected new_physical_page directive");
        }
        if let Line::Directive(ref d) = song.lines[2] {
            assert_eq!(d.kind, DirectiveKind::ColumnBreak);
            assert_eq!(d.name, "column_break");
        } else {
            panic!("expected column_break directive");
        }
        if let Line::Directive(ref d) = song.lines[3] {
            assert_eq!(d.kind, DirectiveKind::Columns);
            assert_eq!(d.name, "columns");
            assert_eq!(d.value.as_deref(), Some("3"));
        } else {
            panic!("expected columns directive");
        }
    }

    #[test]
    fn page_control_not_metadata() {
        let song = parse("{new_page}\n{columns: 2}").unwrap();
        // Page control directives should not populate metadata
        assert!(song.metadata.title.is_none());
        assert!(song.metadata.custom.is_empty());
    }

    // --- Lenient parsing / multi-error (#61) ---

    #[test]
    fn parse_lenient_no_errors() {
        let result = parse_lenient("{title: Test}\n[Am]Hello");
        assert!(result.is_ok());
        assert!(!result.has_errors());
        assert_eq!(result.song.metadata.title.as_deref(), Some("Test"));
        assert_eq!(result.song.lines.len(), 2);
    }

    #[test]
    fn parse_lenient_collects_multiple_errors() {
        // Two errors: unclosed directive on line 1, unclosed chord on line 3
        let result = parse_lenient("{title\nHello world\n[Am");
        assert!(result.has_errors());
        assert_eq!(result.errors.len(), 2);
        // The valid lyrics line in the middle should still be present.
        assert!(result.song.lines.iter().any(|l| {
            if let Line::Lyrics(ll) = l {
                ll.text() == "Hello world"
            } else {
                false
            }
        }));
    }

    #[test]
    fn parse_lenient_partial_ast_with_metadata() {
        // Title parses successfully, then an error, then more content.
        let result = parse_lenient("{title: My Song}\n{bad\n[G]La la");
        assert_eq!(result.errors.len(), 1);
        assert_eq!(result.song.metadata.title.as_deref(), Some("My Song"));
        // Title directive + skipped error line + lyrics = at least 2 lines
        assert!(result.song.lines.len() >= 2);
    }

    #[test]
    fn parse_lenient_all_lines_bad() {
        let result = parse_lenient("{unclosed\n[bad");
        assert_eq!(result.errors.len(), 2);
        assert!(result.song.lines.is_empty());
    }

    #[test]
    fn parse_lenient_error_locations() {
        let result = parse_lenient("{ok: fine}\n{bad\n[Am]Good\n{also bad");
        assert_eq!(result.errors.len(), 2);
        assert_eq!(result.errors[0].line(), 2);
        assert_eq!(result.errors[1].line(), 4);
    }

    #[test]
    fn parse_lenient_empty_input() {
        let result = parse_lenient("");
        assert!(result.is_ok());
        assert!(result.song.lines.is_empty());
    }

    #[test]
    fn parse_lenient_size_limit() {
        let opts = ParseOptions {
            max_input_size: 10,
            ..Default::default()
        };
        let result = parse_lenient_with_options("this input is too long", &opts);
        assert!(result.has_errors());
        assert_eq!(result.errors.len(), 1);
        assert!(result.errors[0].message.contains("exceeds maximum"));
    }

    #[test]
    fn parse_lenient_max_errors_limits_collection() {
        // Generate input with many errors (unclosed directives)
        let input: String = (0..100).map(|_| "{unclosed\n").collect();
        let opts = ParseOptions {
            max_errors: 5,
            ..Default::default()
        };
        let result = parse_lenient_with_options(&input, &opts);
        assert!(result.has_errors());
        assert_eq!(result.errors.len(), 5);
    }

    #[test]
    fn parse_lenient_zero_max_errors_disables_limit() {
        let input: String = (0..20).map(|_| "{unclosed\n").collect();
        let opts = ParseOptions {
            max_errors: 0,
            ..Default::default()
        };
        let result = parse_lenient_with_options(&input, &opts);
        assert_eq!(result.errors.len(), 20);
    }

    #[test]
    fn transpose_directive_parsed() {
        let song = parse("{transpose: 2}").expect("parse failed");
        assert_eq!(song.lines.len(), 1);
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Transpose);
            assert_eq!(d.name, "transpose");
            assert_eq!(d.value.as_deref(), Some("2"));
        } else {
            panic!("expected transpose directive");
        }
    }

    #[test]
    fn transpose_directive_negative_value() {
        let song = parse("{transpose: -3}").expect("parse failed");
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Transpose);
            assert_eq!(d.value.as_deref(), Some("-3"));
        } else {
            panic!("expected transpose directive");
        }
    }

    #[test]
    fn transpose_directive_no_value() {
        let song = parse("{transpose}").expect("parse failed");
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Transpose);
            assert!(d.value.is_none());
        } else {
            panic!("expected transpose directive");
        }
    }

    #[test]
    fn transpose_directive_is_not_metadata() {
        let kind = DirectiveKind::Transpose;
        assert!(!kind.is_metadata());
    }

    #[test]
    fn transpose_directive_case_insensitive() {
        let song = parse("{Transpose: 5}").expect("parse failed");
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.kind, DirectiveKind::Transpose);
            assert_eq!(d.name, "transpose");
            assert_eq!(d.value.as_deref(), Some("5"));
        } else {
            panic!("expected transpose directive");
        }
    }

    // -- Custom section directives (#108) -----------------------------------

    #[test]
    fn custom_section_start_parsed() {
        let result = lines("{start_of_intro}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "start_of_intro");
            assert_eq!(d.kind, DirectiveKind::StartOfSection("intro".to_string()));
            assert!(d.is_section_start());
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn custom_section_end_parsed() {
        let result = lines("{end_of_intro}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "end_of_intro");
            assert_eq!(d.kind, DirectiveKind::EndOfSection("intro".to_string()));
            assert!(d.is_section_end());
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn custom_section_with_label() {
        let result = lines("{start_of_intro: Guitar Intro}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "start_of_intro");
            assert_eq!(d.value.as_deref(), Some("Guitar Intro"));
            assert_eq!(d.kind, DirectiveKind::StartOfSection("intro".to_string()));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn custom_section_lyrics_parsed_normally() {
        let song = parse("{start_of_intro}\n[Am]Hello [G]world\n{end_of_intro}").unwrap();
        // Lines: start_of_intro, lyrics, end_of_intro
        assert_eq!(song.lines.len(), 3);
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert!(l.has_chords());
            assert_eq!(l.segments.len(), 2);
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "Am");
        } else {
            panic!("expected lyrics line inside custom section");
        }
    }

    #[test]
    fn custom_section_various_names() {
        for name in &["outro", "solo", "interlude", "coda", "pre_chorus"] {
            let input = format!("{{start_of_{name}}}");
            let result = lines(&input);
            if let Line::Directive(ref d) = result[0] {
                assert_eq!(d.name, format!("start_of_{name}"));
                assert!(d.is_section_start(), "should be section start for {name}");
            } else {
                panic!("expected directive for {name}");
            }
        }
    }

    // -- Inline markup in lyrics -------------------------------------------

    #[test]
    fn lyrics_with_bold_markup() {
        use crate::inline_markup::TextSpan;

        let result = lines("[Am]Hello <b>world</b>");
        match &result[0] {
            Line::Lyrics(lyrics) => {
                assert_eq!(lyrics.segments.len(), 1);
                let seg = &lyrics.segments[0];
                assert_eq!(seg.text, "Hello world");
                assert_eq!(
                    seg.spans,
                    vec![
                        TextSpan::Plain("Hello ".to_string()),
                        TextSpan::Bold(vec![TextSpan::Plain("world".to_string())]),
                    ]
                );
            }
            _ => panic!("expected lyrics line"),
        }
    }

    #[test]
    fn custom_section_case_insensitive() {
        let result = lines("{Start_Of_Intro}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "start_of_intro");
            assert_eq!(d.kind, DirectiveKind::StartOfSection("intro".to_string()));
        } else {
            panic!("expected directive");
        }
    }

    // --- Image directive (#124) ---

    #[test]
    fn image_directive_basic() {
        let song = parse("{image: src=photo.jpg}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.name, "image");
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "photo.jpg");
                assert!(attrs.width.is_none());
                assert!(attrs.height.is_none());
                assert!(attrs.scale.is_none());
                assert!(attrs.title.is_none());
                assert!(attrs.anchor.is_none());
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    // --- Inline markup (#112) ---

    #[test]
    fn lyrics_without_markup_has_empty_spans() {
        let result = lines("[Am]Hello world");
        match &result[0] {
            Line::Lyrics(lyrics) => {
                assert_eq!(lyrics.segments[0].text, "Hello world");
                assert!(lyrics.segments[0].spans.is_empty());
            }
            _ => panic!("expected lyrics line"),
        }
    }

    #[test]
    fn image_directive_all_attributes() {
        let song =
            parse(r#"{image: src=logo.png width=200 height=100 scale=0.5 title="Album Cover" anchor=top}"#)
                .unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "logo.png");
                assert_eq!(attrs.width.as_deref(), Some("200"));
                assert_eq!(attrs.height.as_deref(), Some("100"));
                assert_eq!(attrs.scale.as_deref(), Some("0.5"));
                assert_eq!(attrs.title.as_deref(), Some("Album Cover"));
                assert_eq!(attrs.anchor.as_deref(), Some("top"));
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn lyrics_with_nested_markup() {
        use crate::inline_markup::TextSpan;

        let result = lines("<b><i>both</i></b>");
        match &result[0] {
            Line::Lyrics(lyrics) => {
                assert_eq!(lyrics.segments[0].text, "both");
                assert_eq!(
                    lyrics.segments[0].spans,
                    vec![TextSpan::Bold(vec![TextSpan::Italic(vec![
                        TextSpan::Plain("both".to_string())
                    ])])]
                );
            }
            _ => panic!("expected lyrics line"),
        }
    }

    #[test]
    fn image_directive_quoted_value_with_spaces() {
        let song = parse(r#"{image: src=cover.jpg title="My Great Album"}"#).unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "cover.jpg");
                assert_eq!(attrs.title.as_deref(), Some("My Great Album"));
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn lyrics_markup_text_field_has_stripped_content() {
        let result = lines("<b>bold</b> and <i>italic</i> text");
        match &result[0] {
            Line::Lyrics(lyrics) => {
                // text field should have markup stripped
                assert_eq!(lyrics.segments[0].text, "bold and italic text");
                // spans should be populated
                assert!(!lyrics.segments[0].spans.is_empty());
            }
            _ => panic!("expected lyrics line"),
        }
    }

    #[test]
    fn image_directive_no_value() {
        let song = parse("{image}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.name, "image");
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "");
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn image_directive_unknown_attributes_ignored() {
        let song = parse("{image: src=pic.jpg unknown=foo bar}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "pic.jpg");
                // unknown attribute is silently ignored
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn image_directive_case_insensitive() {
        let song = parse("{IMAGE: src=photo.jpg}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            assert_eq!(d.name, "image");
            assert!(d.kind.is_image());
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn image_directive_width_only() {
        let song = parse("{image: src=img.png width=50%}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            if let DirectiveKind::Image(ref attrs) = d.kind {
                assert_eq!(attrs.src, "img.png");
                assert_eq!(attrs.width.as_deref(), Some("50%"));
                assert!(attrs.height.is_none());
            } else {
                panic!("expected Image directive kind");
            }
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn image_directive_preserves_raw_value() {
        let song = parse("{image: src=photo.jpg width=200}").unwrap();
        if let Line::Directive(ref d) = song.lines[0] {
            // The raw value string is preserved.
            assert_eq!(d.value.as_deref(), Some("src=photo.jpg width=200"));
        } else {
            panic!("expected directive");
        }
    }

    // --- parse_image_attributes unit tests ---

    #[test]
    fn parse_image_attributes_src_and_width() {
        let attrs = super::parse_image_attributes("src=photo.jpg width=200");
        assert_eq!(attrs.src, "photo.jpg");
        assert_eq!(attrs.width.as_deref(), Some("200"));
    }

    #[test]
    fn parse_image_attributes_empty_input() {
        let attrs = super::parse_image_attributes("");
        assert_eq!(attrs.src, "");
        assert!(attrs.width.is_none());
    }

    #[test]
    fn parse_image_attributes_src_only() {
        let attrs = super::parse_image_attributes("src=test.png");
        assert_eq!(attrs.src, "test.png");
    }

    #[test]
    fn parse_image_attributes_reads_a_leading_bare_token_as_the_source() {
        for (input, src, width) in [
            ("score.png", "score.png", None),
            ("\"score.png\"", "score.png", None),
            ("\"my score.png\" width=100", "my score.png", Some("100")),
            ("score.png width=100", "score.png", Some("100")),
            ("width=100 stray", "", Some("100")),
            ("first.png src=second.png", "second.png", None),
        ] {
            let attrs = super::parse_image_attributes(input);
            assert_eq!(
                (attrs.src.as_str(), attrs.width.as_deref()),
                (src, width),
                "{input}"
            );
        }
    }

    #[test]
    fn parse_image_attributes_multiple() {
        let attrs = super::parse_image_attributes("src=a.jpg width=100 height=200");
        assert_eq!(attrs.src, "a.jpg");
        assert_eq!(attrs.width.as_deref(), Some("100"));
        assert_eq!(attrs.height.as_deref(), Some("200"));
    }

    #[test]
    fn parse_image_attributes_quoted_value() {
        let attrs = super::parse_image_attributes(r#"src=a.jpg title="Hello World""#);
        assert_eq!(attrs.src, "a.jpg");
        assert_eq!(attrs.title.as_deref(), Some("Hello World"));
    }

    #[test]
    fn parse_image_attributes_extra_whitespace() {
        let attrs = super::parse_image_attributes("  src=a.jpg   width=100  ");
        assert_eq!(attrs.src, "a.jpg");
        assert_eq!(attrs.width.as_deref(), Some("100"));
    }

    #[test]
    fn parse_image_attributes_case_insensitive_keys() {
        let attrs = super::parse_image_attributes("SRC=photo.jpg WIDTH=200 Height=100");
        assert_eq!(attrs.src, "photo.jpg");
        assert_eq!(attrs.width.as_deref(), Some("200"));
        assert_eq!(attrs.height.as_deref(), Some("100"));
    }

    #[test]
    fn parse_image_attributes_mixed_case_keys() {
        let attrs = super::parse_image_attributes("Src=a.jpg Scale=0.5 Title=test Anchor=column");
        assert_eq!(attrs.src, "a.jpg");
        assert_eq!(attrs.scale.as_deref(), Some("0.5"));
        assert_eq!(attrs.title.as_deref(), Some("test"));
        assert_eq!(attrs.anchor.as_deref(), Some("column"));
    }

    #[test]
    fn parse_image_attributes_src_truncated_at_limit() {
        let long_src = "a".repeat(5000);
        let input = format!("src={long_src}");
        let attrs = super::parse_image_attributes(&input);
        assert_eq!(attrs.src.len(), super::IMAGE_SRC_MAX_BYTES);
    }

    #[test]
    fn parse_image_attributes_other_attrs_truncated_at_limit() {
        let long_title = "x".repeat(2000);
        let input = format!("src=ok.jpg title=\"{long_title}\" width={long_title}");
        let attrs = super::parse_image_attributes(&input);
        assert_eq!(attrs.src, "ok.jpg");
        assert_eq!(
            attrs.title.as_deref().map(str::len),
            Some(super::IMAGE_ATTR_MAX_BYTES)
        );
        assert_eq!(
            attrs.width.as_deref().map(str::len),
            Some(super::IMAGE_ATTR_MAX_BYTES)
        );
    }

    #[test]
    fn parse_image_attributes_truncation_respects_utf8_boundary() {
        // Each CJK character is 3 bytes. 341 chars = 1023 bytes, 342 = 1026.
        // With a 1024 limit the truncation must land on a char boundary.
        let cjk = "漢".repeat(342); // 1026 bytes
        let input = format!("title=\"{cjk}\"");
        let attrs = super::parse_image_attributes(&input);
        let title = attrs.title.unwrap();
        assert!(title.len() <= super::IMAGE_ATTR_MAX_BYTES);
        // Must be valid UTF-8 (String guarantees this, but verify length is
        // at a 3-byte boundary).
        assert_eq!(title.len(), 1023); // 341 * 3
    }

    #[test]
    fn parse_image_attributes_values_within_limit_unchanged() {
        let title = "a".repeat(1024);
        let input = format!("src=ok.jpg title=\"{title}\"");
        let attrs = super::parse_image_attributes(&input);
        assert_eq!(attrs.title.as_deref(), Some(title.as_str()));
    }

    #[test]
    fn truncate_string_empty() {
        assert_eq!(super::truncate_string(String::new(), 100), "");
    }

    #[test]
    fn split_key_value_pairs_basic() {
        let pairs = super::split_key_value_pairs("key=value");
        assert_eq!(pairs, vec![("key".to_string(), "value".to_string())]);
    }

    #[test]
    fn split_key_value_pairs_quoted() {
        let pairs = super::split_key_value_pairs(r#"key="hello world""#);
        assert_eq!(pairs, vec![("key".to_string(), "hello world".to_string())]);
    }

    #[test]
    fn split_key_value_pairs_mixed() {
        let pairs = super::split_key_value_pairs(r#"a=1 b="two three" c=4"#);
        assert_eq!(pairs.len(), 3);
        assert_eq!(pairs[0], ("a".to_string(), "1".to_string()));
        assert_eq!(pairs[1], ("b".to_string(), "two three".to_string()));
        assert_eq!(pairs[2], ("c".to_string(), "4".to_string()));
    }

    #[test]
    fn split_key_value_pairs_no_equals() {
        let pairs = super::split_key_value_pairs("bare_token");
        assert!(pairs.is_empty());
    }

    #[test]
    fn split_key_value_pairs_empty() {
        let pairs = super::split_key_value_pairs("");
        assert!(pairs.is_empty());
    }

    #[test]
    fn split_key_value_pairs_unterminated_quote() {
        // Unterminated quote: value should be everything after the opening quote.
        let pairs = super::split_key_value_pairs(r#"key="hello world"#);
        assert_eq!(pairs, vec![("key".to_string(), "hello world".to_string())]);
    }

    #[test]
    fn parse_image_attributes_unterminated_quoted_title() {
        // From issue #288 (M5): unterminated quoted value should be accepted
        // gracefully — the value is everything from the opening quote to EOI.
        let attrs = super::parse_image_attributes(r#"src=photo.jpg title="My Album"#);
        assert_eq!(attrs.src, "photo.jpg");
        assert_eq!(attrs.title.as_deref(), Some("My Album"));
    }

    #[test]
    fn parse_image_attributes_unterminated_quote_with_trailing_attrs() {
        // When a quote is not terminated, all remaining text becomes the value.
        let attrs = super::parse_image_attributes(r#"src=photo.jpg title="My Album width=100"#);
        assert_eq!(attrs.src, "photo.jpg");
        assert_eq!(attrs.title.as_deref(), Some("My Album width=100"));
        // width should NOT be parsed since it was consumed as part of the title.
        assert!(attrs.width.is_none());
    }
}

#[cfg(test)]
mod delegate_tests {
    use super::*;
    use crate::ast::{CommentStyle, DirectiveKind, Line};

    fn lines(input: &str) -> Vec<Line> {
        parse(input).expect("parse failed").lines
    }

    #[test]
    fn abc_content_is_verbatim() {
        let song = parse("{start_of_abc}\nX:1\nK:G\n{end_of_abc}").unwrap();
        assert_eq!(song.lines.len(), 4);
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments.len(), 1);
            assert!(l.segments[0].chord.is_none());
            assert_eq!(l.segments[0].text, "X:1");
        } else {
            panic!("expected lyrics line for ABC content");
        }
    }

    #[test]
    fn abc_preserves_brackets() {
        let song = parse("{start_of_abc}\n|:GABc|[1d2d2:|[2d4d4:|\n{end_of_abc}").unwrap();
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments[0].text, "|:GABc|[1d2d2:|[2d4d4:|");
        } else {
            panic!("expected verbatim lyrics line");
        }
    }

    #[test]
    fn ly_content_is_verbatim() {
        let song = parse("{start_of_ly}\n\\relative c' { c4 d e f }\n{end_of_ly}").unwrap();
        assert_eq!(song.lines.len(), 3);
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert!(l.segments[0].chord.is_none());
        } else {
            panic!("expected lyrics line for Lilypond content");
        }
    }

    #[test]
    fn svg_content_is_verbatim() {
        let song = parse("{start_of_svg}\n<svg><rect/></svg>\n{end_of_svg}").unwrap();
        assert_eq!(song.lines.len(), 3);
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert!(l.segments[0].chord.is_none());
        } else {
            panic!("expected lyrics line for SVG content");
        }
    }

    #[test]
    fn textblock_content_is_verbatim() {
        let song = parse("{start_of_textblock}\n[Am]Not a chord\n{end_of_textblock}").unwrap();
        assert_eq!(song.lines.len(), 3);
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments.len(), 1);
            assert!(l.segments[0].chord.is_none());
            assert_eq!(l.segments[0].text, "[Am]Not a chord");
        } else {
            panic!("expected lyrics line for textblock content");
        }
    }

    #[test]
    fn textblock_preserves_braces() {
        let song = parse("{start_of_textblock}\n{some directive}\n{end_of_textblock}").unwrap();
        if let Line::Lyrics(ref l) = song.lines[1] {
            assert_eq!(l.segments[0].text, "{some directive}");
        } else {
            panic!("expected verbatim lyrics line");
        }
    }

    #[test]
    fn chords_parsed_after_abc_ends() {
        let song = parse("{start_of_abc}\nX:1\n{end_of_abc}\n[Am]Hello").unwrap();
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "Am");
        } else {
            panic!("expected lyrics line with chord after ABC section");
        }
    }

    #[test]
    fn chords_parsed_after_ly_ends() {
        let song = parse("{start_of_ly}\nnotes\n{end_of_ly}\n[G]Hello").unwrap();
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "G");
        } else {
            panic!("expected lyrics line with chord after Lilypond section");
        }
    }

    #[test]
    fn chords_parsed_after_svg_ends() {
        let song = parse("{start_of_svg}\n<svg/>\n{end_of_svg}\n[C]Hello").unwrap();
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "C");
        } else {
            panic!("expected lyrics line with chord after SVG section");
        }
    }

    #[test]
    fn chords_parsed_after_textblock_ends() {
        let song = parse("{start_of_textblock}\ntext\n{end_of_textblock}\n[D]Hello").unwrap();
        if let Line::Lyrics(ref l) = song.lines[3] {
            assert!(l.segments[0].chord.is_some());
            assert_eq!(l.segments[0].chord.as_ref().unwrap().name, "D");
        } else {
            panic!("expected lyrics line with chord after textblock section");
        }
    }

    #[test]
    fn abc_directive_with_label() {
        let result = lines("{start_of_abc: My Melody}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfAbc);
            assert_eq!(d.value.as_deref(), Some("My Melody"));
        } else {
            panic!("expected directive");
        }
    }

    // -- Selector suffix parsing --------------------------------------------

    #[test]
    fn selector_suffix_on_metadata_directive() {
        let result = lines("{title-piano: My Song}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "title");
            assert_eq!(d.value.as_deref(), Some("My Song"));
            assert_eq!(d.kind, DirectiveKind::Title);
            assert_eq!(d.selector.as_deref(), Some("piano"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn textblock_directive_with_label() {
        let result = lines("{start_of_textblock: Notes}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfTextblock);
            assert_eq!(d.value.as_deref(), Some("Notes"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn selector_suffix_on_key_directive() {
        let result = lines("{key-bass: E}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "key");
            assert_eq!(d.value.as_deref(), Some("E"));
            assert_eq!(d.kind, DirectiveKind::Key);
            assert_eq!(d.selector.as_deref(), Some("bass"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn delegate_sections_not_custom() {
        assert_eq!(
            DirectiveKind::from_name("start_of_abc"),
            DirectiveKind::StartOfAbc
        );
        assert_eq!(
            DirectiveKind::from_name("start_of_ly"),
            DirectiveKind::StartOfLy
        );
        assert_eq!(
            DirectiveKind::from_name("start_of_svg"),
            DirectiveKind::StartOfSvg
        );
        assert_eq!(
            DirectiveKind::from_name("start_of_textblock"),
            DirectiveKind::StartOfTextblock
        );
    }

    #[test]
    fn lyrics_markup_preserves_backward_compat() {
        // The LyricsLine::text() method should return plain text
        let result = lines("[Am]Hello <b>bold</b> [G]world");
        match &result[0] {
            Line::Lyrics(lyrics) => {
                assert_eq!(lyrics.text(), "Hello bold world");
            }
            _ => panic!("expected lyrics line"),
        }
    }

    // -- NewSong directive --------------------------------------------------

    #[test]
    fn new_song_directive_kind() {
        assert_eq!(DirectiveKind::from_name("new_song"), DirectiveKind::NewSong);
        assert_eq!(DirectiveKind::from_name("ns"), DirectiveKind::NewSong);
        assert_eq!(DirectiveKind::from_name("NEW_SONG"), DirectiveKind::NewSong);
        assert_eq!(DirectiveKind::from_name("Ns"), DirectiveKind::NewSong);
    }

    #[test]
    fn new_song_canonical_name() {
        assert_eq!(DirectiveKind::NewSong.canonical_name(), "new_song");
    }

    #[test]
    fn new_song_parsed_as_directive() {
        let result = lines("{new_song}");
        assert_eq!(result.len(), 1);
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "new_song");
            assert_eq!(d.kind, DirectiveKind::NewSong);
            assert!(d.value.is_none());
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn selector_suffix_on_comment_directive() {
        // Comment directives with selectors are kept as Line::Directive
        // (not converted to Line::Comment) to preserve the selector.
        let result = lines("{comment-piano: Play softly}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::Comment);
            assert_eq!(d.value.as_deref(), Some("Play softly"));
            assert_eq!(d.selector.as_deref(), Some("piano"));
        } else {
            panic!(
                "expected directive for comment with selector, got {:?}",
                result[0]
            );
        }
    }

    #[test]
    fn ns_alias_parsed_as_directive() {
        let result = lines("{ns}");
        assert_eq!(result.len(), 1);
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "new_song");
            assert_eq!(d.kind, DirectiveKind::NewSong);
        } else {
            panic!("expected directive");
        }
    }

    // -- Multi-song parsing -------------------------------------------------

    #[test]
    fn parse_multi_single_song() {
        let input = "{title: Only Song}\n[G]Hello";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 1);
        assert_eq!(songs[0].metadata.title.as_deref(), Some("Only Song"));
    }

    #[test]
    fn parse_multi_two_songs() {
        let input = "{title: Song One}\nLyrics one\n{new_song}\n{title: Song Two}\nLyrics two";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].metadata.title.as_deref(), Some("Song One"));
        assert_eq!(songs[1].metadata.title.as_deref(), Some("Song Two"));
    }

    #[test]
    fn parse_multi_ns_alias() {
        let input = "{title: First}\n{ns}\n{title: Second}";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].metadata.title.as_deref(), Some("First"));
        assert_eq!(songs[1].metadata.title.as_deref(), Some("Second"));
    }

    #[test]
    fn parse_multi_three_songs() {
        let input = "{title: A}\n{new_song}\n{title: B}\n{new_song}\n{title: C}";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 3);
        assert_eq!(songs[0].metadata.title.as_deref(), Some("A"));
        assert_eq!(songs[1].metadata.title.as_deref(), Some("B"));
        assert_eq!(songs[2].metadata.title.as_deref(), Some("C"));
    }

    #[test]
    fn parse_multi_empty_first_song() {
        // {new_song} at the very beginning means the first segment is empty
        let input = "{new_song}\n{title: Second}";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
        assert!(songs[0].metadata.title.is_none());
        assert_eq!(songs[1].metadata.title.as_deref(), Some("Second"));
    }

    #[test]
    fn parse_multi_case_insensitive() {
        let input = "{title: A}\n{NEW_SONG}\n{title: B}";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
    }

    #[test]
    fn parse_multi_with_whitespace() {
        let input = "{title: A}\n{ new_song }\n{title: B}";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
    }

    #[test]
    fn parse_multi_crlf_line_endings() {
        let input = "{title: A}\r\n[G]Hello\r\n{new_song}\r\n{title: B}\r\n[Am]World\r\n";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].metadata.title, Some("A".to_string()));
        assert_eq!(songs[1].metadata.title, Some("B".to_string()));
    }

    #[test]
    fn into_songs_gives_one_song_per_new_song_segment_in_order() {
        let songs = parse_multi_lenient("{title: A}\n{new_song}\n{title: B}").into_songs();
        let titles: Vec<_> = songs.iter().map(|s| s.metadata.title.as_deref()).collect();
        assert_eq!(titles, [Some("A"), Some("B")]);
    }

    #[test]
    fn into_songs_gives_one_empty_song_for_empty_input() {
        let songs = parse_multi_lenient("").into_songs();
        assert_eq!(songs.len(), 1);
        assert!(songs[0].lines.is_empty());
    }

    #[test]
    fn parse_multi_lenient_collects_errors() {
        let input = "{title: Good}\n[Am\n{new_song}\n{title: Also Good}\n[G]Hello";
        let result = parse_multi_lenient(input);
        assert_eq!(result.results.len(), 2);
        assert!(result.results[0].has_errors()); // unclosed chord
        assert!(result.results[1].is_ok());
        assert_eq!(
            result.results[1].song.metadata.title.as_deref(),
            Some("Also Good")
        );
    }

    #[test]
    fn comment_without_selector_still_becomes_line_comment() {
        let result = lines("{comment: Normal comment}");
        assert!(
            matches!(result[0], Line::Comment(CommentStyle::Normal, _)),
            "comment without selector should still be Line::Comment"
        );
    }

    #[test]
    fn parse_multi_songs_helper() {
        let input = "{title: A}\n{new_song}\n{title: B}";
        let result = parse_multi_lenient(input);
        let songs = result.songs();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].metadata.title.as_deref(), Some("A"));
        assert_eq!(songs[1].metadata.title.as_deref(), Some("B"));
    }

    #[test]
    fn parse_multi_preserves_song_content() {
        let input = "{title: Song One}
{artist: Artist One}
{start_of_chorus}
[G]La la [C]la
{end_of_chorus}
{new_song}
{title: Song Two}
{key: Am}
[Am]Hello [G]world";
        let songs = parse_multi(input).unwrap();
        assert_eq!(songs.len(), 2);

        // First song
        assert_eq!(songs[0].metadata.title.as_deref(), Some("Song One"));
        assert_eq!(songs[0].metadata.artists, vec!["Artist One".to_string()]);

        // Second song
        assert_eq!(songs[1].metadata.title.as_deref(), Some("Song Two"));
        assert_eq!(songs[1].metadata.key.as_deref(), Some("Am"));
    }

    #[test]
    fn is_new_song_line_detection() {
        assert!(is_new_song_line("{new_song}"));
        assert!(is_new_song_line("{ns}"));
        assert!(is_new_song_line("{NEW_SONG}"));
        assert!(is_new_song_line("{NS}"));
        assert!(is_new_song_line("{ new_song }"));
        assert!(is_new_song_line("{ ns }"));
        // Directives with values should also be detected (#315).
        assert!(is_new_song_line("{new_song: value}"));
        assert!(is_new_song_line("{ns: tag}"));
        assert!(is_new_song_line("{ new_song : tag }"));

        assert!(!is_new_song_line("{title}"));
        assert!(!is_new_song_line("new_song"));
        assert!(!is_new_song_line(""));
        assert!(!is_new_song_line("{new_songs}"));
    }

    #[test]
    fn split_at_new_song_bare_cr() {
        // Bare \r (classic Mac line endings) should be handled correctly (#313).
        let input = "{title: A}\r{new_song}\r{title: B}";
        let segments = split_at_new_song(input);
        assert_eq!(segments.len(), 2);
        assert!(segments[0].text.contains("title: A"));
        assert!(segments[1].text.contains("title: B"));
    }

    #[test]
    fn single_parse_ignores_new_song() {
        // The single-song parse() should treat {new_song} as a regular directive
        // and not fail.
        let song = parse("{title: Test}\n{new_song}\n[G]Hello").unwrap();
        assert_eq!(song.metadata.title.as_deref(), Some("Test"));
        // The {new_song} should appear as a Directive line
        let has_new_song = song
            .lines
            .iter()
            .any(|l| matches!(l, Line::Directive(d) if d.kind == DirectiveKind::NewSong));
        assert!(has_new_song);
    }

    #[test]
    fn selector_suffix_on_environment_directive() {
        let result = lines("{start_of_chorus-piano}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "start_of_chorus");
            assert_eq!(d.kind, DirectiveKind::StartOfChorus);
            assert_eq!(d.selector.as_deref(), Some("piano"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn selector_suffix_on_end_environment() {
        let result = lines("{end_of_verse-guitar}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "end_of_verse");
            assert_eq!(d.kind, DirectiveKind::EndOfVerse);
            assert_eq!(d.selector.as_deref(), Some("guitar"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn no_selector_on_plain_directive() {
        let result = lines("{title: My Song}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.selector, None);
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn selector_suffix_case_insensitive() {
        let result = lines("{Title-PIANO: My Song}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::Title);
            assert_eq!(d.selector.as_deref(), Some("piano"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn selector_with_short_alias() {
        let result = lines("{t-guitar: My Song}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.name, "title");
            assert_eq!(d.kind, DirectiveKind::Title);
            assert_eq!(d.selector.as_deref(), Some("guitar"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn unknown_directive_with_hyphen_no_selector() {
        // "my-custom" -> "my" is Unknown, so the whole name is Unknown
        let result = lines("{my-custom: value}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::Unknown("my-custom".to_string()));
            assert_eq!(d.selector, None);
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn custom_section_with_selector() {
        let result = lines("{start_of_intro-piano}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(d.kind, DirectiveKind::StartOfSection("intro".to_string()));
            assert_eq!(d.selector.as_deref(), Some("piano"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    #[should_panic(expected = "token list must contain at least an Eof token")]
    fn parser_new_panics_on_empty_tokens() {
        let _parser = Parser::new(Vec::new());
    }

    #[test]
    fn parser_try_new_returns_err_on_empty_tokens() {
        // Non-panicking counterpart to Parser::new. Callers that build
        // token vectors by hand (LSP, fuzz harnesses) can recover from an
        // empty stream without aborting.
        //
        // Parser does not derive Debug, so unwrap the Result by hand rather
        // than via `expect_err`.
        match Parser::try_new(Vec::new()) {
            Ok(_) => panic!("try_new should reject an empty token list"),
            Err(err) => {
                assert!(
                    err.message.contains("empty token list"),
                    "unexpected message: {}",
                    err.message,
                );
                assert_eq!(err.line(), 1);
                assert_eq!(err.column(), 1);
            }
        }
    }

    #[test]
    fn parser_try_new_accepts_non_empty_tokens() {
        let tokens = Lexer::new("[C]Hello").tokenize();
        let song = Parser::try_new(tokens)
            .expect("try_new should accept a non-empty token list")
            .parse()
            .expect("parse failed");
        assert_eq!(song.lines.len(), 1);
    }

    // -- Multi-song input size limits -----------------------------------------

    #[test]
    fn multi_song_oversized_input_rejected() {
        let opts = ParseOptions {
            max_input_size: 10,
            ..Default::default()
        };
        let input = "{title: A}\n{new_song}\n{title: B}";
        let result = parse_multi_with_options(input, &opts);
        assert!(result.is_err());
        assert!(result.unwrap_err().message.contains("exceeds maximum"));
    }

    #[test]
    fn multi_song_lenient_oversized_input_rejected() {
        let opts = ParseOptions {
            max_input_size: 10,
            ..Default::default()
        };
        let input = "{title: A}\n{new_song}\n{title: B}";
        let result = parse_multi_lenient_with_options(input, &opts);
        assert_eq!(result.results.len(), 1);
        assert!(
            result.results[0].errors[0]
                .message
                .contains("exceeds maximum")
        );
    }

    #[test]
    fn multi_song_within_limit_succeeds() {
        let opts = ParseOptions {
            max_input_size: 1000,
            ..Default::default()
        };
        let input = "{title: A}\n{new_song}\n{title: B}";
        let result = parse_multi_with_options(input, &opts);
        assert!(result.is_ok());
        assert_eq!(result.unwrap().len(), 2);
    }

    // -- Config override directives -------------------------------------------

    #[test]
    fn config_override_basic() {
        let result = lines("{+config.pdf.margins.top: 100}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(
                d.kind,
                DirectiveKind::ConfigOverride("pdf.margins.top".to_string())
            );
            assert_eq!(d.value.as_deref(), Some("100"));
            assert_eq!(d.name, "+config.pdf.margins.top");
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn config_override_string_value() {
        let result = lines("{+config.pdf.theme.foreground: blue}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(
                d.kind,
                DirectiveKind::ConfigOverride("pdf.theme.foreground".to_string())
            );
            assert_eq!(d.value.as_deref(), Some("blue"));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn config_override_no_value() {
        let result = lines("{+config.settings.lyrics_only}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(
                d.kind,
                DirectiveKind::ConfigOverride("settings.lyrics_only".to_string())
            );
            assert_eq!(d.value, None);
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn config_override_case_insensitive() {
        let result = lines("{+Config.PDF.Margins.Top: 50}");
        if let Line::Directive(ref d) = result[0] {
            assert_eq!(
                d.kind,
                DirectiveKind::ConfigOverride("pdf.margins.top".to_string())
            );
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn bare_plus_config_is_unknown() {
        // {+config} without a dot-separated key is Unknown
        let result = lines("{+config: something}");
        if let Line::Directive(ref d) = result[0] {
            assert!(matches!(d.kind, DirectiveKind::Unknown(_)));
        } else {
            panic!("expected directive");
        }
    }

    #[test]
    fn config_overrides_extracted_from_song() {
        let song = crate::parse(
            "{title: Test}\n{+config.pdf.margins.top: 100}\n{+config.settings.transpose: 2}\n",
        )
        .unwrap();
        let overrides = song.config_overrides();
        assert_eq!(overrides.len(), 2);
        assert_eq!(overrides[0], ("pdf.margins.top", "100"));
        assert_eq!(overrides[1], ("settings.transpose", "2"));
    }

    #[test]
    fn config_overrides_empty_when_none() {
        let song = crate::parse("{title: Test}\n[G]Hello\n").unwrap();
        assert!(song.config_overrides().is_empty());
    }

    #[test]
    fn config_overrides_not_in_multi_song_leak() {
        let songs = crate::parse_multi(
            "{title: A}\n{+config.settings.transpose: 5}\n{new_song}\n{title: B}\n",
        )
        .unwrap();
        assert_eq!(songs.len(), 2);
        assert_eq!(songs[0].config_overrides().len(), 1);
        assert!(songs[1].config_overrides().is_empty());
    }
}

#[cfg(test)]
mod metadata_cap_tests {
    use super::*;

    #[test]
    fn test_metadata_entries_capped_at_limit() {
        // Generate more subtitles than the cap allows.
        let count = Parser::MAX_METADATA_ENTRIES + 100;
        let mut input = String::new();
        for i in 0..count {
            input.push_str(&format!("{{subtitle: sub{i}}}\n"));
        }
        let song = parse(&input).unwrap();
        assert_eq!(
            song.metadata.subtitles.len(),
            Parser::MAX_METADATA_ENTRIES,
            "subtitles should be capped at MAX_METADATA_ENTRIES"
        );
    }

    #[test]
    fn test_metadata_cap_applies_per_field() {
        // Each field has its own cap — filling subtitles does not affect artists.
        let mut input = String::new();
        for i in 0..Parser::MAX_METADATA_ENTRIES {
            input.push_str(&format!("{{subtitle: s{i}}}\n"));
        }
        input.push_str("{artist: Alice}\n");
        let song = parse(&input).unwrap();
        assert_eq!(song.metadata.subtitles.len(), Parser::MAX_METADATA_ENTRIES);
        assert_eq!(song.metadata.artists.len(), 1);
    }

    #[test]
    fn test_metadata_cap_via_meta_directive() {
        // The {meta: subtitle ...} path should also enforce the cap.
        let count = Parser::MAX_METADATA_ENTRIES + 50;
        let mut input = String::new();
        for i in 0..count {
            input.push_str(&format!("{{meta: subtitle s{i}}}\n"));
        }
        let song = parse(&input).unwrap();
        assert_eq!(
            song.metadata.subtitles.len(),
            Parser::MAX_METADATA_ENTRIES,
            "meta directive path should also cap subtitles"
        );
    }
}

#[cfg(test)]
mod survivor_tests {
    use super::*;
    use crate::ast::{CommentStyle, Line};

    fn limit(max: usize) -> ParseOptions {
        ParseOptions {
            max_input_size: max,
            ..Default::default()
        }
    }

    // -- ParseError / ParseResult accessors ---------------------------------

    #[test]
    fn parse_error_reports_the_column_of_the_failure() {
        let result = parse_lenient("Hello [Am");
        assert_eq!(result.errors.len(), 1);
        let err = &result.errors[0];
        assert_eq!(err.line(), 1);
        assert_eq!(err.column(), err.span.start.column);
        assert!(err.column() > 1, "column was {}", err.column());
    }

    #[test]
    fn parse_result_with_an_error_is_not_ok() {
        let result = parse_lenient("[Am");
        assert!(!result.is_ok());
        assert!(result.has_errors());
    }

    #[test]
    fn parse_result_without_errors_is_ok() {
        let result = parse_lenient("Hello");
        assert!(result.is_ok());
        assert!(!result.has_errors());
    }

    #[test]
    fn multi_result_with_one_bad_song_is_not_ok_and_lists_its_errors() {
        let result = parse_multi_lenient("{title: A}\n{new_song}\n[Am\n{new_song}\nfine");
        assert_eq!(result.results.len(), 3);
        assert!(!result.is_ok());
        assert!(result.has_errors());
        let errors = result.all_errors();
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("unclosed"));
    }

    #[test]
    fn multi_result_without_errors_is_ok_and_lists_no_errors() {
        let result = parse_multi_lenient("{title: A}\n{new_song}\nfine");
        assert!(result.is_ok());
        assert!(!result.has_errors());
        assert!(result.all_errors().is_empty());
    }

    // -- Input size limit boundary ------------------------------------------

    #[test]
    fn input_exactly_at_the_limit_is_accepted_by_every_entry_point() {
        let input = "{title: T}";
        let opts = limit(input.len());

        assert!(parse_with_options(input, &opts).is_ok());
        assert!(parse_lenient_with_options(input, &opts).is_ok());
        assert!(parse_multi_with_options(input, &opts).is_ok());
        assert!(parse_multi_lenient_with_options(input, &opts).is_ok());
    }

    #[test]
    fn input_one_byte_over_the_limit_is_rejected_by_every_entry_point() {
        let input = "{title: T}";
        let opts = limit(input.len() - 1);

        assert!(parse_with_options(input, &opts).is_err());
        assert!(!parse_lenient_with_options(input, &opts).is_ok());
        assert!(parse_multi_with_options(input, &opts).is_err());
        assert!(!parse_multi_lenient_with_options(input, &opts).is_ok());
    }

    // -- {new_song} detection and splitting ---------------------------------

    #[test]
    fn is_new_song_line_rejects_text_that_only_has_one_brace() {
        // Both strings would read as `ns` if the missing brace were ignored.
        assert!(!is_new_song_line("{nsx"));
        assert!(!is_new_song_line("xns}"));
        assert!(is_new_song_line("{ns}"));
        assert!(is_new_song_line("{ New_Song : tag }"));
    }

    fn segment_texts(input: &str) -> Vec<&str> {
        split_at_new_song(input).iter().map(|s| s.text).collect()
    }

    #[test]
    fn split_at_new_song_keeps_crlf_line_endings_with_their_line() {
        assert_eq!(segment_texts("a\r\n{ns}\r\nb"), vec!["a\r\n", "b"]);
    }

    #[test]
    fn split_at_new_song_handles_bare_cr_line_endings() {
        assert_eq!(segment_texts("a\r{ns}\rb"), vec!["a\r", "b"]);
    }

    #[test]
    fn split_at_new_song_handles_a_trailing_bare_cr() {
        assert_eq!(segment_texts("a\r"), vec!["a\r"]);
        assert_eq!(segment_texts("a\r{ns}\r"), vec!["a\r", ""]);
    }

    #[test]
    fn when_a_later_song_has_an_error_its_line_is_counted_from_the_start_of_the_input() {
        let input = "{title: A}\n[C]a\n{ns}\n{title: B}\n\n{title: bad";
        let error = parse_multi(input).unwrap_err();
        assert_eq!(error.span.start.line, 6);
        let lenient = parse_multi_lenient(input);
        assert_eq!(lenient.results[1].errors[0].span.start.line, 6);
    }

    #[test]
    fn split_at_new_song_counts_lines_as_the_lexer_does() {
        let lines: Vec<usize> = split_at_new_song("a\r\n{ns}\nb\r{ns}\rc")
            .iter()
            .map(|s| s.first_line)
            .collect();
        assert_eq!(lines, vec![1, 3, 3]);
    }

    // -- Metadata directives -------------------------------------------------

    #[test]
    fn sort_and_descriptive_metadata_directives_populate_their_fields() {
        let song = parse(
            "{sorttitle: Sort T}\n{sortartist: Sort A}\n{arranger: Arr}\n\
             {copyright: (c) 2026}\n{duration: 3:45}\n{tag: folk}",
        )
        .unwrap();
        let m = &song.metadata;
        assert_eq!(m.sort_title.as_deref(), Some("Sort T"));
        assert_eq!(m.sort_artist.as_deref(), Some("Sort A"));
        assert_eq!(m.arrangers, vec!["Arr".to_string()]);
        assert_eq!(m.copyright.as_deref(), Some("(c) 2026"));
        assert_eq!(m.duration.as_deref(), Some("3:45"));
        assert_eq!(m.tags, vec!["folk".to_string()]);
    }

    #[test]
    fn meta_directive_populates_sort_and_descriptive_fields_by_key() {
        let song = parse(
            "{meta: sorttitle Sort T}\n{meta: sortartist Sort A}\n{meta: arranger Arr}\n\
             {meta: copyright (c) 2026}\n{meta: duration 3:45}\n{meta: tag folk}",
        )
        .unwrap();
        let m = &song.metadata;
        assert_eq!(m.sort_title.as_deref(), Some("Sort T"));
        assert_eq!(m.sort_artist.as_deref(), Some("Sort A"));
        assert_eq!(m.arrangers, vec!["Arr".to_string()]);
        assert_eq!(m.copyright.as_deref(), Some("(c) 2026"));
        assert_eq!(m.duration.as_deref(), Some("3:45"));
        assert_eq!(m.tags, vec!["folk".to_string()]);
        assert!(m.custom.is_empty(), "custom was {:?}", m.custom);
    }

    #[test]
    fn highlight_directive_becomes_a_highlight_comment() {
        let song = parse("{highlight: Look}").unwrap();
        assert_eq!(
            song.lines,
            vec![Line::Comment(CommentStyle::Highlight, "Look".to_string())]
        );
    }

    // -- Verbatim sections ---------------------------------------------------

    #[test]
    fn ly_svg_and_musicxml_sections_keep_their_content_verbatim() {
        for (start, end) in [
            ("start_of_ly", "end_of_ly"),
            ("start_of_svg", "end_of_svg"),
            ("start_of_musicxml", "end_of_musicxml"),
        ] {
            let song = parse(&format!("{{{start}}}\n[Am] {{x}}\n{{{end}}}\n[C]go")).unwrap();
            let Line::Lyrics(inner) = &song.lines[1] else {
                panic!("{start}: expected verbatim lyrics, got {:?}", song.lines[1]);
            };
            assert_eq!(inner.segments.len(), 1, "{start}");
            assert!(inner.segments[0].chord.is_none(), "{start}");
            assert_eq!(inner.segments[0].text, "[Am] {x}", "{start}");
            // After the end directive, chords parse normally again.
            let Line::Lyrics(after) = &song.lines[3] else {
                panic!("{start}: expected lyrics after {end}");
            };
            assert!(after.segments[0].chord.is_some(), "{start}");
        }
    }

    // -- Image attribute parsing ---------------------------------------------

    #[test]
    fn quoted_value_followed_directly_by_a_key_does_not_leak_the_quote() {
        let pairs = split_key_value_pairs(r#"title="a b"width=100"#);
        assert_eq!(
            pairs,
            vec![
                ("title".to_string(), "a b".to_string()),
                ("width".to_string(), "100".to_string()),
            ]
        );
    }

    #[test]
    fn key_value_pairs_ignore_tokens_without_an_equals_sign() {
        let pairs = split_key_value_pairs("  junk  src=a.png  tail ");
        assert_eq!(pairs, vec![("src".to_string(), "a.png".to_string())]);
    }
}
