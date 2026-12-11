use std::collections::BTreeMap;

use crate::{Diagnostic, DiagnosticCode, DiagnosticFact, Document, Schema, SemanticSubject};

use super::{
    core_diagnostic, is_valid_identifier, key_mismatch_diagnostic,
    missing_required_field_diagnostic,
    present_entity_field::{EntityFieldValidation, validate_present_entity_field},
    schema_fields::validate_schema_fields,
    validate_field_order,
};

pub(super) fn validate_document_internal(
    document: &Document,
    include_formula_references: bool,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();

    validate_stable_id(
        document.id.as_str(),
        || "id".to_owned(),
        "document",
        || SemanticSubject::Document(document.id.clone()),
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

    validate_schema_keys(document, &mut diagnostics);
    validate_entity_keys(document, &mut diagnostics);
    validate_schemas(document, &mut diagnostics);
    validate_names(document, &mut diagnostics);
    validate_entities(document, include_formula_references, &mut diagnostics);

    diagnostics.sort();
    diagnostics
}

fn admitted_effective_name<'a>(
    stored: Option<&'a str>,
    key: &'a str,
    subject: &SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<&'a str> {
    let Some(name) = stored else {
        return is_valid_identifier(key).then_some(key);
    };
    let failures = crate::display_name_failures(name);
    for failure in &failures {
        let code = match failure {
            crate::DisplayNameFailure::Empty => DiagnosticCode::EMPTY_DISPLAY_NAME,
            crate::DisplayNameFailure::TooLong => DiagnosticCode::DISPLAY_NAME_TOO_LONG,
            crate::DisplayNameFailure::ForbiddenScalar => {
                DiagnosticCode::FORBIDDEN_DISPLAY_NAME_SCALAR
            }
            crate::DisplayNameFailure::Untrimmed => DiagnosticCode::UNTRIMMED_DISPLAY_NAME,
        };
        diagnostics.push(
            core_diagnostic(
                "display_name",
                code,
                failure.reason(),
                vec![subject.clone()],
            )
            .with_fact(DiagnosticFact::new("reason", failure.reason())),
        );
    }
    failures.is_empty().then_some(name)
}

fn duplicate_names(names: BTreeMap<&str, Vec<SemanticSubject>>, diagnostics: &mut Vec<Diagnostic>) {
    for (name, subjects) in names {
        if subjects.len() > 1 {
            diagnostics.push(
                core_diagnostic(
                    "display_name",
                    DiagnosticCode::DUPLICATE_DISPLAY_NAME,
                    "effective names must be unique in their owning namespace",
                    subjects.clone(),
                )
                .with_related_subjects(subjects)
                .with_fact(DiagnosticFact::new("effective_name", name)),
            );
        }
    }
}

pub(super) fn validate_names(document: &Document, diagnostics: &mut Vec<Diagnostic>) {
    let mut tables: BTreeMap<&str, Vec<SemanticSubject>> = BTreeMap::new();
    for (schema_id, schema) in &document.schemas {
        let subject = SemanticSubject::Schema(schema_id.clone());
        if let Some(name) = admitted_effective_name(
            schema.display_name.as_deref(),
            schema.key.as_str(),
            &subject,
            diagnostics,
        ) {
            tables.entry(name).or_default().push(subject);
        }
        let mut columns: BTreeMap<&str, Vec<SemanticSubject>> = BTreeMap::new();
        for (field_id, field) in &schema.fields {
            let subject = SemanticSubject::SchemaField {
                schema: schema_id.clone(),
                field: field_id.clone(),
            };
            if let Some(name) = admitted_effective_name(
                field.display_name.as_deref(),
                field.key.as_str(),
                &subject,
                diagnostics,
            ) {
                columns.entry(name).or_default().push(subject);
            }
        }
        duplicate_names(columns, diagnostics);
    }
    duplicate_names(tables, diagnostics);
}

fn validate_schemas(document: &Document, diagnostics: &mut Vec<Diagnostic>) {
    for (schema_id, schema) in &document.schemas {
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
            || format!("{schema_path}.id"),
            "schema",
            || SemanticSubject::Schema(schema_id.clone()),
            diagnostics,
        );
        validate_human_key(
            schema.key.as_str(),
            || format!("{schema_path}.key"),
            "schema",
            || SemanticSubject::Schema(schema_id.clone()),
            diagnostics,
        );
        validate_field_keys(schema_id, schema, &schema_path, diagnostics);
        validate_schema_fields(document, schema_id, schema, &schema_path, diagnostics);
    }
}

fn validate_entities(
    document: &Document,
    include_formula_references: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (entity_id, entity) in &document.entities {
        let entity_path = || format!("entities.{entity_id}");
        let entity_subject = || SemanticSubject::Entity(entity_id.clone());
        if entity_id != &entity.id {
            diagnostics.push(key_mismatch_diagnostic(
                format!("{}.id", entity_path()),
                format!(
                    "entity store key '{entity_id}' does not match stable id '{}'",
                    entity.id
                ),
                vec![entity_subject(), SemanticSubject::Entity(entity.id.clone())],
                entity_id.as_str(),
                entity.id.as_str(),
            ));
        }
        validate_stable_id(
            entity.id.as_str(),
            || format!("{}.id", entity_path()),
            "entity",
            entity_subject,
            diagnostics,
        );
        validate_human_key(
            entity.key.as_str(),
            || format!("{}.key", entity_path()),
            "entity",
            entity_subject,
            diagnostics,
        );

        let Some(schema) = document.schemas.get(&entity.schema) else {
            diagnostics.push(
                core_diagnostic(
                    format!("{}.schema", entity_path()),
                    DiagnosticCode::MISSING_SCHEMA,
                    format!("schema '{}' does not exist", entity.schema),
                    vec![entity_subject()],
                )
                .with_related_subjects(vec![SemanticSubject::Schema(entity.schema.clone())]),
            );
            continue;
        };

        validate_required_fields(schema, entity_id, entity, diagnostics);

        let context = EntityFieldValidation {
            document,
            schema,
            entity_id,
        };
        for (field, value) in &entity.fields {
            validate_present_entity_field(
                context,
                field,
                value,
                include_formula_references,
                diagnostics,
            );
        }
    }
}

fn validate_schema_keys(document: &Document, diagnostics: &mut Vec<Diagnostic>) {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (schema_id, schema) in &document.schemas {
        groups
            .entry(schema.key.clone())
            .or_default()
            .push(schema_id.clone());
    }
    for (key, ids) in groups.into_iter().filter(|(_, ids)| ids.len() > 1) {
        diagnostics.push(core_diagnostic(
            format!("schema_keys.{key}"),
            DiagnosticCode::DUPLICATE_KEY,
            format!("schema key '{key}' is ambiguous across stable ids {ids:?}"),
            ids.into_iter().map(SemanticSubject::Schema).collect(),
        ));
    }
}

fn validate_entity_keys(document: &Document, diagnostics: &mut Vec<Diagnostic>) {
    // A unique key needs only a borrowed first ID. Allocate the owned
    // diagnostic IDs only for actual duplicate groups.
    let mut groups = BTreeMap::<_, (&crate::EntityId, Vec<&crate::EntityId>)>::new();
    for (entity_id, entity) in &document.entities {
        groups
            .entry(&entity.key)
            .and_modify(|(_, duplicates)| duplicates.push(entity_id))
            .or_insert((entity_id, Vec::new()));
    }
    for (key, (first, duplicates)) in groups
        .into_iter()
        .filter(|(_, (_, duplicates))| !duplicates.is_empty())
    {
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
}

fn validate_field_keys(
    schema_id: &crate::SchemaId,
    schema: &Schema,
    schema_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let mut groups = BTreeMap::<_, Vec<_>>::new();
    for (field_id, field) in &schema.fields {
        groups
            .entry(field.key.clone())
            .or_default()
            .push(field_id.clone());
    }
    for (key, ids) in groups.into_iter().filter(|(_, ids)| ids.len() > 1) {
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
}

pub(super) fn validate_stable_id(
    value: &str,
    path: impl FnOnce() -> String,
    kind: &str,
    subject: impl FnOnce() -> SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.is_empty() {
        diagnostics.push(core_diagnostic(
            path(),
            DiagnosticCode::EMPTY_STABLE_ID,
            format!("{kind} stable id must not be empty"),
            vec![subject()],
        ));
    }
}

pub(super) fn validate_human_key(
    value: &str,
    path: impl FnOnce() -> String,
    kind: &str,
    subject: impl FnOnce() -> SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if value.is_empty() {
        diagnostics.push(core_diagnostic(
            path(),
            DiagnosticCode::EMPTY_KEY,
            format!("{kind} key must not be empty"),
            vec![subject()],
        ));
    } else if !is_valid_identifier(value) {
        diagnostics.push(core_diagnostic(
            path(),
            DiagnosticCode::INVALID_KEY,
            format!(
                "{kind} key '{value}' must use only a-z, 0-9, '_' or '-', starting with a letter or digit"
            ),
            vec![subject()],
        ));
    }
}

fn validate_required_fields(
    schema: &Schema,
    entity_id: &crate::EntityId,
    entity: &crate::Entity,
    diagnostics: &mut Vec<Diagnostic>,
) {
    for (field, definition) in &schema.fields {
        if definition.required && !entity.fields.contains_key(field) {
            diagnostics.push(missing_required_field_diagnostic(
                entity_id, field, definition,
            ));
        }
    }
}
