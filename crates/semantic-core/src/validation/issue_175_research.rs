mod entity_identity;
mod expression_traversal;
mod reference_target;
mod schema_fields;
mod unexpected_field;

use std::collections::BTreeMap;

use entity_identity::validate_entity_identity;
use reference_target::validate_reference_target;
use schema_fields::validate_schema_fields;
use unexpected_field::unexpected_field_diagnostic;

use super::{
    Diagnostic, DiagnosticCode, DiagnosticFact, Document, Expression, FieldRef, FieldType,
    FormulaValidationContext, Schema, SemanticSubject, Value, core_diagnostic, field_type_name,
    is_valid_identifier, key_mismatch_diagnostic, validate_column_operand, validate_field_order,
    validate_formula_reference, validate_stored_value_constraint, value_type_name,
};

/// Run the accepted semantic validator with a research-only cancellation poll.
///
/// Returns `None` when `cancelled` requests cancellation. A completed result is
/// byte-for-byte the same ordered diagnostic set as [`validate_document`].
#[cfg(feature = "issue-175-research")]
#[must_use]
pub(super) fn validate_document_cancellable(
    document: &Document,
    mut cancelled: impl FnMut() -> bool,
) -> Option<Vec<Diagnostic>> {
    validate_document_controlled(document, true, &mut cancelled).ok()
}

#[derive(Debug)]
struct ValidationCancelled;

type ValidationControl = Result<(), ValidationCancelled>;

fn validate_document_controlled(
    document: &Document,
    include_formula_references: bool,
    cancelled: &mut impl FnMut() -> bool,
) -> Result<Vec<Diagnostic>, ValidationCancelled> {
    let mut diagnostics = Vec::new();
    poll_cancellation(cancelled)?;

    validate_stable_id(
        document.id.as_str(),
        "id",
        "document",
        SemanticSubject::Document(document.id.clone()),
        &mut diagnostics,
    );
    if document.title.trim().is_empty() {
        diagnostics.push(core_diagnostic(
            "title",
            DiagnosticCode::EMPTY_TITLE,
            "document title must not be empty",
            vec![SemanticSubject::Document(document.id.clone())],
        ));
    }

    validate_schema_keys(document, &mut diagnostics, cancelled)?;
    validate_entity_keys(document, &mut diagnostics, cancelled)?;
    validate_schemas(document, &mut diagnostics, cancelled)?;
    validate_entities(
        document,
        include_formula_references,
        &mut diagnostics,
        cancelled,
    )?;

    poll_cancellation(cancelled)?;
    diagnostics.sort();
    Ok(diagnostics)
}

fn poll_cancellation(cancelled: &mut impl FnMut() -> bool) -> ValidationControl {
    if cancelled() {
        Err(ValidationCancelled)
    } else {
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct SchemaFieldContext<'a> {
    document: &'a Document,
    schema: &'a Schema,
    schema_id: &'a crate::SchemaId,
    schema_path: &'a str,
}

fn validate_schemas(
    document: &Document,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    for (schema_id, schema) in &document.schemas {
        poll_cancellation(cancelled)?;
        let schema_path = format!("schemas.{schema_id}");
        validate_field_order(schema, &schema_path, diagnostics);
        if schema_id != &schema.id {
            diagnostics.push(key_mismatch_diagnostic(
                format!("{schema_path}.id"),
                format!(
                    "schema store key '{schema_id}' does not match stable id '{}'",
                    schema.id
                ),
                vec![
                    SemanticSubject::Schema(schema_id.clone()),
                    SemanticSubject::Schema(schema.id.clone()),
                ],
                schema_id.as_str(),
                schema.id.as_str(),
            ));
        }
        validate_stable_id(
            schema.id.as_str(),
            &format!("{schema_path}.id"),
            "schema",
            SemanticSubject::Schema(schema_id.clone()),
            diagnostics,
        );
        validate_human_key(
            schema.key.as_str(),
            &format!("{schema_path}.key"),
            "schema",
            SemanticSubject::Schema(schema_id.clone()),
            diagnostics,
        );
        validate_field_keys(schema_id, schema, &schema_path, diagnostics, cancelled)?;

        validate_schema_fields(
            SchemaFieldContext {
                document,
                schema,
                schema_id,
                schema_path: &schema_path,
            },
            diagnostics,
            cancelled,
        )?;
    }
    Ok(())
}

fn validate_entities(
    document: &Document,
    include_formula_references: bool,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    for (entity_id, entity) in &document.entities {
        poll_cancellation(cancelled)?;
        let entity_path = format!("entities.{entity_id}");
        let entity_subject = validate_entity_identity(entity_id, entity, &entity_path, diagnostics);

        let Some(schema) = document.schemas.get(&entity.schema) else {
            diagnostics.push(
                core_diagnostic(
                    format!("{entity_path}.schema"),
                    DiagnosticCode::MISSING_SCHEMA,
                    format!("schema '{}' does not exist", entity.schema),
                    vec![entity_subject],
                )
                .with_related_subjects(vec![SemanticSubject::Schema(entity.schema.clone())]),
            );
            continue;
        };

        validate_required_fields(schema, entity_id, entity, diagnostics, cancelled)?;

        for (field, value) in &entity.fields {
            poll_cancellation(cancelled)?;
            let field_path = format!("{entity_path}.fields.{field}");
            let field_ref = FieldRef::new(entity_id.clone(), field.clone());
            let Some(definition) = schema.fields.get(field) else {
                diagnostics.push(unexpected_field_diagnostic(field_path, field_ref, schema));
                continue;
            };
            validate_value(
                FormulaValidationContext {
                    document,
                    owner: &field_ref,
                    path: &field_path,
                },
                ResearchFieldValue { definition, value },
                include_formula_references,
                diagnostics,
                cancelled,
            )?;
        }
    }
    Ok(())
}

fn validate_schema_keys(
    document: &Document,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (schema_id, schema) in &document.schemas {
        poll_cancellation(cancelled)?;
        groups
            .entry(schema.key.clone())
            .or_default()
            .push(schema_id.clone());
    }
    for (key, ids) in groups.into_iter().filter(|(_, ids)| ids.len() > 1) {
        poll_cancellation(cancelled)?;
        diagnostics.push(core_diagnostic(
            format!("schema_keys.{key}"),
            DiagnosticCode::DUPLICATE_KEY,
            format!("schema key '{key}' is ambiguous across stable ids {ids:?}"),
            ids.into_iter().map(SemanticSubject::Schema).collect(),
        ));
    }
    Ok(())
}

fn validate_entity_keys(
    document: &Document,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    let mut groups = BTreeMap::<_, (&crate::EntityId, Vec<&crate::EntityId>)>::new();
    for (entity_id, entity) in &document.entities {
        poll_cancellation(cancelled)?;
        groups
            .entry(&entity.key)
            .and_modify(|(_, duplicates)| duplicates.push(entity_id))
            .or_insert((entity_id, Vec::new()));
    }
    for (key, (first, duplicates)) in groups
        .into_iter()
        .filter(|(_, (_, duplicates))| !duplicates.is_empty())
    {
        poll_cancellation(cancelled)?;
        let ids = std::iter::once(first)
            .chain(duplicates)
            .cloned()
            .collect::<Vec<_>>();
        diagnostics.push(core_diagnostic(
            format!("entity_keys.{key}"),
            DiagnosticCode::DUPLICATE_KEY,
            format!("entity key '{key}' is ambiguous across stable ids {ids:?}"),
            ids.into_iter().map(SemanticSubject::Entity).collect(),
        ));
    }
    Ok(())
}

fn validate_field_keys(
    schema_id: &crate::SchemaId,
    schema: &Schema,
    schema_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (field_id, field) in &schema.fields {
        poll_cancellation(cancelled)?;
        groups
            .entry(field.key.clone())
            .or_default()
            .push(field_id.clone());
    }
    for (key, ids) in groups.into_iter().filter(|(_, ids)| ids.len() > 1) {
        poll_cancellation(cancelled)?;
        diagnostics.push(core_diagnostic(
            format!("{schema_path}.field_keys.{key}"),
            DiagnosticCode::DUPLICATE_KEY,
            format!("field key '{key}' is ambiguous across stable ids {ids:?}"),
            ids.into_iter()
                .map(|field| SemanticSubject::SchemaField {
                    schema: schema_id.clone(),
                    field,
                })
                .collect(),
        ));
    }
    Ok(())
}

fn validate_stable_id(
    value: &str,
    path: &str,
    kind: &str,
    subject: SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.is_empty() {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::EMPTY_STABLE_ID,
            format!("{kind} stable id must not be empty"),
            vec![subject],
        ));
    }
}

fn validate_human_key(
    value: &str,
    path: &str,
    kind: &str,
    subject: SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.is_empty() {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::EMPTY_KEY,
            format!("{kind} key must not be empty"),
            vec![subject],
        ));
    } else if !is_valid_identifier(value) {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::INVALID_KEY,
            format!(
                "{kind} key '{value}' must use only a-z, 0-9, '_' or '-', starting with a letter or digit"
            ),
            vec![subject],
        ));
    }
}

fn validate_required_fields(
    schema: &Schema,
    entity_id: &crate::EntityId,
    entity: &crate::Entity,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    for (field, definition) in &schema.fields {
        poll_cancellation(cancelled)?;
        if definition.required && !entity.fields.contains_key(field) {
            diagnostics.push(core_diagnostic(
                format!("entities.{entity_id}.fields.{field}"),
                DiagnosticCode::MISSING_REQUIRED_FIELD,
                format!("required field '{}' is missing", definition.key),
                vec![SemanticSubject::EntityField(FieldRef::new(
                    entity_id.clone(),
                    field.clone(),
                ))],
            ));
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct ResearchFieldValue<'a> {
    definition: &'a crate::FieldDefinition,
    value: &'a Value,
}

fn validate_value(
    context @ FormulaValidationContext {
        owner: field, path, ..
    }: FormulaValidationContext<'_>,
    ResearchFieldValue { definition, value }: ResearchFieldValue<'_>,
    include_formula_references: bool,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    poll_cancellation(cancelled)?;
    match (&definition.field_type, value) {
        (
            FieldType::Auto,
            Value::Number(_) | Value::Text(_) | Value::Boolean(_) | Value::Date(_),
        )
        | (FieldType::Number, Value::Number(_))
        | (FieldType::Text, Value::Text(_))
        | (FieldType::Boolean, Value::Boolean(_))
        | (FieldType::Date, Value::Date(_)) => {}
        (expected, Value::Formula(expression))
            if super::stored_value::allows_formula(expected, expression) =>
        {
            if include_formula_references {
                validate_expression(context, expression, diagnostics, cancelled)?;
            }
        }
        (FieldType::Reference { schema }, Value::Reference(entity_id)) => {
            if !validate_reference_target(context, schema, entity_id, diagnostics) {
                return Ok(());
            }
        }
        (expected, _) => diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::TYPE_MISMATCH,
                format!(
                    "field '{field}' expects {}, but found {}",
                    field_type_name(expected),
                    value_type_name(value)
                ),
                vec![SemanticSubject::EntityField(field.clone())],
            )
            .with_fact(DiagnosticFact::new(
                "expected_kind",
                field_type_name(expected),
            ))
            .with_fact(DiagnosticFact::new("actual_kind", value_type_name(value))),
        ),
    }
    let subject = || (field.clone(), path.to_owned());
    validate_stored_value_constraint(&definition.constraint, value, subject, diagnostics);
    Ok(())
}

fn validate_expression(
    context @ FormulaValidationContext {
        document,
        owner,
        path,
    }: FormulaValidationContext<'_>,
    expression: &Expression,
    diagnostics: &mut Vec<Diagnostic>,
    cancelled: &mut impl FnMut() -> bool,
) -> ValidationControl {
    let mut pending = vec![(expression, true)];
    let mut nodes = 0usize;
    while let Some((node, numeric)) = pending.pop() {
        if nodes % 64 == 0 {
            poll_cancellation(cancelled)?;
        }
        nodes += 1;
        match node {
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                validate_formula_reference(context, reference, numeric, diagnostics);
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                validate_formula_reference(
                    context,
                    &FieldRef::new(owner.entity.clone(), field.clone()),
                    numeric,
                    diagnostics,
                );
            }
            Expression::ColumnTotal(_)
            | Expression::ColumnAggregate { .. }
            | Expression::RangeAggregate { .. } => {
                validate_column_operand(document, owner, node, path, diagnostics);
            }
            Expression::IsBlank(value) => pending.push((value, false)),
            _ => {
                if !expression_traversal::validate_special_operands(
                    context,
                    node,
                    &mut pending,
                    diagnostics,
                ) {
                    pending.extend(
                        node.children()
                            .into_iter()
                            .rev()
                            .map(|child| (child, numeric)),
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
