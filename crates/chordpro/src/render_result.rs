//! Structured render result type for capturing warnings during rendering,
//! plus the canonical warning-accumulation helpers used by every renderer.
//!
//! Shared by `chordsketch-render-text`, `chordsketch-render-html`, and
//! `chordsketch-render-pdf`. Consolidating the helpers here eliminates
//! three maintenance points for the same logic (issue #1874).

use crate::ast::{CapoValidation, Directive, DirectiveKind, Line, Metadata, Song};
use crate::config::Config;
use crate::input_limit::MAX_INPUT_BYTES;
use crate::render_options::RenderError;
use crate::token::Position;
use crate::warning::{MAX_WARNINGS, Warning, WarningKind};

/// Push a warning into the renderer's accumulator, enforcing
/// [`MAX_WARNINGS`].
///
/// Once the cap is reached the function pushes a single truncation
/// marker in place of the overflowing warning and silently ignores
/// every subsequent warning in the same pass. Every renderer
/// (`render-text`, `render-html`, `render-pdf`) calls this helper so
/// the cap behaviour is identical across output formats.
pub fn push_warning(warnings: &mut Vec<Warning>, warning: Warning) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(warning);
    } else if warnings.len() == MAX_WARNINGS {
        warnings.push(Warning::new(
            WarningKind::Truncated,
            format!("additional warnings suppressed; MAX_WARNINGS ({MAX_WARNINGS}) reached"),
        ));
    }
}

/// Parses `input` leniently and renders every song in it, reporting each
/// line the parser had to drop ahead of the renderer's own warnings.
pub fn render_lenient<T>(
    input: &str,
    render: impl FnOnce(&[Song]) -> RenderResult<T>,
) -> RenderResult<T> {
    let parsed = crate::parser::parse_multi_lenient(input);
    let mut warnings = Vec::new();
    for error in parsed.results.iter().flat_map(|result| &result.errors) {
        push_warning(&mut warnings, Warning::from(error));
    }
    let rendered = render(&parsed.into_songs());
    for warning in rendered.warnings {
        push_warning(&mut warnings, warning);
    }
    RenderResult::with_warnings(rendered.output, warnings)
}

/// [`render_lenient`] for a renderer's public entry point: a source over the
/// input size limit renders nothing and is an error.
pub fn render_source<T>(
    input: &str,
    render: impl FnOnce(&[Song]) -> RenderResult<T>,
) -> Result<RenderResult<T>, RenderError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(RenderError::InputTooLarge {
            size: input.len(),
            limit: MAX_INPUT_BYTES,
        });
    }
    Ok(render_lenient(input, render))
}

fn find_directive(
    song: &Song,
    from: usize,
    matches: impl Fn(&Directive) -> bool,
) -> Option<(usize, Option<Position>)> {
    song.lines
        .iter()
        .enumerate()
        .skip(from)
        .find_map(|(index, line)| match line {
            Line::Directive(d) if matches(d) => Some((index + 1, d.position)),
            _ => None,
        })
}

fn sets_capo(directive: &Directive) -> bool {
    directive.selector.is_none()
        && directive.value.is_some()
        && match &directive.kind {
            DirectiveKind::Capo => true,
            DirectiveKind::Meta(key) => key.eq_ignore_ascii_case("capo"),
            _ => false,
        }
}

/// Validate the `{capo}` metadata value at the render boundary and push
/// a warning for any value outside `1..=24` (issue #1834).
///
/// Renderers call this helper once at the top of their main entry point
/// so the validation message is byte-identical across output formats —
/// a user who pipes the same `.cho` file to text, HTML, and PDF now
/// sees the same warning regardless of which renderer they chose.
pub fn validate_capo(song: &Song, warnings: &mut Vec<Warning>) {
    // The "rendered as no capo" suffix mirrors what the renderer
    // pipeline actually does with the invalid value
    // (`effective_transpose` receives `capo = 0` and the chord-line
    // shift collapses), so a user who sees the warning understands
    // both *what* was wrong with their input and *what* the output
    // they are looking at represents.
    let message = match song.metadata.capo_validated() {
        CapoValidation::Unset | CapoValidation::Valid(_) => return,
        CapoValidation::OutOfRange(n) => format!(
            "{{capo}} value {n} out of range (expected 1..=24); ignored \
             (rendered as no capo)"
        ),
        CapoValidation::NotInteger(raw) => format!(
            "{{capo}} value {raw:?} is not a valid integer; ignored \
             (rendered as no capo)"
        ),
    };
    let position = song
        .lines
        .iter()
        .rev()
        .find_map(|line| match line {
            Line::Directive(d) if sets_capo(d) => Some(d.position),
            _ => None,
        })
        .flatten();
    push_warning(
        warnings,
        Warning::new(WarningKind::InvalidCapo, message).at(position),
    );
}

/// Walk the song and push a warning when more than one `{capo}` directive
/// is present, mirroring Perl ChordPro's behaviour
/// (`lib/ChordPro/Song.pm::dir_capo`: `do_warn("Multiple capo settings may
/// yield surprising results.")`).
///
/// `{capo}` is modelled as a song-global last-wins value in the AST
/// (`Metadata.capo: Option<String>`), matching Perl's `$capo` scalar —
/// the spec does not define positional capo semantics. This helper exists
/// so users who do try to write multiple `{capo}` directives get the same
/// surprised-results warning Perl emits, regardless of which renderer
/// produced the output.
///
/// Counts unselectored `Capo` directives (the same ones
/// `Parser::populate_metadata` writes into `Metadata.capo`) so the warning
/// fires exactly when the AST contains a state we cannot faithfully
/// reproduce in a single capo slot.
pub fn validate_multiple_capo(song: &Song, warnings: &mut Vec<Warning>) {
    let Some((next, _)) = find_directive(song, 0, sets_capo) else {
        return;
    };
    if let Some((_, position)) = find_directive(song, next, sets_capo) {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::MultipleCapo,
                "Multiple capo settings may yield surprising results.",
            )
            .at(position),
        );
    }
}

/// Validate strict-mode requirements at the render boundary and push a
/// warning when `settings.strict` is true and the song does not declare a
/// `{key}` directive (ChordPro R6.100.0).
///
/// Renderers call this helper alongside [`validate_capo`] so the warning
/// message is byte-identical across output formats — a user who pipes the
/// same `.cho` file to text, HTML, and PDF sees the same warning regardless
/// of which renderer they chose.
pub fn validate_strict_key(metadata: &Metadata, config: &Config, warnings: &mut Vec<Warning>) {
    if config.get_path("settings.strict").as_bool() != Some(true) {
        return;
    }
    if metadata.key.is_none() {
        push_warning(
            warnings,
            Warning::new(
                WarningKind::MissingKey,
                "song does not declare a {key} directive (settings.strict)",
            ),
        );
    }
}

/// Validate every `{key}` directive value at the render boundary and push a
/// warning for any value [`crate::key::parse_key`] does not recognise as a key
/// (issue #2665).
///
/// The parser is **lenient**: the common human key spellings —
/// `Gm` / `G m` / `G minor` / `Gminor` / `G min`, `G` / `G major`, and the
/// church modes — are all recognised and render in their canonical form, so
/// they do NOT warn. The warning fires only for values that are not keys at
/// all: a chord extension on a key (`{key: G7}`, `{key: Gm7}`), a non-note
/// root (`{key: H}`), or other garbage. Those render verbatim (no
/// key-signature glyph, no audition), and this warning tells the user the
/// value wasn't understood as a key.
///
/// Walks [`Metadata::keys`] so mid-song `{key}` changes are validated too, not
/// only the last-wins [`Metadata::key`]. Renderers call this helper alongside
/// [`validate_capo`] so the message is byte-identical across output formats.
pub fn validate_keys(song: &Song, warnings: &mut Vec<Warning>) {
    let mut from = 0;
    for raw in &song.metadata.keys {
        if crate::key::parse_key(raw).is_some() {
            continue;
        }
        let found = find_directive(song, from, |d| {
            d.selector.is_none() && d.value.as_deref().is_some_and(|v| v.trim() == raw)
        });
        if let Some((next, _)) = found {
            from = next;
        }
        push_warning(
            warnings,
            Warning::new(
                WarningKind::InvalidKey,
                format!(
                    "{{key}} value {raw:?} is not a valid key (expected e.g. \"G minor\", \
                     \"G major\", or \"G dorian\" for a mode); rendered \
                     verbatim, untransposed"
                ),
            )
            .at(found.and_then(|(_, position)| position)),
        );
    }
}

/// Walk the song and push a warning for every chord written in ChordSketch's
/// rejected ambiguous notation — a bare extended "stack" (`G13`, `Cm9`) or a
/// seventh-less parenthesised tension (`C(9)`) — pointing the user at the
/// explicit spelling.
///
/// ChordSketch still parses and renders the ambiguous form (the chord's tones
/// and printed name are unchanged); this warning is the read-side half of the
/// decision: the editor never *produces* ambiguous notation, and when one is
/// read back the render boundary explains how to write it unambiguously. The
/// source is never rewritten automatically.
///
/// Each distinct ambiguous chord name warns once, in first-appearance order, so
/// a song that repeats `[G13]` forty times produces one warning rather than
/// forty. Renderers call this helper alongside [`validate_keys`] so the message
/// is byte-identical across output formats.
pub fn validate_ambiguous_chords(song: &Song, warnings: &mut Vec<Warning>) {
    // `HashSet` (not `Vec::contains`) keeps the per-chord dedup check O(1), so a
    // pathological song with many distinct chords stays linear rather than
    // O(n²). Once the warning cap is reached there is nothing left to emit, so
    // the walk stops — bounding both work and the `seen` set's memory on
    // adversarial input.
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for line in &song.lines {
        if warnings.len() >= MAX_WARNINGS {
            return;
        }
        let Line::Lyrics(lyrics) = line else { continue };
        for segment in &lyrics.segments {
            let Some(chord) = &segment.chord else {
                continue;
            };
            if !seen.insert(chord.name.as_str()) {
                continue;
            }
            if let Some(suggestion) = crate::chord::suggest_canonical_chord(&chord.name) {
                let alt = match &suggestion.alternative {
                    Some(a) => format!(" (or {a})"),
                    None => String::new(),
                };
                push_warning(
                    warnings,
                    Warning::new(
                        WarningKind::AmbiguousChord,
                        format!(
                            "chord {name:?} uses ambiguous extended notation; rendered as \
                             {canonical:?}. ChordSketch prefers explicit notation — write \
                             {canonical}{alt}.",
                            name = chord.name,
                            canonical = suggestion.canonical,
                        ),
                    )
                    .at(segment.position),
                );
            }
        }
    }
}

/// Result of a render operation, containing both the rendered output
/// and any warnings produced during rendering.
///
/// Renderers collect warnings (e.g., transpose saturation, chorus recall
/// limits) into [`warnings`](Self::warnings) instead of printing them
/// directly. Callers can inspect and display warnings as they see fit.
#[derive(Debug, Clone)]
#[must_use]
#[non_exhaustive]
pub struct RenderResult<T> {
    /// The rendered output.
    pub output: T,
    /// Warnings emitted during rendering.
    pub warnings: Vec<Warning>,
}

impl<T> RenderResult<T> {
    /// Create a new `RenderResult` with the given output and no warnings.
    pub fn new(output: T) -> Self {
        Self {
            output,
            warnings: Vec::new(),
        }
    }

    /// Create a new `RenderResult` with the given output and warnings.
    pub fn with_warnings(output: T, warnings: Vec<Warning>) -> Self {
        Self { output, warnings }
    }

    /// Returns `true` if there are no warnings.
    #[must_use]
    pub fn has_warnings(&self) -> bool {
        !self.warnings.is_empty()
    }

    /// Returns `true` if the parser could not read part of the source, so the
    /// output leaves it out.
    #[must_use]
    pub fn has_parse_errors(&self) -> bool {
        self.warnings
            .iter()
            .any(|warning| warning.kind == WarningKind::ParseError)
    }

    /// Hand every warning to `sink` as `chordsketch: <warning>` and return
    /// the output.
    ///
    /// For entry points that have no structured warnings channel: each one
    /// supplies the stream warnings belong on (standard error, a browser
    /// console) and gets the same message form on every surface.
    #[must_use = "the rendered output is returned here"]
    pub fn forward_warnings(self, mut sink: impl FnMut(&str)) -> T {
        for w in &self.warnings {
            sink(&format!("chordsketch: {w}"));
        }
        self.output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(message: impl Into<String>) -> Warning {
        Warning::new(WarningKind::Unsupported, message)
    }

    fn song_with(metadata: Metadata) -> Song {
        Song {
            metadata,
            ..Song::new()
        }
    }

    #[test]
    fn test_new_has_no_warnings() {
        let result = RenderResult::new("hello");
        assert_eq!(result.output, "hello");
        assert!(result.warnings.is_empty());
        assert!(!result.has_warnings());
    }

    #[test]
    fn forward_warnings_hands_each_prefixed_warning_to_the_sink_and_returns_the_output() {
        let result =
            RenderResult::with_warnings("output", vec![warning("first"), warning("second")]);
        let mut seen = Vec::new();
        let output = result.forward_warnings(|m| seen.push(m.to_string()));
        assert_eq!(output, "output");
        assert_eq!(seen, ["chordsketch: first", "chordsketch: second"]);
    }

    #[test]
    fn forward_warnings_does_not_call_the_sink_when_there_are_no_warnings() {
        let mut calls = 0;
        let output = RenderResult::new(7).forward_warnings(|_| calls += 1);
        assert_eq!((output, calls), (7, 0));
    }

    #[test]
    fn test_with_warnings() {
        let result = RenderResult::with_warnings("output", vec![warning("warning 1")]);
        assert_eq!(result.output, "output");
        assert_eq!(result.warnings.len(), 1);
        assert!(result.has_warnings());
    }

    #[test]
    fn has_parse_errors_is_true_only_with_a_parse_error_warning() {
        let other = RenderResult::with_warnings((), vec![warning("other")]);
        assert!(!other.has_parse_errors());
        let parse = Warning::new(WarningKind::ParseError, "unclosed");
        let result = RenderResult::with_warnings((), vec![warning("other"), parse]);
        assert!(result.has_parse_errors());
    }

    #[test]
    fn render_source_returns_an_error_without_rendering_an_oversized_source() {
        let input = "a".repeat(MAX_INPUT_BYTES + 1);
        let error = render_source(&input, |_| -> RenderResult<()> {
            unreachable!("nothing is rendered")
        })
        .unwrap_err();
        assert_eq!(
            error,
            RenderError::InputTooLarge {
                size: MAX_INPUT_BYTES + 1,
                limit: MAX_INPUT_BYTES,
            }
        );
        assert_eq!(
            error.to_string(),
            "input size (10485761 bytes) exceeds maximum (10485760 bytes)"
        );
    }

    #[test]
    fn render_source_renders_a_source_of_exactly_the_limit() {
        let input = "a".repeat(MAX_INPUT_BYTES);
        let result = render_source(&input, |songs| RenderResult::new(songs.len())).unwrap();
        assert_eq!(result.output, 1);
    }

    #[test]
    fn render_source_reports_parse_errors_ahead_of_the_renderer_warnings_by_file_line() {
        let result = render_source("{title: A}\n{new_song}\n{title: B}\n[G\n", |songs| {
            RenderResult::with_warnings(songs.len(), vec![warning("from the renderer")])
        })
        .unwrap();
        assert_eq!(result.output, 2);
        assert_eq!(result.warnings[0].kind, WarningKind::ParseError);
        assert_eq!(result.warnings[0].position.map(|p| p.line), Some(4));
        assert_eq!(result.warnings[1].message, "from the renderer");
    }

    #[test]
    fn test_with_empty_warnings() {
        let result = RenderResult::with_warnings(42, Vec::new());
        assert_eq!(result.output, 42);
        assert!(!result.has_warnings());
    }

    // -- push_warning cap -------------------------------------------------

    #[test]
    fn test_push_warning_under_cap_appends() {
        let mut v: Vec<Warning> = Vec::new();
        push_warning(&mut v, warning("a"));
        push_warning(&mut v, warning("b"));
        assert_eq!(v, vec![warning("a"), warning("b")]);
    }

    #[test]
    fn test_push_warning_caps_and_truncates_once() {
        let mut v: Vec<Warning> = Vec::with_capacity(MAX_WARNINGS + 5);
        for i in 0..(MAX_WARNINGS + 50) {
            push_warning(&mut v, warning(format!("w{i}")));
        }
        assert_eq!(v.len(), MAX_WARNINGS + 1);
        assert!(
            v.last().unwrap().message.contains("MAX_WARNINGS"),
            "last entry must be the truncation marker; got {:?}",
            v.last()
        );
    }

    #[test]
    fn validator_warnings_point_at_the_line_and_column_that_caused_them() {
        let song =
            crate::parse("{title: T}\n{capo: 2}\n{key: H}\n{capo: 99}\n[C]La [G13]la").unwrap();
        let mut warnings = Vec::new();
        validate_capo(&song, &mut warnings);
        validate_keys(&song, &mut warnings);
        validate_multiple_capo(&song, &mut warnings);
        validate_ambiguous_chords(&song, &mut warnings);
        let found: Vec<_> = warnings
            .iter()
            .map(|w| (w.kind, w.position.map(|p| (p.line, p.column))))
            .collect();
        assert_eq!(
            found,
            [
                (WarningKind::InvalidCapo, Some((4, 1))),
                (WarningKind::InvalidKey, Some((3, 1))),
                (WarningKind::MultipleCapo, Some((4, 1))),
                (WarningKind::AmbiguousChord, Some((5, 7))),
            ]
        );
    }

    // -- validate_capo uniform messages -----------------------------------

    #[test]
    fn test_validate_capo_unset_and_valid_emit_nothing() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata::default();
        validate_capo(&song_with(md), &mut v);
        assert!(v.is_empty());

        let md = Metadata {
            capo: Some("5".to_string()),
            ..Metadata::default()
        };
        validate_capo(&song_with(md), &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_validate_capo_out_of_range_warns_with_value() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            capo: Some("999".to_string()),
            ..Metadata::default()
        };
        validate_capo(&song_with(md), &mut v);
        assert_eq!(v.len(), 1);
        assert!(v[0].message.contains("999") && v[0].message.contains("out of range"));
    }

    #[test]
    fn test_validate_capo_non_integer_warns_with_value() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            capo: Some("foo".to_string()),
            ..Metadata::default()
        };
        validate_capo(&song_with(md), &mut v);
        assert_eq!(v.len(), 1);
        assert!(v[0].message.contains("foo") && v[0].message.contains("not a valid integer"));
    }

    // -- validate_strict_key (R6.100.0) -----------------------------------

    fn config_with_strict(strict: bool) -> Config {
        Config::defaults()
            .with_define(&format!("settings.strict={strict}"))
            .expect("defining settings.strict must succeed")
    }

    #[test]
    fn test_validate_strict_key_default_off_emits_nothing() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata::default();
        validate_strict_key(&md, &Config::defaults(), &mut v);
        assert!(
            v.is_empty(),
            "default config has settings.strict=false; no warning expected"
        );
    }

    #[test]
    fn test_validate_strict_key_strict_off_with_missing_key_emits_nothing() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata::default();
        validate_strict_key(&md, &config_with_strict(false), &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_validate_strict_key_strict_on_with_missing_key_warns() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata::default();
        validate_strict_key(&md, &config_with_strict(true), &mut v);
        assert_eq!(v.len(), 1);
        assert!(v[0].message.contains("{key}") && v[0].message.contains("settings.strict"));
    }

    #[test]
    fn test_validate_strict_key_strict_on_with_present_key_emits_nothing() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            key: Some("C".to_string()),
            ..Metadata::default()
        };
        validate_strict_key(&md, &config_with_strict(true), &mut v);
        assert!(v.is_empty());
    }

    // -- validate_multiple_capo (Perl parity) ------------------------------

    fn parse_song(input: &str) -> crate::ast::Song {
        crate::parser::parse(input).expect("parse failed")
    }

    #[test]
    fn test_validate_multiple_capo_zero_capos_emits_nothing() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("{title: T}\n[Am]Hello");
        validate_multiple_capo(&song, &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_validate_multiple_capo_single_capo_emits_nothing() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("{capo: 2}\n[Am]Hello");
        validate_multiple_capo(&song, &mut v);
        assert!(v.is_empty());
    }

    #[test]
    fn test_validate_multiple_capo_two_capos_warns_once() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("{capo: 2}\n[Am]Hello\n{capo: 4}\n[C]World");
        validate_multiple_capo(&song, &mut v);
        assert_eq!(v.len(), 1, "expected exactly one warning");
        assert!(
            v[0].message.contains("Multiple capo settings"),
            "unexpected message: {:?}",
            v[0]
        );
    }

    #[test]
    fn test_validate_multiple_capo_three_capos_still_warns_once() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("{capo: 1}\n{capo: 2}\n{capo: 3}");
        validate_multiple_capo(&song, &mut v);
        assert_eq!(v.len(), 1);
    }

    // -- validate_keys (issue #2665) --------------------------------------

    #[test]
    fn test_validate_keys_accepts_canonical_lenient_and_modal_and_slash() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            keys: vec![
                // Canonical, lenient spellings, major words, modal, slash — all
                // recognised as keys, so none warn.
                "C".into(),
                "Gm".into(),
                "F#m".into(),
                "Cmin".into(),
                "G minor".into(),
                "G m".into(),
                "Gminor".into(),
                "G major".into(),
                "C dorian".into(),
                "G/B".into(),
            ],
            ..Metadata::default()
        };
        validate_keys(&song_with(md), &mut v);
        assert!(v.is_empty(), "recognised keys must not warn; got {v:?}");
    }

    #[test]
    fn test_validate_keys_warns_only_for_non_keys() {
        // The editor is lenient: only values that are not keys
        // at all — chord extensions, non-note roots, garbage — still warn.
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            keys: vec!["G7".into(), "H".into(), "Cmaj7".into()],
            ..Metadata::default()
        };
        validate_keys(&song_with(md), &mut v);
        assert_eq!(v.len(), 3, "one warning per non-key; got {v:?}");
        assert!(v[0].message.contains("\"G7\"") && v[0].message.contains("not a valid key"));
        assert!(v[1].message.contains("\"H\""));
    }

    #[test]
    fn test_validate_keys_message_suggests_canonical_form() {
        let mut v = Vec::<Warning>::new();
        let md = Metadata {
            keys: vec!["G7".into()],
            ..Metadata::default()
        };
        validate_keys(&song_with(md), &mut v);
        assert_eq!(v.len(), 1);
        // The message names the canonical alternatives so the user can fix it.
        assert!(v[0].message.contains("G minor") && v[0].message.contains("dorian"));
    }

    // -- validate_ambiguous_chords -----------------------------

    #[test]
    fn test_validate_ambiguous_chords_flags_bare_stack_once() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("[G13]Hello [G13]again");
        validate_ambiguous_chords(&song, &mut v);
        assert_eq!(v.len(), 1, "repeated ambiguous chord warns once; got {v:?}");
        assert!(v[0].message.contains("\"G13\"") && v[0].message.contains("G7(9,11,13)"));
        // The dominant-7-plus-13 alternative is named too.
        assert!(
            v[0].message.contains("G7(13)"),
            "unexpected message: {:?}",
            v[0]
        );
    }

    #[test]
    fn test_validate_ambiguous_chords_ignores_explicit_forms() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("[C]Hi [Cmaj7]there [C7(9,11,13)]now [Cadd9]end [Cm7b5]fin");
        validate_ambiguous_chords(&song, &mut v);
        assert!(v.is_empty(), "explicit chords must not warn; got {v:?}");
    }

    #[test]
    fn test_validate_ambiguous_chords_flags_seventhless_paren() {
        let mut v = Vec::<Warning>::new();
        let song = parse_song("[C(9)]Hello");
        validate_ambiguous_chords(&song, &mut v);
        assert_eq!(v.len(), 1);
        assert!(v[0].message.contains("C7(9)") && v[0].message.contains("Cadd9"));
    }

    #[test]
    fn test_validate_ambiguous_chords_bare_nine_has_no_alternative_clause() {
        // `C9`'s only explicit spelling is `C7(9)` (no distinct shorter form),
        // so the message names the canonical form without an "(or …)" clause.
        let mut v = Vec::<Warning>::new();
        let song = parse_song("[C9]Hello");
        validate_ambiguous_chords(&song, &mut v);
        assert_eq!(v.len(), 1);
        assert!(
            v[0].message.contains("C7(9)"),
            "unexpected message: {:?}",
            v[0]
        );
        assert!(
            !v[0].message.contains("(or "),
            "no alternative clause expected: {:?}",
            v[0]
        );
    }

    #[test]
    fn test_validate_ambiguous_chords_early_exit_at_max_warnings() {
        // The early-exit guard at the top of the `for line` loop in
        // `validate_ambiguous_chords` must fire when the `warnings` vec is
        // already at or beyond MAX_WARNINGS, so we never append more than one
        // additional "suppressed" entry beyond the cap.
        let song = parse_song("[C9]Hello [C13]world");
        let mut v: Vec<Warning> = vec![warning("placeholder"); MAX_WARNINGS];
        validate_ambiguous_chords(&song, &mut v);
        // The vec was already at the cap before the call — the early-exit
        // returns immediately without appending anything (the `push_warning`
        // overflow guard would add a suppression entry, but the outer early-
        // exit fires first).
        assert_eq!(
            v.len(),
            MAX_WARNINGS,
            "no entries should be appended when warnings is already at cap"
        );
    }

    #[test]
    fn test_validate_multiple_capo_meta_form_counts() {
        // `{meta: capo X}` is the long form Perl accepts equivalently.
        let mut v = Vec::<Warning>::new();
        let song = parse_song("{capo: 2}\n{meta: capo 4}");
        validate_multiple_capo(&song, &mut v);
        assert_eq!(v.len(), 1);
    }
}
