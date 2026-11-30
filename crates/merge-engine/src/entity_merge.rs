use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{DocumentId, Entity, EntityId};

use super::{
    ConflictCoordinate, ConflictFacet, ConflictTarget, EntitySubject, FieldMergeEvidence,
    MergeConflict, MergeValue, OptionalChoice, ThreeWay, UnmaterializedStoredFact,
    merge_entity_fields, merge_optional, merge_scalar,
};

pub(super) fn merge_entities(
    document: &DocumentId,
    inputs: ThreeWay<&BTreeMap<EntityId, Entity>>,
    unmaterialized_fields: &mut Vec<UnmaterializedStoredFact>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<BTreeMap<EntityId, Entity>> {
    let ThreeWay { base, ours, theirs } = inputs;
    let entity_ids: BTreeSet<_> = base
        .keys()
        .chain(ours.keys())
        .chain(theirs.keys())
        .cloned()
        .collect();
    let mut entities = BTreeMap::new();
    let mut complete = true;

    for entity_id in entity_ids {
        match (
            base.get(&entity_id),
            ours.get(&entity_id),
            theirs.get(&entity_id),
        ) {
            (Some(base), Some(ours), Some(theirs)) => {
                if let Some(entity) = merge_entity(
                    document,
                    &entity_id,
                    ThreeWay::new(base, ours, theirs),
                    unmaterialized_fields,
                    conflicts,
                ) {
                    entities.insert(entity_id, entity);
                } else {
                    complete = false;
                }
            }
            (base, ours, theirs) => match merge_optional(
                ConflictCoordinate::new(
                    document,
                    ConflictTarget::Entity(entity_id.clone()),
                    ConflictFacet::Subject,
                ),
                ThreeWay::new(base, ours, theirs),
                |entity| MergeValue::EntitySubject(EntitySubject::from(entity)),
                conflicts,
            ) {
                OptionalChoice::Chosen(Some(entity)) => {
                    entities.insert(entity_id, entity);
                }
                OptionalChoice::Chosen(None) => {}
                OptionalChoice::Conflict => complete = false,
            },
        }
    }

    complete.then_some(entities)
}

fn merge_entity(
    document: &DocumentId,
    entity_id: &EntityId,
    entities: ThreeWay<&Entity>,
    unmaterialized_fields: &mut Vec<UnmaterializedStoredFact>,
    conflicts: &mut Vec<MergeConflict>,
) -> Option<Entity> {
    let ThreeWay { base, ours, theirs } = entities;
    let schema = merge_scalar(
        ConflictCoordinate::new(
            document,
            ConflictTarget::Entity(entity_id.clone()),
            ConflictFacet::Schema,
        ),
        ThreeWay::new(&base.schema, &ours.schema, &theirs.schema),
        |schema| MergeValue::SchemaId(schema.clone()),
        conflicts,
    );
    let key = merge_scalar(
        ConflictCoordinate::new(
            document,
            ConflictTarget::Entity(entity_id.clone()),
            ConflictFacet::Key,
        ),
        ThreeWay::new(&base.key, &ours.key, &theirs.key),
        |key| MergeValue::EntityKey(key.clone()),
        conflicts,
    );
    let mut field_evidence = FieldMergeEvidence {
        unmaterialized_fields,
        conflicts,
    };
    let fields = merge_entity_fields(
        document,
        entity_id,
        schema.as_ref(),
        entities,
        &mut field_evidence,
    );

    Some(Entity {
        rank: None,
        id: entity_id.clone(),
        key: key?,
        schema: schema?,
        fields: fields?,
    })
}
