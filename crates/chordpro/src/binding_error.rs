//! The error contract shared by the WebAssembly, Node.js and UniFFI bindings.
//!
//! Every binding reports a rejected call as one of the [`ErrorCode`] values,
//! with a message built here, so the same input fails the same way whichever
//! language calls it:
//!
//! | Binding | Where the code is |
//! |---|---|
//! | WebAssembly | `code` property of the thrown `Error` |
//! | Node.js | `code` property of the thrown `Error` |
//! | UniFFI | variant of `ChordSketchError` |
//!
//! The option checks live here too, so no binding can accept a value another
//! one rejects.

use std::fmt;

use crate::chord_diagram_impl::try_parse_orientation_value;
use crate::config::Config;
use crate::diagram_instrument::UnknownInstrument;

/// The names a render-options object may carry.
pub const RENDER_OPTION_KEYS: [&str; 2] = ["transpose", "config"];

/// The kind of a binding error.
///
/// Exhaustive on purpose: each binding maps every code to its own language, so
/// adding one must not compile until all of them handle it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorCode {
    /// An argument or option has a value the call does not accept.
    InvalidArgument,
    /// The configuration is neither a preset name nor valid RRJSON.
    InvalidConfig,
    /// The instrument name is not supported.
    UnknownInstrument,
    /// The input could not be parsed, converted, or rendered to the target
    /// format.
    ConversionFailed,
}

impl ErrorCode {
    /// The code as the bindings expose it.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InvalidArgument => "InvalidArgument",
            Self::InvalidConfig => "InvalidConfig",
            Self::UnknownInstrument => "UnknownInstrument",
            Self::ConversionFailed => "ConversionFailed",
        }
    }
}

impl AsRef<str> for ErrorCode {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

/// A rejected binding call.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct BindingError {
    /// The kind of failure. Callers branch on this.
    pub code: ErrorCode,
    /// Human-readable description. The wording may change between releases.
    pub message: String,
}

impl BindingError {
    /// An [`ErrorCode::InvalidArgument`] error.
    #[must_use]
    pub fn invalid_argument(message: impl Into<String>) -> Self {
        Self {
            code: ErrorCode::InvalidArgument,
            message: message.into(),
        }
    }

    /// An [`ErrorCode::ConversionFailed`] error.
    #[must_use]
    pub fn conversion_failed(detail: impl fmt::Display) -> Self {
        Self {
            code: ErrorCode::ConversionFailed,
            message: format!("conversion failed: {detail}"),
        }
    }

    /// The error for AST JSON that cannot be read back.
    #[must_use]
    pub fn invalid_ast_json(detail: impl fmt::Display) -> Self {
        Self::conversion_failed(format_args!("invalid AST JSON: {detail}"))
    }

    /// The error for a chart that parsed but could not be rendered to
    /// `format` (`"PNG"`, `"PDF"`).
    #[must_use]
    pub fn render_failed(format: &str, detail: impl fmt::Display) -> Self {
        Self::conversion_failed(format_args!("{format} render failed: {detail}"))
    }

    /// The error for a key that a render-options object does not have.
    #[must_use]
    pub fn unknown_option(key: &str) -> Self {
        Self::invalid_argument(format!(
            "unknown option {key:?}; expected \"transpose\" or \"config\""
        ))
    }
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for BindingError {}

impl From<UnknownInstrument> for BindingError {
    fn from(error: UnknownInstrument) -> Self {
        Self {
            code: ErrorCode::UnknownInstrument,
            message: error.to_string(),
        }
    }
}

/// Resolve an optional preset name or inline RRJSON string.
///
/// # Errors
///
/// [`ErrorCode::InvalidConfig`] when `spec` is neither.
#[must_use = "callers must handle an invalid config"]
pub fn resolve_config(spec: Option<&str>) -> Result<Config, BindingError> {
    Config::preset_or_inline(spec).map_err(|e| BindingError {
        code: ErrorCode::InvalidConfig,
        message: format!("invalid config: {e}"),
    })
}

/// Check a transposition offset that arrived as a JavaScript number.
///
/// # Errors
///
/// [`ErrorCode::InvalidArgument`] unless `value` is a whole number in
/// `-128..=127`. Fractions, `NaN` and the infinities are rejected rather than
/// rounded.
#[must_use = "callers must handle an invalid transpose"]
pub fn transpose_from_number(value: f64) -> Result<i8, BindingError> {
    let in_range = value >= f64::from(i8::MIN) && value <= f64::from(i8::MAX);
    if in_range && value.fract() == 0.0 {
        // The range and fraction checks make the cast exact.
        Ok(value as i8)
    } else {
        Err(BindingError::invalid_argument(format!(
            "invalid transpose {value}; expected an integer in -128..=127"
        )))
    }
}

/// Check a chord-diagram orientation. `None` selects the default.
///
/// # Errors
///
/// [`ErrorCode::InvalidArgument`] for a string other than `"vertical"` or
/// `"horizontal"` (compared without regard to case).
#[must_use = "callers must handle an invalid orientation"]
pub fn check_orientation(value: Option<&str>) -> Result<Option<&str>, BindingError> {
    match value {
        Some(raw) if try_parse_orientation_value(Some(raw)).is_none() => {
            // An oversized string is not echoed back whole.
            let shown: String = raw.chars().take(32).collect();
            Err(BindingError::invalid_argument(format!(
                "invalid orientation {shown:?}; expected \"vertical\" or \"horizontal\""
            )))
        }
        _ => Ok(value),
    }
}

/// Check the `[name, raw]` pairs that carry song-level `{define}` voicings.
///
/// # Errors
///
/// [`ErrorCode::InvalidArgument`] when an entry does not hold exactly two
/// strings.
#[must_use = "callers must handle a malformed define entry"]
pub fn define_pairs(defines: Vec<Vec<String>>) -> Result<Vec<(String, String)>, BindingError> {
    defines
        .into_iter()
        .enumerate()
        .map(|(i, entry)| {
            <[String; 2]>::try_from(entry)
                .map(|[name, raw]| (name, raw))
                .map_err(|entry| {
                    BindingError::invalid_argument(format!(
                        "invalid defines argument: defines[{i}] must be [name, raw] \
                         (length 2); got length {}",
                        entry.len()
                    ))
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_is_exposed_under_its_variant_name() {
        for code in [
            ErrorCode::InvalidArgument,
            ErrorCode::InvalidConfig,
            ErrorCode::UnknownInstrument,
            ErrorCode::ConversionFailed,
        ] {
            assert_eq!(code.as_str(), format!("{code:?}"));
            assert_eq!(code.as_ref(), code.as_str());
        }
    }

    #[test]
    fn transpose_accepts_the_whole_i8_range() {
        for (value, expected) in [(-128.0, -128), (-0.0, 0), (2.0, 2), (127.0, 127)] {
            assert_eq!(transpose_from_number(value), Ok(expected), "{value}");
        }
    }

    #[test]
    fn transpose_rejects_fractions_non_finite_and_out_of_range_numbers() {
        for value in [
            2.7,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            128.0,
            -129.0,
            4_294_967_298.0,
        ] {
            let error = transpose_from_number(value).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{value}");
        }
    }

    #[test]
    fn orientation_accepts_both_layouts_and_none() {
        for value in [None, Some("vertical"), Some("Horizontal")] {
            assert_eq!(check_orientation(value), Ok(value), "{value:?}");
        }
    }

    #[test]
    fn orientation_rejects_any_other_string() {
        for value in ["diagonal", "", &"x".repeat(1000)] {
            let error = check_orientation(Some(value)).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument, "{value}");
            assert!(error.message.len() < 120, "{}", error.message);
        }
    }

    #[test]
    fn define_pairs_takes_exactly_two_strings_per_entry() {
        let pair = vec![vec!["C".to_string(), "frets 0".to_string()]];
        assert_eq!(
            define_pairs(pair),
            Ok(vec![("C".to_string(), "frets 0".to_string())])
        );
        for entry in [vec![], vec!["C".to_string()], vec!["C".to_string(); 3]] {
            let error = define_pairs(vec![entry]).unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidArgument);
        }
    }

    #[test]
    fn invalid_config_is_reported_with_its_own_code() {
        let error = resolve_config(Some("{ not rrjson")).unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidConfig);
        assert!(error.message.starts_with("invalid config: "), "{error}");
        assert!(resolve_config(Some("ukulele")).is_ok());
        assert!(resolve_config(None).is_ok());
    }
}
