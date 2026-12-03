use super::{
    ColumnRef, Diagnostic, DiagnosticCode, DiagnosticFact, Document, Expression, FieldRef,
    FieldType, SemanticSubject, core_diagnostic, field_type_name,
};

fn validate_formula_range(
    document: &Document,
    owner: &FieldRef,
    (column, first, last): (&ColumnRef, u32, u32),
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if !crate::valid_row_span(first, last) {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
            "formula range has invalid stored row bounds",
            vec![SemanticSubject::EntityField(owner.clone())],
        ));
    }
    if document
        .schemas
        .get(&column.schema)
        .and_then(|schema| schema.fields.get(&column.field))
        .is_none_or(|field| field.field_type != FieldType::Auto)
    {
        validate_formula_column(document, owner, column, path, diagnostics);
    }
}

pub(super) fn validate_formula_column(
    document: &Document,
    owner: &FieldRef,
    column: &ColumnRef,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let column_subject = || SemanticSubject::SchemaField {
        schema: column.schema.clone(),
        field: column.field.clone(),
    };
    let Some(schema) = document.schemas.get(&column.schema) else {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::MISSING_FORMULA_REFERENCE,
                format!(
                    "formula column schema stable id '{}' does not exist",
                    column.schema
                ),
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_related_subjects(vec![column_subject()]),
        );
        return;
    };
    let Some(definition) = schema.fields.get(&column.field) else {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::MISSING_FORMULA_REFERENCE,
                format!(
                    "formula column field stable id '{}' does not exist",
                    column.field
                ),
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_related_subjects(vec![column_subject()]),
        );
        return;
    };
    if definition.field_type != FieldType::Number {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
                format!("formula column '{column}' does not target a numeric field"),
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_related_subjects(vec![column_subject()])
            .with_fact(DiagnosticFact::new("expected_kind", "number"))
            .with_fact(DiagnosticFact::new(
                "actual_kind",
                field_type_name(&definition.field_type),
            )),
        );
    }
}

pub(super) fn validate_column_operand(
    document: &Document,
    owner: &FieldRef,
    node: &Expression,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    match node {
        Expression::RangeAggregate {
            column,
            first_row,
            last_row,
            ..
        } => {
            validate_formula_range(
                document,
                owner,
                (column, *first_row, *last_row),
                path,
                diagnostics,
            );
        }
        Expression::ColumnTotal(column) | Expression::ColumnAggregate { column, .. } => {
            validate_formula_column(document, owner, column, path, diagnostics);
        }
        _ => unreachable!("column operand"),
    }
}
