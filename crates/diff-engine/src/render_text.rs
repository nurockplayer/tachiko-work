//! Plain-text rendering of a [`SemanticDiff`].

use std::collections::BTreeMap;

use tachiko_formula_engine::{CalculatedValue, project_expression, project_expression_with_index};
use tachiko_semantic_core::{
    AddressIndex, Document, EntityId, FieldDefinition, FieldRef, Number, SchemaId, Value,
};

use crate::{SemanticChange, SemanticDiff};

pub(crate) fn render(diff: &SemanticDiff) -> String {
    if diff.changes.is_empty() {
        return "No semantic changes.\n".to_owned();
    }

    // One index per document serves every rendered formula change.
    let before_index = AddressIndex::build(&diff.before).ok();
    let after_index = AddressIndex::build(&diff.after).ok();
    let renderer = Renderer {
        before: &diff.before,
        after: &diff.after,
        before_index: before_index.as_ref(),
        after_index: after_index.as_ref(),
    };

    let mut sections = Vec::new();
    let document_changes: Vec<_> = diff
        .changes
        .iter()
        .filter(|change| change.is_document_change())
        .collect();
    if !document_changes.is_empty() {
        sections.push(renderer.section("Document".to_owned(), document_changes));
    }

    let mut grouped_schemas: BTreeMap<&SchemaId, Vec<&SemanticChange>> = BTreeMap::new();
    for change in &diff.changes {
        if let Some(schema) = change.schema() {
            grouped_schemas.entry(schema).or_default().push(change);
        }
    }
    for (schema, changes) in grouped_schemas {
        let key = diff
            .after
            .schemas
            .get(schema)
            .or_else(|| diff.before.schemas.get(schema))
            .map_or_else(
                || schema.to_string(),
                |definition| definition.key.to_string(),
            );
        sections.push(renderer.section(format!("Schema {key}"), changes));
    }

    let mut grouped: BTreeMap<&EntityId, Vec<&SemanticChange>> = BTreeMap::new();
    for change in &diff.changes {
        if let Some(entity) = change.entity() {
            grouped.entry(entity).or_default().push(change);
        }
    }
    for (entity_id, changes) in grouped {
        sections.push(renderer.section(diff.descriptors[entity_id].heading(), changes));
    }

    format!("{}\n", sections.join("\n\n"))
}

/// Both sides of the diff, with the address index built once per side.
struct Renderer<'a> {
    before: &'a Document,
    after: &'a Document,
    before_index: Option<&'a AddressIndex>,
    after_index: Option<&'a AddressIndex>,
}

impl Renderer<'_> {
    fn section(&self, heading: String, changes: Vec<&SemanticChange>) -> String {
        let mut lines = vec![heading];
        lines.extend(changes.into_iter().map(|change| self.line(change)));
        lines.join("\n")
    }

    fn line(&self, change: &SemanticChange) -> String {
        self.record_line(change)
            .unwrap_or_else(|| self.structure_line(change))
    }

    /// Renders entity and field changes; `None` for document and schema changes.
    fn record_line(&self, change: &SemanticChange) -> Option<String> {
        Some(match change {
            SemanticChange::EntityAdded { .. } => "entity added".to_owned(),
            SemanticChange::EntityRemoved { .. } => "entity removed".to_owned(),
            SemanticChange::EntityKeyChanged { before, after, .. } => {
                format!("key: {before} -> {after}")
            }
            SemanticChange::EntitySchemaChanged { before, after, .. } => format!(
                "schema: {} -> {}",
                schema_key(self.before, before),
                schema_key(self.after, after)
            ),
            SemanticChange::FieldAdded { field, value } => format!(
                "{} added: {}",
                field_key(self.after, field),
                format_value(field, value, self.after, self.after_index)
            ),
            SemanticChange::FieldRemoved { field, value } => format!(
                "{} removed: {}",
                field_key(self.before, field),
                format_value(field, value, self.before, self.before_index)
            ),
            SemanticChange::FieldChanged {
                field,
                before,
                after,
            } => format!(
                "{}: {} -> {}",
                field_key(self.after, field),
                format_value(field, before, self.before, self.before_index),
                format_value(field, after, self.after, self.after_index)
            ),
            SemanticChange::FormulaImpact {
                field,
                before,
                after,
                ..
            } => format!(
                "affected {}: {} -> {}",
                field_key(self.after, field),
                format_calculated(before),
                format_calculated(after)
            ),
            _ => return None,
        })
    }

    fn structure_line(&self, change: &SemanticChange) -> String {
        match change {
            SemanticChange::DocumentIdChanged { before, after } => {
                format!("id: {before} -> {after}")
            }
            SemanticChange::DocumentTitleChanged { before, after } => {
                format!("title: {before:?} -> {after:?}")
            }
            SemanticChange::SchemaAdded { .. } => "schema added".to_owned(),
            SemanticChange::SchemaRemoved { .. } => "schema removed".to_owned(),
            SemanticChange::SchemaKeyChanged { before, after, .. } => {
                format!("key: {before} -> {after}")
            }
            SemanticChange::SchemaFieldAdded { definition, .. } => format!(
                "{} added: {}",
                definition.key,
                format_definition(definition, self.after)
            ),
            SemanticChange::SchemaFieldRemoved { definition, .. } => format!(
                "{} removed: {}",
                definition.key,
                format_definition(definition, self.before)
            ),
            SemanticChange::SchemaFieldChanged { before, after, .. } => format!(
                "{}: {} -> {}",
                after.key,
                format_definition(before, self.before),
                format_definition(after, self.after)
            ),
            SemanticChange::FieldKeyChanged { before, after, .. } => {
                format!("field key: {before} -> {after}")
            }
            SemanticChange::EntityAdded { .. }
            | SemanticChange::EntityRemoved { .. }
            | SemanticChange::EntityKeyChanged { .. }
            | SemanticChange::EntitySchemaChanged { .. }
            | SemanticChange::FieldAdded { .. }
            | SemanticChange::FieldRemoved { .. }
            | SemanticChange::FieldChanged { .. }
            | SemanticChange::FormulaImpact { .. } => {
                unreachable!("record changes render in record_line")
            }
        }
    }
}

fn format_calculated(value: &CalculatedValue) -> String {
    match value {
        CalculatedValue::Number(number) => format_number(*number),
        CalculatedValue::Date(date) => date.to_string(),
        CalculatedValue::Text(text) => text.clone(),
        CalculatedValue::Boolean(value) => value.to_string(),
    }
}

fn format_definition(definition: &FieldDefinition, document: &Document) -> String {
    let field_type = match &definition.field_type {
        tachiko_semantic_core::FieldType::Auto => "auto".to_owned(),
        tachiko_semantic_core::FieldType::Number => "number".to_owned(),
        tachiko_semantic_core::FieldType::Text => "text".to_owned(),
        tachiko_semantic_core::FieldType::Boolean => "boolean".to_owned(),
        tachiko_semantic_core::FieldType::Date => "date".to_owned(),
        tachiko_semantic_core::FieldType::Reference { schema } => {
            format!("reference({})", schema_key(document, schema))
        }
    };
    let presence = if definition.required {
        "required"
    } else {
        "optional"
    };
    format!("{field_type} ({presence})")
}

fn format_value(
    field: &FieldRef,
    value: &Value,
    document: &Document,
    index: Option<&AddressIndex>,
) -> String {
    match value {
        Value::Number(number) => format_number(*number),
        Value::Text(text) => format!("\"{text}\""),
        Value::Boolean(boolean) => boolean.to_string(),
        Value::Date(date) => date.to_string(),
        Value::Reference(entity) => format!(
            "reference({})",
            document
                .entities
                .get(entity)
                .map_or_else(|| entity.to_string(), |target| target.key.to_string())
        ),
        Value::Formula(expression) => {
            let projection = match index {
                Some(index) => project_expression_with_index(document, index, field, expression),
                None => project_expression(document, field, expression),
            };
            projection.unwrap_or_else(|error| format!("<unprojectable formula: {error}>"))
        }
    }
}

fn schema_key(document: &Document, schema: &SchemaId) -> String {
    document.schemas.get(schema).map_or_else(
        || schema.to_string(),
        |definition| definition.key.to_string(),
    )
}

fn field_key(document: &Document, reference: &FieldRef) -> String {
    document
        .entities
        .get(&reference.entity)
        .and_then(|entity| document.schemas.get(&entity.schema))
        .and_then(|schema| schema.fields.get(&reference.field))
        .map_or_else(
            || reference.field.to_string(),
            |definition| definition.key.to_string(),
        )
}

fn format_number(number: Number) -> String {
    number.to_string()
}
