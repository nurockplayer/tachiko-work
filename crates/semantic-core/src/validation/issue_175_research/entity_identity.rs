use crate::{Diagnostic, Entity, EntityId, SemanticSubject};

use super::{key_mismatch_diagnostic, validate_human_key, validate_stable_id};

pub(super) fn validate_entity_identity(
    entity_id: &EntityId,
    entity: &Entity,
    entity_path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) -> SemanticSubject {
    let entity_subject = SemanticSubject::Entity(entity_id.clone());
    if entity_id != &entity.id {
        diagnostics.push(key_mismatch_diagnostic(
            format!("{entity_path}.id"),
            format!(
                "entity store key '{entity_id}' does not match stable id '{}'",
                entity.id
            ),
            vec![
                entity_subject.clone(),
                SemanticSubject::Entity(entity.id.clone()),
            ],
            entity_id.as_str(),
            entity.id.as_str(),
        ));
    }
    validate_stable_id(
        entity.id.as_str(),
        &format!("{entity_path}.id"),
        "entity",
        entity_subject.clone(),
        diagnostics,
    );
    validate_human_key(
        entity.key.as_str(),
        &format!("{entity_path}.key"),
        "entity",
        entity_subject.clone(),
        diagnostics,
    );
    entity_subject
}
