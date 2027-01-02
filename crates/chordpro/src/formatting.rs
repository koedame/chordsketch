//! Font / size / colour formatting directives (`{textfont}`, `{chordsize}`, …)
//! as every renderer reads them.
//!
//! The HTML and PDF renderers keep their own per-element style values, but
//! both need the same answers: which element and property a directive sets
//! ([`style_target`]), what a size value means once it is bounded to a sane
//! range ([`parse_font_size`]), which element styles a line of the body
//! ([`BodySection`]), and which directives style the song header
//! ([`header_formatting`]).

use crate::ast::{Directive, DirectiveKind, Line, Song};

/// Minimum font size (in points) accepted from user directives.
pub const MIN_FONT_SIZE: f32 = 0.5;
/// Maximum font size (in points) accepted from user directives.
pub const MAX_FONT_SIZE: f32 = 200.0;

/// The element a formatting directive styles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleElement {
    /// Lyrics text (`{textfont}` …).
    Text,
    /// Chord names (`{chordfont}` …).
    Chord,
    /// Tab sections (`{tabfont}` …).
    Tab,
    /// Titles (`{titlefont}` …).
    Title,
    /// Chorus sections (`{chorusfont}` …).
    Chorus,
    /// Section labels (`{labelfont}` …).
    Label,
    /// Grid sections (`{gridfont}` …).
    Grid,
}

/// One style value per [`StyleElement`].
#[derive(Clone, Debug, Default)]
pub struct StyleSheet<T> {
    /// Lyrics text.
    pub text: T,
    /// Chord names.
    pub chord: T,
    /// Tab sections.
    pub tab: T,
    /// The song title.
    pub title: T,
    /// Chorus sections.
    pub chorus: T,
    /// Section labels.
    pub label: T,
    /// Grid sections.
    pub grid: T,
}

impl<T> StyleSheet<T> {
    /// The value for `element`.
    #[must_use]
    pub fn element(&self, element: StyleElement) -> &T {
        match element {
            StyleElement::Text => &self.text,
            StyleElement::Chord => &self.chord,
            StyleElement::Tab => &self.tab,
            StyleElement::Title => &self.title,
            StyleElement::Chorus => &self.chorus,
            StyleElement::Label => &self.label,
            StyleElement::Grid => &self.grid,
        }
    }

    /// The value for `element`, mutably.
    pub fn element_mut(&mut self, element: StyleElement) -> &mut T {
        match element {
            StyleElement::Text => &mut self.text,
            StyleElement::Chord => &mut self.chord,
            StyleElement::Tab => &mut self.tab,
            StyleElement::Title => &mut self.title,
            StyleElement::Chorus => &mut self.chorus,
            StyleElement::Label => &mut self.label,
            StyleElement::Grid => &mut self.grid,
        }
    }
}

/// The sections a renderer is inside, as far as they change how a body line
/// is styled.
#[derive(Clone, Copy, Debug, Default)]
pub struct BodySection {
    chorus: bool,
    tab: bool,
    grid: bool,
}

impl BodySection {
    /// Follow a section start or end directive. Other directives are ignored.
    pub fn apply(&mut self, kind: &DirectiveKind) {
        match kind {
            DirectiveKind::StartOfChorus => self.chorus = true,
            DirectiveKind::EndOfChorus => self.chorus = false,
            DirectiveKind::StartOfTab => self.tab = true,
            DirectiveKind::EndOfTab => self.tab = false,
            DirectiveKind::StartOfGrid => self.grid = true,
            DirectiveKind::EndOfGrid => self.grid = false,
            _ => {}
        }
    }

    /// The elements that style lines here on top of [`StyleElement::Text`],
    /// highest precedence first. For each property the first of these that
    /// sets it wins, so a tab nested in a chorus keeps what only the chorus
    /// sets.
    pub fn elements(self) -> impl Iterator<Item = StyleElement> {
        [
            (self.tab, StyleElement::Tab),
            (self.grid, StyleElement::Grid),
            (self.chorus, StyleElement::Chorus),
        ]
        .into_iter()
        .filter_map(|(inside, element)| inside.then_some(element))
    }

    /// Whether lines here are grid rows.
    #[must_use]
    pub fn is_grid(self) -> bool {
        self.grid
    }

    /// Whether lines here are preformatted: inside a tab or grid.
    #[must_use]
    pub fn is_verbatim(self) -> bool {
        self.tab || self.grid
    }
}

/// The font / size / colour directives that style the song header: those
/// before the first lyrics line. The title is drawn above the body, so a
/// later directive cannot reach it.
pub fn header_formatting(song: &Song) -> impl Iterator<Item = &Directive> {
    song.lines
        .iter()
        .take_while(|line| !matches!(line, Line::Lyrics(_)))
        .filter_map(|line| match line {
            Line::Directive(d) if d.kind.is_font_size_color() => Some(d),
            _ => None,
        })
}

/// The property of a [`StyleElement`] a formatting directive sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StyleProperty {
    /// Font family.
    Font,
    /// Font size.
    Size,
    /// Colour.
    Colour,
}

/// The element and property a font / size / colour directive sets, or `None`
/// for every other directive.
///
/// Header, footer and table-of-contents formatting directives have no element
/// that a renderer styles, so they return `None` too.
#[must_use]
pub fn style_target(kind: &DirectiveKind) -> Option<(StyleElement, StyleProperty)> {
    use StyleElement::{Chord, Chorus, Grid, Label, Tab, Text, Title};
    use StyleProperty::{Colour, Font, Size};
    Some(match kind {
        DirectiveKind::TextFont => (Text, Font),
        DirectiveKind::TextSize => (Text, Size),
        DirectiveKind::TextColour => (Text, Colour),
        DirectiveKind::ChordFont => (Chord, Font),
        DirectiveKind::ChordSize => (Chord, Size),
        DirectiveKind::ChordColour => (Chord, Colour),
        DirectiveKind::TabFont => (Tab, Font),
        DirectiveKind::TabSize => (Tab, Size),
        DirectiveKind::TabColour => (Tab, Colour),
        DirectiveKind::TitleFont => (Title, Font),
        DirectiveKind::TitleSize => (Title, Size),
        DirectiveKind::TitleColour => (Title, Colour),
        DirectiveKind::ChorusFont => (Chorus, Font),
        DirectiveKind::ChorusSize => (Chorus, Size),
        DirectiveKind::ChorusColour => (Chorus, Colour),
        DirectiveKind::LabelFont => (Label, Font),
        DirectiveKind::LabelSize => (Label, Size),
        DirectiveKind::LabelColour => (Label, Colour),
        DirectiveKind::GridFont => (Grid, Font),
        DirectiveKind::GridSize => (Grid, Size),
        DirectiveKind::GridColour => (Grid, Colour),
        _ => return None,
    })
}

/// Parse a size directive value and bound it to
/// `[MIN_FONT_SIZE, MAX_FONT_SIZE]`, so an extreme value cannot produce
/// degenerate CSS or page layout. Returns `None` when the value is missing or
/// not a number (`NaN` parses as a float but is not a size, so it is `None`
/// too).
#[must_use]
pub fn parse_font_size(value: Option<&str>) -> Option<f32> {
    value
        .and_then(|v| v.parse::<f32>().ok())
        .filter(|s| !s.is_nan())
        .map(|s| s.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_target_maps_every_body_font_size_colour_directive_to_its_element() {
        let cases = [
            ("text", StyleElement::Text),
            ("chord", StyleElement::Chord),
            ("tab", StyleElement::Tab),
            ("title", StyleElement::Title),
            ("chorus", StyleElement::Chorus),
            ("label", StyleElement::Label),
            ("grid", StyleElement::Grid),
        ];
        for (prefix, element) in cases {
            for (suffix, property) in [
                ("font", StyleProperty::Font),
                ("size", StyleProperty::Size),
                ("colour", StyleProperty::Colour),
            ] {
                let kind = DirectiveKind::from_name(&format!("{prefix}{suffix}"));
                assert_eq!(
                    style_target(&kind),
                    Some((element, property)),
                    "{prefix}{suffix}"
                );
            }
        }
    }

    #[test]
    fn style_target_is_none_for_page_level_and_unrelated_directives() {
        for name in ["headerfont", "footersize", "tocfont", "title", "comment"] {
            let kind = DirectiveKind::from_name(name);
            assert_eq!(style_target(&kind), None, "{name}");
        }
    }

    #[test]
    fn body_section_lists_tab_and_grid_before_the_enclosing_chorus() {
        let mut section = BodySection::default();
        let elements = |s: BodySection| s.elements().collect::<Vec<_>>();
        assert!(elements(section).is_empty());
        section.apply(&DirectiveKind::StartOfChorus);
        assert_eq!(elements(section), [StyleElement::Chorus]);
        assert!(!section.is_verbatim());
        section.apply(&DirectiveKind::StartOfTab);
        assert_eq!(elements(section), [StyleElement::Tab, StyleElement::Chorus]);
        assert!(section.is_verbatim());
        section.apply(&DirectiveKind::EndOfTab);
        section.apply(&DirectiveKind::StartOfGrid);
        assert_eq!(
            elements(section),
            [StyleElement::Grid, StyleElement::Chorus]
        );
        section.apply(&DirectiveKind::EndOfGrid);
        section.apply(&DirectiveKind::EndOfChorus);
        assert!(elements(section).is_empty());
    }

    #[test]
    fn header_formatting_stops_at_the_first_lyrics_line() {
        let song =
            crate::parse("{titlesize: 30}\n{sov}\n{titlecolour: red}\nla\n{titlefont: serif}")
                .unwrap();
        let kinds: Vec<_> = header_formatting(&song).map(|d| d.kind.clone()).collect();
        assert_eq!(
            kinds,
            [DirectiveKind::TitleSize, DirectiveKind::TitleColour]
        );
    }

    #[test]
    fn parse_font_size_clamps_to_the_accepted_range() {
        assert_eq!(parse_font_size(Some("12")), Some(12.0));
        assert_eq!(parse_font_size(Some("12.5")), Some(12.5));
        assert_eq!(parse_font_size(Some("99999")), Some(MAX_FONT_SIZE));
        assert_eq!(parse_font_size(Some("-4")), Some(MIN_FONT_SIZE));
        assert_eq!(parse_font_size(Some("0")), Some(MIN_FONT_SIZE));
        assert_eq!(parse_font_size(Some("inf")), Some(MAX_FONT_SIZE));
        assert_eq!(parse_font_size(Some("-inf")), Some(MIN_FONT_SIZE));
    }

    #[test]
    fn parse_font_size_is_none_when_the_value_is_missing_or_not_a_number() {
        assert_eq!(parse_font_size(None), None);
        assert_eq!(parse_font_size(Some("big")), None);
        assert_eq!(parse_font_size(Some("")), None);
        assert_eq!(
            parse_font_size(Some(" 12")),
            None,
            "whitespace is not trimmed"
        );
        assert_eq!(parse_font_size(Some("NaN")), None);
        assert_eq!(parse_font_size(Some("nan")), None);
    }
}
