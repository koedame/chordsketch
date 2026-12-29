//! Selector resolution for conditional directives.
//!
//! ChordPro directives can have a selector suffix (e.g., `{textfont-piano: Courier}`)
//! that limits them to an instrument, a user, or songs that carry a metadata
//! item. A trailing `!` (`{comment-piano!: ...}`) reverses the selection. A
//! directive whose selector does not match is ignored, and a section whose
//! start directive does not match is ignored together with its content.
//!
//! The text, HTML and PDF renderers apply this through [`apply_selectors`], so
//! a caller that renders a song does not filter it first.
//!
//! # Examples
//!
//! ```
//! use chordsketch_chordpro::ast::Metadata;
//! use chordsketch_chordpro::config::Config;
//! use chordsketch_chordpro::selector::SelectorContext;
//!
//! let ctx = SelectorContext::from_config(&Config::defaults());
//! let metadata = Metadata::new();
//! assert!(ctx.matches(None, &metadata));           // No selector = always matches
//! assert!(ctx.matches(Some("guitar"), &metadata)); // The default instrument
//! assert!(!ctx.matches(Some("piano"), &metadata)); // A different instrument
//! assert!(ctx.matches(Some("piano!"), &metadata)); // Reversed
//! ```

use std::borrow::Cow;

use crate::ast::{Directive, DirectiveKind, Line, Metadata, Song};
use crate::config::Config;

/// The instrument selected when the configuration names none.
const DEFAULT_INSTRUMENT: &str = "guitar";

/// `song` as `config` selects it.
///
/// The configuration is read with the song's `{+config.*}` overrides applied,
/// so `{+config.instrument.type: piano}` selects the piano directives of that
/// song. A song without selectors is returned as it is.
///
/// The result carries no selectors, so applying this to it again changes
/// nothing: to render a song for another instrument or user than the
/// configuration names, filter it with [`SelectorContext::filter_song`]
/// before handing it to a renderer.
#[must_use]
pub fn apply_selectors<'a>(song: &'a Song, config: &Config) -> Cow<'a, Song> {
    if !has_selectors(song) {
        return Cow::Borrowed(song);
    }
    let mut reported_by_the_renderer = Vec::new();
    let config = config
        .clone()
        .with_song_overrides(&song.config_overrides(), &mut reported_by_the_renderer);
    Cow::Owned(SelectorContext::from_config(&config).filter_song(song))
}

fn has_selectors(song: &Song) -> bool {
    song.lines
        .iter()
        .any(|line| matches!(line, Line::Directive(d) if d.selector.is_some()))
}

/// Whether the metadata item `name` exists and its first value is true: not
/// empty, `0`, `false`, `null`, `no`, `none` or `off`.
fn is_set(metadata: &Metadata, name: &str) -> bool {
    let value = match name.to_ascii_lowercase().as_str() {
        "title" => metadata.title.as_ref(),
        "subtitle" => metadata.subtitles.first(),
        "artist" => metadata.artists.first(),
        "composer" => metadata.composers.first(),
        "lyricist" => metadata.lyricists.first(),
        "album" => metadata.album.as_ref(),
        "year" => metadata.year.as_ref(),
        "key" => metadata.keys.first(),
        "tempo" => metadata.tempos.first(),
        "time" => metadata.times.first(),
        "capo" => metadata.capo.as_ref(),
        "sorttitle" => metadata.sort_title.as_ref(),
        "sortartist" => metadata.sort_artist.as_ref(),
        "arranger" => metadata.arrangers.first(),
        "copyright" => metadata.copyright.as_ref(),
        "duration" => metadata.duration.as_ref(),
        "tag" => metadata.tags.first(),
        _ => metadata
            .custom
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value),
    };
    value.is_some_and(|value| {
        let value = value.trim();
        !value.is_empty()
            && !["0", "false", "null", "no", "none", "off"]
                .iter()
                .any(|falsy| value.eq_ignore_ascii_case(falsy))
    })
}

/// Context for resolving directive selectors.
///
/// Holds the active instrument type and user name. Directives with selectors
/// are tested against them, and against the metadata of the song, to decide
/// whether they apply.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct SelectorContext {
    /// The active instrument type (e.g., `"guitar"`, `"ukulele"`).
    pub instrument: Option<String>,
    /// The active user name (e.g., `"default"`, `"john"`).
    pub user: Option<String>,
}

impl SelectorContext {
    /// Create a new selector context.
    #[must_use]
    pub fn new(instrument: Option<&str>, user: Option<&str>) -> Self {
        Self {
            instrument: instrument.map(|s| s.to_ascii_lowercase()),
            user: user.map(|s| s.to_ascii_lowercase()),
        }
    }

    /// Create a context from a [`Config`].
    ///
    /// Reads `instrument.type` and `user.name` from the configuration. The
    /// instrument is `guitar` when the configuration names none.
    #[must_use]
    pub fn from_config(config: &Config) -> Self {
        let instrument = config
            .get_path("instrument.type")
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(DEFAULT_INSTRUMENT)
            .to_ascii_lowercase();
        let user = config
            .get_path("user.name")
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_ascii_lowercase());
        Self {
            instrument: Some(instrument),
            user,
        }
    }

    /// Test whether a directive selector matches this context.
    ///
    /// - `None` (no selector) → always matches
    /// - `Some(name)` → matches if `name` equals the active instrument or
    ///   user, or if `metadata` holds an item of that name with a true value.
    ///   Names are compared without regard to case.
    /// - `Some(name!)` → matches when `name` would not
    #[must_use]
    pub fn matches(&self, selector: Option<&str>, metadata: &Metadata) -> bool {
        let Some(selector) = selector else {
            return true;
        };
        let (name, reversed) = match selector.strip_suffix('!') {
            Some(name) => (name, true),
            None => (selector, false),
        };
        let selected = [&self.instrument, &self.user]
            .into_iter()
            .flatten()
            .any(|active| active.eq_ignore_ascii_case(name))
            || is_set(metadata, name);
        selected != reversed
    }

    /// Test whether `directive` applies, as [`matches`](Self::matches) does
    /// for its selector.
    #[must_use]
    pub fn matches_directive(&self, directive: &Directive, metadata: &Metadata) -> bool {
        self.matches(directive.selector.as_deref(), metadata)
    }

    /// The song as this context selects it.
    ///
    /// - Directives without selectors are kept.
    /// - Directives with a matching selector are kept, and their selector is
    ///   removed, so that filtering the result again changes nothing. A
    ///   comment directive becomes a [`Line::Comment`],
    ///   the form the renderers draw.
    /// - Directives with a selector that does not match are ignored.
    /// - A section whose start directive is ignored is ignored up to and
    ///   including its end.
    ///
    /// A selector that names a metadata item sees the items set above it in
    /// the song.
    ///
    /// The result has as many lines as `song`: an ignored line is left as an
    /// empty [`Line::SourceComment`], which
    /// is never drawn, so that line numbers still match the source. Its
    /// metadata and chord display names are those of the directives that
    /// are left.
    #[must_use]
    pub fn filter_song(&self, song: &Song) -> Song {
        let ignored = || Line::SourceComment(String::new());
        let mut lines = Vec::with_capacity(song.lines.len());
        let mut metadata = Metadata::new();
        let mut metadata_so_far = Metadata::new();
        let mut selected_definition = false;
        let mut suppress_depth: usize = 0;

        for line in &song.lines {
            let Line::Directive(directive) = line else {
                lines.push(if suppress_depth == 0 {
                    line.clone()
                } else {
                    ignored()
                });
                continue;
            };
            if suppress_depth > 0 {
                if directive.kind.is_section_start() {
                    suppress_depth += 1;
                } else if directive.kind.is_section_end() {
                    suppress_depth -= 1;
                }
                lines.push(ignored());
                continue;
            }
            if !self.matches(directive.selector.as_deref(), &metadata_so_far) {
                if directive.kind.is_section_start() {
                    suppress_depth = 1;
                }
                lines.push(ignored());
                continue;
            }
            if !matches!(directive.kind, DirectiveKind::Unknown(_)) {
                crate::parser::Parser::populate_metadata(&mut metadata_so_far, directive);
            }
            crate::parser::Parser::populate_metadata(&mut metadata, directive);
            if directive.selector.is_none() {
                lines.push(line.clone());
                continue;
            }
            selected_definition |= matches!(
                directive.kind,
                DirectiveKind::Define | DirectiveKind::ChordDirective
            );
            lines.push(match directive.kind.comment_style() {
                Some(style) => Line::Comment(style, directive.value.clone().unwrap_or_default()),
                None => {
                    let mut selected = directive.clone();
                    selected.selector = None;
                    Line::Directive(selected)
                }
            });
        }

        let mut filtered = Song { metadata, lines };
        if selected_definition {
            filtered.reapply_define_displays();
        }
        filtered
    }
}

// ===========================================================================
// Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matching_comment_with_a_selector_becomes_a_comment_line() {
        let song = crate::parse(
            "{comment-john: a}\n{ci-john: b}\n{comment_box-john: c}\n{highlight-jane: d}",
        )
        .unwrap();
        let filtered = SelectorContext::new(None, Some("john")).filter_song(&song);
        assert_eq!(
            filtered.lines,
            vec![
                crate::ast::Line::Comment(crate::ast::CommentStyle::Normal, "a".to_string()),
                crate::ast::Line::Comment(crate::ast::CommentStyle::Italic, "b".to_string()),
                crate::ast::Line::Comment(crate::ast::CommentStyle::Boxed, "c".to_string()),
                crate::ast::Line::SourceComment(String::new()),
            ]
        );
    }

    #[test]
    fn test_no_selector_always_matches() {
        let ctx = SelectorContext::default();
        assert!(ctx.matches(None, &Metadata::new()));
    }

    #[test]
    fn test_instrument_match() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        assert!(ctx.matches(Some("guitar"), &Metadata::new()));
    }

    #[test]
    fn test_instrument_mismatch() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        assert!(!ctx.matches(Some("piano"), &Metadata::new()));
    }

    #[test]
    fn test_instrument_case_insensitive() {
        let ctx = SelectorContext::new(Some("Guitar"), None);
        assert!(ctx.matches(Some("GUITAR"), &Metadata::new()));
        assert!(ctx.matches(Some("guitar"), &Metadata::new()));
    }

    #[test]
    fn test_user_match() {
        let ctx = SelectorContext::new(None, Some("john"));
        assert!(ctx.matches(Some("john"), &Metadata::new()));
    }

    #[test]
    fn test_user_mismatch() {
        let ctx = SelectorContext::new(None, Some("john"));
        assert!(!ctx.matches(Some("alice"), &Metadata::new()));
    }

    #[test]
    fn test_both_instrument_and_user() {
        let ctx = SelectorContext::new(Some("guitar"), Some("john"));
        assert!(ctx.matches(Some("guitar"), &Metadata::new()));
        assert!(ctx.matches(Some("john"), &Metadata::new()));
        assert!(!ctx.matches(Some("piano"), &Metadata::new()));
    }

    #[test]
    fn test_empty_context_rejects_selector() {
        let ctx = SelectorContext::default();
        assert!(!ctx.matches(Some("anything"), &Metadata::new()));
    }

    #[test]
    fn test_from_config() {
        let config = crate::config::Config::parse(
            r#"{"instrument": {"type": "ukulele"}, "user": {"name": "Alice"}}"#,
        )
        .unwrap();
        let ctx = SelectorContext::from_config(&config);
        assert!(ctx.matches(Some("ukulele"), &Metadata::new()));
        assert!(ctx.matches(Some("alice"), &Metadata::new())); // case-insensitive
        assert!(!ctx.matches(Some("guitar"), &Metadata::new()));
    }

    #[test]
    fn test_from_config_missing_fields() {
        let config = crate::config::Config::empty();
        let ctx = SelectorContext::from_config(&config);
        assert!(ctx.matches(None, &Metadata::new()));
        assert!(ctx.matches(Some("guitar"), &Metadata::new()));
        assert!(!ctx.matches(Some("piano"), &Metadata::new()));
        assert!(ctx.user.is_none());
    }

    #[test]
    fn test_from_config_empty_instrument_is_the_default() {
        let config = crate::config::Config::parse(r#"{"instrument": {"type": ""}}"#).unwrap();
        let ctx = SelectorContext::from_config(&config);
        assert_eq!(ctx.instrument.as_deref(), Some("guitar"));
    }

    #[test]
    fn test_from_config_whitespace_instrument_is_the_default() {
        let config = crate::config::Config::parse(r#"{"instrument": {"type": "  "}}"#).unwrap();
        let ctx = SelectorContext::from_config(&config);
        assert_eq!(ctx.instrument.as_deref(), Some("guitar"));
    }

    #[test]
    fn test_from_config_empty_user_treated_as_none() {
        let config = crate::config::Config::parse(r#"{"user": {"name": ""}}"#).unwrap();
        let ctx = SelectorContext::from_config(&config);
        assert!(ctx.user.is_none(), "empty user.name should be None");
    }

    #[test]
    fn test_from_config_whitespace_user_treated_as_none() {
        let config = crate::config::Config::parse(r#"{"user": {"name": "  "}}"#).unwrap();
        let ctx = SelectorContext::from_config(&config);
        assert!(
            ctx.user.is_none(),
            "whitespace-only user.name should be None"
        );
    }

    #[test]
    fn test_matches_directive() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        let directive = crate::ast::Directive {
            name: "textfont".to_string(),
            value: Some("Courier".to_string()),
            kind: crate::ast::DirectiveKind::TextFont,
            selector: Some("guitar".to_string()),
            position: None,
        };
        assert!(ctx.matches_directive(&directive, &Metadata::new()));
    }

    #[test]
    fn test_matches_directive_no_selector() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        let directive = crate::ast::Directive {
            name: "textfont".to_string(),
            value: Some("Courier".to_string()),
            kind: crate::ast::DirectiveKind::TextFont,
            selector: None,
            position: None,
        };
        assert!(ctx.matches_directive(&directive, &Metadata::new()));
    }

    #[test]
    fn test_matches_directive_mismatch() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        let directive = crate::ast::Directive {
            name: "textfont".to_string(),
            value: Some("Courier".to_string()),
            kind: crate::ast::DirectiveKind::TextFont,
            selector: Some("piano".to_string()),
            position: None,
        };
        assert!(!ctx.matches_directive(&directive, &Metadata::new()));
    }

    // -- edge case tests (#322) ------------------------------------------------

    #[test]
    fn test_empty_string_selector_does_not_match() {
        let ctx = SelectorContext::new(Some("guitar"), Some("john"));
        assert!(
            !ctx.matches(Some(""), &Metadata::new()),
            "empty selector should not match"
        );
    }

    #[test]
    fn test_trailing_hyphen_directive_no_selector() {
        // "title-" has an empty suffix after the hyphen — should resolve
        // without a selector since the suffix is empty.
        let (kind, sel) = crate::ast::DirectiveKind::resolve_with_selector("title-");
        // Empty suffix is rejected by the `!suffix.is_empty()` check,
        // so it falls back to Unknown("title-") with no selector.
        assert_eq!(sel, None);
        assert!(matches!(kind, crate::ast::DirectiveKind::Unknown(_)));
    }

    #[test]
    fn test_with_selector_normalizes_to_lowercase() {
        let d = crate::ast::Directive::with_selector("title", Some("Test".into()), "PIANO");
        assert_eq!(d.selector.as_deref(), Some("piano"));
    }

    // -- filter_song tests ----------------------------------------------------

    #[test]
    fn test_filter_song_keeps_matching_directives() {
        let song = crate::parse("{textfont-guitar: Courier}\nLyrics").unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        // The directive should be kept
        let has_directive = filtered
            .lines
            .iter()
            .any(|l| matches!(l, crate::ast::Line::Directive(_)));
        assert!(has_directive);
    }

    #[test]
    fn test_filter_song_removes_non_matching_directives() {
        let song = crate::parse("{textfont-piano: Courier}\nLyrics").unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        // The piano directive should be removed
        let has_directive = filtered
            .lines
            .iter()
            .any(|l| matches!(l, crate::ast::Line::Directive(_)));
        assert!(!has_directive);
    }

    #[test]
    fn test_filter_song_keeps_unselectored_directives() {
        let song = crate::parse("{textfont: Courier}\nLyrics").unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        let has_directive = filtered
            .lines
            .iter()
            .any(|l| matches!(l, crate::ast::Line::Directive(_)));
        assert!(has_directive);
    }

    #[test]
    fn test_filter_song_keeps_lyrics_and_comments() {
        let song = crate::parse("{textfont-piano: Courier}\nLyrics\n{comment: Note}").unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        let has_lyrics = filtered
            .lines
            .iter()
            .any(|l| matches!(l, crate::ast::Line::Lyrics(_)));
        assert!(has_lyrics);
    }

    #[test]
    fn test_filter_song_mixed_selectors() {
        let input = "{textfont-guitar: Courier}\n{textfont-piano: Times}\n[Am]Hello";
        let song = crate::parse(input).unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        // Should have guitar directive but not piano
        let directive_count = filtered
            .lines
            .iter()
            .filter(|l| matches!(l, crate::ast::Line::Directive(_)))
            .count();
        assert_eq!(directive_count, 1);
    }

    // -- Section content filtering (#319) ------------------------------------

    #[test]
    fn test_filter_song_removes_section_contents() {
        let input =
            "{start_of_chorus-piano}\n[C]La la la\n{end_of_chorus-piano}\n[Am]Regular lyrics";
        let song = crate::parse(input).unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        // The piano chorus and its lyrics should be removed.
        let texts: Vec<_> = filtered
            .lines
            .iter()
            .filter_map(|l| match l {
                crate::ast::Line::Lyrics(ly) => Some(ly.text()),
                _ => None,
            })
            .collect();
        assert!(
            !texts.iter().any(|t| t.contains("La la")),
            "piano chorus lyrics should be removed"
        );
        assert!(
            texts.iter().any(|t| t.contains("Regular")),
            "unselectored lyrics should remain"
        );
    }

    #[test]
    fn test_filter_song_keeps_matching_section_contents() {
        let input = "{start_of_chorus-guitar}\n[C]Guitar chorus\n{end_of_chorus-guitar}";
        let song = crate::parse(input).unwrap();
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        let has_chorus_lyrics = filtered.lines.iter().any(|l| match l {
            crate::ast::Line::Lyrics(ly) => ly.text().contains("Guitar chorus"),
            _ => false,
        });
        assert!(
            has_chorus_lyrics,
            "matching section contents should be kept"
        );
    }

    // -- Metadata re-derivation (#318) ---------------------------------------

    #[test]
    fn test_metadata_skips_selector_directives_during_parse() {
        let input = "{title: Main Title}\n{title-band: Band Title}";
        let song = crate::parse(input).unwrap();
        // During parsing, only the unselectored title should populate metadata.
        assert_eq!(
            song.metadata.title.as_deref(),
            Some("Main Title"),
            "selector-bearing title should not overwrite metadata during parsing"
        );
    }

    #[test]
    fn test_filter_song_rederives_metadata_from_matching_selector() {
        let input = "{title: Main Title}\n{title-band: Band Title}";
        let song = crate::parse(input).unwrap();
        // When filtering for "band", the band title should be applied.
        let ctx = SelectorContext::new(None, Some("band"));
        let filtered = ctx.filter_song(&song);
        assert_eq!(
            filtered.metadata.title.as_deref(),
            Some("Band Title"),
            "matching selector title should override metadata after filtering"
        );
    }

    #[test]
    fn test_filter_song_keeps_base_metadata_when_no_selector_match() {
        let input = "{title: Main Title}\n{title-band: Band Title}";
        let song = crate::parse(input).unwrap();
        // When filtering for "guitar" (no match for "band"), only the base title remains.
        let ctx = SelectorContext::new(Some("guitar"), None);
        let filtered = ctx.filter_song(&song);
        assert_eq!(
            filtered.metadata.title.as_deref(),
            Some("Main Title"),
            "base metadata should remain when selector doesn't match"
        );
    }

    fn kept_lyrics(ctx: &SelectorContext, input: &str) -> Vec<String> {
        ctx.filter_song(&crate::parse(input).unwrap())
            .lines
            .iter()
            .filter_map(|line| match line {
                Line::Lyrics(lyrics) => Some(lyrics.text()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_reversed_selector_matches_when_the_name_is_not_active() {
        let ctx = SelectorContext::new(Some("guitar"), Some("john"));
        let metadata = Metadata::new();
        assert!(ctx.matches(Some("piano!"), &metadata));
        assert!(!ctx.matches(Some("guitar!"), &metadata));
        assert!(!ctx.matches(Some("John!"), &metadata));
    }

    #[test]
    fn a_selector_naming_a_metadata_item_matches_when_its_value_is_true() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        let mut metadata = Metadata::new();
        metadata.album = Some("First".to_string());
        metadata.custom.push(("live".to_string(), "1".to_string()));
        assert!(ctx.matches(Some("album"), &metadata));
        assert!(ctx.matches(Some("live"), &metadata));
        assert!(!ctx.matches(Some("live!"), &metadata));
        assert!(!ctx.matches(Some("artist"), &metadata));
    }

    #[test]
    fn a_metadata_item_with_a_false_value_does_not_match() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        for value in ["", "  ", "0", "false", "Null", "no", "none", "OFF"] {
            let mut metadata = Metadata::new();
            metadata
                .custom
                .push(("live".to_string(), value.to_string()));
            assert!(!ctx.matches(Some("live"), &metadata), "{value:?}");
        }
    }

    #[test]
    fn a_metadata_selector_sees_the_items_above_it() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        assert_eq!(
            kept_lyrics(
                &ctx,
                "{start_of_verse-live}\nbefore\n{end_of_verse}\n{meta: live 1}\n\
                 {start_of_verse-live}\nafter\n{end_of_verse}"
            ),
            vec!["after"]
        );
    }

    #[test]
    fn a_metadata_item_set_inside_an_ignored_section_does_not_match() {
        let ctx = SelectorContext::new(Some("guitar"), None);
        assert_eq!(
            kept_lyrics(
                &ctx,
                "{start_of_verse-piano}\n{meta: live 1}\n{end_of_verse}\n\
                 {start_of_verse-live}\nlive\n{end_of_verse}\nalways"
            ),
            vec!["always"]
        );
    }

    #[test]
    fn metadata_set_inside_an_ignored_section_is_not_that_of_the_song() {
        let song = crate::parse(
            "{capo: 1}\n{key: C}\n{x: a}\n{start_of_verse-piano}\n{capo: 5}\n{key: G}\n\
             {end_of_verse}",
        )
        .unwrap();
        let metadata = SelectorContext::new(Some("guitar"), None)
            .filter_song(&song)
            .metadata;
        assert_eq!(metadata.capo.as_deref(), Some("1"));
        assert_eq!(metadata.keys, vec!["C"]);
        assert_eq!(metadata.custom, vec![("x".to_string(), "a".to_string())]);
    }

    #[test]
    fn a_filtered_song_keeps_its_line_numbers() {
        let song = crate::parse(
            "{textfont-piano: Times}\n{start_of_chorus-piano}\n[C]La\n{end_of_chorus}\nlast",
        )
        .unwrap();
        let filtered = SelectorContext::new(Some("guitar"), None).filter_song(&song);
        assert_eq!(filtered.lines.len(), song.lines.len());
        assert_eq!(filtered.lines[4], song.lines[4]);
        assert!(
            filtered.lines[..4]
                .iter()
                .all(|line| *line == Line::SourceComment(String::new()))
        );
    }

    #[test]
    fn filtering_a_filtered_song_changes_nothing() {
        let song = crate::parse("{artist-guitar: A}\n{textfont-guitar: Courier}\nLyrics").unwrap();
        let guitar = SelectorContext::new(Some("guitar"), None);
        let once = guitar.filter_song(&song);
        assert_eq!(once.metadata.artists, vec!["A"]);
        assert_eq!(guitar.filter_song(&once), once);
    }

    #[test]
    fn a_chord_is_displayed_as_the_definition_that_applies_says() {
        let source = "{define-guitar: Am display=\"guitar Am\"}\n\
                      {define-piano: Am display=\"piano Am\"}\n[Am]Hello";
        let song = crate::parse(source).unwrap();
        let displayed = |instrument: &str| {
            let filtered = SelectorContext::new(Some(instrument), None).filter_song(&song);
            filtered
                .lines
                .iter()
                .find_map(|line| match line {
                    Line::Lyrics(lyrics) => Some(
                        lyrics.segments[0]
                            .chord
                            .as_ref()
                            .unwrap()
                            .display_name()
                            .to_string(),
                    ),
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(displayed("guitar"), "guitar Am");
        assert_eq!(displayed("piano"), "piano Am");
        assert_eq!(displayed("ukulele"), "Am");
    }

    #[test]
    fn a_song_without_selectors_is_not_copied() {
        let song = crate::parse("{title: T}\n[Am]Hello").unwrap();
        assert!(matches!(
            apply_selectors(&song, &Config::defaults()),
            Cow::Borrowed(_)
        ));
    }

    #[test]
    fn a_song_level_instrument_override_selects_its_directives() {
        let song = crate::parse(
            "{+config.instrument.type: piano}\n{start_of_verse-piano}\nkeys\n{end_of_verse}",
        )
        .unwrap();
        let applied = apply_selectors(&song, &Config::defaults());
        assert!(
            applied
                .lines
                .iter()
                .any(|line| matches!(line, Line::Lyrics(l) if l.text() == "keys"))
        );
    }
}
