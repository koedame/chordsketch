//! iReal Pro AST types and a zero-dependency JSON debug serializer / parser.
//!
//! This crate carries the iReal Pro data model plus the
//! `irealb://` URL parser (#2054) and serializer (#2052).
//! Conversion to/from ChordPro (#2053 / #2061) and the
//! iReal-style graphical renderer (#2058 et seq) build on this
//! foundation in their own crates.
//!
//! The AST shape, and the field/variant choices made up front to keep
//! the follow-up crates non-breaking, are documented on the types at
//! the crate root ([`IrealSong`] and what it contains). The JSON traits
//! and value type live in [`json`].
//!
//! # Dependency policy
//!
//! Like `chordsketch-chordpro`, this crate has **zero external
//! dependencies**. Mirrors the policy that anchors the core AST in the
//! standard library so downstream crates inherit a minimal compile
//! surface and a stable transitive-dep tree.

#![forbid(unsafe_code)]

mod ast;
pub mod json;
mod parser;
mod serialize;

pub use ast::{
    Accidental, Bar, BarChord, BarChordKind, BarLine, BeatGrouping, BeatPosition, Chord,
    ChordQuality, ChordRoot, ChordSize, Ending, IrealSong, JumpTarget, KeyMode, KeySignature,
    MusicalSymbol, Section, SectionLabel, StaffText, TimeSignature,
};
pub use parser::{MAX_INPUT_BYTES, ParseError, parse, parse_collection};
pub use serialize::{
    irealb_serialize, irealbook_serialize, serialize_collection, serialize_open_protocol,
    serialize_open_protocol_collection,
};

/// Returns the library version (the workspace `Cargo.toml` `version`
/// field, baked in at compile time).
#[must_use]
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
