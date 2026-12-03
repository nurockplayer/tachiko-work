use std::fmt;

use serde::{Deserialize, Serialize};

use crate::FieldType;

/// Display-only presentation of a Number; never changes stored or calculated values.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct NumberFormat {
    pub decimals: u8,
    pub kind: NumberFormatKind,
    pub thousands_separator: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", from = "NumberFormatKindWire")]
pub enum NumberFormatKind {
    Plain,
    Currency { code: String },
    Percent,
    Time { pattern: TimeFormatPattern },
}

/// A bounded display pattern for a Number interpreted as a fraction of a day.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum TimeFormatPattern {
    #[serde(rename = "h:mm")]
    ClockMinutes,
    #[serde(rename = "hh:mm")]
    PaddedClockMinutes,
    #[serde(rename = "hh:mm:ss")]
    ClockSeconds,
    #[serde(rename = "[h]:mm")]
    ElapsedMinutes,
    #[serde(rename = "[h]:mm:ss")]
    ElapsedSeconds,
}

impl TimeFormatPattern {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ClockMinutes => "h:mm",
            Self::PaddedClockMinutes => "hh:mm",
            Self::ClockSeconds => "hh:mm:ss",
            Self::ElapsedMinutes => "[h]:mm",
            Self::ElapsedSeconds => "[h]:mm:ss",
        }
    }

    #[must_use]
    pub const fn is_elapsed(self) -> bool {
        matches!(self, Self::ElapsedMinutes | Self::ElapsedSeconds)
    }
}

// Unit variants of an internally tagged enum ignore extra keys, so the wire
// shape wraps each kind in a `deny_unknown_fields` struct to keep it closed.
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum NumberFormatKindWire {
    Plain(EmptyKindWire),
    Currency(CurrencyKindWire),
    Percent(EmptyKindWire),
    Time(TimeKindWire),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyKindWire {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CurrencyKindWire {
    code: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TimeKindWire {
    pattern: TimeFormatPattern,
}

impl From<NumberFormatKindWire> for NumberFormatKind {
    fn from(wire: NumberFormatKindWire) -> Self {
        match wire {
            NumberFormatKindWire::Plain(_) => Self::Plain,
            NumberFormatKindWire::Currency(CurrencyKindWire { code }) => Self::Currency { code },
            NumberFormatKindWire::Percent(_) => Self::Percent,
            NumberFormatKindWire::Time(TimeKindWire { pattern }) => Self::Time { pattern },
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NumberFormatError {
    NonNumberField,
    DecimalsOutOfRange,
    InvalidCurrencyCode,
    InvalidTimeOptions,
}

impl fmt::Display for NumberFormatError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::NonNumberField => "number format is only valid on Number or Auto fields",
            Self::DecimalsOutOfRange => "number format decimals must be between 0 and 10",
            Self::InvalidCurrencyCode => "currency code must be three uppercase ASCII letters",
            Self::InvalidTimeOptions => {
                "time formats require zero decimals and no thousands separator"
            }
        })
    }
}

impl std::error::Error for NumberFormatError {}

impl NumberFormat {
    /// Validate the format declaration independently of storage or rendering.
    ///
    /// # Errors
    /// Returns a typed declaration error without coercion.
    pub fn validate_for(&self, field_type: &FieldType) -> Result<(), NumberFormatError> {
        if !matches!(field_type, FieldType::Number | FieldType::Auto) {
            return Err(NumberFormatError::NonNumberField);
        }
        if self.decimals > 10 {
            return Err(NumberFormatError::DecimalsOutOfRange);
        }
        if let NumberFormatKind::Currency { code } = &self.kind {
            if code.len() != 3 || !code.bytes().all(|byte| byte.is_ascii_uppercase()) {
                return Err(NumberFormatError::InvalidCurrencyCode);
            }
        }
        if matches!(self.kind, NumberFormatKind::Time { .. })
            && (self.decimals != 0 || self.thousands_separator)
        {
            return Err(NumberFormatError::InvalidTimeOptions);
        }
        Ok(())
    }
}
