//! ChordPro ↔ iReal Pro conversion entry points.
//!
//! The mapping lives in `to_ireal` and `from_ireal`; the documented
//! drops are listed in `crates/convert/known-deviations.md`.

use chordsketch_chordpro::ast::Song;
use chordsketch_ireal::IrealSong;

use crate::{ConversionError, ConversionOutput};

/// Converts a ChordPro [`Song`] into an [`IrealSong`].
///
/// The mapping is lossy (lyrics, fonts, colours and capo have no iReal
/// counterpart); every drop is reported as a [`crate::ConversionWarning`]
/// with [`crate::WarningKind::LossyDrop`].
///
/// # Errors
///
/// The current mapping never returns `Err` — every well-formed
/// [`Song`] produces a (possibly warning-laden) [`IrealSong`].
/// The [`ConversionError`] return type is preserved so future
/// strictness-mode hooks can introduce
/// [`ConversionError::InvalidSource`] without a breaking change.
#[must_use = "ignoring a conversion result drops both warnings and errors"]
pub fn chordpro_to_ireal(song: &Song) -> Result<ConversionOutput<IrealSong>, ConversionError> {
    crate::to_ireal::convert(song)
}

/// Converts an [`IrealSong`] into a ChordPro [`Song`].
///
/// The mapping is near-lossless.
///
/// # Errors
///
/// The current implementation never returns an error — every
/// well-formed [`IrealSong`] produces a well-formed [`Song`].
/// The `Result` return type is preserved so future
/// strictness-mode hooks can introduce
/// [`ConversionError::InvalidSource`] without a breaking change.
/// Lossy but successful conversions return `Ok` with a non-empty
/// `warnings` list.
#[must_use = "ignoring a conversion result drops both warnings and errors"]
pub fn ireal_to_chordpro(song: &IrealSong) -> Result<ConversionOutput<Song>, ConversionError> {
    crate::from_ireal::convert(song)
}
