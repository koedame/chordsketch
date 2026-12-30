//! ChordPro parser, AST definitions, and transforms.
//!
//! # Public API layout
//!
//! Every public name has one path:
//!
//! - Parsing, importing, formatting, chord and key analysis and voicing
//!   lookup are at the crate root.
//! - Types that form a family of their own are in a module: [`ast`],
//!   [`chord_diagram`], [`config`], [`transpose`] and so on. The root does
//!   not re-export them.
//!
//! `internal` (hidden from these docs) holds helpers that the other
//! ChordSketch crates share. It is not part of the public API and changes in
//! any release, so the ChordSketch crates must be upgraded together.

mod abc_importer;
pub mod ast;
pub mod binding_error;
mod chord;
#[path = "chord_diagram.rs"]
mod chord_diagram_impl;
mod chord_reading;
pub mod config;
pub mod diagram_instrument;
pub mod directive_catalog;
mod escape;
#[cfg(not(target_arch = "wasm32"))]
mod external_tool;
mod formatter;
mod formatting;
mod grid;
mod heuristic;
mod image_path;
pub mod inline_markup;
pub mod input_limit;
pub mod json;
mod key;
mod lexer;
pub mod notation;
mod parser;
mod render_options;
mod render_result;
#[path = "rrjson.rs"]
mod rrjson_impl;
pub mod selector;
mod song_info;
mod song_walk;
mod token;
pub mod transpose;
mod typography;
mod voicing_synth;
mod voicings;
pub mod warning;

/// Chord diagrams: fretted and keyboard diagram data and their SVG and
/// ASCII renderers.
pub mod chord_diagram {
    pub use crate::chord_diagram_impl::{
        DiagramData, DiagramSize, KeyboardVoicing, Orientation, canonical_chord_name, render_ascii,
        render_keyboard_svg, render_keyboard_svg_with_size, render_svg, render_svg_with_options,
        render_svg_with_orientation,
    };
}

/// RRJSON values, as returned by [`config::Config::get`].
pub mod rrjson {
    pub use crate::rrjson_impl::{ParseError, Value};
}

pub use abc_importer::convert_abc;
pub use chord::{
    Accidental, ChordDetail, ChordQuality, ChordSuggestion, ChordTones, Note, StaffNote,
    chord_pitches, chord_staff_notes, chord_tones, key_scale_pitches, key_tonic_triad, parse_chord,
    suggest_canonical_chord,
};
pub use key::{ChurchMode, Key, KeyMode, parse_key};
// Aliased as `format_chordpro` to avoid ambiguity with the `format!` macro at
// call sites that use glob imports.
pub use formatter::{FormatOptions, format as format_chordpro};
pub use heuristic::{
    InputFormat, PlainTextImporter, ThresholdError, convert_plain_text, detect_format,
    song_to_chordpro,
};
pub use parser::{
    MultiParseResult, ParseError, ParseOptions, ParseResult, parse, parse_lenient,
    parse_lenient_with_options, parse_multi, parse_multi_lenient, parse_multi_lenient_with_options,
    parse_multi_with_options, parse_with_options,
};
pub use render_options::{RenderError, RenderOptions};
pub use render_result::RenderResult;
pub use token::{Position, Span};
pub use voicings::{
    DefinedDiagram, charango_voicing, defined_directive_diagram, diagram_pitches, diagram_warning,
    guitar_voicing, keyboard_voicing, lookup_diagram, lookup_keyboard_voicing, ukulele_voicing,
};

/// Helpers shared by the ChordSketch crates. **Not public API**: anything
/// here may change or disappear in any release.
#[doc(hidden)]
pub mod internal {
    pub mod chord {
        pub use crate::chord::find_bass_slash;
    }
    pub mod chord_diagram {
        pub use crate::chord_diagram_impl::{
            DEFAULT_FRETS_SHOWN, DiagramTitle, DiagramsMode, DiagramsModeKind, MAX_BASE_FRET,
            MAX_FRETS_SHOWN, MAX_RESOLVER_INPUT_LEN, MAX_STRINGS, MIN_FRETS_SHOWN, MIN_STRINGS,
            OrientationKind, decompose_diagram_title, default_diagrams_instrument, finger_label,
            normalise_keyboard_keys, resolve_diagrams_instrument, resolve_diagrams_mode,
            resolve_orientation, try_parse_diagrams_mode, try_parse_orientation_value,
        };
    }
    pub mod escape {
        pub use crate::escape::escape_xml;
    }
    #[cfg(not(target_arch = "wasm32"))]
    pub mod external_tool {
        pub use crate::external_tool::*;
    }
    pub mod formatting {
        pub use crate::formatting::*;
    }
    pub mod grid {
        pub use crate::grid::*;
    }
    pub mod image_path {
        pub use crate::image_path::*;
    }
    pub mod parser {
        pub use crate::parser::Parser;
    }
    pub mod render_result {
        pub use crate::render_result::{
            push_warning, render_lenient, render_source, validate_ambiguous_chords, validate_capo,
            validate_keys, validate_multiple_capo, validate_strict_key,
        };
    }
    pub mod rrjson {
        pub use crate::rrjson_impl::{ParseResult, parse_rrjson, parse_rrjson_with_warnings};
    }
    pub mod song_info {
        pub use crate::song_info::song_info;
    }
    pub mod song_walk {
        pub use crate::song_walk::*;
    }
    pub mod typography {
        pub use crate::typography::*;
    }
}

/// Returns the library version.
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Capitalize the first character of a string.
///
/// Returns a new string with the first character uppercased and the
/// rest unchanged. Returns an empty string for empty input.
#[must_use]
pub(crate) fn capitalize(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().to_string() + chars.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_version() {
        assert_eq!(version(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn capitalize_uppercases_only_the_first_character() {
        assert_eq!(capitalize("hello"), "Hello");
        assert_eq!(capitalize(""), "");
    }
}
