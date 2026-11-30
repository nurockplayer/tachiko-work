use std::collections::BTreeMap;

use tachiko_formula_engine::CellFailureCode;
use tachiko_workspace_engine::formula_operations::FormulaCalculationOutcome;
use tachiko_workspace_engine::{ColumnRef, Document, Expression, FieldRef, FieldType, Value};

use crate::interop_adapter::{
    NativeTablesCheck, native_tables_compatibility, unsupported_formula_function,
};
use crate::interop_document::{ExportCell, ExportColumn, export_expression};

pub(super) fn export_formula(
    expression: &Expression,
    owner: &FieldRef,
    document: &Document,
    (addresses, columns): (
        &BTreeMap<FieldRef, ExportCell>,
        &BTreeMap<ColumnRef, ExportColumn>,
    ),
    (location, live_lookup): (&str, bool),
) -> Result<String, String> {
    let owner_type = field_type(document, owner);
    if *owner_type == FieldType::Date {
        return Err("Date formula definitions are outside the native XLSX formula grammar".into());
    }
    if let Some(reason) = value_only_reason(
        expression,
        owner,
        *owner_type == FieldType::Auto,
        document,
        live_lookup,
    ) {
        return Err(reason.into());
    }
    let text =
        export_expression(expression, owner, addresses, columns).map_err(|error| match error {
            crate::DesignerError::InvalidTrackerOperation { message } => message,
            error => error.to_string(),
        })?;
    if text.len() > crate::MAX_PROFILE_STRING_BYTES {
        return Err("the formula is longer than the export profile allows".into());
    }
    if native_tables_compatibility(NativeTablesCheck::Formula(&text), location).is_err()
        || unsupported_formula_function(&text, true)
    {
        return Err("the formula is outside the native XLSX formula grammar".into());
    }
    Ok(text)
}

fn value_only_reason(
    expression: &Expression,
    owner: &FieldRef,
    owner_is_auto: bool,
    document: &Document,
    live_lookup: bool,
) -> Option<&'static str> {
    match expression {
        Expression::Lookup { .. } if owner_is_auto && !live_lookup => {
            return Some(
                "Excel lookup formulas may match different keys or return different values or errors",
            );
        }
        Expression::Compare { left, right, .. }
        | Expression::Minimum { left, right }
        | Expression::Maximum { left, right }
            if [left.as_ref(), right.as_ref()]
                .into_iter()
                .any(|operand| can_return_auto(operand, owner, document)) =>
        {
            return Some("Excel compares or coerces Auto operands differently");
        }
        _ => {}
    }
    expression
        .children()
        .into_iter()
        .find_map(|child| value_only_reason(child, owner, owner_is_auto, document, false))
}

pub(super) fn lookup_recalculates(
    expression: &Expression,
    owner: &FieldRef,
    document: &Document,
    outcome: &FormulaCalculationOutcome,
) -> bool {
    let Expression::Lookup {
        key, if_missing, ..
    } = expression
    else {
        return false;
    };
    // Work checks both columns for failures and requires a numeric result.
    // An upstream #N/A can look like a miss in the cache, but IFNA would
    // replace that error with the fallback when Excel recalculates.
    let equivalent = match outcome {
        FormulaCalculationOutcome::Value(_) => true,
        FormulaCalculationOutcome::CellFailure(failure) => {
            if_missing.is_none()
                && failure.code == CellFailureCode::NotAvailable
                && failure.origin == *owner
        }
        _ => false,
    };
    equivalent && exact_match_key(key, owner, document)
}

fn exact_match_key(key: &Expression, owner: &FieldRef, document: &Document) -> bool {
    let (entity, field) = match key {
        Expression::Number(_) => return true,
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            (&reference.entity, &reference.field)
        }
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            (&owner.entity, field)
        }
        _ => return false,
    };
    match document.entities[entity].fields.get(field) {
        Some(Value::Number(_) | Value::Boolean(_)) => true,
        Some(Value::Text(text)) => {
            !text.is_empty()
                && text.len() <= 255
                && text.is_ascii()
                && !text.contains(['*', '?', '~'])
        }
        _ => false,
    }
}

// IF and IFERROR can pass an Auto cell's scalar through to their caller.
fn can_return_auto(expression: &Expression, owner: &FieldRef, document: &Document) -> bool {
    match expression {
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            *field_type(
                document,
                &FieldRef::new(owner.entity.clone(), field.clone()),
            ) == FieldType::Auto
        }
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            *field_type(document, reference) == FieldType::Auto
        }
        Expression::If {
            then_value,
            else_value,
            ..
        }
        | Expression::IfError {
            value: then_value,
            fallback: else_value,
        } => {
            can_return_auto(then_value, owner, document)
                || can_return_auto(else_value, owner, document)
        }
        _ => false,
    }
}

fn field_type<'a>(document: &'a Document, reference: &FieldRef) -> &'a FieldType {
    let entity = &document.entities[&reference.entity];
    &document.schemas[&entity.schema].fields[&reference.field].field_type
}
