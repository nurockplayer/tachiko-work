use std::collections::BTreeMap;

use tachiko_semantic_core::{Entity, EntityId};

use super::{
    EntityV1, ROPROJ_V1_MAX_JSON_NESTING, deserialize_roproj, ensure_increasing,
    invalid_representation, map_frontend_error, require_id, shard_index, utf8,
};
use crate::{FormatError, strict_json::inspect_roproj};

pub(super) fn admit(
    path: &str,
    bytes: &[u8],
    shard: usize,
    entities: &mut BTreeMap<EntityId, Entity>,
) -> Result<(), FormatError> {
    if bytes.is_empty() {
        return Ok(());
    }
    let source = utf8(path, bytes)?;
    let records =
        source
            .strip_suffix('\n')
            .ok_or_else(|| FormatError::InvalidRoProjectRepresentation {
                message: format!("nonempty entity shard '{path}' must end with one LF"),
            })?;
    let mut previous_id: Option<String> = None;
    for (record_index, record) in records.split('\n').enumerate() {
        if record.is_empty() {
            return invalid_representation(format!(
                "entity shard '{path}' contains a blank JSONL record"
            ));
        }
        let record_path = format!("{path}:{}", record_index + 1);
        inspect_roproj(record, ROPROJ_V1_MAX_JSON_NESTING)
            .map_err(|error| map_frontend_error(&record_path, error))?;
        let dto: EntityV1 = deserialize_roproj(&record_path, record)?;
        require_id("entity id", &dto.id)?;
        ensure_increasing("entity", previous_id.as_deref(), &dto.id)?;
        previous_id = Some(dto.id.clone());
        if shard_index(&dto.id) != shard {
            return invalid_representation(format!(
                "entity '{}' is in wrong shard '{path}'",
                dto.id
            ));
        }
        let id_text = dto.id.clone();
        let id = EntityId::from(id_text.clone());
        let entity = dto.into_semantic()?;
        if entities.insert(id, entity).is_some() {
            return invalid_representation(format!("duplicate entity id '{id_text}'"));
        }
    }
    Ok(())
}
