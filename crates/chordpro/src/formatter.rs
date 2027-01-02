//! ChordPro source formatter.
//!
//! The [`format()`] function normalizes ChordPro text to a canonical style:
//! directive names are expanded to their canonical form, spacing inside
//! directives is normalized, chord roots are capitalized, and blank lines
//! between sections are made consistent. The content of verbatim sections
//! (tab, grid, textblock and the delegate environments) is left as written.
//!
//! # Usage
//!
//! ```
//! use chordsketch_chordpro::{FormatOptions, format_chordpro};
//!
//! let input = "{soc}\n[am]Hello\n{eoc}\n";
//! let output = format_chordpro(input, &FormatOptions::default());
//! assert_eq!(output, "{start_of_chorus}\n[Am]Hello\n{end_of_chorus}\n");
//! ```

use crate::ast::DirectiveKind;
use crate::chord::{find_bass_slash, parse_chord};
use crate::parser::Parser;

/// Options that control which normalizations [`format()`] applies.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct FormatOptions {
    /// Expand directive name aliases to their canonical long form.
    ///
    /// Example: `{soc}` → `{start_of_chorus}`, `{t: My Song}` → `{title: My Song}`.
    ///
    /// Default: `true`.
    pub normalize_directive_names: bool,

    /// Normalize chord spelling: capitalize the root and bass notes.
    ///
    /// Example: `[am]` → `[Am]`, `[c#m7]` → `[C#m7]`.
    ///
    /// Default: `true`.
    pub normalize_chord_spelling: bool,

    /// Ensure exactly one blank line between section blocks
    /// (`{end_of_*}` … next non-blank line).
    ///
    /// Default: `true`.
    pub section_blank_lines: bool,
}

impl Default for FormatOptions {
    fn default() -> Self {
        Self {
            normalize_directive_names: true,
            normalize_chord_spelling: true,
            section_blank_lines: true,
        }
    }
}

/// Format a ChordPro source string.
///
/// Applies the normalizations described in [`FormatOptions`] and returns the
/// reformatted source. The output is always syntactically valid ChordPro.
///
/// # Idempotence
///
/// `format(format(s, opts), opts) == format(s, opts)` for any valid `s` and
/// `opts`.
///
/// # Line endings
///
/// All line endings in the input (`\r\n`, `\r`, `\n`) are normalized to `\n`.
/// The output always ends with a `\n` unless the input contained no non-blank
/// content (in which case the output is an empty string).
#[must_use]
pub fn format(input: &str, options: &FormatOptions) -> String {
    // Normalize line endings to LF first.
    let normalized = input.replace("\r\n", "\n").replace('\r', "\n");

    let mut out: Vec<String> = Vec::new();
    // Blank lines accumulated since the last emitted non-blank line.
    let mut pending_blanks: usize = 0;
    // Whether the last emitted non-blank line was a section-ending directive.
    let mut after_section_end = false;
    let mut verbatim_end: Option<String> = None;
    let mut continued = false;

    for raw_line in normalized.lines() {
        if let Some(end_name) = verbatim_end.as_deref() {
            if leading_directive(raw_line)
                .is_none_or(|(kind, _)| kind.full_canonical_name() != end_name)
            {
                out.push(raw_line.to_string());
                continue;
            }
            verbatim_end = None;
        } else if continued {
            continued = raw_line.ends_with('\\');
            out.push(format_continuation(raw_line, options));
            continue;
        }

        if raw_line.trim().is_empty() {
            pending_blanks += 1;
            continue;
        }

        // Format the non-blank line.
        let formatted = format_line(raw_line, options);
        let is_end = is_section_end_directive(&formatted);
        verbatim_end = verbatim_end_after(raw_line);
        continued = verbatim_end.is_none() && formatted.ends_with('\\');

        // Emit pending blank lines (collapsed to at most one), or inject a
        // mandatory blank line after a section-end boundary.
        if options.section_blank_lines && after_section_end {
            // Always exactly one blank line after a section end, even if the
            // original had none.
            out.push(String::new());
        } else if pending_blanks > 0 {
            // Collapse multiple consecutive blank lines to one.
            out.push(String::new());
        }
        pending_blanks = 0;

        out.push(formatted);
        after_section_end = is_end;
    }

    // Trailing blank lines are discarded (they were only accumulated, never
    // emitted because no subsequent non-blank line triggered their flush).

    if out.is_empty() {
        return String::new();
    }

    let mut result = out.join("\n");
    result.push('\n');
    result
}

/// The directive at the start of `line` and the text after its `}`.
fn leading_directive(line: &str) -> Option<(DirectiveKind, &str)> {
    let inner = line
        .trim_start_matches('\u{feff}')
        .trim_start()
        .strip_prefix('{')?;
    let mut depth = 0_usize;
    let close = inner.char_indices().find_map(|(i, c)| match c {
        '{' => {
            depth += 1;
            None
        }
        '}' if depth == 0 => Some(i),
        '}' => {
            depth -= 1;
            None
        }
        _ => None,
    })?;
    let (name, _) = split_directive_name(&inner[..close]);
    let (kind, _) = DirectiveKind::resolve_with_selector(name);
    Some((kind, &inner[close + 1..]))
}

/// The end directive that the verbatim section left open by `line` waits for.
fn verbatim_end_after(line: &str) -> Option<String> {
    let mut open = None;
    let mut rest = line;
    while let Some((kind, after)) = leading_directive(rest) {
        if let Some(end_name) = Parser::verbatim_end_for(&kind) {
            open = Some(end_name);
        } else if kind.is_section_end() {
            open = None;
        }
        rest = after;
    }
    open
}

/// Splits the inside of a directive into its name and everything after it.
fn split_directive_name(inner: &str) -> (&str, &str) {
    let inner = inner.trim_start();
    let end = inner
        .find(|c: char| c == ':' || c.is_whitespace())
        .unwrap_or(inner.len());
    inner.split_at(end)
}

/// Format a single non-blank ChordPro line.
fn format_line(line: &str, options: &FormatOptions) -> String {
    // Remove trailing whitespace only; preserve leading indentation (unusual
    // in ChordPro, but some editors add it).
    let trimmed = line.trim_end();

    // Comment lines are preserved verbatim.
    if trimmed.trim_start().starts_with('#') {
        return keep_line_end(line, trimmed.to_string());
    }

    // Try to parse and reformat as a directive line.
    let directive = trimmed.trim_start();
    if let Some(formatted) = try_format_directive(directive, options) {
        let indent = &trimmed[..trimmed.len() - directive.len()];
        return format!("{indent}{formatted}");
    }

    format_continuation(line, options)
}

/// Format a lyrics line, or a line that continues the one before it.
fn format_continuation(line: &str, options: &FormatOptions) -> String {
    let trimmed = line.trim_end();
    let formatted = if options.normalize_chord_spelling && !trimmed.trim_start().starts_with('#') {
        normalize_chords_in_line(trimmed)
    } else {
        trimmed.to_string()
    };
    keep_line_end(line, formatted)
}

/// Keeps one space after a final `\` that had whitespace behind it: without it
/// the next line would be joined to this one.
fn keep_line_end(source: &str, mut formatted: String) -> String {
    if !source.ends_with('\\') {
        keep_trailing_backslash_literal(&mut formatted);
    }
    formatted
}

/// Try to parse and reformat a line as a ChordPro directive.
///
/// Returns `Some(formatted)` when the entire (trimmed) line is a single
/// `{…}` directive block, `None` otherwise. Only the name is rewritten: the
/// value and any attributes keep their spelling.
fn try_format_directive(line: &str, options: &FormatOptions) -> Option<String> {
    // Must start with `{` and end with `}`.
    let inner = line.strip_prefix('{')?.strip_suffix('}')?;

    // Skip config-override directives (`{+config.key: value}`).
    if inner.starts_with('+') {
        return Some(line.to_string());
    }
    if !leading_directive(line).is_some_and(|(_, after)| after.is_empty()) && closes_early(inner) {
        return None;
    }

    let (name, rest) = split_directive_name(inner);

    // Use the AST resolver to handle selector suffixes (e.g., `textfont-piano`).
    let (kind, selector) = DirectiveKind::resolve_with_selector(name);

    let is_custom = matches!(
        kind,
        DirectiveKind::Unknown(_)
            | DirectiveKind::StartOfSection(_)
            | DirectiveKind::EndOfSection(_)
    );
    let mut result = String::from("{");
    if options.normalize_directive_names && !is_custom {
        result.push_str(&kind.full_canonical_name());
        if let Some(selector) = &selector {
            result.push('-');
            result.push_str(&name[name.len() - selector.len()..]);
        }
    } else {
        result.push_str(name);
    }
    keep_trailing_backslash_literal(&mut result);
    match rest.trim_start().strip_prefix(':') {
        Some(value) => {
            result.push_str(": ");
            result.push_str(value.trim());
        }
        None => result.push_str(rest.trim_end()),
    }
    keep_trailing_backslash_literal(&mut result);
    result.push('}');
    Some(result)
}

/// Whether a `}` in `inner` closes the directive before the end of the line, as
/// in `{sot}{eot}`.
fn closes_early(inner: &str) -> bool {
    let mut depth = 0_usize;
    inner.chars().any(|c| match c {
        '{' => {
            depth += 1;
            false
        }
        '}' => match depth.checked_sub(1) {
            Some(outer) => {
                depth = outer;
                false
            }
            None => true,
        },
        _ => false,
    })
}

/// Appends a space when `directive` ends with `\`, so that what is written
/// next is not read back as escaped or continued.
fn keep_trailing_backslash_literal(directive: &mut String) {
    if directive.ends_with('\\') {
        directive.push(' ');
    }
}

/// Returns `true` if `line` is a section-closing directive.
///
/// Covers all `{end_of_*}` variants: chorus, verse, bridge, tab, grid,
/// ABC, Lilypond, SVG, textblock, MusicXML, and user-defined custom sections.
fn is_section_end_directive(line: &str) -> bool {
    line.trim_end().ends_with('}')
        && leading_directive(line).is_some_and(|(kind, _)| kind.is_section_end())
}

/// Normalize chord spellings within a lyrics line.
///
/// Each `[…]` bracket group is treated as a chord name. Only the case of its
/// root and bass letters is changed; unrecognized strings are kept verbatim.
fn normalize_chords_in_line(line: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();

    while let Some(c) = chars.next() {
        if c != '[' {
            result.push(c);
            continue;
        }

        // Collect characters until the matching `]`.
        let mut chord_raw = String::new();
        let mut closed = false;
        for ch in chars.by_ref() {
            if ch == ']' {
                closed = true;
                break;
            }
            chord_raw.push(ch);
        }

        result.push('[');
        result.push_str(&normalize_chord_name(&chord_raw));
        if closed {
            result.push(']');
        }
    }
    result
}

/// Capitalizes the root and bass letters of a chord name, when that makes it a
/// readable chord. Nothing else is respelled.
fn normalize_chord_name(raw: &str) -> String {
    let mut name = raw.to_string();
    let root = raw.len()
        - raw
            .trim_start_matches(|c: char| c == '(' || c.is_whitespace())
            .len();
    capitalize_note_at(&mut name, root);
    let bass = find_bass_slash(&name)
        .map(|slash| slash + 1)
        .map(|at| at + if name[at..].starts_with("on") { 2 } else { 0 })
        .or_else(|| name.rfind("on").map(|on| on + 2));
    if let Some(bass) = bass {
        let gap = name[bass..].len() - name[bass..].trim_start().len();
        capitalize_note_at(&mut name, bass + gap);
    }
    if parse_chord(&name).is_some() {
        name
    } else {
        raw.to_string()
    }
}

fn capitalize_note_at(name: &mut str, at: usize) {
    if let Some(letter) = name.get_mut(at..at + 1)
        && ("a"..="g").contains(&&*letter)
    {
        letter.make_ascii_uppercase();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> FormatOptions {
        FormatOptions::default()
    }

    // --- Directive name normalization ----------------------------------------

    #[test]
    fn directive_alias_soc_expanded() {
        assert_eq!(format("{soc}\n", &opts()), "{start_of_chorus}\n");
    }

    #[test]
    fn directive_alias_eoc_expanded() {
        assert_eq!(format("{eoc}\n", &opts()), "{end_of_chorus}\n");
    }

    #[test]
    fn directive_alias_sov_expanded() {
        assert_eq!(format("{sov}\n", &opts()), "{start_of_verse}\n");
    }

    #[test]
    fn directive_alias_t_with_value() {
        assert_eq!(format("{t: My Song}\n", &opts()), "{title: My Song}\n");
    }

    #[test]
    fn directive_alias_np_expanded() {
        assert_eq!(format("{np}\n", &opts()), "{new_page}\n");
    }

    // --- Directive spacing normalization ------------------------------------

    #[test]
    fn directive_spacing_added_after_colon() {
        assert_eq!(format("{title:My Song}\n", &opts()), "{title: My Song}\n");
    }

    #[test]
    fn when_a_value_ends_with_a_backslash_the_formatted_directive_still_parses() {
        let formatted = format("{title: a\\  }\n", &opts());
        assert_eq!(formatted, "{title: a\\ }\n");
        let song = crate::parse(&formatted).expect("formatted output parses");
        assert_eq!(song.metadata.title.as_deref(), Some("a\\"));
        assert_eq!(format(&formatted, &opts()), formatted);
    }

    #[test]
    fn when_a_directive_name_ends_with_a_backslash_the_closing_brace_is_not_escaped() {
        assert_eq!(format("{c\\  }\n", &opts()), "{c\\ }\n");
    }

    #[test]
    fn directive_spacing_idempotent() {
        assert_eq!(format("{title: My Song}\n", &opts()), "{title: My Song}\n");
    }

    #[test]
    fn directive_no_value_preserved() {
        assert_eq!(format("{new_page}\n", &opts()), "{new_page}\n");
    }

    #[test]
    fn directive_with_selector_preserved() {
        assert_eq!(
            format("{textfont-piano: Courier}\n", &opts()),
            "{textfont-piano: Courier}\n"
        );
    }

    #[test]
    fn directive_name_normalization_disabled() {
        let opts = FormatOptions {
            normalize_directive_names: false,
            ..FormatOptions::default()
        };
        assert_eq!(format("{soc}\n", &opts), "{soc}\n");
    }

    #[test]
    fn directive_with_selector_normalization_disabled() {
        // Regression test: when normalize_directive_names is false the selector
        // must NOT be appended a second time.  Previously this produced
        // `{textfont-piano-piano: Courier}`.
        let opts = FormatOptions {
            normalize_directive_names: false,
            ..FormatOptions::default()
        };
        assert_eq!(
            format("{textfont-piano: Courier}\n", &opts),
            "{textfont-piano: Courier}\n"
        );
    }

    // --- Chord spelling normalization ----------------------------------------

    #[test]
    fn chord_root_capitalized() {
        assert_eq!(format("[am]Hello\n", &opts()), "[Am]Hello\n");
    }

    #[test]
    fn chord_sharp_root_capitalized() {
        assert_eq!(
            format("[c#m7]Hello [g]World\n", &opts()),
            "[C#m7]Hello [G]World\n"
        );
    }

    #[test]
    fn chord_already_canonical_unchanged() {
        assert_eq!(format("[Am]Hello\n", &opts()), "[Am]Hello\n");
    }

    #[test]
    fn chord_spelling_disabled() {
        let opts = FormatOptions {
            normalize_chord_spelling: false,
            ..FormatOptions::default()
        };
        assert_eq!(format("[am]Hello\n", &opts), "[am]Hello\n");
    }

    // --- Section blank lines -------------------------------------------------

    #[test]
    fn section_blank_line_inserted_after_end() {
        let input = "{start_of_chorus}\n[C]Hello\n{end_of_chorus}\n{start_of_verse}\n[G]World\n{end_of_verse}\n";
        let result = format(input, &opts());
        assert!(
            result.contains("{end_of_chorus}\n\n{start_of_verse}"),
            "expected blank line between sections, got:\n{result}"
        );
    }

    #[test]
    fn section_blank_line_not_doubled() {
        // Input already has a blank line — should not produce two blank lines.
        let input = "{start_of_chorus}\n[C]Hello\n{end_of_chorus}\n\n{start_of_verse}\n[G]World\n{end_of_verse}\n";
        let result = format(input, &opts());
        assert!(
            !result.contains("{end_of_chorus}\n\n\n"),
            "unexpected double blank line, got:\n{result}"
        );
    }

    #[test]
    fn section_blank_lines_disabled() {
        let opts = FormatOptions {
            section_blank_lines: false,
            ..FormatOptions::default()
        };
        let input = "{start_of_chorus}\n[C]Hello\n{end_of_chorus}\n{start_of_verse}\n[G]World\n{end_of_verse}\n";
        let result = format(input, &opts);
        assert!(
            !result.contains("{end_of_chorus}\n\n"),
            "expected no blank line insertion, got:\n{result}"
        );
    }

    // --- Blank line collapsing -----------------------------------------------

    #[test]
    fn multiple_blank_lines_collapsed() {
        let result = format("[C]Hello\n\n\n[G]World\n", &opts());
        assert_eq!(result, "[C]Hello\n\n[G]World\n");
    }

    #[test]
    fn trailing_blank_lines_removed() {
        let result = format("[C]Hello\n\n\n", &opts());
        assert_eq!(result, "[C]Hello\n");
    }

    // --- Encoding and newline normalization -----------------------------------

    #[test]
    fn crlf_normalized() {
        let result = format("[C]Hello\r\n[G]World\r\n", &opts());
        assert_eq!(result, "[C]Hello\n[G]World\n");
    }

    #[test]
    fn cr_normalized() {
        let result = format("[C]Hello\r[G]World\r", &opts());
        assert_eq!(result, "[C]Hello\n[G]World\n");
    }

    #[test]
    fn file_ends_with_newline() {
        let result = format("[C]Hello", &opts());
        assert!(result.ends_with('\n'));
    }

    #[test]
    fn empty_input_returns_empty() {
        assert_eq!(format("", &opts()), "");
    }

    #[test]
    fn blank_only_input_returns_empty() {
        assert_eq!(format("\n\n\n", &opts()), "");
    }

    // --- Comment preservation ------------------------------------------------

    #[test]
    fn comment_line_preserved() {
        assert_eq!(
            format("# This is a comment\n", &opts()),
            "# This is a comment\n"
        );
    }

    // --- Idempotence ---------------------------------------------------------

    #[test]
    fn idempotent_full_song() {
        let input = "{t:My Song}\n{artist:Test}\n{soc}\n[am]Hello [g]World\n{eoc}\n";
        let first = format(input, &opts());
        let second = format(&first, &opts());
        assert_eq!(first, second, "format is not idempotent");
    }

    #[test]
    fn idempotent_already_clean() {
        let clean = "{title: My Song}\n{start_of_chorus}\n[Am]Hello [G]World\n{end_of_chorus}\n";
        let result = format(clean, &opts());
        assert_eq!(result, clean, "clean input should be unchanged");
    }
}
