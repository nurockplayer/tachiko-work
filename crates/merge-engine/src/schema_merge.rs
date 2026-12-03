use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{DocumentId, Schema, SchemaId};

use super::{
    ConflictCoordinate, ConflictFacet, ConflictTarget, MergeConflict, MergeValue, OptionalChoice,
    SchemaSubject, ThreeWay, merge_optional, merge_scalar, schema_field_merge::merge_schema_fields,
};

pub(super) fn merge_schemas(
    document: &DocumentId,
    base: &BTreeMap<SchemaId, Schema>,
    ours: &BTreeMap<SchemaId, Schema>,
    theirs: &BTreeMap<SchemaId, Schema>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<BTreeMap<SchemaId, Schema>> {
    let schema_ids: BTreeSet<_> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .cloned()
        .collect();
    let mut schemas = BTreeMap::new();
    let mut complete = true;

    for schema_id in schema_ids {
        match (
            base.get(&schema_id),
            ours.get(&schema_id),
            theirs.get(&schema_id),
        ) {
            (Some(base), Some(ours), Some(theirs)) => {
                if let Some(schema) = merge_schema(
                    document,
                    &schema_id,
                    ThreeWay::new(base, ours, theirs),
                    conflicts,
                ) {
                    schemas.insert(schema_id, schema);
                } else {
                    complete = false;
                }
            }
            (base, ours, theirs) => match merge_optional(
                ConflictCoordinate::new(
                    document,
                    ConflictTarget::Schema(schema_id.clone()),
                    ConflictFacet::Subject,
                ),
                ThreeWay::new(base, ours, theirs),
                |schema| MergeValue::SchemaSubject(SchemaSubject::from(schema)),
                conflicts,
            ) {
                OptionalChoice::Chosen(Some(schema)) => {
                    schemas.insert(schema_id, schema);
                }
                OptionalChoice::Chosen(None) => {}
                OptionalChoice::Conflict => complete = false,
            },
        }
    }

    complete.then_some(schemas)
}

fn merge_schema(
    document: &DocumentId,
    schema_id: &SchemaId,
    inputs: ThreeWay<&Schema>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<Schema> {
    let ThreeWay { base, ours, theirs } = inputs;
    let fields = merge_schema_fields(
        document,
        schema_id,
        ThreeWay::new(&base.fields, &ours.fields, &theirs.fields),
        conflicts,
    );
    let key = merge_scalar(
        ConflictCoordinate::new(
            document,
            ConflictTarget::Schema(schema_id.clone()),
            ConflictFacet::Key,
        ),
        ThreeWay::new(&base.key, &ours.key, &theirs.key),
        |key| MergeValue::SchemaKey(key.clone()),
        conflicts,
    );

    Some(Schema {
        headerless: false,
        field_order: None,
        id: schema_id.clone(),
        key: key?,
        display_name: None,
        fields: fields?,
    })
}
