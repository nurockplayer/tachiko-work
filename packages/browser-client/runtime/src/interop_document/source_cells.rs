use super::{DesignerError, FieldType, SourceValue, Value, convert_value, tracker_error};
use tachiko_workspace_engine::{Date, Number};

pub(super) fn import_scalar(
    source: &SourceValue,
    kind: &FieldType,
) -> Result<(Option<Value>, bool), DesignerError> {
    let value = source_value(source)?;
    if *kind == FieldType::Auto {
        return Ok((value, false));
    }
    let converted = value
        .as_ref()
        .map(|value| convert_value(value, kind))
        .transpose()?;
    let changed = converted != value;
    Ok((converted, changed))
}

pub(super) fn import_formula_placeholder(
    kind: &FieldType,
    cached: &SourceValue,
) -> Result<Value, DesignerError> {
    match kind {
        FieldType::Auto => Ok(source_value(cached)?.unwrap_or(Value::Number(Number::default()))),
        FieldType::Number => Ok(Value::Number(Number::default())),
        FieldType::Text => Ok(Value::Text(String::new())),
        FieldType::Date => Ok(Value::Date(
            Date::new(1900, 1, 1).expect("valid placeholder date"),
        )),
        _ => Err(tracker_error(
            "source formulas require Auto, Number, Text or Date column selection",
        )),
    }
}

pub(super) fn source_value(value: &SourceValue) -> Result<Option<Value>, DesignerError> {
    Ok(match value {
        SourceValue::Empty => None,
        SourceValue::Text { value } => Some(Value::Text(value.clone())),
        SourceValue::Number { value } => Some(Value::Number(
            Number::new(*value).map_err(|_| tracker_error("source Number is not finite"))?,
        )),
        SourceValue::Boolean { value } => Some(Value::Boolean(*value)),
        SourceValue::Date { value } => Some(Value::Date(
            Date::parse(value).map_err(|_| tracker_error("source Date is invalid"))?,
        )),
    })
}
