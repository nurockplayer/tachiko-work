//! Which entities, fields and schemas a document edit touches, for the
//! resident session's projection and calculation updates.

use std::collections::BTreeSet;

use super::ProjectionChanges;
use crate::{
    Document, Entity, EntityId, FieldDefinition, FieldId, FieldRef, Schema, SchemaId,
    instrumentation,
};

pub(super) fn collect_entity_projection_changes(
    before: &Document,
    after: &Document,
    entity_ids: &BTreeSet<&EntityId>,
    changes: &mut ProjectionChanges,
) {
    #[cfg(test)]
    super::PREPARATION_ENTITIES_INSPECTED.with(|count| count.set(entity_ids.len()));
    instrumentation::record_publication_entities_inspected(
        u64::try_from(entity_ids.len()).unwrap_or(u64::MAX),
    );
    for entity_id in entity_ids {
        let entity_id = *entity_id;
        match (
            before.entities.get(entity_id),
            after.entities.get(entity_id),
        ) {
            (Some(before_entity), Some(after_entity)) => {
                collect_changed_entity(entity_id, before_entity, after_entity, changes);
            }
            (Some(entity), None) | (None, Some(entity)) => {
                collect_added_or_removed_entity(entity_id, entity, changes);
            }
            (None, None) => unreachable!("entity ID came from one document"),
        }
    }
}

fn collect_changed_entity(
    entity_id: &EntityId,
    before_entity: &Entity,
    after_entity: &Entity,
    changes: &mut ProjectionChanges,
) {
    if before_entity == after_entity {
        return;
    }
    let field_ids = before_entity
        .fields
        .keys()
        .chain(after_entity.fields.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    let rank_changed = before_entity.rank != after_entity.rank;
    if rank_changed {
        changes.entities.insert(entity_id.clone());
        changes.unaddressable_calculation_change = true;
    }
    let presentation_changed = before_entity.key != after_entity.key;
    let schema_changed = before_entity.schema != after_entity.schema;
    if presentation_changed || schema_changed || before_entity.id != after_entity.id {
        changes.address_index_changed = true;
    }

    if presentation_changed || schema_changed {
        changes.entities.insert(entity_id.clone());
        changes.fields.extend(
            field_ids
                .iter()
                .cloned()
                .map(|field_id| FieldRef::new(entity_id.clone(), field_id)),
        );
    }
    if schema_changed {
        changes.calculation_roots.extend(
            field_ids
                .iter()
                .cloned()
                .map(|field_id| FieldRef::new(entity_id.clone(), field_id)),
        );
        // The roots above name only the fields the entity holds a
        // value for, but another entity's formula may read one of
        // its blank fields, and the graph's blank slots and schema
        // entry have no root at all.
        changes.unaddressable_calculation_change = true;
    }

    instrumentation::record_publication_field_slots_enumerated(
        u64::try_from(field_ids.len()).unwrap_or(u64::MAX),
    );
    for field_id in field_ids {
        if before_entity.fields.get(&field_id) != after_entity.fields.get(&field_id) {
            let field = FieldRef::new(entity_id.clone(), field_id);
            changes.fields.insert(field.clone());
            changes.calculation_roots.insert(field);
        }
    }
    if before_entity.fields.keys().ne(after_entity.fields.keys()) {
        changes.entities.insert(entity_id.clone());
    }
}

fn collect_added_or_removed_entity(
    entity_id: &EntityId,
    entity: &Entity,
    changes: &mut ProjectionChanges,
) {
    changes.address_index_changed = true;
    changes.entities.insert(entity_id.clone());
    let entity_fields = entity
        .fields
        .keys()
        .cloned()
        .map(|field_id| FieldRef::new(entity_id.clone(), field_id))
        .collect::<BTreeSet<_>>();
    // As in `collect_changed_entity`: only the populated fields become roots,
    // while a formula may read a blank one and the graph's blank slots and
    // schema entry have no root.
    changes.unaddressable_calculation_change = true;
    changes.fields.extend(entity_fields.iter().cloned());
    changes.calculation_roots.extend(entity_fields);
}

pub(super) fn collect_schema_projection_changes(
    before: &Document,
    after: &Document,
    entity_ids: &BTreeSet<&EntityId>,
    changes: &mut ProjectionChanges,
) {
    let schema_ids = before
        .schemas
        .keys()
        .chain(after.schemas.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    for schema_id in schema_ids {
        let before_schema = before.schemas.get(&schema_id);
        let after_schema = after.schemas.get(&schema_id);
        // A schema added or removed changes the graph's schema map and its
        // read columns without any entity field root to name it, even when no
        // entity holds a field of that schema.
        if before_schema.is_some() != after_schema.is_some() {
            changes.unaddressable_calculation_change = true;
        }
        if before_schema.map(|schema| (&schema.id, &schema.key))
            != after_schema.map(|schema| (&schema.id, &schema.key))
        {
            changes.address_index_changed = true;
        }
        // Column order and header state also change schema presentation.
        if before_schema.map(schema_presentation) != after_schema.map(schema_presentation) {
            changes.schemas.insert(schema_id.clone());
        }
        let field_ids = before_schema
            .into_iter()
            .flat_map(|schema| schema.fields.keys())
            .chain(
                after_schema
                    .into_iter()
                    .flat_map(|schema| schema.fields.keys()),
            )
            .cloned()
            .collect::<BTreeSet<_>>();

        for field_id in field_ids {
            instrumentation::record_publication_field_slots_enumerated(1);
            collect_field_definition_change(
                (before, after),
                entity_ids,
                &schema_id,
                &field_id,
                changes,
            );
        }
    }
}

/// The schema state that changes its presentation: identity, key, display
/// name, header state and column order.
fn schema_presentation(schema: &Schema) -> impl PartialEq + '_ {
    (
        &schema.id,
        &schema.key,
        &schema.display_name,
        schema.headerless,
        &schema.field_order,
    )
}

fn collect_field_definition_change(
    (before, after): (&Document, &Document),
    entity_ids: &BTreeSet<&EntityId>,
    schema_id: &SchemaId,
    field_id: &FieldId,
    changes: &mut ProjectionChanges,
) {
    let before_definition = before
        .schemas
        .get(schema_id)
        .and_then(|schema| schema.fields.get(field_id));
    let after_definition = after
        .schemas
        .get(schema_id)
        .and_then(|schema| schema.fields.get(field_id));
    if before_definition == after_definition {
        return;
    }
    changes
        .schema_fields
        .insert((schema_id.clone(), field_id.clone()));
    changes.address_index_changed |=
        address_definition_changed(before_definition, after_definition);
    let semantic_definition_changed =
        semantic_definition_changed(before_definition, after_definition);
    for entity_id in entity_ids {
        let entity_id = *entity_id;
        instrumentation::record_publication_field_slots_enumerated(1);
        let before_has_field = before.entities.get(entity_id).is_some_and(|entity| {
            entity.schema == *schema_id && entity.fields.contains_key(field_id)
        });
        let after_has_field = after.entities.get(entity_id).is_some_and(|entity| {
            entity.schema == *schema_id && entity.fields.contains_key(field_id)
        });
        if before_has_field || after_has_field {
            let field = FieldRef::new(entity_id.clone(), field_id.clone());
            changes.fields.insert(field.clone());
            if semantic_definition_changed {
                changes.calculation_roots.insert(field);
            }
        }
    }
    // A definition change reaches every reader of the field, including
    // readers of entities that leave it blank, which have no field root,
    // and the retained graph's column slots, schema map and validation
    // depend on it too. These are rare structural edits, so a full
    // rebuild is acceptable.
    if semantic_definition_changed {
        changes.unaddressable_calculation_change = true;
    }
}

fn address_definition_changed(
    before: Option<&FieldDefinition>,
    after: Option<&FieldDefinition>,
) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => before.id != after.id || before.key != after.key,
        (Some(_), None) | (None, Some(_)) => true,
        (None, None) => false,
    }
}

fn semantic_definition_changed(
    before: Option<&FieldDefinition>,
    after: Option<&FieldDefinition>,
) -> bool {
    match (before, after) {
        (Some(before), Some(after)) => {
            before.id != after.id
                || before.field_type != after.field_type
                || before.required != after.required
        }
        (Some(_), None) | (None, Some(_)) => true,
        (None, None) => false,
    }
}
