use std::collections::BTreeMap;

use tachiko_workspace_engine::{ColumnRef, Document, Expression, FieldRef, FieldType};

use crate::DesignerError;
use crate::interop_document::{ExportCell, ExportColumn, export_expression};

pub(super) fn export_formula(
    expression: &Expression,
    owner: &FieldRef,
    document: &Document,
    addresses: &BTreeMap<FieldRef, ExportCell>,
    columns: &BTreeMap<ColumnRef, ExportColumn>,
) -> Result<String, DesignerError> {
    let owner_is_auto = is_auto(document, owner);
    if let Some(reason) = value_only_reason(expression, owner, owner_is_auto, document) {
        return Err(DesignerError::InvalidTrackerOperation {
            message: reason.into(),
        });
    }
    export_expression(expression, owner, addresses, columns)
}

fn value_only_reason(
    expression: &Expression,
    owner: &FieldRef,
    owner_is_auto: bool,
    document: &Document,
) -> Option<&'static str> {
    match expression {
        Expression::Lookup { .. } if owner_is_auto => {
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
        .find_map(|child| value_only_reason(child, owner, owner_is_auto, document))
}

// IF and IFERROR can pass an Auto cell's scalar through to their caller.
fn can_return_auto(expression: &Expression, owner: &FieldRef, document: &Document) -> bool {
    match expression {
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            is_auto(
                document,
                &FieldRef::new(owner.entity.clone(), field.clone()),
            )
        }
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            is_auto(document, reference)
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

fn is_auto(document: &Document, reference: &FieldRef) -> bool {
    let entity = &document.entities[&reference.entity];
    document.schemas[&entity.schema].fields[&reference.field].field_type == FieldType::Auto
}
