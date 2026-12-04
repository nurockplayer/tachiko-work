//! Storage-owned optional number-format declaration shared by the current codecs.
use serde::{Deserialize, Deserializer, Serialize};
use tachiko_semantic_core::{Document, NumberFormat, NumberFormatKind, TimeFormatPattern};

pub(crate) fn is_time(format: &NumberFormat) -> bool {
    matches!(format.kind, NumberFormatKind::Time { .. })
}

pub(crate) fn document_uses_time(document: &Document) -> bool {
    document
        .schemas
        .values()
        .flat_map(|schema| schema.fields.values())
        .filter_map(|field| field.number_format.as_ref())
        .any(is_time)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct NumberFormatDto {
    decimals: u8,
    kind: Kind,
    thousands_separator: bool,
}

// Unit variants of an internally tagged enum ignore extra keys, so each kind wraps
// a `deny_unknown_fields` struct to keep the stored wire shape closed.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Kind {
    Plain(EmptyKind),
    Currency(CurrencyKind),
    Percent(EmptyKind),
    Time(TimeKind),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct EmptyKind {}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct CurrencyKind {
    code: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct TimeKind {
    pattern: TimeFormatPattern,
}

impl From<&NumberFormat> for NumberFormatDto {
    fn from(format: &NumberFormat) -> Self {
        Self {
            decimals: format.decimals,
            kind: match &format.kind {
                NumberFormatKind::Plain => Kind::Plain(EmptyKind {}),
                NumberFormatKind::Currency { code } => {
                    Kind::Currency(CurrencyKind { code: code.clone() })
                }
                NumberFormatKind::Percent => Kind::Percent(EmptyKind {}),
                NumberFormatKind::Time { pattern } => Kind::Time(TimeKind { pattern: *pattern }),
            },
            thousands_separator: format.thousands_separator,
        }
    }
}

impl From<NumberFormatDto> for NumberFormat {
    fn from(format: NumberFormatDto) -> Self {
        Self {
            decimals: format.decimals,
            kind: match format.kind {
                Kind::Plain(_) => NumberFormatKind::Plain,
                Kind::Currency(CurrencyKind { code }) => NumberFormatKind::Currency { code },
                Kind::Percent(_) => NumberFormatKind::Percent,
                Kind::Time(TimeKind { pattern }) => NumberFormatKind::Time { pattern },
            },
            thousands_separator: format.thousands_separator,
        }
    }
}

pub(crate) fn optional<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NumberFormatDto>, D::Error> {
    NumberFormatDto::deserialize(deserializer).map(Some)
}

/// Direct `.ro/v2` normalizes every JSON number to binary64 before decoding, so an
/// integer `decimals` arrives as `2.0`. Only an exactly integral value that fits `u8`
/// is rewritten to an integer; everything else still goes through the strict DTO.
pub(crate) fn optional_v2<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<NumberFormatDto>, D::Error> {
    let mut value = serde_json::Value::deserialize(deserializer)?;
    // One `if let` (no let-chain): the workspace MSRV is 1.85.
    if let Some(integer) = value
        .get("decimals")
        .and_then(serde_json::Value::as_f64)
        .and_then(|decimals| decimals.to_string().parse::<u8>().ok())
    {
        value["decimals"] = integer.into();
    }
    let format: NumberFormatDto =
        serde_json::from_value(value).map_err(serde::de::Error::custom)?;
    if matches!(format.kind, Kind::Time(_)) {
        return Err(serde::de::Error::custom("time formats require .roproj/v4"));
    }
    Ok(Some(format))
}

/// Write the compact object used inside a canonical JSONL record.
pub(crate) fn write_compact(
    output: &mut String,
    format: &NumberFormatDto,
) -> Result<(), serde_json::Error> {
    output.push_str("{\"decimals\":");
    output.push_str(&format.decimals.to_string());
    output.push_str(",\"kind\":");
    output.push_str(&serde_json::to_string(&format.kind)?);
    output.push_str(",\"thousands_separator\":");
    output.push_str(if format.thousands_separator {
        "true"
    } else {
        "false"
    });
    output.push('}');
    Ok(())
}

pub(crate) fn write(
    output: &mut String,
    format: &NumberFormatDto,
    indent: usize,
) -> Result<(), serde_json::Error> {
    let json = serde_json::to_string_pretty(format)?;
    for (index, line) in json.lines().enumerate() {
        if index != 0 {
            output.push('\n');
            output.push_str(&"  ".repeat(indent));
        }
        output.push_str(line);
    }
    Ok(())
}
