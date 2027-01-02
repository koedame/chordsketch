use std::fmt;

use crate::parser::ParseError;
use crate::token::Position;

/// The largest number of warnings one render pass keeps. The next one is
/// replaced by a single [`WarningKind::Truncated`] warning and the rest are
/// dropped.
pub const MAX_WARNINGS: usize = 1000;

macro_rules! warning_kinds {
    ($($variant:ident => $name:literal,)+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum WarningKind {
            $($variant,)+
        }

        impl WarningKind {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            #[must_use]
            pub fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $name,)+
                }
            }
        }
    };
}

warning_kinds! {
    ParseError => "parse-error",
    InvalidCapo => "invalid-capo",
    MultipleCapo => "multiple-capo",
    InvalidKey => "invalid-key",
    MissingKey => "missing-key",
    UnsupportedKeySignature => "unsupported-key-signature",
    AmbiguousChord => "ambiguous-chord",
    InvalidTranspose => "invalid-transpose",
    TransposeClamped => "transpose-clamped",
    ChorusRecallLimit => "chorus-recall-limit",
    UnsupportedNotation => "unsupported-notation",
    UndrawableDiagram => "undrawable-diagram",
    DelegateFailed => "delegate-failed",
    RejectedImage => "rejected-image",
    UnreadableImage => "unreadable-image",
    MissingGlyph => "missing-glyph",
    UnclosedSection => "unclosed-section",
    InvalidSetting => "invalid-setting",
    ConfigUnreadable => "config-unreadable",
    ConfigInvalid => "config-invalid",
    IgnoredOverride => "ignored-override",
    UntrustedSetting => "untrusted-setting",
    UnsupportedInclude => "unsupported-include",
    LossyDrop => "lossy-drop",
    Approximated => "approximated",
    Unsupported => "unsupported",
    UnknownFormat => "unknown-format",
    Truncated => "warnings-truncated",
}

impl fmt::Display for WarningKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
    pub position: Option<Position>,
}

impl Warning {
    #[must_use]
    pub fn new(kind: WarningKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            position: None,
        }
    }

    #[must_use]
    pub fn at(mut self, position: impl Into<Option<Position>>) -> Self {
        self.position = position.into();
        self
    }
}

impl From<&ParseError> for Warning {
    fn from(error: &ParseError) -> Self {
        Self::new(WarningKind::ParseError, error.to_string()).at(error.span.start)
    }
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_has_a_distinct_kebab_case_name() {
        let mut seen = std::collections::HashSet::new();
        for kind in WarningKind::ALL {
            let name = kind.as_str();
            assert!(
                name.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{name}"
            );
            assert!(seen.insert(name), "{name} is used twice");
        }
    }
}
