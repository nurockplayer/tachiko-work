//! Scalar authoring over typed and Auto columns.
use crate::{
    ColumnSpec, DesignerError, FieldRef, FieldType, NumberFormat, PresentationStore,
    ScalarEditInput, Value, authored_date, authored_number, auto_input, table_error, time_format,
};

pub(super) fn cell_edit_value(
    column: &ColumnSpec,
    old: Option<&Value>,
    input: &ScalarEditInput,
    field: &FieldRef,
    store: &PresentationStore,
) -> Result<Option<Value>, DesignerError> {
    let (format, _) = auto_input::cell_formats(store, column, field.entity.as_str());
    if column.field_type == FieldType::Auto {
        return auto_input::value(input, format);
    }
    if matches!(input, ScalarEditInput::Clear) {
        // Clearing a formula cell removes its formula; a required column keeps
        // the existing refusal because clearing would leave it blank.
        if matches!(old, Some(Value::Reference(_))) {
            return Err(DesignerError::UnsupportedScalarEdit {
                field: field.clone(),
            });
        }
        if column.required
            || !matches!(
                column.field_type,
                FieldType::Auto
                    | FieldType::Text
                    | FieldType::Number
                    | FieldType::Boolean
                    | FieldType::Date
            )
        {
            return Err(table_error("clear requires an optional column"));
        }
        return Ok(None);
    }
    if let Some(old) = old {
        parse_scalar(old, &column.field_type, input, field, format).map(Some)
    } else if !column.required
        && matches!(
            column.field_type,
            FieldType::Auto
                | FieldType::Text
                | FieldType::Number
                | FieldType::Boolean
                | FieldType::Date
        )
    {
        initial_value(&column.field_type, input, format).map(Some)
    } else {
        Err(DesignerError::UnsupportedScalarEdit {
            field: field.clone(),
        })
    }
}

fn parse_scalar(
    old: &Value,
    field_type: &FieldType,
    input: &ScalarEditInput,
    field: &FieldRef,
    format: Option<&NumberFormat>,
) -> Result<Value, DesignerError> {
    match (old, input) {
        (Value::Formula(_), _) => initial_value(field_type, input, format),
        (Value::Number(_), ScalarEditInput::Number { input }) => parse_number(input, format),
        (Value::Text(_), ScalarEditInput::Text { value }) => Ok(Value::Text(value.clone())),
        (Value::Boolean(_), ScalarEditInput::Boolean { value }) => Ok(Value::Boolean(*value)),
        (Value::Date(_), ScalarEditInput::Date { value }) => authored_date(value)
            .map(Value::Date)
            .ok_or_else(|| DesignerError::InvalidDateInput {
                input: value.clone(),
            }),
        _ => Err(DesignerError::UnsupportedScalarEdit {
            field: field.clone(),
        }),
    }
}

pub(super) fn initial_value(
    field_type: &FieldType,
    input: &ScalarEditInput,
    format: Option<&NumberFormat>,
) -> Result<Value, DesignerError> {
    if *field_type == FieldType::Auto {
        return auto_input::value(input, format)?
            .ok_or_else(|| table_error("blank Auto initializers must be omitted"));
    }
    match (field_type, input) {
        (FieldType::Number, ScalarEditInput::Number { input }) => parse_number(input, format),
        (FieldType::Text, ScalarEditInput::Text { value }) => Ok(Value::Text(value.clone())),
        (FieldType::Boolean, ScalarEditInput::Boolean { value }) => Ok(Value::Boolean(*value)),
        (FieldType::Date, ScalarEditInput::Date { value }) => authored_date(value)
            .map(Value::Date)
            .ok_or_else(|| DesignerError::InvalidDateInput {
                input: value.clone(),
            }),
        _ => Err(table_error("initializer type must match the column type")),
    }
}

fn parse_number(input: &str, format: Option<&NumberFormat>) -> Result<Value, DesignerError> {
    time_format::parse(input, format)
        .or_else(|| authored_number(input))
        .map(Value::Number)
        .ok_or_else(|| DesignerError::InvalidNumberInput {
            input: input.to_owned(),
        })
}
