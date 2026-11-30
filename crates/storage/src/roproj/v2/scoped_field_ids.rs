use std::collections::BTreeSet;

use super::{FormatError, SchemaV2, invalid_representation, require_id};

pub(super) fn prove_uniqueness(schemas: &[SchemaV2]) -> Result<(), FormatError> {
    for schema in schemas {
        let mut field_ids = BTreeSet::new();
        for field in &schema.fields {
            require_id("field id", &field.id)?;
            if !field_ids.insert(field.id.as_str()) {
                return invalid_representation(format!("duplicate field id '{}'", field.id));
            }
        }
    }
    Ok(())
}
