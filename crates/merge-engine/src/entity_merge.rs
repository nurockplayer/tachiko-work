use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{Document, Entity, EntityId, FieldRef};

use super::{
    ConflictCoordinate, ConflictFacet, ConflictTarget, EntitySubject, FieldMergeEvidence,
    MergeValue, OptionalChoice, ThreeWay, merge_entity_fields, merge_optional, merge_scalar,
};

pub(super) fn merge_entities(
    inputs: ThreeWay<&Document>,
    evidence: &mut FieldMergeEvidence<'_>,
) -> Option<BTreeMap<EntityId, Entity>> {
    let (base, ours, theirs) = (
        &inputs.base.entities,
        &inputs.ours.entities,
        &inputs.theirs.entities,
    );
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
                    inputs,
                    &entity_id,
                    ThreeWay::new(base, ours, theirs),
                    evidence,
                ) {
                    entities.insert(entity_id, entity);
                } else {
                    complete = false;
                }
            }
            (base, ours, theirs) => match merge_optional(
                ConflictCoordinate::new(
                    &inputs.base.id,
                    ConflictTarget::Entity(entity_id.clone()),
                    ConflictFacet::Subject,
                ),
                ThreeWay::new(base, ours, theirs),
                |entity| MergeValue::EntitySubject(EntitySubject::from(entity)),
                evidence.conflicts,
            ) {
                OptionalChoice::Chosen(Some(entity)) => {
                    copy_added_sources(inputs, &entity, evidence);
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
    inputs: ThreeWay<&Document>,
    entity_id: &EntityId,
    entities: ThreeWay<&Entity>,
    evidence: &mut FieldMergeEvidence<'_>,
) -> Option<Entity> {
    let ThreeWay { base, ours, theirs } = entities;
    let schema = merge_scalar(
        ConflictCoordinate::new(
            &inputs.base.id,
            ConflictTarget::Entity(entity_id.clone()),
            ConflictFacet::Schema,
        ),
        ThreeWay::new(&base.schema, &ours.schema, &theirs.schema),
        |schema| MergeValue::SchemaId(schema.clone()),
        evidence.conflicts,
    );
    let key = merge_scalar(
        ConflictCoordinate::new(
            &inputs.base.id,
            ConflictTarget::Entity(entity_id.clone()),
            ConflictFacet::Key,
        ),
        ThreeWay::new(&base.key, &ours.key, &theirs.key),
        |key| MergeValue::EntityKey(key.clone()),
        evidence.conflicts,
    );
    let fields = merge_entity_fields(inputs, entity_id, schema.as_ref(), entities, evidence);

    Some(Entity {
        rank: None,
        id: entity_id.clone(),
        key: key?,
        schema: schema?,
        fields: fields?,
    })
}

fn copy_added_sources(
    inputs: ThreeWay<&Document>,
    entity: &Entity,
    evidence: &mut FieldMergeEvidence<'_>,
) {
    // V2 checks complete subject equality before returning concurrent additions.
    let doc = if inputs.ours.entities.contains_key(&entity.id) {
        inputs.ours
    } else {
        inputs.theirs
    };
    if doc.retained_excel_formulas.is_empty() {
        return;
    }
    for field in entity.fields.keys() {
        let cell = FieldRef::new(entity.id.clone(), field.clone());
        if let Some(source) = doc.retained_excel_formulas.get(&cell) {
            evidence
                .retained_excel_formulas
                .insert(cell, source.clone());
        }
    }
}
