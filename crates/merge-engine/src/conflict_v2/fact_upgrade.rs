use tachiko_semantic_core::{Document, FieldRef};

use crate::{ConflictFact, ConflictTarget, MergeValue};

use super::{MergeValueV2, SchemaFieldSubjectV2, SchemaSubjectV2, retained_excel};

pub(super) fn upgrade_fact(
    fact: &ConflictFact,
    source: &Document,
    target: &ConflictTarget,
) -> Option<MergeValueV2> {
    match fact {
        ConflictFact::Absent => None,
        ConflictFact::Present(MergeValue::SchemaSubject(_)) => {
            let ConflictTarget::Schema(schema_id) = target else {
                unreachable!("schema subject conflict has a schema target")
            };
            Some(MergeValueV2::SchemaSubject(SchemaSubjectV2::from(
                source
                    .schemas
                    .get(schema_id)
                    .expect("present source schema"),
            )))
        }
        ConflictFact::Present(MergeValue::SchemaFieldSubject(_)) => {
            let ConflictTarget::SchemaField { schema, field } = target else {
                unreachable!("schema-field subject conflict has a schema-field target")
            };
            Some(MergeValueV2::SchemaFieldSubject(
                SchemaFieldSubjectV2::from(
                    source
                        .schemas
                        .get(schema)
                        .and_then(|schema| schema.fields.get(field))
                        .expect("present source schema field"),
                ),
            ))
        }
        ConflictFact::Present(MergeValue::FieldValue(_)) => {
            let ConflictTarget::StoredEntityField {
                entity,
                schema,
                field,
            } = target
            else {
                unreachable!("stored value requires a qualified field target")
            };
            Some(
                retained_excel::stored(
                    source,
                    schema,
                    &FieldRef::new(entity.clone(), field.clone()),
                )
                .expect("present qualified source cell"),
            )
        }
        ConflictFact::Present(value) => Some(upgrade_non_schema_value(value, source, target)),
    }
}

fn upgrade_non_schema_value(
    value: &MergeValue,
    source: &Document,
    target: &ConflictTarget,
) -> MergeValueV2 {
    match value {
        MergeValue::DocumentTitle(value) => MergeValueV2::DocumentTitle(value.clone()),
        MergeValue::SchemaSubject(_) | MergeValue::SchemaFieldSubject(_) => unreachable!(),
        MergeValue::EntitySubject(_) => {
            let ConflictTarget::Entity(entity_id) = target else {
                unreachable!("entity subject requires an entity target")
            };
            retained_excel::subject(source, &source.entities[entity_id])
        }
        MergeValue::SchemaId(value) => MergeValueV2::SchemaId(value.clone()),
        MergeValue::SchemaKey(value) => MergeValueV2::SchemaKey(value.clone()),
        MergeValue::EntityKey(value) => MergeValueV2::EntityKey(value.clone()),
        MergeValue::FieldKey(value) => MergeValueV2::FieldKey(value.clone()),
        MergeValue::FieldType(value) => MergeValueV2::FieldType(value.clone()),
        MergeValue::Required(value) => MergeValueV2::Required(*value),
        MergeValue::FieldValue(_) => unreachable!(),
    }
}
