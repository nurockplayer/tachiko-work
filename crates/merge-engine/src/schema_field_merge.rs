use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{DocumentId, FieldDefinition, FieldId, SchemaId};

use super::{
    ConflictCoordinate, ConflictFacet, ConflictTarget, MergeConflict, MergeValue, OptionalChoice,
    SchemaFieldSubject, ThreeWay, merge_optional, merge_scalar,
};

pub(super) fn merge_schema_fields(
    document: &DocumentId,
    schema_id: &SchemaId,
    inputs: ThreeWay<&BTreeMap<FieldId, FieldDefinition>>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<BTreeMap<FieldId, FieldDefinition>> {
    let ThreeWay { base, ours, theirs } = inputs;
    let field_ids: BTreeSet<_> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .cloned()
        .collect();
    let mut fields = BTreeMap::new();
    let mut complete = true;

    for field_id in field_ids {
        match (
            base.get(&field_id),
            ours.get(&field_id),
            theirs.get(&field_id),
        ) {
            (Some(base), Some(ours), Some(theirs)) => {
                if let Some(field) = merge_field_definition(
                    document,
                    schema_id,
                    &field_id,
                    ThreeWay::new(base, ours, theirs),
                    conflicts,
                ) {
                    fields.insert(field_id, field);
                } else {
                    complete = false;
                }
            }
            (base, ours, theirs) => match merge_optional(
                ConflictCoordinate::new(
                    document,
                    ConflictTarget::SchemaField {
                        schema: schema_id.clone(),
                        field: field_id.clone(),
                    },
                    ConflictFacet::Subject,
                ),
                ThreeWay::new(base, ours, theirs),
                |field| MergeValue::SchemaFieldSubject(SchemaFieldSubject::from(field)),
                conflicts,
            ) {
                OptionalChoice::Chosen(Some(field)) => {
                    fields.insert(field_id, field);
                }
                OptionalChoice::Chosen(None) => {}
                OptionalChoice::Conflict => complete = false,
            },
        }
    }

    complete.then_some(fields)
}

fn merge_field_definition(
    document: &DocumentId,
    schema_id: &SchemaId,
    field_id: &FieldId,
    inputs: ThreeWay<&FieldDefinition>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<FieldDefinition> {
    let ThreeWay { base, ours, theirs } = inputs;
    let target = || ConflictTarget::SchemaField {
        schema: schema_id.clone(),
        field: field_id.clone(),
    };
    let key = merge_scalar(
        ConflictCoordinate::new(document, target(), ConflictFacet::Key),
        ThreeWay::new(&base.key, &ours.key, &theirs.key),
        |key| MergeValue::FieldKey(key.clone()),
        conflicts,
    );
    let field_type = merge_scalar(
        ConflictCoordinate::new(document, target(), ConflictFacet::FieldType),
        ThreeWay::new(&base.field_type, &ours.field_type, &theirs.field_type),
        |field_type| MergeValue::FieldType(field_type.clone()),
        conflicts,
    );
    let required = merge_scalar(
        ConflictCoordinate::new(document, target(), ConflictFacet::Requiredness),
        ThreeWay::new(&base.required, &ours.required, &theirs.required),
        |required| MergeValue::Required(*required),
        conflicts,
    );

    Some(FieldDefinition {
        id: field_id.clone(),
        key: key?,
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: field_type?,
        required: required?,
        constraint: tachiko_semantic_core::FieldConstraint::None,
    })
}
