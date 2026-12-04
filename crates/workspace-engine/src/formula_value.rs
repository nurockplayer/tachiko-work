use super::{Document, FieldRef, WorkspaceError};

pub(super) fn remove_field_value(
    candidate: &mut Document,
    field: &FieldRef,
) -> Result<(), WorkspaceError> {
    candidate
        .entities
        .get_mut(&field.entity)
        .ok_or_else(|| WorkspaceError::MissingEntityId {
            entity: field.entity.clone(),
        })?
        .fields
        .remove(&field.field);
    candidate.set_authored_formula(field, None);
    Ok(())
}
