//! JSON form of the ChordPro AST.
//!
//! [`parse_to_json`] writes the document every language binding returns
//! from `parseChordpro`: an object carrying [`FORMAT_VERSION`] and one
//! entry per song. It is a public format, described with its version
//! policy in
//! <https://github.com/koedame/chordsketch/blob/main/docs/json-format.md>.
//! The TypeScript types in `packages/react/src/chordpro-ast.ts` describe
//! the same shape.
//!
//! Output is compact and the field order follows the AST structs. Strings
//! escape per RFC 8259 §7. Tagged unions carry their variant in `kind`
//! (`tag` for directive names) with any payload in `value`.
//!
//! The writer is hand-rolled so the crate keeps no dependencies.

use crate::ast::{
    Chord, ChordDefinition, CommentStyle, Directive, DirectiveKind, ImageAttributes, Line,
    LyricsLine, LyricsSegment, Metadata, Song,
};
use crate::chord::{Accidental, ChordDetail, ChordQuality, Note};
use crate::chord_diagram_impl::canonical_chord_name;
use crate::config::Config;
use crate::inline_markup::{SpanAttributes, TextSpan};
use crate::render_result;
use crate::song_walk::{ChorusRecall, SongTranspose, TransposedSong};
use crate::warning::Warning;

mod sealed {
    /// Keeps the JSON traits implementable only inside this crate, so
    /// methods can be added to them without a breaking change.
    pub trait Sealed {}
}

impl sealed::Sealed for Song {}
impl sealed::Sealed for Metadata {}
impl sealed::Sealed for Line {}
impl sealed::Sealed for CommentStyle {}
impl sealed::Sealed for LyricsLine {}
impl sealed::Sealed for LyricsSegment {}
impl sealed::Sealed for TextSpan {}
impl sealed::Sealed for SpanAttributes {}
impl sealed::Sealed for Chord {}
impl sealed::Sealed for ChordDetail {}
impl sealed::Sealed for Note {}
impl sealed::Sealed for Accidental {}
impl sealed::Sealed for ChordQuality {}
impl sealed::Sealed for ImageAttributes {}
impl sealed::Sealed for ChordDefinition {}
impl sealed::Sealed for Directive {}
impl sealed::Sealed for DirectiveKind {}
impl sealed::Sealed for TransposedSong {}

/// Anything that knows how to write itself as JSON into a `String`
/// buffer.
///
/// This trait is sealed: only the AST types of this crate implement it.
pub trait ToJson: sealed::Sealed {
    /// Append this value's JSON form to `out`.
    fn to_json(&self, out: &mut String);

    /// Convenience: allocate a fresh `String` and serialise into it.
    #[must_use]
    fn to_json_string(&self) -> String {
        let mut out = String::new();
        self.to_json(&mut out);
        out
    }
}

// ---------------------------------------------------------------------------
// Primitives
// ---------------------------------------------------------------------------

fn write_str(out: &mut String, s: &str) {
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\x08' => out.push_str("\\b"),
            '\x0c' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => {
                use core::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn write_opt_str(out: &mut String, s: &Option<String>) {
    match s {
        Some(v) => write_str(out, v),
        None => out.push_str("null"),
    }
}

fn write_bool(out: &mut String, v: bool) {
    out.push_str(if v { "true" } else { "false" });
}

/// Append a non-negative or signed integer as a bare JSON number. Shared by
/// every numeric field so a future formatting change (clamping, etc.) lands in
/// one place rather than drifting between the `i32` and `usize` paths.
fn write_num<T: core::fmt::Display>(out: &mut String, v: T) {
    use core::fmt::Write;
    let _ = write!(out, "{v}");
}

fn write_str_array(out: &mut String, items: &[String]) {
    out.push('[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_str(out, item);
    }
    out.push(']');
}

fn write_array<T: ToJson>(out: &mut String, items: &[T]) {
    out.push('[');
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        item.to_json(out);
    }
    out.push(']');
}

fn write_pair_array(out: &mut String, items: &[(String, String)]) {
    out.push('[');
    for (i, (k, v)) in items.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push('[');
        write_str(out, k);
        out.push(',');
        write_str(out, v);
        out.push(']');
    }
    out.push(']');
}

// ---------------------------------------------------------------------------
// Song / Metadata
// ---------------------------------------------------------------------------

impl ToJson for Song {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"metadata\":");
        self.metadata.to_json(out);
        out.push_str(",\"lines\":");
        write_array(out, &self.lines);
        out.push('}');
    }
}

impl ToJson for Metadata {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"title\":");
        write_opt_str(out, &self.title);
        out.push_str(",\"subtitles\":");
        write_str_array(out, &self.subtitles);
        out.push_str(",\"artists\":");
        write_str_array(out, &self.artists);
        out.push_str(",\"composers\":");
        write_str_array(out, &self.composers);
        out.push_str(",\"lyricists\":");
        write_str_array(out, &self.lyricists);
        out.push_str(",\"album\":");
        write_opt_str(out, &self.album);
        out.push_str(",\"year\":");
        write_opt_str(out, &self.year);
        out.push_str(",\"key\":");
        write_opt_str(out, &self.key);
        out.push_str(",\"keys\":");
        write_str_array(out, &self.keys);
        out.push_str(",\"tempo\":");
        write_opt_str(out, &self.tempo);
        out.push_str(",\"tempos\":");
        write_str_array(out, &self.tempos);
        out.push_str(",\"time\":");
        write_opt_str(out, &self.time);
        out.push_str(",\"times\":");
        write_str_array(out, &self.times);
        out.push_str(",\"capo\":");
        write_opt_str(out, &self.capo);
        out.push_str(",\"sortTitle\":");
        write_opt_str(out, &self.sort_title);
        out.push_str(",\"sortArtist\":");
        write_opt_str(out, &self.sort_artist);
        out.push_str(",\"arrangers\":");
        write_str_array(out, &self.arrangers);
        out.push_str(",\"copyright\":");
        write_opt_str(out, &self.copyright);
        out.push_str(",\"duration\":");
        write_opt_str(out, &self.duration);
        out.push_str(",\"tags\":");
        write_str_array(out, &self.tags);
        out.push_str(",\"custom\":");
        write_pair_array(out, &self.custom);
        out.push('}');
    }
}

impl ToJson for TransposedSong {
    /// The shape of [`Song`], with the display data that depends on a line's
    /// position added to directive lines: `soundingKey` on a `{key}` that
    /// sounds in another key, and `recall` on a `{chorus}` that sounds
    /// different from its definition.
    fn to_json(&self, out: &mut String) {
        out.push('{');
        write_walked_song(out, self, 1);
        out.push('}');
    }
}

/// Write the `metadata` and `lines` members of a song whose first line is
/// line `first_line` of the source.
fn write_walked_song(out: &mut String, walked: &TransposedSong, first_line: usize) {
    out.push_str("\"metadata\":");
    walked.song.metadata.to_json(out);
    out.push_str(",\"lines\":[");
    for (index, line) in walked.song.lines.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        let recall = walked
            .chorus_recalls
            .get(&index)
            .map(|recall| (recall, first_line + recall.start));
        write_walked_line(out, line, walked.sounding_keys.get(&index), recall);
    }
    out.push(']');
    write_diagrams_off(out, walked);
}

fn write_diagrams_off(out: &mut String, walked: &TransposedSong) {
    let off = walked.song.diagrams_off();
    if off.is_empty() {
        return;
    }
    let defined = walked.song.lines.iter().filter_map(|line| match line {
        Line::Directive(directive)
            if matches!(
                directive.kind,
                DirectiveKind::Define | DirectiveKind::ChordDirective
            ) =>
        {
            let value = directive.value.as_deref()?;
            Some(ChordDefinition::parse_value(value).name)
        }
        _ => None,
    });
    let mut names: Vec<String> = Vec::new();
    for name in walked.used_chord_names().into_iter().chain(defined) {
        if off.contains(&canonical_chord_name(&name)) && !names.contains(&name) {
            names.push(name);
        }
    }
    out.push_str(",\"diagramsOff\":");
    write_str_array(out, &names);
}

fn write_walked_line(
    out: &mut String,
    line: &Line,
    sounding_key: Option<&String>,
    recall: Option<(&ChorusRecall, usize)>,
) {
    let Line::Directive(directive) = line else {
        line.to_json(out);
        return;
    };
    out.push_str("{\"kind\":\"directive\",\"value\":{");
    write_directive_fields(out, directive);
    if let Some(key) = sounding_key {
        out.push_str(",\"soundingKey\":");
        write_str(out, key);
    }
    if let Some((recall, start_line)) = recall {
        out.push_str(",\"recall\":{\"startLine\":");
        out.push_str(&start_line.to_string());
        out.push_str(",\"lines\":[");
        for (index, line) in recall.lines.iter().enumerate() {
            if index > 0 {
                out.push(',');
            }
            write_walked_line(out, line, recall.sounding_keys.get(&index), None);
        }
        out.push_str("]}");
    }
    out.push_str("}}");
}

fn write_directive_fields(out: &mut String, directive: &Directive) {
    out.push_str("\"name\":");
    write_str(out, &directive.name);
    out.push_str(",\"value\":");
    write_opt_str(out, &directive.value);
    out.push_str(",\"kind\":");
    directive.kind.to_json(out);
    out.push_str(",\"selector\":");
    write_opt_str(out, &directive.selector);
}

// ---------------------------------------------------------------------------
// Line + CommentStyle
// ---------------------------------------------------------------------------

impl ToJson for Line {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        match self {
            Line::Lyrics(l) => {
                out.push_str("\"kind\":\"lyrics\",\"value\":");
                l.to_json(out);
            }
            Line::Directive(d) => {
                out.push_str("\"kind\":\"directive\",\"value\":");
                d.to_json(out);
            }
            Line::Comment(style, text) => {
                out.push_str("\"kind\":\"comment\",\"style\":");
                style.to_json(out);
                out.push_str(",\"text\":");
                write_str(out, text);
            }
            Line::SourceComment(text) => {
                out.push_str("\"kind\":\"sourceComment\",\"text\":");
                write_str(out, text);
            }
            Line::Empty => {
                out.push_str("\"kind\":\"empty\"");
            }
        }
        out.push('}');
    }
}

impl ToJson for CommentStyle {
    fn to_json(&self, out: &mut String) {
        let s = match self {
            CommentStyle::Normal => "\"normal\"",
            CommentStyle::Italic => "\"italic\"",
            CommentStyle::Boxed => "\"boxed\"",
            CommentStyle::Highlight => "\"highlight\"",
        };
        out.push_str(s);
    }
}

// ---------------------------------------------------------------------------
// LyricsLine / LyricsSegment / TextSpan
// ---------------------------------------------------------------------------

impl ToJson for LyricsLine {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"segments\":");
        write_array(out, &self.segments);
        out.push('}');
    }
}

impl ToJson for LyricsSegment {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"chord\":");
        match &self.chord {
            Some(c) => c.to_json(out),
            None => out.push_str("null"),
        }
        out.push_str(",\"text\":");
        write_str(out, &self.text);
        out.push_str(",\"spans\":");
        write_array(out, &self.spans);
        out.push_str(",\"sourceColumn\":");
        match self.source_column {
            Some(col) => write_num(out, col),
            None => out.push_str("null"),
        }
        out.push('}');
    }
}

impl ToJson for TextSpan {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        match self {
            TextSpan::Plain(s) => {
                out.push_str("\"kind\":\"plain\",\"value\":");
                write_str(out, s);
            }
            TextSpan::Bold(children) => {
                out.push_str("\"kind\":\"bold\",\"children\":");
                write_array(out, children);
            }
            TextSpan::Italic(children) => {
                out.push_str("\"kind\":\"italic\",\"children\":");
                write_array(out, children);
            }
            TextSpan::Highlight(children) => {
                out.push_str("\"kind\":\"highlight\",\"children\":");
                write_array(out, children);
            }
            TextSpan::Comment(children) => {
                out.push_str("\"kind\":\"comment\",\"children\":");
                write_array(out, children);
            }
            TextSpan::Span(attrs, children) => {
                out.push_str("\"kind\":\"span\",\"attributes\":");
                attrs.to_json(out);
                out.push_str(",\"children\":");
                write_array(out, children);
            }
        }
        out.push('}');
    }
}

impl ToJson for SpanAttributes {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"fontFamily\":");
        write_opt_str(out, &self.font_family);
        out.push_str(",\"size\":");
        write_opt_str(out, &self.size);
        out.push_str(",\"foreground\":");
        write_opt_str(out, &self.foreground);
        out.push_str(",\"background\":");
        write_opt_str(out, &self.background);
        out.push_str(",\"weight\":");
        write_opt_str(out, &self.weight);
        out.push_str(",\"style\":");
        write_opt_str(out, &self.style);
        out.push('}');
    }
}

// ---------------------------------------------------------------------------
// Chord / ChordDetail
// ---------------------------------------------------------------------------

impl ToJson for Chord {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"name\":");
        write_str(out, &self.name);
        out.push_str(",\"detail\":");
        match &self.detail {
            Some(d) => d.to_json(out),
            None => out.push_str("null"),
        }
        out.push_str(",\"display\":");
        write_opt_str(out, &self.display);
        out.push('}');
    }
}

impl ToJson for ChordDetail {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"root\":");
        self.root.to_json(out);
        out.push_str(",\"rootAccidental\":");
        match &self.root_accidental {
            Some(a) => a.to_json(out),
            None => out.push_str("null"),
        }
        out.push_str(",\"quality\":");
        self.quality.to_json(out);
        out.push_str(",\"extension\":");
        write_opt_str(out, &self.extension);
        out.push_str(",\"bassNote\":");
        match &self.bass_note {
            Some((note, acc)) => {
                out.push('{');
                out.push_str("\"note\":");
                note.to_json(out);
                out.push_str(",\"accidental\":");
                match acc {
                    Some(a) => a.to_json(out),
                    None => out.push_str("null"),
                }
                out.push('}');
            }
            None => out.push_str("null"),
        }
        out.push('}');
    }
}

impl ToJson for Note {
    fn to_json(&self, out: &mut String) {
        let s = match self {
            Note::C => "\"C\"",
            Note::D => "\"D\"",
            Note::E => "\"E\"",
            Note::F => "\"F\"",
            Note::G => "\"G\"",
            Note::A => "\"A\"",
            Note::B => "\"B\"",
        };
        out.push_str(s);
    }
}

impl ToJson for Accidental {
    fn to_json(&self, out: &mut String) {
        let s = match self {
            Accidental::Sharp => "\"sharp\"",
            Accidental::Flat => "\"flat\"",
        };
        out.push_str(s);
    }
}

impl ToJson for ChordQuality {
    fn to_json(&self, out: &mut String) {
        let s = match self {
            ChordQuality::Major => "\"major\"",
            ChordQuality::Minor => "\"minor\"",
            ChordQuality::Diminished => "\"diminished\"",
            ChordQuality::Augmented => "\"augmented\"",
        };
        out.push_str(s);
    }
}

// ---------------------------------------------------------------------------
// ImageAttributes / ChordDefinition
// ---------------------------------------------------------------------------

impl ToJson for ImageAttributes {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"src\":");
        write_str(out, &self.src);
        out.push_str(",\"width\":");
        write_opt_str(out, &self.width);
        out.push_str(",\"height\":");
        write_opt_str(out, &self.height);
        out.push_str(",\"scale\":");
        write_opt_str(out, &self.scale);
        out.push_str(",\"title\":");
        write_opt_str(out, &self.title);
        out.push_str(",\"anchor\":");
        write_opt_str(out, &self.anchor);
        out.push('}');
    }
}

impl ToJson for ChordDefinition {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        out.push_str("\"name\":");
        write_str(out, &self.name);
        out.push_str(",\"keys\":");
        match &self.keys {
            Some(keys) => {
                out.push('[');
                for (i, k) in keys.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write_num(out, *k);
                }
                out.push(']');
            }
            None => out.push_str("null"),
        }
        out.push_str(",\"copy\":");
        write_opt_str(out, &self.copy);
        out.push_str(",\"copyall\":");
        write_opt_str(out, &self.copyall);
        out.push_str(",\"display\":");
        write_opt_str(out, &self.display);
        out.push_str(",\"format\":");
        write_opt_str(out, &self.format);
        out.push_str(",\"diagram\":");
        write_opt_str(out, &self.diagram);
        out.push_str(",\"raw\":");
        write_opt_str(out, &self.raw);
        out.push_str(",\"transposable\":");
        write_bool(out, self.transposable);
        out.push('}');
    }
}

// ---------------------------------------------------------------------------
// Directive / DirectiveKind
// ---------------------------------------------------------------------------

impl ToJson for Directive {
    fn to_json(&self, out: &mut String) {
        out.push('{');
        write_directive_fields(out, self);
        out.push('}');
    }
}

impl ToJson for DirectiveKind {
    fn to_json(&self, out: &mut String) {
        // Tagged-union encoding: every variant emits `{"tag":"…"}`,
        // payload-bearing variants add a `value` field. Camel-case
        // tag names so the TS consumer can index by literal type
        // without an extra mapping table.
        out.push('{');
        match self {
            // -- Metadata ------------------------------------------------
            DirectiveKind::Title => out.push_str("\"tag\":\"title\""),
            DirectiveKind::Subtitle => out.push_str("\"tag\":\"subtitle\""),
            DirectiveKind::Artist => out.push_str("\"tag\":\"artist\""),
            DirectiveKind::Composer => out.push_str("\"tag\":\"composer\""),
            DirectiveKind::Lyricist => out.push_str("\"tag\":\"lyricist\""),
            DirectiveKind::Album => out.push_str("\"tag\":\"album\""),
            DirectiveKind::Year => out.push_str("\"tag\":\"year\""),
            DirectiveKind::Key => out.push_str("\"tag\":\"key\""),
            DirectiveKind::Tempo => out.push_str("\"tag\":\"tempo\""),
            DirectiveKind::Time => out.push_str("\"tag\":\"time\""),
            DirectiveKind::Capo => out.push_str("\"tag\":\"capo\""),
            DirectiveKind::SortTitle => out.push_str("\"tag\":\"sortTitle\""),
            DirectiveKind::SortArtist => out.push_str("\"tag\":\"sortArtist\""),
            DirectiveKind::Arranger => out.push_str("\"tag\":\"arranger\""),
            DirectiveKind::Copyright => out.push_str("\"tag\":\"copyright\""),
            DirectiveKind::Duration => out.push_str("\"tag\":\"duration\""),
            DirectiveKind::Tag => out.push_str("\"tag\":\"tag\""),

            // -- Transpose -----------------------------------------------
            DirectiveKind::Transpose => out.push_str("\"tag\":\"transpose\""),

            // -- Comment -------------------------------------------------
            DirectiveKind::Comment => out.push_str("\"tag\":\"comment\""),
            DirectiveKind::CommentItalic => out.push_str("\"tag\":\"commentItalic\""),
            DirectiveKind::CommentBox => out.push_str("\"tag\":\"commentBox\""),
            DirectiveKind::Highlight => out.push_str("\"tag\":\"highlight\""),

            // -- Sections ------------------------------------------------
            DirectiveKind::StartOfChorus => out.push_str("\"tag\":\"startOfChorus\""),
            DirectiveKind::EndOfChorus => out.push_str("\"tag\":\"endOfChorus\""),
            DirectiveKind::StartOfVerse => out.push_str("\"tag\":\"startOfVerse\""),
            DirectiveKind::EndOfVerse => out.push_str("\"tag\":\"endOfVerse\""),
            DirectiveKind::StartOfBridge => out.push_str("\"tag\":\"startOfBridge\""),
            DirectiveKind::EndOfBridge => out.push_str("\"tag\":\"endOfBridge\""),
            DirectiveKind::StartOfTab => out.push_str("\"tag\":\"startOfTab\""),
            DirectiveKind::EndOfTab => out.push_str("\"tag\":\"endOfTab\""),
            DirectiveKind::StartOfGrid => out.push_str("\"tag\":\"startOfGrid\""),
            DirectiveKind::EndOfGrid => out.push_str("\"tag\":\"endOfGrid\""),

            // -- Font / size / colour ------------------------------------
            DirectiveKind::TextFont => out.push_str("\"tag\":\"textFont\""),
            DirectiveKind::TextSize => out.push_str("\"tag\":\"textSize\""),
            DirectiveKind::TextColour => out.push_str("\"tag\":\"textColour\""),
            DirectiveKind::ChordFont => out.push_str("\"tag\":\"chordFont\""),
            DirectiveKind::ChordSize => out.push_str("\"tag\":\"chordSize\""),
            DirectiveKind::ChordColour => out.push_str("\"tag\":\"chordColour\""),
            DirectiveKind::TabFont => out.push_str("\"tag\":\"tabFont\""),
            DirectiveKind::TabSize => out.push_str("\"tag\":\"tabSize\""),
            DirectiveKind::TabColour => out.push_str("\"tag\":\"tabColour\""),

            // -- Recall --------------------------------------------------
            DirectiveKind::Chorus => out.push_str("\"tag\":\"chorus\""),

            // -- Page control --------------------------------------------
            DirectiveKind::NewPage => out.push_str("\"tag\":\"newPage\""),
            DirectiveKind::NewPhysicalPage => out.push_str("\"tag\":\"newPhysicalPage\""),
            DirectiveKind::ColumnBreak => out.push_str("\"tag\":\"columnBreak\""),
            DirectiveKind::Columns => out.push_str("\"tag\":\"columns\""),
            DirectiveKind::Pagetype => out.push_str("\"tag\":\"pagetype\""),

            // -- Extended fonts ------------------------------------------
            DirectiveKind::TitleFont => out.push_str("\"tag\":\"titleFont\""),
            DirectiveKind::TitleSize => out.push_str("\"tag\":\"titleSize\""),
            DirectiveKind::TitleColour => out.push_str("\"tag\":\"titleColour\""),
            DirectiveKind::ChorusFont => out.push_str("\"tag\":\"chorusFont\""),
            DirectiveKind::ChorusSize => out.push_str("\"tag\":\"chorusSize\""),
            DirectiveKind::ChorusColour => out.push_str("\"tag\":\"chorusColour\""),
            DirectiveKind::FooterFont => out.push_str("\"tag\":\"footerFont\""),
            DirectiveKind::FooterSize => out.push_str("\"tag\":\"footerSize\""),
            DirectiveKind::FooterColour => out.push_str("\"tag\":\"footerColour\""),
            DirectiveKind::HeaderFont => out.push_str("\"tag\":\"headerFont\""),
            DirectiveKind::HeaderSize => out.push_str("\"tag\":\"headerSize\""),
            DirectiveKind::HeaderColour => out.push_str("\"tag\":\"headerColour\""),
            DirectiveKind::LabelFont => out.push_str("\"tag\":\"labelFont\""),
            DirectiveKind::LabelSize => out.push_str("\"tag\":\"labelSize\""),
            DirectiveKind::LabelColour => out.push_str("\"tag\":\"labelColour\""),
            DirectiveKind::GridFont => out.push_str("\"tag\":\"gridFont\""),
            DirectiveKind::GridSize => out.push_str("\"tag\":\"gridSize\""),
            DirectiveKind::GridColour => out.push_str("\"tag\":\"gridColour\""),
            DirectiveKind::TocFont => out.push_str("\"tag\":\"tocFont\""),
            DirectiveKind::TocSize => out.push_str("\"tag\":\"tocSize\""),
            DirectiveKind::TocColour => out.push_str("\"tag\":\"tocColour\""),

            // -- Song boundary -------------------------------------------
            DirectiveKind::NewSong => out.push_str("\"tag\":\"newSong\""),

            // -- Chord definition ----------------------------------------
            DirectiveKind::Define => out.push_str("\"tag\":\"define\""),
            DirectiveKind::ChordDirective => out.push_str("\"tag\":\"chordDirective\""),

            // -- Delegate envs -------------------------------------------
            DirectiveKind::StartOfAbc => out.push_str("\"tag\":\"startOfAbc\""),
            DirectiveKind::EndOfAbc => out.push_str("\"tag\":\"endOfAbc\""),
            DirectiveKind::StartOfLy => out.push_str("\"tag\":\"startOfLy\""),
            DirectiveKind::EndOfLy => out.push_str("\"tag\":\"endOfLy\""),
            DirectiveKind::StartOfSvg => out.push_str("\"tag\":\"startOfSvg\""),
            DirectiveKind::EndOfSvg => out.push_str("\"tag\":\"endOfSvg\""),
            DirectiveKind::StartOfTextblock => out.push_str("\"tag\":\"startOfTextblock\""),
            DirectiveKind::EndOfTextblock => out.push_str("\"tag\":\"endOfTextblock\""),
            DirectiveKind::StartOfMusicxml => out.push_str("\"tag\":\"startOfMusicxml\""),
            DirectiveKind::EndOfMusicxml => out.push_str("\"tag\":\"endOfMusicxml\""),

            // -- Custom sections -----------------------------------------
            DirectiveKind::StartOfSection(name) => {
                out.push_str("\"tag\":\"startOfSection\",\"value\":");
                write_str(out, name);
            }
            DirectiveKind::EndOfSection(name) => {
                out.push_str("\"tag\":\"endOfSection\",\"value\":");
                write_str(out, name);
            }

            // -- Generic meta --------------------------------------------
            DirectiveKind::Meta(value) => {
                out.push_str("\"tag\":\"meta\",\"value\":");
                write_str(out, value);
            }

            // -- Diagrams -----------------------------------------------
            DirectiveKind::Diagrams => out.push_str("\"tag\":\"diagrams\""),
            DirectiveKind::NoDiagrams => out.push_str("\"tag\":\"noDiagrams\""),

            // -- Image --------------------------------------------------
            DirectiveKind::Image(attrs) => {
                out.push_str("\"tag\":\"image\",\"value\":");
                attrs.to_json(out);
            }

            // -- Config override -----------------------------------------
            DirectiveKind::ConfigOverride(key) => {
                out.push_str("\"tag\":\"configOverride\",\"value\":");
                write_str(out, key);
            }

            // -- Unknown ------------------------------------------------
            DirectiveKind::Unknown(name) => {
                out.push_str("\"tag\":\"unknown\",\"value\":");
                write_str(out, name);
            }
        }
        out.push('}');
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Source to JSON
// ---------------------------------------------------------------------------

/// The `formatVersion` of the documents [`parse_to_json`] writes.
pub const FORMAT_VERSION: u32 = 1;

/// A ChordPro source parsed into the AST JSON, as [`parse_to_json`] returns it.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ParsedJson {
    /// The AST JSON document:
    /// `{"formatVersion":1,"songs":[<song>,...]}`.
    pub json: String,
    /// What the lenient parser and the transposition walk reported.
    pub warnings: Vec<Warning>,
}

/// Parse ChordPro source into the AST JSON document.
///
/// The document holds one song per `{new_song}` section, split the way the
/// renderers split the source. Each song is transposed on its own:
/// `transpose` and the transposition of `config`, `{transpose}` and `{capo}`
/// reach the AST as they reach the renderers. `{key}` values that can be read
/// as a key are written in their canonical spelling. Directives and sections
/// with a selector that `config` does not select are left out, as
/// [`apply_selectors`](crate::selector::apply_selectors) does.
///
/// Every line of a song keeps its place: `lines[i]` of a song is line
/// `firstLine + i` of `input`, and a line that cannot be parsed is written as
/// an empty line and reported in the warnings.
#[must_use]
pub fn parse_to_json(input: &str, config: &Config, transpose: i8) -> ParsedJson {
    let parsed =
        crate::parser::parse_multi_lenient_with_options(input, &crate::ParseOptions::default());
    let mut warnings = Vec::new();
    for error in parsed.results.iter().flat_map(|result| &result.errors) {
        render_result::push_warning(&mut warnings, Warning::from(error));
    }

    let mut json = format!("{{\"formatVersion\":{FORMAT_VERSION},\"songs\":[");
    for (index, result) in parsed.results.into_iter().enumerate() {
        if index > 0 {
            json.push(',');
        }
        write_document_song(&mut json, result, config, transpose, &mut warnings);
    }
    json.push_str("]}");
    ParsedJson { json, warnings }
}

/// Write one song of the [`parse_to_json`] document.
fn write_document_song(
    out: &mut String,
    result: crate::parser::ParseResult,
    config: &Config,
    transpose: i8,
    warnings: &mut Vec<Warning>,
) {
    let mut song = result.song;
    for (inserted, index) in result.skipped_lines.into_iter().enumerate() {
        song.lines.insert(index + inserted, Line::Empty);
    }
    let mut song = crate::selector::apply_selectors(&song, config).into_owned();
    canonicalize_key_directives(&mut song);
    render_result::validate_capo(&song, warnings);
    render_result::validate_keys(&song, warnings);
    render_result::validate_ambiguous_chords(&song, warnings);
    crate::song_walk::unclosed_sections(&song, warnings);
    let transpose_at_top = SongTranspose::new(&song, config, transpose, warnings);
    let walked = crate::song_walk::transpose_walk(&song, transpose_at_top.clone(), warnings);
    let transposed_key = sounding_primary_key(&song, &walked, &transpose_at_top);

    out.push_str("{\"firstLine\":");
    out.push_str(&result.first_line.to_string());
    out.push_str(",\"transposedKey\":");
    write_opt_str(out, &transposed_key);
    out.push(',');
    write_walked_song(out, &walked, result.first_line);
    out.push('}');
}

/// The song-primary `{key}` as displayed at the position that declares it.
fn sounding_primary_key(
    song: &Song,
    walked: &TransposedSong,
    transpose_at_top: &SongTranspose,
) -> Option<String> {
    let declaration = song.lines.iter().rposition(
        |line| matches!(line, Line::Directive(d) if d.kind == DirectiveKind::Key && d.value.is_some()),
    );
    if let Some(index) = declaration {
        return walked.sounding_keys.get(&index).cloned();
    }
    let top = transpose_at_top.at(&song.metadata);
    let authored = song.metadata.key.as_deref()?;
    top.key(authored)
        .filter(|sounding| !top.is_identity() && sounding != authored)
}

/// Write every `{key}` value, and `metadata.key` / `keys`, in its canonical
/// spelling (`Gm` and `Gmin` become `G minor`). Values that are not keys (chord
/// extensions, no note-letter root) are left as written.
fn canonicalize_key_directives(song: &mut Song) {
    fn canon(v: &str) -> Option<String> {
        crate::parse_key(v).map(|k| k.to_string())
    }
    for line in &mut song.lines {
        if let Line::Directive(directive) = line {
            let is_key = match &directive.kind {
                DirectiveKind::Key => true,
                DirectiveKind::Meta(name) => name.eq_ignore_ascii_case("key"),
                _ => false,
            };
            if is_key && let Some(canonical) = directive.value.as_deref().and_then(canon) {
                directive.value = Some(canonical);
            }
        }
    }
    if let Some(canonical) = song.metadata.key.as_deref().and_then(canon) {
        song.metadata.key = Some(canonical);
    }
    for entry in &mut song.metadata.keys {
        if let Some(canonical) = canon(entry) {
            *entry = canonical;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Chord, LyricsSegment, Song};
    use crate::parse;

    #[test]
    fn empty_song_serialises_to_minimal_object() {
        let song = Song::new();
        let json = song.to_json_string();
        assert!(json.starts_with('{'));
        assert!(json.contains("\"metadata\":"));
        assert!(json.contains("\"lines\":[]"));
    }

    #[test]
    fn lyrics_line_round_trips_chord_and_text() {
        let song = parse("[Am]Hello [G]world").unwrap();
        let json = song.to_json_string();
        // Structural assertions, not byte-exact: enough fields present.
        assert!(json.contains("\"kind\":\"lyrics\""));
        assert!(json.contains("\"name\":\"Am\""));
        assert!(json.contains("\"name\":\"G\""));
        assert!(json.contains("\"text\":\"Hello \""));
        assert!(json.contains("\"text\":\"world\""));
    }

    #[test]
    fn lyrics_segment_serialises_source_column() {
        // Chord-bearing segments carry their `[` source column; the second
        // chord sits at column 10 of `[Am]Hello [G]world`.
        let song = parse("[Am]Hello [G]world").unwrap();
        let json = song.to_json_string();
        assert!(
            json.contains("\"sourceColumn\":0"),
            "first chord column missing, got: {json}"
        );
        assert!(
            json.contains("\"sourceColumn\":10"),
            "second chord column missing, got: {json}"
        );
    }

    #[test]
    fn lyrics_segment_source_column_survives_escaped_special() {
        // Regression for #2634: `[Am]` after the escaped `\[` lands at the
        // real source column 6, not the post-lex-text column 5.
        let song = parse("do\\[re[Am]mi").unwrap();
        let json = song.to_json_string();
        assert!(
            json.contains("\"sourceColumn\":6"),
            "escaped-special chord column wrong, got: {json}"
        );
        assert!(
            !json.contains("\"sourceColumn\":5"),
            "must not emit the drifted post-lex column 5, got: {json}"
        );
    }

    #[test]
    fn text_only_segment_serialises_null_source_column() {
        let seg = LyricsSegment::text_only("plain");
        let json = seg.to_json_string();
        assert!(json.contains("\"sourceColumn\":null"), "got: {json}");
    }

    #[test]
    fn directive_emits_kind_tag() {
        let song = parse("{title: My Song}").unwrap();
        let json = song.to_json_string();
        assert!(json.contains("\"kind\":\"directive\""));
        assert!(json.contains("\"tag\":\"title\""));
        assert!(json.contains("\"value\":\"My Song\""));
    }

    #[test]
    fn comment_line_carries_style() {
        let song = parse("{comment_italic: chorus next}").unwrap();
        let json = song.to_json_string();
        // The parser materialises `{comment_italic: …}` as a
        // `Line::Comment(Italic, …)` rather than a directive line —
        // the style flows through as the `style` field on the
        // comment-line JSON variant.
        assert!(json.contains("\"kind\":\"comment\""));
        assert!(json.contains("\"style\":\"italic\""));
        assert!(json.contains("\"text\":\"chorus next\""));
    }

    #[test]
    fn empty_lines_emit_empty_kind() {
        let song = parse("[Am]Hello\n\nWorld").unwrap();
        let json = song.to_json_string();
        assert!(json.contains("\"kind\":\"empty\""));
    }

    #[test]
    fn json_strings_escape_control_chars() {
        let mut s = String::new();
        write_str(&mut s, "tab\there");
        assert_eq!(s, "\"tab\\there\"");
        let mut s = String::new();
        write_str(&mut s, "\x01ctrl");
        assert_eq!(s, "\"\\u0001ctrl\"");
    }

    #[test]
    fn json_strings_escape_quote_and_backslash() {
        let mut s = String::new();
        write_str(&mut s, "she said \"hi\"\\back");
        assert_eq!(s, "\"she said \\\"hi\\\"\\\\back\"");
    }

    #[test]
    fn chord_detail_round_trips_root_quality_extension() {
        let chord = Chord::new("C#m7");
        let json = chord.to_json_string();
        assert!(json.contains("\"root\":\"C\""));
        assert!(json.contains("\"rootAccidental\":\"sharp\""));
        assert!(json.contains("\"quality\":\"minor\""));
        assert!(json.contains("\"extension\":\"7\""));
    }

    #[test]
    fn chord_with_no_detail_emits_null_detail() {
        // A non-parseable chord — the AST keeps the raw name and
        // `detail` is `None`; JSON should still round-trip.
        let seg = LyricsSegment::chord_only(Chord::new("???"));
        let json = seg.to_json_string();
        assert!(json.contains("\"name\":\"???\""));
        assert!(json.contains("\"detail\":null"));
    }

    #[test]
    fn section_directives_emit_distinct_tags() {
        let song = parse("{start_of_chorus}\n[Am]Hi\n{end_of_chorus}").unwrap();
        let json = song.to_json_string();
        assert!(json.contains("\"tag\":\"startOfChorus\""));
        assert!(json.contains("\"tag\":\"endOfChorus\""));
    }

    #[test]
    fn unknown_directive_carries_raw_name() {
        let song = parse("{frobnicate: yes}").unwrap();
        let json = song.to_json_string();
        assert!(json.contains("\"tag\":\"unknown\""));
        assert!(json.contains("\"value\":\"frobnicate\""));
    }

    #[test]
    fn multibyte_unicode_lyrics_round_trip() {
        // Unicode-safety regression guard. The hand-rolled JSON serializer must preserve
        // multi-byte UTF-8 (CJK, RTL, emoji) verbatim — a regression
        // that escaped them through `\uXXXX` would still parse, but
        // a regression that truncated mid-byte would break the
        // `parseChordpro` → JSX walker pipeline silently.
        let song = parse("[Am]こんにちは [G]世界").unwrap();
        let json = song.to_json_string();
        assert!(
            json.contains("\"text\":\"こんにちは \""),
            "CJK lyrics must round-trip verbatim, got: {json}"
        );
        assert!(
            json.contains("\"text\":\"世界\""),
            "trailing CJK lyric must round-trip, got: {json}"
        );
    }

    #[test]
    fn rtl_and_emoji_lyrics_round_trip() {
        // Bidi marks and 4-byte emoji codepoints — separate test
        // because the parser's lyric handling for RTL-bearing
        // input has bitten us before (#2087-class).
        let song = parse("[Am]שלום 🎵").unwrap();
        let json = song.to_json_string();
        assert!(
            json.contains("\"text\":\"שלום 🎵\""),
            "RTL + emoji lyric must round-trip verbatim, got: {json}"
        );
    }

    // -- Exact output of the composite serialisers ---------------------------

    #[test]
    fn metadata_serialises_every_field_with_comma_separated_lists() {
        let m = Metadata {
            title: Some("T".to_string()),
            subtitles: vec!["s1".to_string(), "s2".to_string()],
            artists: vec!["a1".to_string(), "a2".to_string()],
            sort_title: Some("ST".to_string()),
            sort_artist: Some("SA".to_string()),
            arrangers: vec!["r1".to_string()],
            copyright: Some("(c)".to_string()),
            duration: Some("3:45".to_string()),
            tags: vec!["t1".to_string(), "t2".to_string()],
            custom: vec![
                ("k1".to_string(), "v1".to_string()),
                ("k2".to_string(), "v2".to_string()),
            ],
            ..Metadata::default()
        };
        assert_eq!(
            m.to_json_string(),
            concat!(
                r#"{"title":"T","subtitles":["s1","s2"],"artists":["a1","a2"],"#,
                r#""composers":[],"lyricists":[],"album":null,"year":null,"#,
                r#""key":null,"keys":[],"tempo":null,"tempos":[],"time":null,"#,
                r#""times":[],"capo":null,"sortTitle":"ST","sortArtist":"SA","#,
                r#""arrangers":["r1"],"copyright":"(c)","duration":"3:45","#,
                r#""tags":["t1","t2"],"custom":[["k1","v1"],["k2","v2"]]}"#,
            )
        );
    }

    #[test]
    fn text_span_serialises_nested_children_and_attributes() {
        let span = TextSpan::Span(
            SpanAttributes {
                font_family: Some("Serif".to_string()),
                size: Some("12".to_string()),
                foreground: Some("red".to_string()),
                background: Some("yellow".to_string()),
                weight: Some("bold".to_string()),
                style: Some("italic".to_string()),
            },
            vec![
                TextSpan::Plain("a".to_string()),
                TextSpan::Bold(vec![TextSpan::Plain("b".to_string())]),
            ],
        );
        assert_eq!(
            span.to_json_string(),
            concat!(
                r#"{"kind":"span","attributes":{"fontFamily":"Serif","size":"12","#,
                r#""foreground":"red","background":"yellow","weight":"bold","#,
                r#""style":"italic"},"children":[{"kind":"plain","value":"a"},"#,
                r#"{"kind":"bold","children":[{"kind":"plain","value":"b"}]}]}"#,
            )
        );
    }

    #[test]
    fn span_attributes_serialise_unset_fields_as_null() {
        assert_eq!(
            SpanAttributes::default().to_json_string(),
            r#"{"fontFamily":null,"size":null,"foreground":null,"background":null,"weight":null,"style":null}"#
        );
    }

    #[test]
    fn image_attributes_serialise_every_field() {
        let attrs = ImageAttributes {
            src: "a.png".to_string(),
            width: Some("10".to_string()),
            height: Some("20".to_string()),
            scale: Some("0.5".to_string()),
            title: Some("T".to_string()),
            anchor: Some("line".to_string()),
        };
        assert_eq!(
            attrs.to_json_string(),
            r#"{"src":"a.png","width":"10","height":"20","scale":"0.5","title":"T","anchor":"line"}"#
        );
    }

    #[test]
    fn chord_definition_serialises_multiple_keys_and_the_transposable_flag() {
        let mut def = ChordDefinition::parse_value("Am keys 0 3 7");
        assert_eq!(
            def.to_json_string(),
            r#"{"name":"Am","keys":[0,3,7],"copy":null,"copyall":null,"display":null,"format":null,"diagram":null,"raw":null,"transposable":false}"#
        );
        def.transposable = true;
        def.keys = None;
        assert_eq!(
            def.to_json_string(),
            r#"{"name":"Am","keys":null,"copy":null,"copyall":null,"display":null,"format":null,"diagram":null,"raw":null,"transposable":true}"#
        );
    }

    #[test]
    fn a_transposed_song_carries_the_keys_and_recalls_that_depend_on_position() {
        let song = crate::parse(
            "{start_of_chorus}\n{key: C}\n[C]La\n{end_of_chorus}\n{transpose: 3f}\n{chorus}",
        )
        .unwrap();
        let top = crate::song_walk::SongTranspose::new(
            &song,
            &crate::config::Config::empty(),
            0,
            &mut Vec::new(),
        );
        let json = crate::song_walk::transpose_walk(&song, top, &mut Vec::new()).to_json_string();
        assert!(json.contains("\"recall\":{\"startLine\":2,\"lines\":["));
        assert!(json.contains("\"soundingKey\":\"Eb major\""));
        assert!(json.contains("\"name\":\"Eb\""));
    }
    #[test]
    fn parse_to_json_reports_the_transposed_key_and_the_warnings() {
        let parsed = parse_to_json("{key: C}\n{capo: 99}\n[C]Hi", &Config::defaults(), 2);
        assert!(parsed.json.contains("\"transposedKey\":\"D major\""));
        assert!(
            parsed
                .warnings
                .iter()
                .any(|w| w.kind.as_str() == "invalid-capo")
        );
        assert!(parsed.json.contains("\"soundingKey\":\"D major\""));
    }

    #[test]
    fn a_source_is_written_as_a_versioned_document_of_every_song() {
        let parsed = parse_to_json("[C]a\n{new_song}\nb", &Config::defaults(), 0);
        let metadata = concat!(
            r#"{"title":null,"subtitles":[],"artists":[],"composers":[],"lyricists":[],"#,
            r#""album":null,"year":null,"key":null,"keys":[],"tempo":null,"tempos":[],"#,
            r#""time":null,"times":[],"capo":null,"sortTitle":null,"sortArtist":null,"#,
            r#""arrangers":[],"copyright":null,"duration":null,"tags":[],"custom":[]}"#,
        );
        let expected = format!(
            concat!(
                r#"{{"formatVersion":1,"songs":["#,
                r#"{{"firstLine":1,"transposedKey":null,"metadata":{metadata},"lines":["#,
                r#"{{"kind":"lyrics","value":{{"segments":[{{"chord":{{"name":"C","detail":"#,
                r#"{{"root":"C","rootAccidental":null,"quality":"major","extension":null,"#,
                r#""bassNote":null}},"display":null}},"text":"a","spans":[],"sourceColumn":0}}]}}}}]}},"#,
                r#"{{"firstLine":3,"transposedKey":null,"metadata":{metadata},"lines":["#,
                r#"{{"kind":"lyrics","value":{{"segments":[{{"chord":null,"text":"b","#,
                r#""spans":[],"sourceColumn":null}}]}}}}]}}]}}"#,
            ),
            metadata = metadata,
        );
        assert_eq!(parsed.json, expected);
    }

    #[test]
    fn each_song_of_a_document_is_transposed_by_its_own_directives() {
        let parsed = parse_to_json(
            "{key: C}\n{capo: 2}\n[C]a\n{new_song}\n{key: G}\n[G]b",
            &Config::defaults(),
            2,
        );
        let second = &parsed.json[parsed.json.find("\"firstLine\":5").expect("second song")..];
        assert!(
            second.starts_with("\"firstLine\":5,\"transposedKey\":\"A major\""),
            "{second}"
        );
        assert!(second.contains("\"name\":\"A\""), "{second}");
        assert!(
            parsed
                .json
                .contains("\"firstLine\":1,\"transposedKey\":null")
        );
    }

    #[test]
    fn a_recall_in_a_later_song_names_the_source_line_of_its_chorus() {
        let parsed = parse_to_json(
            "a\n{new_song}\n{soc}\n{key: C}\n[C]La\n{eoc}\n{transpose: 3f}\n{chorus}",
            &Config::defaults(),
            0,
        );
        assert!(
            parsed.json.contains("\"recall\":{\"startLine\":4,"),
            "{}",
            parsed.json
        );
    }

    #[test]
    fn a_line_that_cannot_be_parsed_keeps_its_place_as_an_empty_line() {
        for broken in ["[Am", "{title"] {
            let parsed = parse_to_json(&format!("a\n{broken}\nb"), &Config::defaults(), 0);
            assert!(!parsed.warnings.is_empty(), "{broken}");
            let lines = &parsed.json[parsed.json.find("\"lines\":[").expect("lines")..];
            let kinds: Vec<&str> = lines
                .match_indices("{\"kind\":\"")
                .map(|(at, open)| &lines[at + open.len()..])
                .map(|rest| &rest[..rest.find('"').expect("closing quote")])
                .collect();
            assert_eq!(kinds, ["lyrics", "empty", "lyrics"], "{broken}");
        }
    }
}
