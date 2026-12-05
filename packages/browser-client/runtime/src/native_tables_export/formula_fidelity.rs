use std::collections::BTreeMap;

use tachiko_formula_engine::CellFailureCode;
use tachiko_workspace_engine::formula_operations::FormulaCalculationOutcome;
use tachiko_workspace_engine::{
    ColumnRef, Document, Expression, FieldRef, FieldType, Number, Value,
};

use crate::CollectionSpec;
use crate::interop_adapter::{
    NativeTablesCheck, SourceSheet, SourceValue, native_tables_caseless_key,
    native_tables_compatibility, unsupported_formula_function,
};
use crate::interop_document::{ExportCell, ExportColumn, export_expression};

use super::projected_rows::ProjectedFormulas;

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
    if *owner_type == FieldType::Date && !matches!(expression, Expression::DateConstructor(_)) {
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
            crate::DesignerError::ImportedSpreadsheetExport { finding } => finding.message,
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

pub(crate) fn lookup_recalculates(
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
    equivalent && exact_match_key(key, owner, document).is_some()
}

#[derive(Eq, Ord, PartialEq, PartialOrd)]
enum ExactLookupKey {
    Number(Number),
    Text(String),
    Boolean(bool),
}

fn exact_match_key(
    key: &Expression,
    owner: &FieldRef,
    document: &Document,
) -> Option<ExactLookupKey> {
    let (entity, field) = match key {
        Expression::Number(number) => return Some(ExactLookupKey::Number(*number)),
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            (&reference.entity, &reference.field)
        }
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            (&owner.entity, field)
        }
        _ => return None,
    };
    match document.entities[entity].fields.get(field) {
        Some(Value::Number(number)) => Some(ExactLookupKey::Number(*number)),
        Some(Value::Boolean(value)) => Some(ExactLookupKey::Boolean(*value)),
        Some(Value::Text(text))
            if !text.is_empty()
                && text.len() <= 255
                && text.is_ascii()
                && !text.contains(['*', '?', '~']) =>
        {
            Some(ExactLookupKey::Text(native_tables_caseless_key(text)))
        }
        _ => None,
    }
}

pub(super) fn retain_unique_lookup_keys(
    document: &Document,
    specs: &[&CollectionSpec],
    sheets: &[SourceSheet],
    formulas: &mut [ProjectedFormulas],
) {
    let mut key_counts = BTreeMap::new();
    for ((spec, sheet), formulas) in specs.iter().zip(sheets).zip(formulas) {
        formulas.live_lookups.retain(|&(row, col)| {
            let owner = FieldRef::new(spec.entities[row].clone(), spec.columns[col].id.clone());
            let Value::Formula(Expression::Lookup {
                key,
                key_column,
                rows,
                ..
            }) = &document.entities[&owner.entity].fields[&owner.field]
            else {
                unreachable!("live lookup candidates are root lookup formulas");
            };
            let key = exact_match_key(key, &owner, document).expect("live lookup has an exact key");
            let (counts, has_dates) = key_counts
                .entry((key_column, *rows))
                .or_insert_with(|| projected_lookup_key_counts(key_column, *rows, specs, sheets));
            // Excel can match a numeric lookup key against a date serial, even for a Work miss.
            if *has_dates && matches!(key, ExactLookupKey::Number(_)) {
                return false;
            }
            // Work uses entity ID order, while MATCH uses worksheet row order.
            formulas
                .errors
                .contains_key(&(row + usize::from(sheet.has_header), col))
                || counts.get(&key) == Some(&1)
        });
    }
}

fn projected_lookup_key_counts(
    column: &ColumnRef,
    rows: Option<(u32, u32)>,
    specs: &[&CollectionSpec],
    sheets: &[SourceSheet],
) -> (BTreeMap<ExactLookupKey, usize>, bool) {
    let (spec, sheet) = specs
        .iter()
        .zip(sheets)
        .find(|(spec, _)| spec.summary.id == column.schema.as_str())
        .expect("XLSX exports every collection");
    let index = spec
        .columns
        .iter()
        .position(|field| field.id == column.field)
        .expect("XLSX exports every field in the collection");
    let mut counts = BTreeMap::new();
    let mut has_dates = false;
    let (start, count) = rows.map_or((0, sheet.rows.len()), |(first, last)| {
        (first as usize - 1, (last - first + 1) as usize)
    });
    for row in sheet.rows.iter().skip(start).take(count) {
        let key = match &row[index].value {
            SourceValue::Number { value } => {
                ExactLookupKey::Number(Number::new(*value).expect("projected numbers are finite"))
            }
            SourceValue::Text { value } => ExactLookupKey::Text(native_tables_caseless_key(value)),
            SourceValue::Boolean { value } => ExactLookupKey::Boolean(*value),
            SourceValue::Date { .. } => {
                has_dates = true;
                continue;
            }
            SourceValue::Empty => continue,
        };
        *counts.entry(key).or_default() += 1;
    }
    (counts, has_dates)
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
