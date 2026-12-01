use std::collections::BTreeMap;

use serde_json::json;
use tachiko_semantic_core::{
    Diagnostic, DiagnosticCode, DiagnosticFact, DiagnosticProvider, DiagnosticSeverity, Document,
    DocumentId, Entity, EntityId, FieldDefinition, FieldId, FieldKey, FieldRef, FieldType, Schema,
    SchemaId, SchemaKey, SemanticSubject, validate_document_core,
};

fn duplicate_schema_keys(key: &str) -> Document {
    let mut document = Document::empty("document-id", "Diagnostics");
    for id in ["schema-a", "schema-b"] {
        document.schemas.insert(
            SchemaId::from(id),
            Schema {
                headerless: false,
                field_order: None,
                id: SchemaId::from(id),
                key: SchemaKey::from(key),
                display_name: None,
                fields: BTreeMap::new(),
            },
        );
    }
    document
}

#[test]
fn scalar_and_structured_semantic_subjects_serialize() {
    let cases = [
        (
            SemanticSubject::Document(DocumentId::from("document-id")),
            json!({"kind": "document", "value": "document-id"}),
        ),
        (
            SemanticSubject::Schema(SchemaId::from("schema-id")),
            json!({"kind": "schema", "value": "schema-id"}),
        ),
        (
            SemanticSubject::SchemaField {
                schema: SchemaId::from("schema-id"),
                field: FieldId::from("field-id"),
            },
            json!({
                "kind": "schema_field",
                "value": {"schema": "schema-id", "field": "field-id"},
            }),
        ),
        (
            SemanticSubject::Entity(EntityId::from("entity-id")),
            json!({"kind": "entity", "value": "entity-id"}),
        ),
        (
            SemanticSubject::EntityField(FieldRef::new("entity-id", "field-id")),
            json!({
                "kind": "entity_field",
                "value": {"entity": "entity-id", "field": "field-id"},
            }),
        ),
    ];

    for (subject, expected) in cases {
        assert_eq!(serde_json::to_value(subject).unwrap(), expected);
    }
}

#[test]
fn semantic_subject_serialization_round_trips_all_variants() {
    let subjects = [
        SemanticSubject::Document(DocumentId::from("document-id")),
        SemanticSubject::Schema(SchemaId::from("schema-id")),
        SemanticSubject::SchemaField {
            schema: SchemaId::from("schema-id"),
            field: FieldId::from("field-id"),
        },
        SemanticSubject::Entity(EntityId::from("entity-id")),
        SemanticSubject::EntityField(FieldRef::new("entity-id", "field-id")),
    ];

    for subject in subjects {
        let encoded = serde_json::to_vec(&subject).unwrap();
        let decoded: SemanticSubject = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded, subject);
    }
}

#[test]
fn stable_observation_excludes_presentation() {
    let semantic = Diagnostic::new(
        DiagnosticCode::new("test.rule"),
        DiagnosticSeverity::Error,
        vec![SemanticSubject::Schema(SchemaId::from("schema-id"))],
        DiagnosticProvider::new("test.validator"),
    )
    .with_related_subjects(vec![SemanticSubject::Schema(SchemaId::from("related-id"))])
    .with_fact(DiagnosticFact::new("expected_kind", "number"));

    let first = semantic
        .clone()
        .with_presentation("schemas.old-key", "old wording");
    let second = semantic.with_presentation("schemas.new-key", "new wording");

    assert_eq!(first.stable_observation(), second.stable_observation());
    assert_ne!(first.path, second.path);
    assert_ne!(first.message, second.message);
}

#[test]
fn multi_subject_duplicate_is_stable_across_human_key_rename() {
    let before = validate_document_core(&duplicate_schema_keys("old-key"));
    let after = validate_document_core(&duplicate_schema_keys("new-key"));

    let before = before
        .iter()
        .find(|diagnostic| diagnostic.code == DiagnosticCode::DUPLICATE_KEY)
        .expect("duplicate diagnostic");
    let after = after
        .iter()
        .find(|diagnostic| diagnostic.code == DiagnosticCode::DUPLICATE_KEY)
        .expect("duplicate diagnostic after rename");

    assert_eq!(
        before.subjects,
        vec![
            SemanticSubject::Schema(SchemaId::from("schema-a")),
            SemanticSubject::Schema(SchemaId::from("schema-b")),
        ]
    );
    assert_eq!(before.stable_observation(), after.stable_observation());
    assert_ne!(before.path, after.path);
}

fn duplicate_schema_and_field_entries() -> BTreeMap<SchemaId, Schema> {
    let duplicate_fields = BTreeMap::from([
        (
            FieldId::from("field-a"),
            FieldDefinition {
                id: "declared-field".into(),
                key: FieldKey::from("duplicate-field"),
                display_name: None,
                number_format: None,
                date_format: None,
                field_type: FieldType::Number,
                required: false,
                constraint: tachiko_semantic_core::FieldConstraint::None,
            },
        ),
        (
            FieldId::from("field-b"),
            FieldDefinition {
                id: "declared-field".into(),
                key: FieldKey::from("duplicate-field"),
                display_name: None,
                number_format: None,
                date_format: None,
                field_type: FieldType::Number,
                required: false,
                constraint: tachiko_semantic_core::FieldConstraint::None,
            },
        ),
    ]);
    BTreeMap::from([
        (
            SchemaId::from("schema-a"),
            Schema {
                headerless: false,
                field_order: None,
                id: "declared-schema".into(),
                key: SchemaKey::from("duplicate-schema"),
                display_name: None,
                fields: duplicate_fields,
            },
        ),
        (
            SchemaId::from("schema-b"),
            Schema {
                headerless: false,
                field_order: None,
                id: "declared-schema".into(),
                key: SchemaKey::from("duplicate-schema"),
                display_name: None,
                fields: BTreeMap::new(),
            },
        ),
    ])
}

fn duplicate_entity_entries() -> BTreeMap<EntityId, Entity> {
    BTreeMap::from([
        (
            EntityId::from("entity-a"),
            Entity {
                rank: None,
                id: "declared-entity".into(),
                key: "duplicate-entity".into(),
                schema: "schema-a".into(),
                fields: BTreeMap::new(),
            },
        ),
        (
            EntityId::from("entity-b"),
            Entity {
                rank: None,
                id: "declared-entity".into(),
                key: "duplicate-entity".into(),
                schema: "schema-a".into(),
                fields: BTreeMap::new(),
            },
        ),
    ])
}

#[test]
fn duplicate_keys_identify_distinct_store_entries_when_declared_ids_match() {
    let mut document = Document::empty("document-id", "Diagnostics");
    document.schemas = duplicate_schema_and_field_entries();
    document.entities = duplicate_entity_entries();

    let duplicates = validate_document_core(&document)
        .into_iter()
        .filter(|diagnostic| diagnostic.code == DiagnosticCode::DUPLICATE_KEY)
        .map(|diagnostic| diagnostic.subjects)
        .collect::<Vec<_>>();

    assert_eq!(
        duplicates,
        vec![
            vec![
                SemanticSubject::Schema(SchemaId::from("schema-a")),
                SemanticSubject::Schema(SchemaId::from("schema-b")),
            ],
            vec![
                SemanticSubject::SchemaField {
                    schema: "schema-a".into(),
                    field: "field-a".into(),
                },
                SemanticSubject::SchemaField {
                    schema: "schema-a".into(),
                    field: "field-b".into(),
                },
            ],
            vec![
                SemanticSubject::Entity(EntityId::from("entity-a")),
                SemanticSubject::Entity(EntityId::from("entity-b")),
            ],
        ]
    );
}

#[test]
fn deterministic_order_uses_stable_observations_before_presentation() {
    let provider = DiagnosticProvider::new("test.validator");
    let subject = SemanticSubject::Document("document-id".into());
    let later_code = Diagnostic::new(
        DiagnosticCode::new("test.z"),
        DiagnosticSeverity::Error,
        vec![subject.clone()],
        provider,
    )
    .with_presentation("a.presentation.path", "first by presentation");
    let earlier_code = Diagnostic::new(
        DiagnosticCode::new("test.a"),
        DiagnosticSeverity::Error,
        vec![subject],
        provider,
    )
    .with_presentation("z.presentation.path", "last by presentation");

    let mut diagnostics = [later_code, earlier_code];
    diagnostics.sort();

    assert_eq!(diagnostics[0].code, DiagnosticCode::new("test.a"));
}
