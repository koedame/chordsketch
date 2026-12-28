//! Plain text renderer for ChordPro documents.
//!
//! This crate converts a parsed ChordPro AST (from `chordsketch-chordpro`) into
//! formatted plain text with chords aligned above their corresponding lyrics.

use chordsketch_chordpro::ast::{CommentStyle, Directive, DirectiveKind, Line, LyricsLine, Song};
use chordsketch_chordpro::config::Config;
use chordsketch_chordpro::internal::chord_diagram::{
    default_diagrams_instrument, resolve_diagrams_instrument,
};
use chordsketch_chordpro::internal::formatting::BodySection;
use chordsketch_chordpro::internal::grid::display_grid_row;
use chordsketch_chordpro::internal::song_info::song_info;
use chordsketch_chordpro::internal::song_walk::{
    ChorusReplay, ChorusTracker, NotationSkip, SongTranspose, displayed_chord_names,
    replay_chorus_body,
};
use chordsketch_chordpro::internal::typography::{tempo_marking_for, unicode_accidentals};
use chordsketch_chordpro::notation::NotationKind;
use chordsketch_chordpro::transpose::{
    canonical_key_for_display, transpose_chord_with_style, transposed_key_prefers_flat,
};
use chordsketch_chordpro::warning::{Warning, WarningKind};
use chordsketch_chordpro::{
    RenderResult,
    internal::render_result::{
        push_warning, validate_ambiguous_chords, validate_capo, validate_keys,
        validate_multiple_capo, validate_strict_key,
    },
};
use unicode_width::UnicodeWidthStr;

/// Maximum number of warnings the renderer will accumulate for a single
/// render pass. Re-exported from the canonical location in
/// `chordsketch-chordpro::render_result` so existing downstream callers can
/// keep importing `chordsketch_render_text::MAX_WARNINGS` unchanged
/// (issue #1874).
pub use chordsketch_chordpro::internal::render_result::MAX_WARNINGS;

/// Render a [`Song`] AST to plain text.
///
/// The output format:
/// - Title and subtitle are rendered as header lines.
/// - `{artist}`, `{composer}`, `{lyricist}`, `{arranger}`, `{capo}`,
///   `{duration}`, `{album}`, `{year}` and `{copyright}` follow them, one
///   `[Label: value]` line each.
/// - Section markers (chorus, verse, bridge, tab) render as labeled headers.
/// - Lyrics with chords produce two lines: chords above, lyrics below.
/// - Lyrics without chords produce a single lyrics line.
/// - Comments are rendered with style markers.
/// - The `{chorus}` directive recalls (re-renders) the most recently defined
///   chorus section. If no chorus has been defined yet, a `[Chorus]` marker
///   is emitted instead.
/// - `{key}`, `{tempo}` and `{time}` are printed where they occur, as
///   `[Key: ...]`, `[Tempo: ...]` and `[Time: ...]`. The key is transposed
///   the same way as the chords, so with `{capo}` it is the key of the chord
///   shapes on the page.
/// - `{tag}`, `{sorttitle}`, `{sortartist}` and custom metadata are not
///   printed.
/// - Empty lines are preserved.
#[must_use]
pub fn render_song(song: &Song) -> String {
    render_song_with_transpose(song, 0, &Config::defaults())
}

/// Render a [`Song`] AST to plain text with an additional CLI transposition offset.
///
/// The `cli_transpose` parameter is added to any in-file `{transpose}` directive
/// values, allowing the CLI `--transpose` flag to combine with in-file directives.
///
/// Warnings are printed to stderr via `eprintln!`. Use
/// [`render_song_with_warnings`] to capture them programmatically.
#[must_use]
pub fn render_song_with_transpose(song: &Song, cli_transpose: i8, config: &Config) -> String {
    let result = render_song_with_warnings(song, cli_transpose, config);
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    result.output
}

/// Render a [`Song`] AST to plain text, returning warnings programmatically.
///
/// This is the structured variant of [`render_song_with_transpose`]. Instead
/// of printing warnings to stderr, they are collected into
/// [`RenderResult::warnings`].
#[must_use = "caller must check warnings in the returned RenderResult"]
pub fn render_song_with_warnings(
    song: &Song,
    cli_transpose: i8,
    config: &Config,
) -> RenderResult<String> {
    let mut warnings = Vec::new();
    let output = render_song_impl(song, cli_transpose, config, &mut warnings);
    RenderResult::with_warnings(output, warnings)
}

/// Internal implementation that renders a song and collects warnings.
fn render_song_impl(
    song: &Song,
    cli_transpose: i8,
    config: &Config,
    warnings: &mut Vec<Warning>,
) -> String {
    // Apply song-level config overrides ({+config.KEY: VALUE} directives).
    // The effective config is used for diagram instrument selection and
    // strict-mode validation (validate_strict_key), consistent with the
    // HTML and PDF renderers.
    let song_overrides = song.config_overrides();
    let song_config;
    let _config = if song_overrides.is_empty() {
        config
    } else {
        song_config = config
            .clone()
            .with_song_overrides(&song_overrides, warnings);
        &song_config
    };
    let mut output = Vec::new();
    // Capo subtracts from the effective transpose so the
    // displayed chord names match the shapes a guitarist holds at fret N.
    let mut transpose = SongTranspose::new(song, config, cli_transpose, warnings);
    let transpose_at_top = transpose;
    // The most recently defined chorus body, re-rendered at recall time so
    // the current transpose offset is applied.
    let mut chorus = ChorusTracker::default();
    let mut section = BodySection::default();

    // #1971: parity with the PDF renderer (#1825). When inside a
    // `{start_of_<tag>} … {end_of_<tag>}` pair for a notation block
    // (ABC, Lilypond, MusicXML, SVG), discard every body line and
    // emit a single structured warning at StartOf. Rendering the raw
    // notation source as plain text (as this renderer did before)
    // was just as unhelpful as in the PDF renderer — readers get a
    // wall of `X:1` / `K:C` / `\relative c' {` with no context.
    let mut notation_skip = NotationSkip::default();

    // Instrument for the auto-inject ASCII diagram block.
    // Set by {diagrams: guitar/ukulele/charango/on}; cleared by {diagrams: off} / {no_diagrams}.
    let default_instrument = default_diagrams_instrument(_config);
    let mut auto_diagrams_instrument: Option<String> = None;

    validate_capo(song, warnings);
    validate_keys(song, warnings);
    validate_multiple_capo(song, warnings);
    validate_ambiguous_chords(song, warnings);
    validate_strict_key(&song.metadata, _config, warnings);
    render_metadata(&song.metadata, &mut output);

    for line in &song.lines {
        // #1971: inside a notation block, discard every line until
        // the matching EndOf directive. Mirrors the PDF renderer's
        // skip-until-end window introduced in #1825/#1968.
        if notation_skip.consume(line) {
            continue;
        }
        match line {
            Line::Lyrics(lyrics_line) => {
                chorus.record(line);
                let prefer_flat = transposed_key_prefers_flat(&song.metadata, transpose.offset());
                if section.is_grid() {
                    render_grid_row(lyrics_line, transpose.offset(), prefer_flat, &mut output);
                } else {
                    render_lyrics(lyrics_line, transpose.offset(), prefer_flat, &mut output);
                }
            }
            Line::Directive(directive) => {
                section.apply(&directive.kind);
                // Metadata directives are already rendered via song.metadata;
                // skip them in the body to avoid duplicate output —
                // except `{key}` / `{tempo}` / `{time}`, which are
                // `[Nx] [Pos]` per spec (`chordpro.org/directives-
                // key/`, `…tempo/`, `…time/`): every declaration
                // applies forward from its position. Emit a positional
                // marker so a reader can see *where* mid-song meta
                // changes happen (Phase B of #2454; sister-site to
                // `crates/render-html/src/lib.rs::render_song_body_into`
                // and `packages/react/src/chordpro-jsx.tsx`).
                if directive.kind.is_metadata() {
                    if let Some(value) = directive
                        .value
                        .as_deref()
                        .map(str::trim)
                        .filter(|v| !v.is_empty())
                    {
                        match directive.kind {
                            DirectiveKind::Key => {
                                // Apply the active transpose offset to the
                                // displayed key so it matches the chord
                                // lines, which are transposed in-place via
                                // `transpose_chord_with_style`. Routes
                                // through `_with_style` so we can pass the
                                // SAME `prefer_flat` the chord lines use —
                                // otherwise a multi-`{key}` song where
                                // `metadata.key` (the last `{key}`) lands
                                // on the sharp side but the directive
                                // being rendered would land on the flat
                                // side would surface `[Key: A♭]` next to
                                // chord lines spelled with `G#` for the
                                // same pitch (see #2522). The helper also
                                // preserves the modal qualifier
                                // (`{key: C dorian}` ↦ `D dorian`) and
                                // the slash-bass (`{key: G/B}` ↦ `A/C#`),
                                // which the simpler `canonical_transposed_key`
                                // drops. Falls back to the authored value
                                // when the directive value doesn't even
                                // start with a note letter. Sister-site to
                                // render-html / render-pdf / the React JSX
                                // walker;
                                // closes #2522. Typeset `Bb` / `F#` with
                                // Unicode accidentals.
                                // Render the canonical key: the
                                // editor accepts lenient spellings
                                // (`G minor`, `Gmin`, …) but the rendered
                                // marker always shows `Gm` / `G` / `C dorian`.
                                // At a non-zero transpose this also applies the
                                // song-wide flat/sharp side. Falls back to the
                                // authored value when it isn't a key (chord
                                // extensions, no note root).
                                let prefer_flat =
                                    transposed_key_prefers_flat(&song.metadata, transpose.offset());
                                let displayed = canonical_key_for_display(
                                    Some(value),
                                    transpose.offset(),
                                    prefer_flat,
                                )
                                .unwrap_or_else(|| value.to_string());
                                output.push(format!("[Key: {}]", unicode_accidentals(&displayed)));
                            }
                            DirectiveKind::Tempo => {
                                // Append the Italian tempo marking
                                // (`Allegro`, `Andante`, …) when the
                                // BPM matches a conventional band.
                                let marking = value
                                    .parse::<f32>()
                                    .ok()
                                    .and_then(tempo_marking_for)
                                    .map(|m| format!(" ({m})"))
                                    .unwrap_or_default();
                                output.push(format!("[Tempo: {value} BPM{marking}]"));
                            }
                            DirectiveKind::Time => {
                                output.push(format!("[Time: {value}]"));
                            }
                            _ => {}
                        }
                    }
                    continue;
                }
                // #1971: handle notation block openers. Route the
                // warning through `push_warning` (participates in the
                // MAX_WARNINGS cap), emit an inline placeholder, and
                // flip the skip window on. The section header still
                // renders so readers see where the block was.
                if let Some(kind) = NotationKind::from_start_directive(&directive.kind) {
                    render_section_header(kind.label(), &directive.label_value(), &mut output);
                    let placeholder =
                        notation_skip.begin(kind, "Text", directive.position, warnings);
                    output.push(placeholder);
                    continue;
                }
                if directive.kind == DirectiveKind::Diagrams {
                    auto_diagrams_instrument = resolve_diagrams_instrument(
                        directive.value.as_deref(),
                        &default_instrument,
                    );
                    continue;
                }
                if directive.kind == DirectiveKind::NoDiagrams {
                    auto_diagrams_instrument = None;
                    continue;
                }
                if directive.kind == DirectiveKind::Transpose {
                    // {transpose: N} sets the in-file transposition amount.
                    transpose.apply_directive(directive, warnings);
                    continue;
                }
                match &directive.kind {
                    DirectiveKind::StartOfChorus => {
                        render_section_start(directive, &mut output);
                        // Begin collecting chorus content lines.
                        chorus.start();
                    }
                    DirectiveKind::EndOfChorus => chorus.end(),
                    DirectiveKind::Chorus => {
                        if chorus.try_recall(directive.position, warnings) {
                            let offset = transpose.offset();
                            let prefer_flat = transposed_key_prefers_flat(&song.metadata, offset);
                            render_chorus_recall(
                                &directive.label_value(),
                                chorus.body(),
                                offset,
                                prefer_flat,
                                &mut output,
                                warnings,
                            );
                        }
                    }
                    // All page-layout directives are intentionally excluded from the
                    // chorus buffer — they must not be replayed on chorus recall.
                    // Plain-text rendering produces no output for these directives
                    // (parity with HTML and PDF renderers which do the same exclusion).
                    DirectiveKind::NewPage
                    | DirectiveKind::NewPhysicalPage
                    | DirectiveKind::ColumnBreak
                    | DirectiveKind::Columns => {}
                    _ => {
                        chorus.record(line);
                        let mut target = Vec::new();
                        render_directive(directive, &mut target, warnings);
                        output.extend(target);
                    }
                }
            }
            Line::Comment(style, text) => {
                chorus.record(line);
                render_comment(*style, text, &mut output);
            }
            Line::Empty => {
                chorus.record(line);
                output.push(String::new());
            }
        }
    }

    // Auto-inject ASCII diagram block when {diagrams} (or {diagrams: guitar/ukulele/charango/piano}) was seen.
    if let Some(ref instrument) = auto_diagrams_instrument {
        if instrument == "piano" {
            // Plain-text rendering of keyboard diagrams is not supported; emit a note
            // listing the chord names so the reader knows which chords are in use.
            let kbd_defines = song.keyboard_defines();
            let displays = song.define_displays();
            let voicings: Vec<_> = displayed_chord_names(song, transpose_at_top)
                .into_iter()
                .filter_map(|name| {
                    let mut voicing =
                        chordsketch_chordpro::lookup_keyboard_voicing(&name, &kbd_defines)?;
                    if let Some(display) = displays.get(&name) {
                        voicing.display_name = Some(display.clone());
                    }
                    Some(voicing)
                })
                .collect();
            if !voicings.is_empty() {
                output.push(String::new());
                output.push("[Chord Diagrams]".to_string());
                for voicing in &voicings {
                    output.push(format!(
                        // Typeset the title's accidentals (`Bb` → `B♭`) so this
                        // keyboard-diagram chord name matches the fretted ASCII
                        // diagram (`render_ascii`) and the inline chord-name
                        // typography every other surface applies.
                        "  {}: keys {}",
                        unicode_accidentals(voicing.title()),
                        voicing
                            .keys
                            .iter()
                            .map(|k| k.to_string())
                            .collect::<Vec<_>>()
                            .join(" ")
                    ));
                }
            }
        } else {
            let frets_shown = _config.get_path("diagrams.frets").as_f64().map_or(
                chordsketch_chordpro::internal::chord_diagram::DEFAULT_FRETS_SHOWN,
                |n| (n as usize).max(1),
            );
            let defines = song.fretted_defines();
            let displays = song.define_displays();
            let diagrams: Vec<_> = displayed_chord_names(song, transpose_at_top)
                .into_iter()
                .filter_map(|name| {
                    let mut diagram = chordsketch_chordpro::lookup_diagram(
                        &name,
                        &defines,
                        instrument,
                        frets_shown,
                    )?;
                    if let Some(display) = displays.get(&name) {
                        diagram.display_name = Some(display.clone());
                    }
                    Some(diagram)
                })
                .collect();
            if !diagrams.is_empty() {
                output.push(String::new());
                output.push("[Chord Diagrams]".to_string());
                for diagram in &diagrams {
                    output.push(String::new());
                    for diagram_line in
                        chordsketch_chordpro::chord_diagram::render_ascii(diagram).lines()
                    {
                        output.push(diagram_line.to_string());
                    }
                }
            }
        }
    }

    // Remove trailing empty lines, then add a final newline.
    while output.last().is_some_and(|l| l.is_empty()) {
        output.pop();
    }

    if output.is_empty() {
        return String::new();
    }

    let mut result = replace_terminal_control_chars(&output.join("\n"));
    result.push('\n');
    result
}

fn replace_terminal_control_chars(text: &str) -> String {
    text.chars()
        .map(|c| {
            if c.is_control() && c != '\t' && c != '\n' {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

/// Render multiple [`Song`]s to plain text, separated by a blank line.
#[must_use]
pub fn render_songs(songs: &[Song]) -> String {
    render_songs_with_transpose(songs, 0, &Config::defaults())
}

/// Render multiple [`Song`]s to plain text with transposition.
///
/// Warnings are printed to stderr via `eprintln!`. Use
/// [`render_songs_with_warnings`] to capture them programmatically.
#[must_use]
pub fn render_songs_with_transpose(songs: &[Song], cli_transpose: i8, config: &Config) -> String {
    let result = render_songs_with_warnings(songs, cli_transpose, config);
    for w in &result.warnings {
        eprintln!("warning: {w}");
    }
    result.output
}

/// Render multiple [`Song`]s to plain text, returning warnings programmatically.
///
/// This is the structured variant of [`render_songs_with_transpose`]. Instead
/// of printing warnings to stderr, they are collected into
/// [`RenderResult::warnings`].
#[must_use = "caller must check warnings in the returned RenderResult"]
pub fn render_songs_with_warnings(
    songs: &[Song],
    cli_transpose: i8,
    config: &Config,
) -> RenderResult<String> {
    let mut warnings = Vec::new();
    let mut parts: Vec<String> = songs
        .iter()
        .map(|song| {
            render_song_impl(song, cli_transpose, config, &mut warnings)
                .trim_end()
                .to_string()
        })
        .collect();
    // Ensure the final output ends with a newline.
    if let Some(last) = parts.last_mut() {
        last.push('\n');
    }
    RenderResult::with_warnings(parts.join("\n\n"), warnings)
}

/// Parse a ChordPro source string and render it to plain text.
///
/// Returns `Ok(text)` on success, or the [`chordsketch_chordpro::ParseError`] if
/// the input cannot be parsed.
///
/// For pre-parsed input, use [`render_song`] directly.
#[must_use = "parse errors should be handled"]
pub fn try_render(input: &str) -> Result<String, chordsketch_chordpro::ParseError> {
    let song = chordsketch_chordpro::parse(input)?;
    Ok(render_song(&song))
}

/// Parse a ChordPro source string and render it to plain text.
///
/// This is a convenience wrapper around [`try_render`] that converts parse
/// errors into a human-readable error string. Because success and failure
/// both return a `String`, callers **cannot** distinguish between them
/// programmatically — use [`try_render`] if you need error handling.
#[must_use]
pub fn render(input: &str) -> String {
    match try_render(input) {
        Ok(text) => text,
        Err(e) => format!(
            "Parse error at line {} column {}: {}\n",
            e.line(),
            e.column(),
            replace_terminal_control_chars(&e.message)
        ),
    }
}

// ---------------------------------------------------------------------------
// Metadata header
// ---------------------------------------------------------------------------

/// Render the song title, subtitles and song information as a header block.
///
/// No trailing blank line is added — the document's own empty lines
/// provide spacing between the metadata header and the song body.
fn render_metadata(metadata: &chordsketch_chordpro::ast::Metadata, output: &mut Vec<String>) {
    if let Some(title) = &metadata.title {
        output.push(title.clone());
    }
    for subtitle in &metadata.subtitles {
        output.push(subtitle.clone());
    }
    for (label, value) in song_info(metadata) {
        output.push(format!("[{label}: {value}]"));
    }
}

// ---------------------------------------------------------------------------
// Lyrics rendering (chord-over-lyrics alignment)
// ---------------------------------------------------------------------------

const TAB_STOP: usize = 8;

fn expand_tabs(text: &str, start_col: usize) -> String {
    if !text.contains('\t') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + TAB_STOP);
    let mut col = start_col;
    for ch in text.chars() {
        if ch == '\t' {
            let next = (col / TAB_STOP + 1) * TAB_STOP;
            out.extend(std::iter::repeat_n(' ', next - col));
            col = next;
        } else {
            out.push(ch);
            col += unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        }
    }
    out
}

/// Render a lyrics line with chords aligned above the lyrics.
///
/// If the line has chords, two lines are produced:
///   1. A chord line with each chord positioned above its lyrics segment.
///   2. The lyrics text.
///
/// If the line has no chords, only the lyrics text is emitted.
///
/// Alignment is based on Unicode display width (`UnicodeWidthStr::width()`),
/// which correctly handles full-width CJK characters and other wide glyphs.
fn render_lyrics(
    lyrics_line: &LyricsLine,
    transpose_offset: i8,
    prefer_flat: bool,
    output: &mut Vec<String>,
) {
    if !lyrics_line.has_chords() {
        output.push(expand_tabs(&lyrics_line.text(), 0));
        return;
    }

    let mut chord_line = String::new();
    let mut lyric_line = String::new();
    let mut lyric_width = 0;

    for segment in &lyrics_line.segments {
        // Typeset accidentals (`Bb` -> `B♭`) at the display boundary, after any
        // transposition, so the chord line matches the `[Key: ...]` line and
        // the diagram titles. Width is measured on the typeset string below.
        let chord_name: String = match &segment.chord {
            Some(chord) if transpose_offset != 0 => {
                transpose_chord_with_style(chord, transpose_offset, prefer_flat).typeset_name()
            }
            Some(chord) => chord.typeset_name(),
            None => String::new(),
        };
        let chord_name = replace_terminal_control_chars(&chord_name);
        let chord_name = chord_name.as_str();
        let text = expand_tabs(&replace_terminal_control_chars(&segment.text), lyric_width);
        let text = &text;

        let chord_len = UnicodeWidthStr::width(chord_name);
        let text_len = UnicodeWidthStr::width(text.as_str());

        // Write the chord (or equivalent spacing) on the chord line.
        chord_line.push_str(chord_name);

        // Write the text on the lyric line.
        lyric_line.push_str(text);
        lyric_width += text_len;

        // Ensure alignment: both lines must advance to at least the same column.
        // If the chord is longer than the text, pad the lyric line.
        // If the text is longer than the chord, pad the chord line.
        // Add 1 space of padding after chord when chord >= text length,
        // so chords don't run together.
        if chord_len > 0 && chord_len >= text_len {
            let padding = chord_len - text_len + 1;
            lyric_line.extend(std::iter::repeat_n(' ', padding));
            lyric_width += padding;
            chord_line.push(' ');
        } else if chord_len > 0 && text_len > chord_len {
            let padding = text_len - chord_len;
            chord_line.extend(std::iter::repeat_n(' ', padding));
        }
        // If chord_len == 0 (no chord), text just advances lyric_line naturally
        // and chord_line needs to keep up.
        if chord_len == 0 && text_len > 0 {
            chord_line.extend(std::iter::repeat_n(' ', text_len));
        }
    }

    output.push(chord_line.trim_end().to_string());
    output.push(lyric_line.trim_end().to_string());
}

fn render_grid_row(
    line: &LyricsLine,
    transpose_offset: i8,
    prefer_flat: bool,
    output: &mut Vec<String>,
) {
    let row = display_grid_row(&line.text(), transpose_offset, prefer_flat);
    output.push(expand_tabs(&row, 0));
}

// ---------------------------------------------------------------------------
// Directive rendering
// ---------------------------------------------------------------------------

/// Render a directive to text output.
///
/// - Section start directives produce a labeled header (e.g., "Chorus").
/// - Section end directives are not rendered (they are structural markers).
/// - Metadata directives are not rendered here (handled by `render_metadata`).
/// - Page-layout directives (`{new_page}`, `{new_physical_page}`, `{column_break}`,
///   `{columns}`) produce no output — plain text has no concept of pages or columns.
/// - Unknown directives are silently ignored.
fn render_directive(
    directive: &chordsketch_chordpro::ast::Directive,
    output: &mut Vec<String>,
    warnings: &mut Vec<Warning>,
) {
    // Notation block openers (ABC / Lilypond / MusicXML / SVG) are
    // handled in the main render loop's notation-block skip window
    // so they never reach this function. The `{start_of_textblock}`
    // directive is NOT a notation block — it's documented text so
    // it renders its section header here like any other section.
    if directive.kind.is_section_start() {
        render_section_start(directive, output);
        return;
    }
    match &directive.kind {
        DirectiveKind::Image(attrs) if attrs.has_src() => {
            // Validate the src for parity with the HTML renderer (#1832).
            // Dangerous URI
            // schemes such as `javascript:` and `file:///etc/passwd`
            // never belong in rendered output — text output is not
            // executed, but embedding such strings would mislead any
            // tool or human that copies them downstream.
            if !chordsketch_chordpro::internal::image_path::is_safe_image_src(&attrs.src) {
                push_warning(
                    warnings,
                    Warning::new(
                        WarningKind::RejectedImage,
                        format!(
                            "Image src {:?} rejected by sanitizer; omitted from text output",
                            attrs.src
                        ),
                    )
                    .at(directive.position),
                );
            } else {
                output.push(format!("[Image: {}]", attrs.src));
            }
        }
        DirectiveKind::Image(_) => {}
        // Page-layout directives are intentionally no-ops in plain-text output:
        // plain text has no concept of pages, columns, or column breaks.
        // Explicit arms here make the omission visible to future contributors
        // (every renderer handles every directive with an explicit arm).
        DirectiveKind::NewPage
        | DirectiveKind::NewPhysicalPage
        | DirectiveKind::ColumnBreak
        | DirectiveKind::Columns => {}
        // End-of-section, metadata, and unknown directives produce no output.
        _ => {}
    }
}

/// Render a `{chorus}` recall directive.
///
/// Re-renders the stored chorus AST lines with the current transpose offset,
/// so chords are transposed correctly even if `{transpose}` changed after
/// the chorus was defined.
fn render_chorus_recall(
    value: &Option<String>,
    chorus_body: &[Line],
    transpose_offset: i8,
    prefer_flat: bool,
    output: &mut Vec<String>,
    warnings: &mut Vec<Warning>,
) {
    render_section_header(DirectiveKind::CHORUS_LABEL, value, output);
    replay_chorus_body(
        chorus_body,
        &mut TextReplay {
            section: BodySection::default(),
            transpose_offset,
            prefer_flat,
            output,
            warnings,
        },
    );
}

/// [`ChorusReplay`] sink that appends the recalled chorus as text lines.
struct TextReplay<'a> {
    section: BodySection,
    transpose_offset: i8,
    prefer_flat: bool,
    output: &'a mut Vec<String>,
    warnings: &'a mut Vec<Warning>,
}

impl ChorusReplay for TextReplay<'_> {
    fn lyrics(&mut self, line: &LyricsLine) {
        if self.section.is_grid() {
            render_grid_row(line, self.transpose_offset, self.prefer_flat, self.output);
        } else {
            render_lyrics(line, self.transpose_offset, self.prefer_flat, self.output);
        }
    }

    fn comment(&mut self, style: CommentStyle, text: &str) {
        render_comment(style, text, self.output);
    }

    fn empty(&mut self) {
        self.output.push(String::new());
    }

    fn directive(&mut self, directive: &Directive) {
        self.section.apply(&directive.kind);
        render_directive(directive, self.output, self.warnings);
    }
}

/// Render the header of a section-start directive.
fn render_section_start(directive: &Directive, output: &mut Vec<String>) {
    if let Some(heading) = directive.section_heading() {
        render_section_header(&heading.label, &heading.value, output);
    }
}

/// Render a section header like "Chorus" or "Verse 1".
fn render_section_header(label: &str, value: &Option<String>, output: &mut Vec<String>) {
    match value {
        Some(v) if !v.is_empty() => output.push(format!("[{label}: {v}]")),
        _ => output.push(format!("[{label}]")),
    }
}

// ---------------------------------------------------------------------------
// Comment rendering
// ---------------------------------------------------------------------------

/// Render a comment with its style marker.
///
/// - Normal comments:    `(comment text)`
/// - Italic comments:    `(*comment text*)`
/// - Boxed comments:     `[comment text]`
/// - Highlight comments: `<<comment text>>`
///
/// `{highlight}` shares its text payload with `{comment}` per spec but
/// renders with a distinct delimiter so the text-pipeline output is
/// still able to round-trip the original directive choice. Sister-site
/// to the HTML renderer's `comment--highlight` class and the PDF
/// renderer's bold-weight variant.
fn render_comment(style: CommentStyle, text: &str, output: &mut Vec<String>) {
    match style {
        CommentStyle::Normal => output.push(format!("({text})")),
        CommentStyle::Italic => output.push(format!("(*{text}*)")),
        CommentStyle::Boxed => output.push(format!("[{text}]")),
        CommentStyle::Highlight => output.push(format!("<<{text}>>")),
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_empty() {
        assert_eq!(render(""), "");
    }

    #[test]
    fn test_render_title_only() {
        let input = "{title: Amazing Grace}";
        let output = render(input);
        assert_eq!(output, "Amazing Grace\n");
    }

    #[test]
    fn test_render_title_and_subtitle() {
        let input = "{title: Amazing Grace}\n{subtitle: Traditional}";
        let output = render(input);
        assert_eq!(output, "Amazing Grace\nTraditional\n");
    }

    #[test]
    fn test_render_plain_lyrics() {
        let input = "Hello world\nSecond line";
        let output = render(input);
        assert_eq!(output, "Hello world\nSecond line\n");
    }

    #[test]
    fn test_render_lyrics_with_chords() {
        let input = "[Am]Hello [G]world";
        let output = render(input);
        assert_eq!(output, "Am    G\nHello world\n");
    }

    #[test]
    fn test_render_chords_with_accidentals_typeset_as_unicode_symbols() {
        let output = render("[Bb]Hello [F#m7b5]world [C7(b9,#11)]x");
        assert!(
            output.starts_with("B♭    F♯m7♭5 C7(♭9,♯11)\n"),
            "got: {output}"
        );
    }

    #[test]
    fn test_render_chords_with_accidentals_keep_lyrics_aligned() {
        // `♭` and `♯` are one column wide, so the lyric segments start at the
        // same columns as they would for the ASCII spelling.
        let output = render("[Bb]Hello [Eb]world");
        assert_eq!(output, "B♭    E♭\nHello world\n");
    }

    #[test]
    fn test_render_chord_longer_than_text() {
        // Chord "Cmaj7" is 5 chars, text "I" is 1 char
        let input = "[Cmaj7]I [G]see";
        let output = render(input);
        assert_eq!(output, "Cmaj7 G\nI     see\n");
    }

    #[test]
    fn test_render_chorus_section() {
        let input = "{start_of_chorus}\n[G]La la la\n{end_of_chorus}";
        let output = render(input);
        assert_eq!(output, "[Chorus]\nG\nLa la la\n");
    }

    #[test]
    fn test_render_verse_with_label() {
        let input = "{start_of_verse: Verse 1}\nSome lyrics\n{end_of_verse}";
        let output = render(input);
        assert_eq!(output, "[Verse: Verse 1]\nSome lyrics\n");
    }

    #[test]
    fn test_render_comment_normal() {
        let input = "{comment: This is a comment}";
        let output = render(input);
        assert_eq!(output, "(This is a comment)\n");
    }

    #[test]
    fn test_render_comment_italic() {
        let input = "{comment_italic: Softly}";
        let output = render(input);
        assert_eq!(output, "(*Softly*)\n");
    }

    #[test]
    fn test_render_comment_box() {
        let input = "{comment_box: Important}";
        let output = render(input);
        assert_eq!(output, "[Important]\n");
    }

    #[test]
    fn test_render_comment_highlight() {
        // `{highlight}` is spec's stronger sibling of `{comment}` —
        // distinct delimiter so round-trips can recover the directive
        // choice. Sister to the HTML renderer's `comment--highlight`
        // class and the PDF renderer's bold variant.
        let input = "{highlight: Watch out}";
        let output = render(input);
        assert_eq!(output, "<<Watch out>>\n");
    }

    #[test]
    fn test_render_empty_lines_preserved() {
        let input = "Line one\n\nLine two";
        let output = render(input);
        assert_eq!(output, "Line one\n\nLine two\n");
    }

    /// Regression for the parallel-review High finding: render
    /// surfaces must apply song-wide canonical chord spelling
    /// (sister-site to the wasm path's `transpose(song, …)`),
    /// not the legacy per-chord style preservation. C +3 → Eb
    /// (flat side); a source-side `D#` chord becomes `Gb`.
    #[test]
    fn test_transposed_chord_uses_canonical_spelling() {
        let song = chordsketch_chordpro::parse("{key: C}\n[D#]hi").unwrap();
        let result =
            render_song_with_warnings(&song, 3, &chordsketch_chordpro::config::Config::defaults());
        // The flat-side spelling Gb should appear; the
        // sharp-side F# should NOT (the source spelled D# but
        // the song lands in Eb-major, so flats are canonical).
        assert!(
            result.output.contains("G\u{266D}") || result.output.contains("Gb"),
            "expected flat-side `Gb` chord; got: {}",
            result.output
        );
        assert!(
            !result.output.contains("F#"),
            "must not emit sharp-side `F#` for a flat-side song; got: {}",
            result.output
        );
    }

    #[test]
    fn test_render_metadata_not_duplicated() {
        let input = "{title: Test}\n{artist: Someone}\n{key: G}\nLyrics here";
        let output = render(input);
        assert_eq!(
            output,
            "Test\n[Artist: Someone]\n[Key: G major]\nLyrics here\n"
        );
    }

    /// Inline marker for every `[Pos]` metadata directive — sister-site
    /// to the React JSX walker (`packages/react/src/chordpro-jsx.tsx`)
    /// and the Rust HTML renderer (`crates/render-html/src/lib.rs`).
    #[test]
    fn test_inline_meta_markers_at_position() {
        let input = "[G]first\n{tempo: 120}\n[C]middle\n{time: 6/8}\n[D]end";
        let output = render(input);
        assert!(
            output.contains("[Tempo: 120 BPM (Allegro)]"),
            "expected inline tempo marker with Italian marking; got:\n{output}"
        );
        assert!(
            output.contains("[Time: 6/8]"),
            "expected inline time marker; got:\n{output}"
        );
        // Markers appear in source order, not collapsed.
        let tempo_idx = output.find("[Tempo:").unwrap();
        let time_idx = output.find("[Time:").unwrap();
        assert!(tempo_idx < time_idx, "markers must follow source order");
    }

    /// Empty / whitespace-only values silently drop the marker
    /// instead of emitting a confusing "[Key: ]" empty bracket.
    #[test]
    fn test_inline_meta_marker_skipped_for_empty_value() {
        let output = render("{key:}\n[G]hi");
        assert!(
            !output.contains("[Key:"),
            "empty {{key}} must not produce a marker; got:\n{output}"
        );
    }

    /// Closes #2522: the inline `[Key: …]` marker MUST follow the
    /// active transpose offset so it agrees with the chord lines,
    /// which are transposed in-place. Sister-site to render-html /
    /// render-pdf and (in the "Original → Playing" pair shape) to
    /// the React JSX walker.
    #[test]
    fn test_inline_key_marker_follows_transpose() {
        use chordsketch_chordpro::config::Config;

        let song = chordsketch_chordpro::parse("{key: G}\n[G]hi [D]world").unwrap();

        // No transpose: authored key passes through, canonicalised.
        let zero = render_song_with_transpose(&song, 0, &Config::defaults());
        assert!(
            zero.contains("[Key: G major]"),
            "no-transpose case must preserve authored key; got:\n{zero}"
        );

        // +2 semitones: G → A. Chord line is transposed to A E so the
        // marker must follow.
        let up_two = render_song_with_transpose(&song, 2, &Config::defaults());
        assert!(
            up_two.contains("[Key: A major]"),
            "+2 transpose must surface [Key: A major]; got:\n{up_two}"
        );
        assert!(
            !up_two.contains("[Key: G major]"),
            "+2 transpose must NOT leave [Key: G major] in output; got:\n{up_two}"
        );

        // -3 semitones: G → E. Same invariant in the opposite direction.
        let down_three = render_song_with_transpose(&song, -3, &Config::defaults());
        assert!(
            down_three.contains("[Key: E major]"),
            "-3 transpose must surface [Key: E major]; got:\n{down_three}"
        );

        // Flat-side spelling: transposing G by +3 lands on Bb (not A#).
        // The displayed key matches the prefer-flat convention the
        // chord lines use (the renderer now feeds the same song-wide
        // `prefer_flat` into `canonical_transposed_key_with_style`).
        let to_bflat = render_song_with_transpose(&song, 3, &Config::defaults());
        assert!(
            to_bflat.contains("[Key: B♭ major]"),
            "+3 transpose must surface flat-side [Key: B♭ major]; got:\n{to_bflat}"
        );

        // Unparseable key (a value that doesn't start with a chord
        // root letter at all) falls through to the authored value
        // rather than producing nonsense — same contract as
        // `canonical_transposed_key_with_style`. The chord parser is
        // permissive about trailing text (e.g. `C dorian` parses as
        // C with extra text), and forgiving on letters like `F` that
        // ARE root letters even in non-chord words (`Foo`), so this
        // branch only fires for strings that don't even start with a
        // valid note letter (C / D / E / F / G / A / B).
        let nonchord = chordsketch_chordpro::parse("{key: Hidden}\n[C]hi").unwrap();
        let nonchord_out = render_song_with_transpose(&nonchord, 2, &Config::defaults());
        assert!(
            nonchord_out.contains("[Key: Hidden]"),
            "unparseable key falls back to authored value; got:\n{nonchord_out}"
        );
    }

    /// Closes #2522 (HIGH-2 from the silent-failure audit): modal
    /// qualifiers, slash-bass notes, and extension text MUST be
    /// preserved when the inline `{key:}` marker is transposed.
    /// Before the fix in `canonical_transposed_key_with_style`, the
    /// renderers used `canonical_transposed_key` which drops these
    /// — surfacing the same class of information loss the original
    /// regression introduced, but in a different direction.
    #[test]
    fn test_inline_key_marker_preserves_modal_extension_and_bass() {
        use chordsketch_chordpro::config::Config;

        // Modal qualifier: "dorian" is preserved verbatim (it's not
        // a transposable theory token).
        let modal = chordsketch_chordpro::parse("{key: C dorian}\n[C]hi").unwrap();
        let modal_out = render_song_with_transpose(&modal, 2, &Config::defaults());
        assert!(
            modal_out.contains("[Key: D dorian]"),
            "modal qualifier must round-trip on transpose; got:\n{modal_out}"
        );

        // Lenient: "minor" written out as a word is accepted as a minor key
        // and rendered in the spelled-out canonical form,
        // transposed. `Bb minor` at +2 lands on `C minor` (flat-side, so the
        // root spells `C`).
        let bb_minor = chordsketch_chordpro::parse("{key: Bb minor}\n[Bb]hi").unwrap();
        let bb_minor_out = render_song_with_transpose(&bb_minor, 2, &Config::defaults());
        assert!(
            bb_minor_out.contains("[Key: C minor]"),
            "lenient `Bb minor` must render canonical transposed `C minor`; got:\n{bb_minor_out}"
        );

        // Slash bass: the bass note transposes in lockstep with the
        // root via `transpose_detail_with_style`. The major quality is
        // spelled out before the slash.
        let slash = chordsketch_chordpro::parse("{key: G/B}\n[G]hi").unwrap();
        let slash_out = render_song_with_transpose(&slash, 2, &Config::defaults());
        assert!(
            slash_out.contains("[Key: A major/C♯]"),
            "slash-bass must transpose alongside the root; got:\n{slash_out}"
        );

        // Malformed: a chord extension on a key (`G7`) is rejected by the
        // strict grammar — a key is a tonal centre, not a chord — so it is
        // rendered verbatim and untransposed (issue #2665).
        let seventh = chordsketch_chordpro::parse("{key: G7}\n[G]hi").unwrap();
        let seventh_out = render_song_with_transpose(&seventh, 2, &Config::defaults());
        assert!(
            seventh_out.contains("[Key: G7]"),
            "extension-key `G7` must render verbatim, untransposed; got:\n{seventh_out}"
        );

        // Compact-form minor (`Em`) uses ChordQuality::Minor — the
        // helper spells out ` minor` after the (transposed) accidental.
        // At +2 the song-wide `prefer_flat` for an Em key
        // lands sharp side, so the helper spells F♯ minor (consistent with
        // the chord lines, which also use F♯m). F♯m is the conventional
        // minor key (3♯); G♭m would be 9♭. The convention is owned by
        // `transposed_key_prefers_flat` and not negotiated here.
        let em = chordsketch_chordpro::parse("{key: Em}\n[Em]hi").unwrap();
        let em_out = render_song_with_transpose(&em, 2, &Config::defaults());
        assert!(
            em_out.contains("[Key: F♯ minor]"),
            "minor key must transpose to `F♯ minor` at +2 (song-wide prefer_flat); got:\n{em_out}"
        );
        assert!(
            em_out.contains("F♯m\n"),
            "chord lines must agree with key marker root spelling; got:\n{em_out}"
        );

        // Flat-side authored key + transpose lands on a flat-side
        // target — chord lines and key marker must agree on the root.
        let bb_song = chordsketch_chordpro::parse("{key: Bb}\n[Bb]hi").unwrap();
        let bb_up_two = render_song_with_transpose(&bb_song, 2, &Config::defaults());
        assert!(
            bb_up_two.contains("[Key: C major]"),
            "Bb at +2 lands on C major; got:\n{bb_up_two}"
        );
    }

    /// Issue #2674: the editor accepts the various ways a
    /// user might write a G-minor key, but the RENDERED marker is always the
    /// spelled-out canonical form. `Gm` / `G m` / `Gminor` / `G minor` /
    /// `G min` all render `A minor` at +2 with no warning; a non-key (`G7`)
    /// still warns and renders verbatim.
    #[test]
    fn lenient_key_notations_render_canonical() {
        use chordsketch_chordpro::config::Config;

        // Every lenient minor spelling transposes to the canonical `A minor` at
        // +2, with no warning.
        for spelling in ["Gm", "G m", "Gminor", "G minor", "G min"] {
            let song =
                chordsketch_chordpro::parse(&format!("{{key: {spelling}}}\n[Gm]hi")).unwrap();
            let res = render_song_with_warnings(&song, 2, &Config::defaults());
            assert!(
                res.output.contains("[Key: A minor]"),
                "`{spelling}` must render canonical `A minor` at +2; got:\n{}",
                res.output
            );
            assert!(
                res.warnings
                    .iter()
                    .all(|w| !w.message.contains("not a valid key")),
                "`{spelling}` is a recognised key and must not warn; got {:?}",
                res.warnings
            );
        }

        // At transpose 0 the marker still normalises to the canonical spelling.
        let zero = chordsketch_chordpro::parse("{key: G minor}\n[Gm]hi").unwrap();
        let zero_out = render_song_with_transpose(&zero, 0, &Config::defaults());
        assert!(
            zero_out.contains("[Key: G minor]"),
            "`G minor` at +0 must render canonical `G minor`; got:\n{zero_out}"
        );

        // A chord extension is not a key: still warns and renders verbatim.
        let non_key = chordsketch_chordpro::parse("{key: G7}\n[Gm]hi").unwrap();
        let non_key_res = render_song_with_warnings(&non_key, 2, &Config::defaults());
        assert!(
            non_key_res.output.contains("[Key: G7]"),
            "`G7` is not a key and must render verbatim; got:\n{}",
            non_key_res.output
        );
        assert!(
            non_key_res
                .warnings
                .iter()
                .any(|w| w.message.contains("not a valid key")),
            "`G7` must still warn; got {:?}",
            non_key_res.warnings
        );
    }

    /// Closes #2522 (MEDIUM-3 from the silent-failure audit):
    /// multi-`{key:}` songs MUST spell the inline key marker the
    /// same way the chord lines do. Before the fix, the chord
    /// lines used the song-wide `prefer_flat` (derived from
    /// `song.metadata.key`, which is the LAST `{key:}` seen) while
    /// the inline marker used a per-directive `prefer_flat`
    /// computed against the specific directive value — producing
    /// outputs where `[Key: A♭]` would appear next to a chord
    /// spelled `G#` for the same pitch.
    #[test]
    fn test_inline_key_marker_agrees_with_chord_lines_on_multi_key_songs() {
        use chordsketch_chordpro::config::Config;

        // Two `{key:}` directives straddling both sides of the
        // circle of fifths. With +1 transpose, the song-wide
        // anchor is the LAST key (`Eb`, sharp side after the
        // shift), so chord lines render `G#` / `E`. The marker
        // MUST match the chord-line spelling at both positions.
        let song = chordsketch_chordpro::parse("{key: G}\n[G]hi\n{key: Eb}\n[Eb]ho").unwrap();
        let up_one = render_song_with_transpose(&song, 1, &Config::defaults());
        assert!(
            up_one.contains("[Key: G♯ major]"),
            "primary G with +1 (under last-key Eb anchor) spells `G♯ major`; got:\n{up_one}"
        );
        assert!(
            up_one.contains("[Key: E major]"),
            "mid-song Eb with +1 spells `E major`; got:\n{up_one}"
        );
        // Chord lines must use the same spelling.
        assert!(
            up_one.contains("G♯\nhi"),
            "chord line G at +1 must spell `G♯` consistent with the marker; got:\n{up_one}"
        );
    }

    #[test]
    fn test_render_full_song() {
        let input = "\
{title: Amazing Grace}
{subtitle: Traditional}
{key: G}

{start_of_verse}
[G]Amazing [G7]grace, how [C]sweet the [G]sound
[G]That saved a [Em]wretch like [D]me
{end_of_verse}

{start_of_chorus}
[G]I once was [G7]lost, but [C]now am [G]found
{end_of_chorus}";
        let output = render(input);
        // Just verify it doesn't panic and produces non-empty output
        assert!(!output.is_empty());
        assert!(output.contains("Amazing Grace"));
        assert!(output.contains("[Verse]"));
        assert!(output.contains("[Chorus]"));
    }

    #[test]
    fn test_render_song_api() {
        let song = chordsketch_chordpro::parse("{title: Test}\n[Am]Hello").unwrap();
        let output = render_song(&song);
        assert!(output.contains("Test"));
        assert!(output.contains("Am"));
        assert!(output.contains("Hello"));
    }

    #[test]
    fn test_render_chord_only_segment() {
        // A chord at end of line with no following text
        let input = "[Am]Hello [G]";
        let output = render(input);
        assert!(output.contains("Am"));
        assert!(output.contains("G"));
        assert!(output.contains("Hello"));
    }

    #[test]
    fn test_render_bridge_section() {
        let input = "{start_of_bridge}\nBridge lyrics\n{end_of_bridge}";
        let output = render(input);
        assert_eq!(output, "[Bridge]\nBridge lyrics\n");
    }

    #[test]
    fn test_render_tab_section() {
        let input = "{start_of_tab}\ne|---0---|\n{end_of_tab}";
        let output = render(input);
        assert_eq!(output, "[Tab]\ne|---0---|\n");
    }

    // --- Issue #65: Unicode alignment ---

    #[test]
    fn test_render_multibyte_lyrics_alignment() {
        // Japanese text: each char is 3 bytes, 1 code point, but 2 columns wide.
        let input = "[Am]こんにちは [G]世界";
        let output = render(input);
        // "こんにちは " = 5×2 + 1 = 11 display columns, "Am" = 2 → pad chord by 9
        // "世界" = 2×2 = 4 display columns, "G" = 1 → pad chord by 3
        assert_eq!(output, "Am         G\nこんにちは 世界\n");
    }

    #[test]
    fn test_render_accented_lyrics_alignment() {
        let input = "[Em]café [D]résumé";
        let output = render(input);
        assert_eq!(output, "Em   D\ncafé résumé\n");
    }

    // --- Issue #66: Text before first chord ---

    #[test]
    fn test_render_text_before_first_chord() {
        let input = "Hello [Am]world";
        let output = render(input);
        assert_eq!(output, "      Am\nHello world\n");
    }

    #[test]
    fn test_render_text_before_first_chord_multiple() {
        let input = "I say [Am]hello [G]world";
        let output = render(input);
        assert_eq!(output, "      Am    G\nI say hello world\n");
    }

    // --- Issue #67: try_render API ---

    #[test]
    fn test_try_render_success() {
        let result = try_render("{title: Test}\n[Am]Hello");
        assert!(result.is_ok());
        let text = result.unwrap();
        assert!(text.contains("Test"));
        assert!(text.contains("Am"));
    }

    #[test]
    fn test_try_render_parse_error() {
        let result = try_render("{title: unclosed");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(err.line(), 1);
    }

    #[test]
    fn test_render_grid_section() {
        let input = "{start_of_grid}\n| Am . | C . |\n{end_of_grid}";
        let output = render(input);
        assert_eq!(output, "[Grid]\n| Am . | C . |\n");
    }

    #[test]
    fn test_render_grid_section_with_label() {
        let input = "{start_of_grid: Intro}\n| Am . | C . |\n{end_of_grid}";
        let output = render(input);
        assert_eq!(output, "[Grid: Intro]\n| Am . | C . |\n");
    }

    #[test]
    fn test_render_grid_short_alias() {
        let input = "{sog}\n| G . | D . |\n{eog}";
        let output = render(input);
        assert_eq!(output, "[Grid]\n| G . | D . |\n");
    }

    // --- Custom sections (#108) ---

    #[test]
    fn test_render_custom_section_intro() {
        let input = "{start_of_intro}\n[Am]Da da da\n{end_of_intro}";
        let output = render(input);
        assert!(output.contains("[Intro]"));
        assert!(output.contains("Am"));
        assert!(output.contains("Da da da"));
    }

    #[test]
    fn test_render_custom_section_with_label() {
        let input = "{start_of_intro: Guitar}\nSome notes\n{end_of_intro}";
        let output = render(input);
        assert_eq!(output, "[Intro: Guitar]\nSome notes\n");
    }

    #[test]
    fn test_render_custom_section_outro() {
        let input = "{start_of_outro}\nFinal notes\n{end_of_outro}";
        let output = render(input);
        assert!(output.contains("[Outro]"));
    }

    #[test]
    fn test_render_custom_section_solo() {
        let input = "{start_of_solo}\n[Em]Solo line\n{end_of_solo}";
        let output = render(input);
        assert!(output.contains("[Solo]"));
    }
}

#[cfg(test)]
mod multi_song_tests {
    use super::*;

    #[test]
    fn test_render_songs_two_songs() {
        let songs = chordsketch_chordpro::parse_multi(
            "{title: Song One}\n[Am]Hello\n{new_song}\n{title: Song Two}\n[G]World",
        )
        .unwrap();
        let output = render_songs(&songs);
        assert!(output.contains("Song One"));
        assert!(output.contains("Am"));
        assert!(output.contains("Hello"));
        assert!(output.contains("Song Two"));
        assert!(output.contains("G\nWorld"));
        // Two songs are separated by exactly one blank line (double newline).
        assert!(output.contains("\n\n"));
        // Must NOT contain triple newline.
        assert!(
            !output.contains("\n\n\n"),
            "Should not have triple newline between songs"
        );
    }

    #[test]
    fn test_render_songs_single_song() {
        let songs = chordsketch_chordpro::parse_multi("{title: Only One}\nLyrics").unwrap();
        let output = render_songs(&songs);
        assert_eq!(output, render_song(&songs[0]));
    }

    #[test]
    fn test_render_songs_with_transpose() {
        let songs =
            chordsketch_chordpro::parse_multi("{title: S1}\n[C]Do\n{new_song}\n{title: S2}\n[G]Re")
                .unwrap();
        let output = render_songs_with_transpose(&songs, 2, &Config::defaults());
        // C+2=D, G+2=A
        assert!(output.contains("D\nDo"));
        assert!(output.contains("A\nRe"));
    }
}

#[cfg(test)]
mod transpose_tests {
    use super::*;

    #[test]
    fn test_transpose_directive_up_2() {
        let input = "{transpose: 2}\n[G]Hello [C]world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song(&song);
        // G+2=A, C+2=D
        assert_eq!(output, "A     D\nHello world\n");
    }

    #[test]
    fn test_transpose_directive_down_3() {
        let input = "{transpose: -3}\n[Am]Hello [Em]world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song(&song);
        // Am-3=F#m, Em-3=C#m
        assert_eq!(output, "F♯m   C♯m\nHello world\n");
    }

    #[test]
    fn test_transpose_directive_replaces_previous() {
        let input = "{transpose: 2}\n[G]First\n{transpose: -1}\n[G]Second";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song(&song);
        // First line: G+2=A, Second line: G-1=F#
        assert!(output.contains("A\nFirst"));
        assert!(output.contains("F♯\nSecond"));
    }

    #[test]
    fn test_transpose_directive_zero_resets() {
        let input = "{transpose: 5}\n[C]Up\n{transpose: 0}\n[C]Normal";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song(&song);
        // First line: C+5=F, Second line: C+0=C
        assert!(output.contains("F\nUp"));
        assert!(output.contains("C\nNormal"));
    }

    #[test]
    fn test_transpose_directive_with_cli_offset() {
        let input = "{transpose: 2}\n[C]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song_with_transpose(&song, 3, &Config::defaults());
        // In-file 2 + CLI 3 = 5 total. C+5=F
        assert!(output.contains("F\nHello"));
    }

    #[test]
    fn test_cli_transpose_without_directive() {
        let input = "[G]Hello [C]world";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song_with_transpose(&song, 2, &Config::defaults());
        // CLI offset only: G+2=A, C+2=D
        assert_eq!(output, "A     D\nHello world\n");
    }

    #[test]
    fn test_transpose_directive_replaces_with_cli_additive() {
        let input = "{transpose: 2}\n[C]First\n{transpose: -1}\n[C]Second";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song_with_transpose(&song, 1, &Config::defaults());
        // First: 2+1=3, C+3=D#. Second: -1+1=0, C+0=C
        assert!(output.contains("D♯\nFirst"));
        assert!(output.contains("C\nSecond"));
    }

    #[test]
    fn test_transpose_no_chord_lyrics_unaffected() {
        let input = "{transpose: 5}\nPlain lyrics no chords";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output = render_song(&song);
        assert_eq!(output, "Plain lyrics no chords\n");
    }

    #[test]
    fn test_transpose_invalid_value_treated_as_zero() {
        let input = "{transpose: abc}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 0, &chordsketch_chordpro::config::Config::defaults());
        // Invalid value -> treated as 0
        assert!(result.output.contains("G\nHello"));
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("\"abc\"")),
            "expected warning about unparseable value, got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_transpose_out_of_i8_range_emits_warning() {
        // 999 cannot be represented as i8; should fall back to 0 with a warning
        let input = "{transpose: 999}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 0, &chordsketch_chordpro::config::Config::defaults());
        assert!(
            result.output.contains("G\nHello"),
            "chord should be untransposed"
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("\"999\"")),
            "expected warning about out-of-range value, got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_capo_transposes_displayed_chords() {
        // {capo: N} now shifts the displayed chord names
        // by -N semitones in every renderer. Sister-site to the
        // render-html / render-pdf tests of the same name.
        let input = "{key: C}\n{capo: 2}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 0, &chordsketch_chordpro::config::Config::defaults());
        assert!(
            result.output.contains("B♭\nHi"),
            "{{capo: 2}} on {{key: C}} must render [C] as B♭, got: {}",
            result.output
        );
    }

    #[test]
    fn test_capo_subtracts_in_composition_with_cli_transpose() {
        // Composition rule: file + cli - capo. cli=+4 and
        // {capo: 2} compose to effective +2 (file=0), so [C]
        // renders as D. This pins the "ONE place" promise — a
        // renderer that accidentally drops capo from the formula
        // (or uses the old `combine_transpose`) would emit C, not
        // D.
        let input = "{key: C}\n{capo: 2}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let output =
            render_song_with_transpose(&song, 4, &chordsketch_chordpro::config::Config::defaults());
        assert!(
            output.contains('D'),
            "cli=+4, capo=2 must net +2 so [C] shifts to D, got: {output}"
        );
    }

    #[test]
    fn test_transpose_directive_with_capo_saturation_emits_warning() {
        // Sister-site to render-html / render-pdf: the combined
        // `file + cli - capo` overflows i8, the saturation arm
        // rewired through `effective_transpose` must surface a
        // warning citing the capo value alongside the
        // `{transpose}` value.
        let input = "{capo: 5}\n{transpose: 120}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 20, &chordsketch_chordpro::config::Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("exceeds i8 range")
                    && w.message.contains("capo")
                    && w.message.contains("120")),
            "expected saturation warning citing capo and 120, got: {:?}",
            result.warnings,
        );
    }

    #[test]
    fn test_capo_top_level_saturation_emits_warning() {
        // A song whose cli_transpose alone
        // already saturates the offset must surface a warning even
        // when no in-song `{transpose}` directive is present. This
        // covers the top-level `effective_transpose` saturation
        // branch rewired by Finding 1.
        let input = "{capo: 5}\n[C]Hi";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(
            &song,
            i8::MIN,
            &chordsketch_chordpro::config::Config::defaults(),
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("exceeds i8 range") && w.message.contains("capo")),
            "expected top-level saturation warning citing capo, got: {:?}",
            result.warnings,
        );
    }

    #[test]
    fn test_transpose_no_value_treated_as_zero() {
        let input = "{transpose}\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 0, &chordsketch_chordpro::config::Config::defaults());
        // No value -> silently treated as 0, no warning emitted.
        assert!(result.output.contains("G\nHello"));
        assert!(
            result.warnings.is_empty(),
            "missing {{transpose}} value should not emit a warning; got: {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_transpose_whitespace_value_treated_as_zero() {
        // {transpose:   } with whitespace-only value should silently reset to 0,
        // no warning emitted. The parser trims whitespace → Some(""), which the
        // Some("") arm converts to 0.
        let input = "{transpose:   }\n[G]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result =
            render_song_with_warnings(&song, 0, &chordsketch_chordpro::config::Config::defaults());
        assert!(
            result.output.contains("G\nHello"),
            "chord should be untransposed"
        );
        assert!(
            result.warnings.is_empty(),
            "whitespace-only {{transpose}} value should not emit a warning; got: {:?}",
            result.warnings
        );
    }

    // --- Issue #109: {chorus} recall ---

    #[test]
    fn test_render_chorus_recall_basic() {
        let input = "\
{start_of_chorus}
[G]La la la
{end_of_chorus}

{start_of_verse}
Some verse
{end_of_verse}

{chorus}";
        let output = render(input);
        // The chorus content should appear twice: once in the original and once recalled
        assert_eq!(
            output,
            "[Chorus]\nG\nLa la la\n\n[Verse]\nSome verse\n\n[Chorus]\nG\nLa la la\n"
        );
    }

    #[test]
    fn test_render_chorus_recall_with_label() {
        let input = "\
{start_of_chorus}
Sing along
{end_of_chorus}

{chorus: Repeat}";
        let output = render(input);
        assert!(output.contains("[Chorus: Repeat]"));
        assert_eq!(
            output,
            "[Chorus]\nSing along\n\n[Chorus: Repeat]\nSing along\n"
        );
    }

    #[test]
    fn test_render_chorus_recall_no_chorus_defined() {
        // When {chorus} is used before any chorus is defined, just show the header
        let input = "{chorus}";
        let output = render(input);
        assert_eq!(output, "[Chorus]\n");
    }

    #[test]
    fn test_render_chorus_recall_multiple() {
        let input = "\
{start_of_chorus}
Chorus line
{end_of_chorus}
{chorus}
{chorus}";
        let output = render(input);
        // Original chorus + two recalls
        assert_eq!(
            output,
            "[Chorus]\nChorus line\n[Chorus]\nChorus line\n[Chorus]\nChorus line\n"
        );
    }

    #[test]
    fn test_render_chorus_recall_uses_latest() {
        // If there are multiple chorus definitions, recall uses the latest
        let input = "\
{start_of_chorus}
First chorus
{end_of_chorus}

{start_of_chorus}
Second chorus
{end_of_chorus}

{chorus}";
        let output = render(input);
        // The recall should use "Second chorus", not "First chorus"
        assert!(output.ends_with("[Chorus]\nSecond chorus\n"));
    }

    #[test]
    fn test_chorus_recall_applies_current_transpose() {
        // Chorus defined with no transpose, recalled after {transpose: 2}.
        // G should become A in the recalled chorus.
        let input = "\
{start_of_chorus}
[G]La la
{end_of_chorus}
{transpose: 2}
{chorus}";
        let output = render(input);
        // Original chorus has [G], recalled chorus should have [A].
        // The recalled chorus should show "A" (G+2) not "G".
        // The output has chord on one line and lyrics on next.
        let recall_idx = output.rfind("[Chorus]").expect("should have recall");
        let recall_section = &output[recall_idx..];
        assert!(
            recall_section.contains('A') && !recall_section.contains('G'),
            "recalled chorus should have transposed chord A (not G), got:\n{recall_section}"
        );
    }

    #[test]
    fn test_chorus_recall_limit_exceeded() {
        // Generate input with more chorus recalls than the limit.
        let mut input = String::from("{start_of_chorus}\nChorus\n{end_of_chorus}\n");
        for _ in 0..1005 {
            input.push_str("{chorus}\n");
        }
        let output = render(&input);
        // Count occurrences of the chorus content (excluding the original).
        let recall_count = output.matches("[Chorus]\nChorus").count() - 1; // subtract original
        assert_eq!(
            recall_count,
            chordsketch_chordpro::internal::song_walk::MAX_CHORUS_RECALLS,
            "should stop at MAX_CHORUS_RECALLS"
        );
    }

    #[test]
    fn test_page_control_not_replayed_in_chorus_recall() {
        // Page-control directives inside a chorus definition must NOT appear in
        // {chorus} recall output. This mirrors the equivalent test in the HTML and
        // PDF renderers.
        let input = "\
{start_of_chorus}
[G]Chorus line
{new_page}
{column_break}
{columns: 2}
{end_of_chorus}
{chorus}";
        let output = render(input);
        // The recalled chorus must contain the lyric content …
        assert!(
            output.contains("G"),
            "chord from chorus must appear in recall: {output}"
        );
        assert!(
            output.contains("Chorus line"),
            "lyric from chorus must appear in recall: {output}"
        );
        // … but must NOT contain any page-control directive text.
        // (Page-control directives produce no text output in the text renderer,
        //  so if they were erroneously replayed, the output would be unchanged;
        //  the key assertion is that the chorus body stored during collection
        //  does not include the directive AST nodes and cause extra empty lines.)
        let chorus_section_lines: Vec<&str> = output.lines().collect();
        // The definition renders: [Chorus] header + chord line + lyric line.
        // The recall renders: [Chorus] header + chord line + lyric line again.
        // Total: 6 non-empty lines (3 original + 3 recall). No extra blank lines
        // introduced by replayed page-control directives.
        let non_empty_count = chorus_section_lines
            .iter()
            .filter(|l| !l.is_empty())
            .count();
        assert_eq!(
            non_empty_count, 6,
            "expected 6 non-empty output lines (3 original + 3 recall), got {non_empty_count}; \
             output:\n{output}"
        );
    }
}

#[cfg(test)]
mod define_display_tests {
    use super::*;

    #[test]
    fn test_auto_diagram_title_uses_define_display_name() {
        let song = chordsketch_chordpro::parse(
            "{define: Am base-fret 1 frets x 0 2 2 1 0 display=\"Aminor\"}\n\
             {diagrams: guitar}\n[Am]Hi",
        )
        .unwrap();
        let output = render_song(&song);
        let diagrams = output
            .split("[Chord Diagrams]")
            .nth(1)
            .expect("auto diagram block must be rendered");
        assert!(
            diagrams.contains("Aminor"),
            "the auto diagram's title must use the define's display name; got: {diagrams}"
        );
    }

    #[test]
    fn test_auto_keyboard_diagram_title_uses_define_display_name() {
        let song = chordsketch_chordpro::parse(
            "{define: Am keys 57 60 64 display=\"Aminor\"}\n{diagrams: piano}\n[Am]Hi",
        )
        .unwrap();
        let output = render_song(&song);
        let diagrams = output
            .split("[Chord Diagrams]")
            .nth(1)
            .expect("auto diagram block must be rendered");
        assert!(
            diagrams.contains("Aminor"),
            "the auto keyboard diagram's title must use the define's display name; got: {diagrams}"
        );
    }
}

#[cfg(test)]
mod delegate_tests {
    use super::*;

    // -- Notation blocks (#1971): body is skipped, warning is captured,
    //    placeholder line renders. Parity with the PDF renderer's
    //    behaviour from #1825/#1968.

    #[test]
    fn test_render_abc_section() {
        let input = "{start_of_abc}\nX:1\nK:G\n{end_of_abc}";
        let output = render(input);
        assert!(output.contains("[ABC]"));
        assert!(
            !output.contains("X:1"),
            "ABC body must not leak into text output; got:\n{output}"
        );
        assert!(output.contains("[ABC block omitted"));
    }

    #[test]
    fn test_render_abc_section_with_label() {
        let input = "{start_of_abc: Melody}\nX:1\n{end_of_abc}";
        let output = render(input);
        // Section header + placeholder; body is gone.
        assert!(output.contains("[ABC: Melody]"));
        assert!(!output.contains("X:1"));
        assert!(output.contains("[ABC block omitted"));
    }

    #[test]
    fn test_render_abc_section_emits_warning() {
        let input = "{start_of_abc}\nX:1\n{end_of_abc}";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            result.warnings.iter().any(|w| w.message.contains("ABC")),
            "expected an ABC warning; got {:?}",
            result.warnings,
        );
    }

    #[test]
    fn test_render_ly_section() {
        let input = "{start_of_ly}\n\\relative c' { c4 d }\n{end_of_ly}";
        let output = render(input);
        assert!(output.contains("[Lilypond]"));
        assert!(!output.contains("\\relative"));
        assert!(output.contains("[Lilypond block omitted"));
    }

    #[test]
    fn test_render_svg_section() {
        let input = "{start_of_svg}\n<svg><circle/></svg>\n{end_of_svg}";
        let output = render(input);
        assert!(output.contains("[SVG]"));
        assert!(!output.contains("<circle"));
        assert!(output.contains("[SVG block omitted"));
    }

    #[test]
    fn test_render_textblock_section() {
        // `{start_of_textblock}` is NOT a notation block — body must
        // continue to render as plain text. Guard against accidental
        // inclusion in the notation skip window.
        let input = "{start_of_textblock}\nPreformatted text\n{end_of_textblock}";
        let output = render(input);
        assert!(output.contains("[Textblock]"));
        assert!(output.contains("Preformatted text"));
    }

    #[test]
    fn test_render_musicxml_section() {
        let input =
            "{start_of_musicxml}\n<score-partwise>notes</score-partwise>\n{end_of_musicxml}";
        let output = render(input);
        assert!(output.contains("[MusicXML]"));
        assert!(!output.contains("<score-partwise"));
        assert!(output.contains("[MusicXML block omitted"));
    }

    #[test]
    fn test_render_musicxml_section_with_label() {
        let input = "{start_of_musicxml: Score}\n<score-partwise/>\n{end_of_musicxml}";
        let output = render(input);
        assert!(output.contains("[MusicXML: Score]"));
        assert!(output.contains("[MusicXML block omitted"));
        // Negative assertion — body must not leak even when the
        // section header carries a label. Mirrors the unlabelled
        // variant so a future regression touching either code path
        // fails here.
        assert!(
            !output.contains("<score-partwise"),
            "MusicXML body must not leak into text output; got:\n{output}"
        );
    }

    // #1974 — edge-case coverage for the notation-block skip window.
    // Mirrors the tests added to the PDF renderer in #1969 so both
    // skip-and-warn implementations are guarded by the same set of
    // scenarios.

    #[test]
    fn test_text_notation_block_inside_chorus_is_excluded_from_recall() {
        let input = "{start_of_chorus}\n\
                     [G]Sing along\n\
                     {start_of_abc}\n\
                     X:1\n\
                     {end_of_abc}\n\
                     [C]another line\n\
                     {end_of_chorus}\n\
                     {chorus}\n";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        // One ABC block seen once → exactly one ABC warning. A recall
        // that re-emitted the placeholder would double this.
        let abc_warnings = result
            .warnings
            .iter()
            .filter(|w| w.message.contains("ABC"))
            .count();
        assert_eq!(
            abc_warnings, 1,
            "exactly one ABC warning expected (recall must not re-emit); got {:?}",
            result.warnings,
        );
        assert!(result.output.contains("Sing along"));
        assert!(result.output.contains("another line"));
    }

    #[test]
    fn test_text_unterminated_notation_block_renders_without_panic() {
        let input = "[C]Before\n{start_of_abc}\nX:1\nK:C\n";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            result.warnings.iter().any(|w| w.message.contains("ABC")),
            "unterminated ABC block should still emit the warning; got {:?}",
            result.warnings,
        );
        assert!(result.output.contains("Before"));
        assert!(result.output.contains("[ABC block omitted"));
        // Body must not leak even though no EndOf was seen.
        assert!(!result.output.contains("X:1"));
        assert!(!result.output.contains("K:C"));
    }

    #[test]
    fn test_text_stray_end_of_notation_is_silently_ignored() {
        let input = "[C]Hello\n{end_of_abc}\n[D]World\n";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.message.contains("ABC") && w.message.contains("omitted")),
            "stray `end_of_abc` must not trigger the notation-block warning; got {:?}",
            result.warnings,
        );
        assert!(result.output.contains("Hello"));
        assert!(result.output.contains("World"));
    }

    #[test]
    fn test_delegate_verbatim_no_chords() {
        let input = "{start_of_textblock}\n[Am]Not a chord\n{end_of_textblock}";
        let output = render(input);
        assert!(output.contains("[Am]Not a chord"));
    }

    // -- inline markup rendering (plain text strips all tags) ------------------

    #[test]
    fn test_markup_stripped_in_text_output() {
        let output = render("Hello <b>bold</b> world");
        assert!(output.contains("Hello bold world"));
        assert!(!output.contains("<b>"));
        assert!(!output.contains("</b>"));
    }

    #[test]
    fn test_markup_stripped_with_chord() {
        let output = render("[Am]Hello <b>bold</b> world");
        assert!(output.contains("Am"));
        assert!(output.contains("Hello bold world"));
        assert!(!output.contains("<b>"));
    }

    #[test]
    fn test_span_markup_stripped_in_text_output() {
        let output = render(r#"<span foreground="red">red text</span>"#);
        assert!(output.contains("red text"));
        assert!(!output.contains("<span"));
        assert!(!output.contains("foreground"));
    }

    // --- Unicode display width alignment ---

    #[test]
    fn test_render_tab_in_lyrics_keeps_chord_above_following_lyrics() {
        let output = render("[C]a\tb[D]x");
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[1], "a       bx");
        let chord_col = lines[0].find('D').unwrap();
        let lyric_col = lines[1].find('x').unwrap();
        assert_eq!(chord_col, lyric_col);
        assert!(!output.contains('\t'));
    }

    #[test]
    fn test_render_tab_after_chord_column_advances_to_next_tab_stop() {
        let output = render("[C]abc\t[D]x");
        assert_eq!(output, "C       D\nabc     x\n");
    }

    #[test]
    fn test_render_tab_in_lyrics_without_chords_is_expanded() {
        assert_eq!(render("ab\tcd"), "ab      cd\n");
    }

    #[test]
    fn test_render_tab_stop_counts_wide_characters_as_two_columns() {
        assert_eq!(render("\u{65e5}\tx"), "\u{65e5}      x\n");
    }

    #[test]
    fn test_render_tab_after_several_chord_segments_uses_the_running_column() {
        assert_eq!(render("[C]a[D]bc[Em7]d\te"), "C D Em7\na bcd   e\n");
    }

    #[test]
    fn test_render_one_line_with_many_chord_segments_finishes_quickly() {
        let input = "[C]a".repeat(100_000);
        let start = std::time::Instant::now();
        let output = render(&input);
        assert_eq!(output.lines().count(), 2);
        assert!(
            start.elapsed() < std::time::Duration::from_secs(5),
            "took {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn test_render_with_warnings_unicode_accidental_chords_render_with_symbols() {
        let songs =
            vec![chordsketch_chordpro::parse("[B\u{266D}]a [C\u{266F}m]b [E\u{266D}13]c").unwrap()];
        let result = render_songs_with_warnings(&songs, 0, &Config::defaults());
        assert!(
            result
                .output
                .starts_with("B\u{266D} C\u{266F}m E\u{266D}13\n"),
            "{:?}",
            result.output
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("E\u{266D}7(9,11,13)")),
            "{:?}",
            result.warnings
        );
    }

    #[test]
    fn test_render_fullwidth_cjk_alignment() {
        // Full-width CJK characters are 2 columns wide
        let input = "[C]日本語";
        let output = render(input);
        // "日本語" = 3×2 = 6 display columns, "C" = 1 → pad chord by 5
        assert_eq!(output, "C\n日本語\n");
    }

    #[test]
    fn test_render_mixed_width_alignment() {
        // Mix of ASCII (width 1) and CJK (width 2)
        let input = "[Am]hello世界 [G]test";
        let output = render(input);
        // "hello世界 " = 5 + 4 + 1 = 10, "Am" = 2 → pad chord by 8
        // "test" = 4, "G" = 1 → pad chord by 3
        assert_eq!(output, "Am        G\nhello世界 test\n");
    }

    #[test]
    fn test_render_image_placeholder() {
        let input = "{image: src=photo.jpg}";
        let output = render(input);
        assert!(output.contains("[Image: photo.jpg]"));
    }

    #[test]
    fn test_render_image_placeholder_with_path() {
        let input = "{image: src=images/cover.png width=200}";
        let output = render(input);
        assert!(output.contains("[Image: images/cover.png]"));
    }

    #[test]
    fn test_render_image_empty_src_suppressed() {
        let input = "{image}";
        let output = render(input);
        assert!(!output.contains("[Image"));
    }

    #[test]
    fn test_render_image_empty_src_with_other_attrs_suppressed() {
        let input = "{image: width=200 height=100}";
        let output = render(input);
        assert!(!output.contains("[Image"));
    }

    #[test]
    fn test_render_image_dangerous_scheme_rejected() {
        // #1832: text renderer must reject the same URI schemes HTML does.
        let song = chordsketch_chordpro::parse("{image: src=\"javascript:alert(1)\"}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            !result.output.contains("[Image"),
            "javascript: src must not reach text output: {}",
            result.output
        );
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("javascript")),
            "expected a warning mentioning the rejected src; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_render_image_file_uri_rejected() {
        let song = chordsketch_chordpro::parse("{image: src=\"file:///etc/passwd\"}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            !result.output.contains("[Image"),
            "file: src must not reach text output"
        );
        // Sister-site parity with `test_render_image_dangerous_scheme_rejected`:
        // silent rejection is not enough — the renderer must surface a
        // warning so users know the `{image}` directive was dropped.
        assert!(
            result.warnings.iter().any(|w| w.message.contains("file")),
            "expected a warning mentioning the rejected src; got {:?}",
            result.warnings
        );
    }

    // -- {capo} validation parity (#1834) ---------------------------------

    #[test]
    fn test_capo_out_of_range_emits_warning() {
        let song = chordsketch_chordpro::parse("{title: T}\n{capo: 999}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("capo") && w.message.contains("999")),
            "expected out-of-range {{capo}} warning; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_capo_non_numeric_emits_warning() {
        let song = chordsketch_chordpro::parse("{title: T}\n{capo: foo}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("capo") && w.message.contains("foo")),
            "expected non-integer {{capo}} warning; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_capo_in_range_is_silent() {
        let song = chordsketch_chordpro::parse("{title: T}\n{capo: 5}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            !result.warnings.iter().any(|w| w.message.contains("capo")),
            "valid {{capo: 5}} should not warn; got {:?}",
            result.warnings
        );
    }

    // -- settings.strict missing-{key} warning (R6.100.0, #2291) ----------

    #[test]
    fn test_strict_off_with_missing_key_is_silent() {
        let song = chordsketch_chordpro::parse("{title: T}").unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.message.contains("settings.strict")),
            "default settings.strict=false must not warn on missing {{key}}; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_strict_on_with_missing_key_warns() {
        let song = chordsketch_chordpro::parse("{title: T}").unwrap();
        let cfg = Config::defaults()
            .with_define("settings.strict=true")
            .unwrap();
        let result = render_song_with_warnings(&song, 0, &cfg);
        assert!(
            result
                .warnings
                .iter()
                .any(|w| w.message.contains("{key}") && w.message.contains("settings.strict")),
            "expected missing-{{key}} warning under settings.strict; got {:?}",
            result.warnings
        );
    }

    #[test]
    fn test_strict_on_with_present_key_is_silent() {
        let song = chordsketch_chordpro::parse("{title: T}\n{key: G}").unwrap();
        let cfg = Config::defaults()
            .with_define("settings.strict=true")
            .unwrap();
        let result = render_song_with_warnings(&song, 0, &cfg);
        assert!(
            !result
                .warnings
                .iter()
                .any(|w| w.message.contains("settings.strict")),
            "settings.strict warning must not fire when {{key}} is present; got {:?}",
            result.warnings
        );
    }

    // -- MAX_WARNINGS cap (#1833) -----------------------------------------

    #[test]
    fn test_max_warnings_truncates() {
        // Generate many bad {transpose} lines so every one emits a warning.
        let mut input = String::from("{title: T}\n");
        for _ in 0..(MAX_WARNINGS + 50) {
            input.push_str("{transpose: not-a-number}\n");
        }
        let song = chordsketch_chordpro::parse(&input).unwrap();
        let result = render_song_with_warnings(&song, 0, &Config::defaults());
        assert_eq!(
            result.warnings.len(),
            MAX_WARNINGS + 1,
            "expected exactly MAX_WARNINGS warnings plus one truncation marker"
        );
        assert!(
            result
                .warnings
                .last()
                .unwrap()
                .message
                .contains("MAX_WARNINGS"),
            "last entry must be the truncation marker; got {:?}",
            result.warnings.last()
        );
    }

    // -- Selector filtering integration (#320) --

    #[test]
    fn test_selector_filtering_removes_non_matching_directive() {
        let input = "{title: Song}\n{textfont-piano: Courier}\n[Am]Hello";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let ctx = chordsketch_chordpro::selector::SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        // The piano textfont directive should be absent from the filtered song.
        let has_textfont = filtered.lines.iter().any(|l| {
            matches!(l, chordsketch_chordpro::ast::Line::Directive(d) if d.kind == chordsketch_chordpro::ast::DirectiveKind::TextFont)
        });
        assert!(
            !has_textfont,
            "piano textfont directive should be removed for guitar context"
        );
        let output = render_song(&filtered);
        assert!(output.contains("Hello"), "lyrics should survive filtering");
    }

    #[test]
    fn test_selector_filtering_removes_section_with_contents() {
        let input = "{title: Song}\n{start_of_chorus-piano}\n[C]Piano only\n{end_of_chorus-piano}\n[Am]Guitar verse";
        let song = chordsketch_chordpro::parse(input).unwrap();
        let ctx = chordsketch_chordpro::selector::SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        let output = render_song(&filtered);
        assert!(
            !output.contains("Piano only"),
            "piano chorus should be removed for guitar context"
        );
        assert!(
            output.contains("Guitar verse"),
            "unselectored content should remain"
        );
    }

    // -- auto-inject ASCII diagram block (issue #1140) ----------------------------

    #[test]
    fn test_diagrams_auto_inject_text() {
        let output = render("{diagrams}\n[Am]Hello");
        assert!(
            output.contains("[Chord Diagrams]"),
            "text output should include Chord Diagrams header"
        );
        assert!(output.contains("Am"), "Am ASCII diagram expected");
        // Am = x o 2 2 1 o (guitar open position)
        assert!(output.contains("x o"), "Am fret pattern expected");
    }

    #[test]
    fn test_no_diagrams_suppresses_text_inject() {
        let output = render("{no_diagrams}\n[Am]Hello");
        assert!(
            !output.contains("[Chord Diagrams]"),
            "{{no_diagrams}} should suppress ASCII diagram block"
        );
    }

    #[test]
    fn test_diagrams_off_suppresses_text_inject() {
        let output = render("{diagrams: off}\n[Am]Hello");
        assert!(
            !output.contains("[Chord Diagrams]"),
            "{{diagrams: off}} should suppress ASCII diagram block"
        );
    }

    #[test]
    fn test_diagrams_charango_directive_draws_charango_diagrams() {
        // `{diagrams: charango}` picks the instrument, so the list matches the one
        // drawn when charango is the configured default instrument.
        let from_directive = render("{diagrams: charango}\n[Am]Hello");
        let from_config = render_song_with_transpose(
            &chordsketch_chordpro::parse("{diagrams}\n[Am]Hello").unwrap(),
            0,
            &Config::defaults()
                .with_define("instrument.type=charango")
                .unwrap(),
        );
        assert!(
            from_directive.contains("[Chord Diagrams]"),
            "{from_directive}"
        );
        assert_eq!(from_directive, from_config);
        assert_ne!(
            from_directive,
            render("{diagrams: guitar}\n[Am]Hello"),
            "charango diagrams are not the guitar diagrams"
        );
        assert_ne!(
            from_directive,
            render("{diagrams: ukulele}\n[Am]Hello"),
            "charango diagrams are not the ukulele diagrams"
        );
    }

    #[test]
    fn test_diagrams_piano_auto_inject_text() {
        let output = render("{diagrams: piano}\n[Am]Hello [C]world");
        assert!(
            output.contains("[Chord Diagrams]"),
            "piano instrument should include Chord Diagrams header"
        );
        // Text renderer emits chord name + key numbers (no ASCII art for piano).
        assert!(output.contains("Am:"), "Am entry expected");
        assert!(output.contains("C:"), "C entry expected");
        assert!(output.contains("keys"), "key list label expected");
    }

    #[test]
    fn test_diagrams_piano_auto_inject_typesets_accidentals() {
        // Regression: the keyboard-diagram title must typeset its accidentals
        // (`Bb` → `B♭`, `F#` → `F♯`) to match the fretted ASCII diagram and the
        // chord-name typography every other surface applies.
        let output = render("{diagrams: piano}\n[Bb]Hello [F#m]world");
        assert!(
            output.contains("B\u{266D}: keys"),
            "keyboard title should typeset the flat root: {output}"
        );
        assert!(
            output.contains("F\u{266F}m: keys"),
            "keyboard title should typeset the sharp root: {output}"
        );
        assert!(
            !output.contains("Bb: keys") && !output.contains("F#m: keys"),
            "keyboard title must not show ASCII accidentals: {output}"
        );
    }

    #[test]
    fn test_render_decomposed_diacritics_alignment() {
        // "e\u{0301}" is a decomposed e-acute (U+0065 + U+0301 combining acute).
        // The combining character has zero display width, so the word "cafe\u{0301}"
        // should have the same display width (4 columns) as "cafe".
        // This should produce identical alignment to composed "café".
        let input = "[Em]cafe\u{0301} [D]world";
        let output = render(input);
        // "cafe\u{0301} " = 5 display columns (4 + 0 + 1), "Em" = 2 → pad chord by 3
        // Matches composed form: "[Em]café [D]résumé" → "Em   D"
        assert_eq!(output, "Em   D\ncafe\u{0301} world\n");
    }

    fn assert_no_terminal_controls(output: &str) {
        let leaked: Vec<char> = output
            .chars()
            .filter(|c| c.is_control() && *c != '\t' && *c != '\n')
            .collect();
        assert!(
            leaked.is_empty(),
            "control characters leaked: {leaked:?} in {output:?}"
        );
    }

    #[test]
    fn test_render_title_with_osc_title_sequence_replaces_escape_and_bel() {
        let output = render("{title: T\u{1b}]0;pwn\u{7}}");
        assert_no_terminal_controls(&output);
        assert_eq!(output, "T\u{FFFD}]0;pwn\u{FFFD}\n");
    }

    #[test]
    fn test_render_comment_with_osc52_clipboard_write_replaces_escape_and_bel() {
        let output = render("{comment: \u{1b}]52;c;AAAA\u{7}x}");
        assert_no_terminal_controls(&output);
        assert!(output.contains("\u{FFFD}]52;c;AAAA\u{FFFD}x"), "{output:?}");
    }

    #[test]
    fn test_render_lyrics_with_reset_escape_and_c1_csi_replaces_both() {
        let output = render("before\u{1b}c middle\u{9b}2J after");
        assert_no_terminal_controls(&output);
        assert_eq!(output, "before\u{FFFD}c middle\u{FFFD}2J after\n");
    }

    #[test]
    fn test_render_chords_over_lyrics_with_controls_keeps_columns_aligned() {
        let output = render("[C]a\u{1b}b[D]x");
        assert_no_terminal_controls(&output);
        assert_eq!(output, "C  D\na\u{FFFD}bx\n");
    }

    #[test]
    fn test_render_chord_name_with_control_replaces_it() {
        let output = render("[C\u{1b}c]word");
        assert_no_terminal_controls(&output);
    }

    #[test]
    fn test_render_lyrics_with_tab_and_newline_expands_tab_and_keeps_newline() {
        assert_eq!(render("a\tb\nc"), "a       b\nc\n");
    }

    #[test]
    fn test_render_songs_with_controls_in_each_song_replaces_them() {
        let songs = vec![
            chordsketch_chordpro::parse("{title: A\u{7}}").unwrap(),
            chordsketch_chordpro::parse("{title: B\u{9b}}").unwrap(),
        ];
        let output = render_songs(&songs);
        assert_no_terminal_controls(&output);
        assert_eq!(output, "A\u{FFFD}\n\nB\u{FFFD}\n");
    }

    #[test]
    fn test_render_all_c0_c1_and_del_except_tab_and_newline_are_replaced() {
        let controls: String = ('\u{0}'..='\u{1f}')
            .chain('\u{7f}'..='\u{9f}')
            .filter(|c| *c != '\t' && *c != '\n')
            .collect();
        let output = render(&format!("x{controls}y"));
        assert_no_terminal_controls(&output);
        assert_eq!(
            output.chars().filter(|c| *c == '\u{FFFD}').count(),
            controls.chars().count()
        );
    }
}

#[cfg(test)]
mod configured_transpose_tests {
    use super::*;

    #[test]
    fn configured_transpose_renders_like_the_same_transpose_argument() {
        let song = chordsketch_chordpro::parse("{key: C}\n[C]La").unwrap();
        let configured = Config::defaults()
            .with_define("settings.transpose=2")
            .unwrap();
        assert_eq!(
            render_song_with_transpose(&song, 0, &configured),
            render_song_with_transpose(&song, 2, &Config::defaults())
        );
    }

    #[test]
    fn configured_transpose_moves_the_diagram_titles_with_the_chords() {
        let song = chordsketch_chordpro::parse("{diagrams}\n[C]La [G]la").unwrap();
        let configured = Config::defaults()
            .with_define("settings.transpose=1")
            .unwrap();
        assert_eq!(
            render_song_with_transpose(&song, 0, &configured),
            render_song_with_transpose(&song, 1, &Config::defaults())
        );
    }
}
