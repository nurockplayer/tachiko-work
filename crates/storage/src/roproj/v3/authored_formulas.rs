use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{Document, Entity, EntityId, FieldId, FormatError, Value, invalid_representation};

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct FormulaRecord {
    pub(super) entity: EntityId,
    pub(super) field: FieldId,
    pub(super) text: String,
}

pub(super) fn encode(document: &Document) -> Option<Vec<FormulaRecord>> {
    (!document.authored_formulas.is_empty()).then(|| {
        document
            .authored_formulas
            .iter()
            .flat_map(|(entity, formulas)| {
                formulas.iter().map(|(field, text)| FormulaRecord {
                    entity: entity.clone(),
                    field: field.clone(),
                    text: text.clone(),
                })
            })
            .collect()
    })
}

pub(super) fn decode(
    records: Option<Vec<FormulaRecord>>,
    entities: &BTreeMap<EntityId, Entity>,
) -> Result<BTreeMap<EntityId, BTreeMap<FieldId, String>>, FormatError> {
    let mut formulas = BTreeMap::<_, BTreeMap<_, _>>::new();
    let mut previous = None;
    for record in records.into_iter().flatten() {
        let key = (record.entity, record.field);
        if previous.as_ref().is_some_and(|previous| previous >= &key) {
            return invalid_representation(
                "authored formula cells must be strictly ordered".into(),
            );
        }
        check_record(entities, &key.0, &key.1, &record.text)?;
        formulas
            .entry(key.0.clone())
            .or_default()
            .insert(key.1.clone(), record.text);
        previous = Some(key);
    }
    Ok(formulas)
}

pub(super) fn validate(document: &Document) -> Result<(), FormatError> {
    for (entity, formulas) in &document.authored_formulas {
        if formulas.is_empty() {
            return invalid_representation("authored formula record map must not be empty".into());
        }
        for (field, text) in formulas {
            check_record(&document.entities, entity, field, text)?;
        }
    }
    Ok(())
}

fn check_record(
    entities: &BTreeMap<EntityId, Entity>,
    entity: &EntityId,
    field: &FieldId,
    text: &str,
) -> Result<(), FormatError> {
    if !matches!(
        entities.get(entity).and_then(|row| row.fields.get(field)),
        Some(Value::Formula(_))
    ) {
        return invalid_representation(format!(
            "authored text target '{entity}.{field}' is not a formula"
        ));
    }
    if text.trim().is_empty() || text.starts_with('=') || text.len() > 4096 {
        return invalid_representation(format!(
            "invalid authored formula text at '{entity}.{field}'"
        ));
    }
    Ok(())
}
