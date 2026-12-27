use super::{
    BTreeMap, Document, FieldRef, FormatError, FormulaRecord, Value, invalid_representation,
};

pub(super) fn encode(document: &Document) -> Option<Vec<FormulaRecord>> {
    let sources = &document.retained_excel_formulas;
    (!sources.is_empty()).then(|| {
        sources
            .iter()
            .map(|(cell, text)| FormulaRecord {
                entity: cell.entity.clone(),
                field: cell.field.clone(),
                text: text.clone(),
            })
            .collect()
    })
}

pub(super) fn decode(
    records: Option<Vec<FormulaRecord>>,
) -> Result<BTreeMap<FieldRef, String>, FormatError> {
    let mut sources = BTreeMap::new();
    for record in records.into_iter().flatten() {
        let cell = FieldRef::new(record.entity, record.field);
        if sources
            .last_key_value()
            .is_some_and(|(previous, _)| previous >= &cell)
        {
            return invalid_representation("retained Excel cells must be strictly ordered".into());
        }
        sources.insert(cell, record.text);
    }
    Ok(sources)
}

pub(super) fn validate(document: &Document) -> Result<(), FormatError> {
    // Full document validation checks the owning schema and declared type.
    for (cell, text) in &document.retained_excel_formulas {
        let value = document
            .entities
            .get(&cell.entity)
            .and_then(|row| row.fields.get(&cell.field));
        if text.is_empty()
            || !matches!(
                value,
                Some(Value::Number(_) | Value::Text(_) | Value::Boolean(_) | Value::Date(_))
            )
        {
            return invalid_representation(
                "retained Excel source requires nonempty text and a stored scalar".into(),
            );
        }
    }
    Ok(())
}

impl super::CanonicalRoProjectV3 {
    pub(crate) fn has_retained_excel_formulas(&self) -> Result<bool, FormatError> {
        Ok(
            super::decode_manifest(self.files[0].bytes(), super::ROPROJ_V4_FORMAT_VERSION)?
                .retained_excel_formulas
                .is_some(),
        )
    }
}
