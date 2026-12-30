//! State machines shared by every renderer's line-by-line song walk.
//!
//! The text, HTML and PDF renderers each walk [`Song::lines`] top to bottom
//! and have to agree on four pieces of bookkeeping that are not about the
//! output format at all:
//!
//! - how the capo, the CLI offset and the in-file transpose (the
//!   `{+config.settings.transpose}` delta plus the stacked `{transpose}`
//!   directives)
//!   compose into one displayed offset and accidental spelling
//!   ([`SongTranspose`], [`Transposition`]);
//! - which lines make up the most recent chorus and how many times it may
//!   be recalled ([`ChorusTracker`]);
//! - how the body of an unsupported notation block is skipped
//!   ([`NotationSkip`]);
//! - how a recalled chorus body is replayed ([`replay_chorus_body`]).
//!
//! [`transpose_walk`] applies the same rules to the AST itself, for
//! consumers that do not walk the song line by line.
//!
//! Keeping them here means a change to any of these rules lands in one
//! place and every renderer picks it up together.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use crate::ast::{
    CapoValidation, Chord, CommentStyle, Directive, DirectiveKind, Line, LyricsLine, Metadata, Song,
};
use crate::chord::Accidental;
use crate::config::Config;
use crate::formatting::BodySection;
use crate::grid::transpose_grid_row;
use crate::notation::NotationKind;
use crate::render_result::push_warning;
use crate::token::Position;
use crate::transpose::{
    canonical_key_for_display, canonical_transposed_key_with_style, combine_transpose,
    effective_transpose, transpose_chord_with_style, transpose_line_with_style,
    transposed_key_prefers_flat,
};
use crate::warning::{Warning, WarningKind};

/// Maximum number of `{chorus}` recall directives rendered per song.
///
/// Prevents output amplification from inputs with a very large number of
/// `{chorus}` lines.
pub const MAX_CHORUS_RECALLS: usize = 1000;

/// The accidentals a `{transpose}` value asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransposeSpelling {
    /// `s`, `#` or `♯`.
    Sharp,
    /// `f`, `b` or `♭`.
    Flat,
    /// `k`: the transposed key decides, overriding an outer suffix.
    Key,
}

/// A parsed `{transpose}` value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransposeValue {
    /// Semitones to move, up when positive.
    pub semitones: i32,
    /// The value's suffix, or `None` when it has none.
    pub spelling: Option<TransposeSpelling>,
}

/// Parse a `{transpose}` value: a signed number of semitones, optionally
/// followed by a letter that picks the accidentals.
///
/// `s`, `#` and `♯` ask for sharps; `f`, `b` and `♭` for flats; `k` for the
/// spelling of the transposed key. Returns `None` for anything else.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::song_walk::{TransposeSpelling, parse_transpose_value};
///
/// let value = parse_transpose_value("-2f").unwrap();
/// assert_eq!(value.semitones, -2);
/// assert_eq!(value.spelling, Some(TransposeSpelling::Flat));
/// assert_eq!(parse_transpose_value("up"), None);
/// ```
#[must_use]
pub fn parse_transpose_value(raw: &str) -> Option<TransposeValue> {
    let raw = raw.trim();
    let (number, spelling) = match raw.char_indices().next_back()? {
        (at, 's' | '#' | '♯') => (&raw[..at], Some(TransposeSpelling::Sharp)),
        (at, 'f' | 'b' | '♭') => (&raw[..at], Some(TransposeSpelling::Flat)),
        (at, 'k') => (&raw[..at], Some(TransposeSpelling::Key)),
        _ => (raw, None),
    };
    Some(TransposeValue {
        semitones: number.parse().ok()?,
        spelling,
    })
}

#[derive(Clone, Copy, Debug, Default)]
struct StackLevel {
    semitones: i32,
    spelling: Option<TransposeSpelling>,
}

/// The in-file transposition that `{transpose}` directives build up.
///
/// A directive with a value adds its semitones to the transposition in force.
/// A suffix replaces the outer one, and a value without a suffix keeps it.
/// A directive without a value goes back to the transposition in force before
/// the latest directive that still applies.
///
/// # Examples
///
/// ```
/// use chordsketch_chordpro::internal::song_walk::{TransposeStack, parse_transpose_value};
///
/// let mut stack = TransposeStack::default();
/// stack.push(parse_transpose_value("2").unwrap());
/// stack.push(parse_transpose_value("3").unwrap());
/// assert_eq!(stack.semitones(), 5);
/// stack.pop();
/// assert_eq!(stack.semitones(), 2);
/// ```
#[derive(Clone, Debug, Default)]
pub struct TransposeStack {
    current: StackLevel,
    previous: Vec<StackLevel>,
}

impl TransposeStack {
    /// Apply a `{transpose}` value on top of the transposition in force.
    ///
    /// A value of `0` without a suffix changes nothing and is not stacked,
    /// as in the Perl reference implementation.
    pub fn push(&mut self, value: TransposeValue) {
        if value.semitones == 0 && value.spelling.is_none() {
            return;
        }
        self.previous.push(self.current);
        self.current = StackLevel {
            semitones: self.current.semitones.saturating_add(value.semitones),
            spelling: value.spelling.or(self.current.spelling),
        };
    }

    /// Cancel the latest value, as a `{transpose}` without one does.
    pub fn pop(&mut self) {
        self.current = self.previous.pop().unwrap_or_default();
    }

    /// Semitones in force.
    #[must_use]
    pub fn semitones(&self) -> i32 {
        self.current.semitones
    }

    /// The accidentals forced by a suffix, or `None` when the key decides.
    #[must_use]
    pub fn forced_accidental(&self) -> Option<Accidental> {
        match self.current.spelling? {
            TransposeSpelling::Sharp => Some(Accidental::Sharp),
            TransposeSpelling::Flat => Some(Accidental::Flat),
            TransposeSpelling::Key => None,
        }
    }
}

/// How chord names and keys are rewritten at one position of a song.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transposition {
    offset: i8,
    forced: bool,
    prefer_flat: bool,
}

impl Transposition {
    /// Semitones the chords at this position are moved by.
    #[must_use]
    pub fn offset(&self) -> i8 {
        self.offset
    }

    /// Whether chords keep their authored spelling: nothing moves and no
    /// spelling is forced.
    #[must_use]
    pub fn is_identity(&self) -> bool {
        self.offset == 0 && !self.forced
    }

    /// `chord` as it is displayed at this position.
    #[must_use]
    pub fn chord<'a>(&self, chord: &'a Chord) -> Cow<'a, Chord> {
        if self.is_identity() {
            Cow::Borrowed(chord)
        } else {
            Cow::Owned(transpose_chord_with_style(
                chord,
                self.offset,
                self.prefer_flat,
            ))
        }
    }

    /// The `{key}` value `authored` as it is displayed at this position, or
    /// `None` when it is not a key.
    #[must_use]
    pub fn key(&self, authored: &str) -> Option<String> {
        if self.forced {
            canonical_transposed_key_with_style(Some(authored), self.offset, self.prefer_flat)
        } else {
            canonical_key_for_display(Some(authored), self.offset, self.prefer_flat)
        }
    }

    /// `row`, the text of a line inside a grid, with its chords as they are
    /// displayed at this position.
    #[must_use]
    pub fn grid_row(&self, row: &str) -> String {
        if self.is_identity() {
            row.to_string()
        } else {
            transpose_grid_row(row, self.offset, self.prefer_flat)
        }
    }

    /// `line` with its chords and transposable chord definitions rewritten.
    fn line(&self, line: &Line, in_grid: bool) -> Line {
        if self.is_identity() {
            line.clone()
        } else {
            transpose_line_with_style(line, self.offset, self.prefer_flat, in_grid)
        }
    }

    /// The lines of a chorus body as a recall at this position displays them.
    fn recalled_lines(&self, body: &[Line]) -> Vec<Line> {
        let mut section = BodySection::default();
        body.iter()
            .map(|line| {
                let in_grid = section.is_grid();
                if let Line::Directive(directive) = line {
                    section.apply(&directive.kind);
                }
                self.line(line, in_grid)
            })
            .collect()
    }
}

/// `cli_transpose` plus the configured `settings.transpose`.
fn add_config_transpose(config: &Config, cli_transpose: i8, warnings: &mut Vec<Warning>) -> i8 {
    let raw = config
        .get_path("settings.transpose")
        .as_f64()
        .unwrap_or(0.0);
    let clamped = raw.clamp(f64::from(i8::MIN), f64::from(i8::MAX));
    let configured = clamped as i8;
    if clamped != raw {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::TransposeClamped,
                format!(
                    "settings.transpose value {raw} is out of i8 range, clamped to {configured}"
                ),
            ),
        );
    }
    let combined = combine_transpose(configured, cli_transpose);
    if combined.saturated {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::TransposeClamped,
                format!(
                    "transpose offset {configured} + {cli_transpose} exceeds i8 range, clamped to {}",
                    combined.offset
                ),
            ),
        );
    }
    combined.offset
}

/// The displayed transpose offset of a song, tracked as the walk meets
/// `{transpose}` directives.
///
/// The offset is `file + cli - capo`. `file` is the in-file
/// `{+config.settings.transpose}` delta plus the semitones of the
/// [`TransposeStack`], whose suffix, if any, picks the accidentals.
#[derive(Clone, Debug)]
pub struct SongTranspose {
    cli_transpose: i8,
    song_capo: u8,
    config_transpose: i8,
    stack: TransposeStack,
    offset: i8,
}

impl SongTranspose {
    /// Compute the offset in force at the top of `song`.
    ///
    /// `config` is the configuration the caller passed in, before the song's
    /// `{+config.*}` overrides: its `settings.transpose` is added to
    /// `cli_transpose`, and both stay in force across `{transpose}`
    /// directives.
    ///
    /// An offset that does not fit in `i8` is clamped and reported through
    /// `warnings`.
    pub fn new(
        song: &Song,
        config: &Config,
        cli_transpose: i8,
        warnings: &mut Vec<Warning>,
    ) -> Self {
        let cli_transpose = add_config_transpose(config, cli_transpose, warnings);
        let song_transpose_delta = Config::song_transpose_delta(&song.config_overrides());
        let song_capo = match song.metadata.capo_validated() {
            CapoValidation::Valid(n) => n,
            _ => 0,
        };
        let top = effective_transpose(cli_transpose, song_transpose_delta, song_capo);
        if top.saturated {
            push_warning(
                warnings,
                Warning::new(
                    WarningKind::TransposeClamped,
                    format!(
                        "transpose offset {cli_transpose} + {song_transpose_delta} - capo \
                         {song_capo} exceeds i8 range, clamped to {}",
                        top.offset
                    ),
                ),
            );
        }
        Self {
            cli_transpose,
            song_capo,
            config_transpose: song_transpose_delta,
            stack: TransposeStack::default(),
            offset: top.offset,
        }
    }

    /// The offset to apply to chords at the current position.
    #[must_use]
    pub fn offset(&self) -> i8 {
        self.offset
    }

    /// The offset and spelling in force at the current position.
    ///
    /// Without a forced spelling, the key in `metadata` decides between
    /// sharps and flats.
    #[must_use]
    pub fn at(&self, metadata: &Metadata) -> Transposition {
        let spelling = self.stack.forced_accidental();
        let prefer_flat = match spelling {
            Some(spelling) => spelling == Accidental::Flat,
            None => transposed_key_prefers_flat(metadata, self.offset),
        };
        Transposition {
            offset: self.offset,
            forced: spelling.is_some(),
            prefer_flat,
        }
    }

    /// Apply a `{transpose}` directive to the [`TransposeStack`].
    ///
    /// The value is read by [`parse_transpose_value`]; a missing or empty one
    /// cancels the latest value. A value that cannot be read, or whose number
    /// does not fit in `i8`, is reported and changes nothing.
    pub fn apply_directive(&mut self, directive: &Directive, warnings: &mut Vec<Warning>) {
        match directive.value.as_deref() {
            None | Some("") => self.stack.pop(),
            Some(raw) => {
                match parse_transpose_value(raw).filter(|v| i8::try_from(v.semitones).is_ok()) {
                    Some(parsed) => self.stack.push(parsed),
                    None => {
                        push_warning(
                            warnings,
                            Warning::new(
                                WarningKind::InvalidTranspose,
                                format!(
                                    "{{transpose}} value {raw:?} is not a number from -128 to \
                                     127 with an optional s or f, ignored"
                                ),
                            )
                            .at(directive.position),
                        );
                        return;
                    }
                }
            }
        }
        let semitones = self.stack.semitones();
        let stacked = i64::from(self.config_transpose) + i64::from(semitones);
        let file_offset = stacked.clamp(i64::from(i8::MIN), i64::from(i8::MAX)) as i8;
        let cli_transpose = self.cli_transpose;
        let combined = effective_transpose(file_offset, cli_transpose, self.song_capo);
        if combined.saturated || i64::from(file_offset) != stacked {
            push_warning(
                warnings,
                Warning::new(
                    WarningKind::TransposeClamped,
                    format!(
                        "transpose offset {stacked} + {cli_transpose} - capo {} exceeds i8 \
                         range, clamped to {}",
                        self.song_capo, combined.offset
                    ),
                )
                .at(directive.position),
            );
        }
        self.offset = combined.offset;
    }
}

/// A song with the chords at every position already transposed, as
/// [`transpose_walk`] returns it.
#[derive(Clone, Debug)]
pub struct TransposedSong {
    /// The song with each line's chords and transposable chord definitions
    /// rewritten for its position. Metadata is left as authored.
    pub song: Song,
    /// For each `{key}` directive whose displayed key differs from the
    /// authored one, the displayed key, by index into `song.lines`.
    pub sounding_keys: BTreeMap<usize, String>,
    /// For each `{chorus}` recall whose chorus sounds different from the
    /// definition, the chorus body as recalled, by index into `song.lines`.
    pub chorus_recalls: BTreeMap<usize, ChorusRecall>,
}

/// The body of a chorus as one `{chorus}` directive recalls it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChorusRecall {
    /// Index into the song's lines of the first line of the chorus body.
    pub start: usize,
    /// Every line between `{start_of_chorus}` and `{end_of_chorus}`,
    /// transposed for the position of the recall.
    pub lines: Vec<Line>,
    /// Like [`TransposedSong::sounding_keys`], for the `{key}` directives in
    /// the recalled body, by index into `lines`.
    pub sounding_keys: BTreeMap<usize, String>,
}

impl TransposedSong {
    /// The chord names the song displays, recalled choruses included, in
    /// order of first appearance.
    #[must_use]
    pub fn used_chord_names(&self) -> Vec<String> {
        let mut seen = HashSet::new();
        let mut names = Vec::new();
        for (index, line) in self.song.lines.iter().enumerate() {
            let shown = match self.chorus_recalls.get(&index) {
                Some(recall) => recall.lines.as_slice(),
                None => std::slice::from_ref(line),
            };
            let chords = shown
                .iter()
                .filter_map(|line| match line {
                    Line::Lyrics(lyrics) => Some(&lyrics.segments),
                    _ => None,
                })
                .flatten()
                .filter_map(|segment| segment.chord.as_ref())
                .filter(|chord| !chord.is_annotation());
            for chord in chords {
                if seen.insert(chord.name.as_str()) {
                    names.push(chord.name.clone());
                }
            }
        }
        names
    }
}

/// Walk `song` as the renderers do and return it with every position
/// transposed, starting from `transpose` as [`SongTranspose::new`] built it
/// for the top of the song and following each `{transpose}` directive.
///
/// Offsets that do not fit in `i8` and unreadable `{transpose}` values are
/// reported through `warnings`.
#[must_use]
pub fn transpose_walk(
    song: &Song,
    mut transpose: SongTranspose,
    warnings: &mut Vec<Warning>,
) -> TransposedSong {
    let mut lines = Vec::with_capacity(song.lines.len());
    let mut sounding_keys = BTreeMap::new();
    let mut chorus_recalls = BTreeMap::new();
    let mut open_chorus = None;
    let mut chorus_body = 0..0;
    let mut recalls = 0;
    let mut section = BodySection::default();

    for (index, line) in song.lines.iter().enumerate() {
        let current = transpose.at(&song.metadata);
        let in_grid = section.is_grid();
        if let Line::Directive(directive) = line {
            section.apply(&directive.kind);
            match directive.kind {
                DirectiveKind::Transpose => {
                    transpose.apply_directive(directive, warnings);
                }
                DirectiveKind::Key => {
                    if let Some(sounding) = sounding_key(current, line) {
                        sounding_keys.insert(index, sounding);
                    }
                }
                DirectiveKind::StartOfChorus => open_chorus = Some(index + 1),
                DirectiveKind::EndOfChorus => {
                    if let Some(start) = open_chorus.take() {
                        chorus_body = start..index;
                    }
                }
                DirectiveKind::Chorus if recalls < MAX_CHORUS_RECALLS => {
                    recalls += 1;
                    let body = &song.lines[chorus_body.clone()];
                    let recalled = current.recalled_lines(body);
                    let recalled_keys: BTreeMap<usize, String> = body
                        .iter()
                        .enumerate()
                        .filter_map(|(i, l)| Some((i, sounding_key(current, l)?)))
                        .collect();
                    let defined_keys = sounding_keys
                        .range(chorus_body.clone())
                        .map(|(i, key)| (i - chorus_body.start, key));
                    if recalled != lines[chorus_body.clone()]
                        || !recalled_keys.iter().map(|(i, k)| (*i, k)).eq(defined_keys)
                    {
                        chorus_recalls.insert(
                            index,
                            ChorusRecall {
                                start: chorus_body.start,
                                lines: recalled,
                                sounding_keys: recalled_keys,
                            },
                        );
                    }
                }
                _ => {}
            }
        }
        lines.push(current.line(line, in_grid));
    }

    TransposedSong {
        song: Song {
            metadata: song.metadata.clone(),
            lines,
        },
        sounding_keys,
        chorus_recalls,
    }
}

fn sounding_key(at: Transposition, line: &Line) -> Option<String> {
    let Line::Directive(directive) = line else {
        return None;
    };
    if directive.kind != DirectiveKind::Key || at.is_identity() {
        return None;
    }
    let authored = directive.value.as_deref()?.trim();
    at.key(authored).filter(|sounding| sounding != authored)
}

/// Records the lines of the most recent `{start_of_chorus}` section and
/// meters `{chorus}` recalls against [`MAX_CHORUS_RECALLS`].
///
/// The body is stored as AST lines so a recall re-renders it with the
/// transpose offset in force at the recall, not the one at the definition.
#[derive(Debug, Default)]
pub struct ChorusTracker {
    body: Vec<Line>,
    collecting: Option<Vec<Line>>,
    recall_count: usize,
}

impl ChorusTracker {
    /// Start collecting a new chorus body (`{start_of_chorus}`).
    pub fn start(&mut self) {
        self.collecting = Some(Vec::new());
    }

    /// Finish the chorus being collected (`{end_of_chorus}`). The collected
    /// lines replace the previously stored body. Does nothing when no chorus
    /// is open.
    pub fn end(&mut self) {
        if let Some(buf) = self.collecting.take() {
            self.body = buf;
        }
    }

    /// Append `line` to the chorus being collected. Does nothing outside a
    /// chorus.
    pub fn record(&mut self, line: &Line) {
        if let Some(buf) = self.collecting.as_mut() {
            buf.push(line.clone());
        }
    }

    /// Account for one `{chorus}` recall.
    ///
    /// Returns `true` when the recall should be rendered. Once
    /// [`MAX_CHORUS_RECALLS`] recalls have been rendered the next call pushes
    /// a single warning and every call from then on returns `false`.
    pub fn try_recall(&mut self, position: Option<Position>, warnings: &mut Vec<Warning>) -> bool {
        if self.recall_count < MAX_CHORUS_RECALLS {
            self.recall_count += 1;
            true
        } else {
            if self.recall_count == MAX_CHORUS_RECALLS {
                push_warning(
                    warnings,
                    Warning::new(
                        WarningKind::ChorusRecallLimit,
                        format!(
                            "chorus recall limit ({MAX_CHORUS_RECALLS}) reached, \
                             further recalls suppressed"
                        ),
                    )
                    .at(position),
                );
                self.recall_count += 1;
            }
            false
        }
    }

    /// The lines of the most recently completed chorus.
    #[must_use]
    pub fn body(&self) -> &[Line] {
        &self.body
    }
}

/// Skips the body of a notation block (`{start_of_abc}` … `{end_of_abc}` and
/// friends) that a renderer cannot draw.
#[derive(Clone, Copy, Debug, Default)]
pub struct NotationSkip {
    open: Option<NotationKind>,
}

impl NotationSkip {
    /// Enter the notation block `kind`: push the "not supported" warning for
    /// `renderer` (e.g. `"PDF"`) and return the placeholder line to emit in
    /// place of the body. Every following line is discarded by
    /// [`consume`](Self::consume) until the matching end directive.
    pub fn begin(
        &mut self,
        kind: NotationKind,
        renderer: &str,
        position: Option<Position>,
        warnings: &mut Vec<Warning>,
    ) -> String {
        let label = kind.label();
        let tag = kind.tag();
        push_warning(
            warnings,
            Warning::new(
                WarningKind::UnsupportedNotation,
                format!(
                    "{renderer} renderer does not support {label} blocks; body of the \
                     `{{start_of_{tag}}} … {{end_of_{tag}}}` section has been \
                     omitted. Use the HTML renderer for full {label} support.",
                ),
            )
            .at(position),
        );
        self.open = Some(kind);
        format!("[{label} block omitted — use the HTML renderer to view it]")
    }

    /// Returns `true` when `line` is inside a skipped block and must not be
    /// rendered. The matching end directive closes the block and is itself
    /// consumed.
    pub fn consume(&mut self, line: &Line) -> bool {
        let Some(kind) = self.open else {
            return false;
        };
        if let Line::Directive(d) = line
            && kind.is_end_directive(&d.kind)
        {
            self.open = None;
        }
        true
    }
}

/// Where a recalled chorus body is drawn. The walk over the body is the
/// same for every renderer; only these four leaves differ.
pub trait ChorusReplay {
    /// A lyrics line (with or without chords).
    fn lyrics(&mut self, line: &LyricsLine);
    /// A comment line.
    fn comment(&mut self, style: CommentStyle, text: &str);
    /// A blank line.
    fn empty(&mut self);
    /// Any directive that is not metadata (metadata is shown by the header,
    /// not replayed).
    fn directive(&mut self, directive: &Directive);
}

/// Replay `body` into `sink`, skipping metadata directives.
pub fn replay_chorus_body<R: ChorusReplay>(body: &[Line], sink: &mut R) {
    for line in body {
        match line {
            Line::Lyrics(lyrics) => sink.lyrics(lyrics),
            Line::Comment(style, text) => sink.comment(*style, text),
            Line::SourceComment(_) => {}
            Line::Empty => sink.empty(),
            Line::Directive(d) if !d.kind.is_metadata() => sink.directive(d),
            Line::Directive(_) => {}
        }
    }
}

/// Warns about every verbatim or notation section that has no end directive.
///
/// Returns the indexes in [`Song::lines`] of the start directives a renderer
/// must pass over: those of unclosed notation blocks, whose following lines
/// are not notation source.
pub fn unclosed_sections(song: &Song, warnings: &mut Vec<Warning>) -> BTreeSet<usize> {
    let mut ended = Vec::new();
    let mut unclosed = Vec::new();
    for (index, line) in song.lines.iter().enumerate().rev() {
        let Line::Directive(directive) = line else {
            continue;
        };
        let end = match directive.kind {
            DirectiveKind::StartOfTab => DirectiveKind::EndOfTab,
            DirectiveKind::StartOfGrid => DirectiveKind::EndOfGrid,
            DirectiveKind::StartOfTextblock => DirectiveKind::EndOfTextblock,
            DirectiveKind::StartOfAbc => DirectiveKind::EndOfAbc,
            DirectiveKind::StartOfLy => DirectiveKind::EndOfLy,
            DirectiveKind::StartOfSvg => DirectiveKind::EndOfSvg,
            DirectiveKind::StartOfMusicxml => DirectiveKind::EndOfMusicxml,
            _ => {
                ended.push(&directive.kind);
                continue;
            }
        };
        // Each end directive closes the nearest start before it.
        match ended.iter().position(|kind| **kind == end) {
            Some(found) => {
                ended.swap_remove(found);
            }
            None => unclosed.push((index, directive)),
        }
    }
    for (_, directive) in unclosed.iter().rev() {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::UnclosedSection,
                format!(
                    "{{{}}} has no matching end directive",
                    directive.kind.canonical_name()
                ),
            )
            .at(directive.position),
        );
    }
    unclosed
        .into_iter()
        .filter(|(_, directive)| NotationKind::from_start_directive(&directive.kind).is_some())
        .map(|(index, _)| index)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    fn song(src: &str) -> Song {
        parse(src).expect("test input parses")
    }

    fn transpose_to(value: Option<&str>) -> Directive {
        match value {
            Some(value) => Directive::with_value("transpose", value),
            None => Directive::name_only("transpose"),
        }
    }

    fn walk(s: &Song, warnings: &mut Vec<Warning>) -> TransposedSong {
        let top = SongTranspose::new(s, &Config::empty(), 0, &mut Vec::new());
        transpose_walk(s, top, warnings)
    }

    #[test]
    fn song_transpose_new_composes_cli_offset_and_capo_when_capo_is_set() {
        let s = song("{capo: 2}\n[C]La");
        let mut warnings = Vec::new();
        let t = SongTranspose::new(&s, &Config::empty(), 5, &mut warnings);
        assert_eq!(t.offset(), 3, "5 - capo 2");
        assert!(warnings.is_empty());
    }

    #[test]
    fn song_transpose_new_warns_and_clamps_when_the_sum_overflows_i8() {
        let s = song("{+config.settings.transpose: 100}\n[C]La");
        let mut warnings = Vec::new();
        let t = SongTranspose::new(&s, &Config::empty(), 100, &mut warnings);
        assert_eq!(t.offset(), i8::MAX);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].message.contains("exceeds i8 range"),
            "{warnings:?}"
        );
    }

    #[test]
    fn apply_directive_combines_with_cli_and_capo() {
        let s = song("{capo: 1}\n[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 2, &mut warnings);
        t.apply_directive(&transpose_to(Some("4")), &mut warnings);
        assert_eq!(t.offset(), 5, "4 + cli 2 - capo 1");
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert_eq!(t.offset(), 1, "a missing value cancels the only directive");
        t.apply_directive(&transpose_to(Some("")), &mut warnings);
        assert_eq!(t.offset(), 1);
        assert!(warnings.is_empty());
    }

    #[test]
    fn apply_directive_warns_and_changes_nothing_when_the_value_is_not_an_i8() {
        let s = song("[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 3, &mut warnings);
        t.apply_directive(&transpose_to(Some("up")), &mut warnings);
        assert_eq!(t.offset(), 3);
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0]
                .message
                .contains("is not a number from -128 to 127"),
            "{warnings:?}"
        );
    }

    #[test]
    fn parse_transpose_value_reads_the_spelling_suffix() {
        use TransposeSpelling::{Flat, Key, Sharp};
        for (raw, semitones, spelling) in [
            ("3", 3, None),
            ("+3", 3, None),
            (" -2 ", -2, None),
            ("3k", 3, Some(Key)),
            ("3s", 3, Some(Sharp)),
            ("3#", 3, Some(Sharp)),
            ("3♯", 3, Some(Sharp)),
            ("3f", 3, Some(Flat)),
            ("-2b", -2, Some(Flat)),
            ("0♭", 0, Some(Flat)),
        ] {
            assert_eq!(
                parse_transpose_value(raw),
                Some(TransposeValue {
                    semitones,
                    spelling
                }),
                "{raw:?}"
            );
        }
        for raw in ["", "f", "s", "up", "3x", "3sf", "3 f", "F3"] {
            assert_eq!(parse_transpose_value(raw), None, "{raw:?}");
        }
    }

    #[test]
    fn apply_directive_stacks_values_and_keeps_the_outer_suffix_until_replaced() {
        let s = song("{key: C}\n[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 0, &mut warnings);
        let c = Chord::new("C");
        let name = |t: &SongTranspose| t.at(&s.metadata).chord(&c).display_name().to_string();
        t.apply_directive(&transpose_to(Some("1f")), &mut warnings);
        assert_eq!(name(&t), "Db");
        t.apply_directive(&transpose_to(Some("2")), &mut warnings);
        assert_eq!(name(&t), "Eb", "no suffix: the outer one stays");
        t.apply_directive(&transpose_to(Some("3s")), &mut warnings);
        assert_eq!(name(&t), "F#", "a suffix replaces the outer one");
        t.apply_directive(&transpose_to(Some("2k")), &mut warnings);
        assert_eq!(name(&t), "Ab", "k: the key decides again");
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert_eq!(name(&t), "F#");
        t.apply_directive(&transpose_to(None), &mut warnings);
        t.apply_directive(&transpose_to(None), &mut warnings);
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert!(t.at(&s.metadata).is_identity());
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert!(t.at(&s.metadata).is_identity(), "nothing left to cancel");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn apply_directive_does_not_stack_a_zero_without_a_suffix() {
        let s = song("[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 0, &mut warnings);
        t.apply_directive(&transpose_to(Some("5")), &mut warnings);
        t.apply_directive(&transpose_to(Some("0")), &mut warnings);
        assert_eq!(t.offset(), 5);
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert_eq!(t.offset(), 0);
    }

    #[test]
    fn apply_directive_clamps_and_warns_when_the_stacked_offset_leaves_i8() {
        let s = song("[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 0, &mut warnings);
        t.apply_directive(&transpose_to(Some("100")), &mut warnings);
        t.apply_directive(&transpose_to(Some("100")), &mut warnings);
        assert_eq!(t.offset(), i8::MAX);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
    }

    #[test]
    fn a_forced_spelling_rewrites_chords_and_keys_even_when_nothing_moves() {
        let s = song("{capo: 2}\n[G#]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 0, &mut warnings);
        t.apply_directive(&transpose_to(Some("2f")), &mut warnings);
        let at = t.at(&s.metadata);
        assert_eq!(at.offset(), 0);
        assert_eq!(at.chord(&Chord::new("G#")).display_name(), "Ab");
        assert_eq!(at.key("F#m").as_deref(), Some("Gb minor"));
    }

    fn chord_names(lines: &[Line]) -> Vec<String> {
        lines
            .iter()
            .filter_map(|l| match l {
                Line::Lyrics(l) => Some(&l.segments),
                _ => None,
            })
            .flatten()
            .filter_map(|s| s.chord.as_ref().map(|c| c.name.clone()))
            .collect()
    }

    #[test]
    fn transpose_walk_applies_each_directive_from_its_position() {
        let s = song("[C]a\n{transpose: 3f}\n[C]b\n{transpose: 3s}\n[C]c\n{transpose}\n[C]d");
        let mut warnings = Vec::new();
        let walked = walk(&s, &mut warnings);
        assert_eq!(chord_names(&walked.song.lines), ["C", "Eb", "F#", "Eb"]);
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn transpose_walk_recalls_a_chorus_with_the_transposition_at_the_recall() {
        let s =
            song("{start_of_chorus}\n[C]a\n{end_of_chorus}\n{chorus}\n{transpose: 3f}\n{chorus}");
        let walked = walk(&s, &mut Vec::new());
        assert_eq!(
            walked.chorus_recalls.keys().collect::<Vec<_>>(),
            [&5],
            "the recall before the modulation sounds like the definition"
        );
        let recall = &walked.chorus_recalls[&5];
        assert_eq!(recall.start, 1);
        assert_eq!(chord_names(&recall.lines), ["Eb"]);
        assert_eq!(walked.used_chord_names(), ["C", "Eb"]);
    }

    #[test]
    fn transpose_walk_reports_the_sounding_key_of_each_key_directive() {
        let s = song("{key: C}\n{transpose: 3f}\n{key: C}\n{transpose: 2}\n{key: C}\n{key: H}");
        let walked = walk(&s, &mut Vec::new());
        let keys: Vec<_> = walked
            .sounding_keys
            .iter()
            .map(|(i, k)| (*i, k.as_str()))
            .collect();
        assert_eq!(keys, [(2, "Eb major"), (4, "F major")]);
    }

    #[test]
    fn apply_directive_warns_and_clamps_when_the_sum_overflows_i8() {
        let s = song("[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 100, &mut warnings);
        t.apply_directive(&transpose_to(Some("100")), &mut warnings);
        assert_eq!(t.offset(), i8::MAX);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn chorus_tracker_keeps_the_last_completed_chorus_as_the_body() {
        let first = Line::Empty;
        let second = Line::Comment(CommentStyle::Normal, "x".to_string());
        let mut c = ChorusTracker::default();
        c.record(&first);
        assert!(c.body().is_empty(), "lines outside a chorus are not kept");
        c.start();
        c.record(&first);
        c.end();
        assert_eq!(c.body(), std::slice::from_ref(&first));
        c.start();
        c.record(&second);
        assert_eq!(
            c.body(),
            std::slice::from_ref(&first),
            "a chorus still being collected does not replace the stored body"
        );
        c.end();
        assert_eq!(c.body(), std::slice::from_ref(&second));
    }

    #[test]
    fn chorus_tracker_end_without_start_keeps_the_stored_body() {
        let mut c = ChorusTracker::default();
        c.start();
        c.record(&Line::Empty);
        c.end();
        c.end();
        assert_eq!(c.body(), std::slice::from_ref(&Line::Empty));
    }

    #[test]
    fn try_recall_allows_the_limit_then_warns_once_and_refuses_the_rest() {
        let mut c = ChorusTracker::default();
        let mut warnings = Vec::new();
        for _ in 0..MAX_CHORUS_RECALLS {
            assert!(c.try_recall(None, &mut warnings));
        }
        assert!(warnings.is_empty());
        assert!(!c.try_recall(None, &mut warnings));
        assert!(!c.try_recall(None, &mut warnings));
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0].message.contains("chorus recall limit"),
            "{warnings:?}"
        );
    }

    #[test]
    fn notation_skip_discards_lines_until_the_matching_end_directive() {
        let s = song("{start_of_abc}\nX:1\n{end_of_abc}\n[C]La");
        let mut skip = NotationSkip::default();
        let mut warnings = Vec::new();
        let mut kept = 0;
        for line in &s.lines {
            if let Line::Directive(d) = line
                && let Some(kind) = NotationKind::from_start_directive(&d.kind)
            {
                let placeholder = skip.begin(kind, "Text", None, &mut warnings);
                assert_eq!(
                    placeholder,
                    "[ABC block omitted — use the HTML renderer to view it]"
                );
                continue;
            }
            if !skip.consume(line) {
                kept += 1;
            }
        }
        assert_eq!(kept, 1, "only the lyrics line after the block survives");
        assert_eq!(warnings.len(), 1);
        assert!(
            warnings[0]
                .message
                .starts_with("Text renderer does not support ABC blocks"),
            "{warnings:?}"
        );
    }

    #[test]
    fn notation_skip_passes_every_line_through_when_no_block_is_open() {
        let mut skip = NotationSkip::default();
        assert!(!skip.consume(&Line::Empty));
    }

    #[derive(Default)]
    struct Recorder(Vec<&'static str>);

    impl ChorusReplay for Recorder {
        fn lyrics(&mut self, _: &LyricsLine) {
            self.0.push("lyrics");
        }
        fn comment(&mut self, _: CommentStyle, _: &str) {
            self.0.push("comment");
        }
        fn empty(&mut self) {
            self.0.push("empty");
        }
        fn directive(&mut self, _: &Directive) {
            self.0.push("directive");
        }
    }

    #[test]
    fn replay_chorus_body_skips_metadata_and_dispatches_every_other_line_kind() {
        let s = song("{title: T}\n[C]La\n{comment: c}\n\n{textsize: 20}");
        let mut r = Recorder::default();
        replay_chorus_body(&s.lines, &mut r);
        assert_eq!(r.0, ["lyrics", "comment", "empty", "directive"]);
    }

    #[test]
    fn apply_directive_adds_to_the_config_delta() {
        let s = song("{+config.settings.transpose: 5}\n[C]La");
        let mut warnings = Vec::new();
        let mut t = SongTranspose::new(&s, &Config::empty(), 1, &mut warnings);
        assert_eq!(t.offset(), 6, "cli 1 + config delta 5");
        t.apply_directive(&transpose_to(Some("2")), &mut warnings);
        assert_eq!(t.offset(), 8, "cli 1 + config delta 5 + {{transpose: 2}}");
        t.apply_directive(&transpose_to(None), &mut warnings);
        assert_eq!(t.offset(), 6, "the config delta stays");
    }

    #[test]
    fn chorus_tracker_start_inside_an_open_chorus_discards_the_partial_body() {
        let kept = Line::Empty;
        let dropped = Line::Comment(CommentStyle::Normal, "dropped".to_string());
        let mut c = ChorusTracker::default();
        c.start();
        c.record(&dropped);
        c.start();
        c.record(&kept);
        c.end();
        assert_eq!(c.body(), std::slice::from_ref(&kept));
    }

    #[test]
    fn notation_skip_keeps_skipping_when_another_kinds_end_directive_appears() {
        let s = song("{start_of_abc}\n{end_of_ly}\nX:1\n{end_of_abc}\n[C]La");
        let mut skip = NotationSkip::default();
        let mut warnings = Vec::new();
        let _ = skip.begin(NotationKind::Abc, "Text", None, &mut warnings);
        let consumed: Vec<bool> = s.lines[1..].iter().map(|l| skip.consume(l)).collect();
        assert_eq!(
            consumed,
            [true, true, true, false],
            "{{end_of_ly}} and the body are skipped, {{end_of_abc}} closes the block, the lyrics line is kept"
        );
    }
}
