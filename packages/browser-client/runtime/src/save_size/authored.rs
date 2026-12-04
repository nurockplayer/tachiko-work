use tachiko_workspace_engine::Document;

use super::{string_bytes, total};

pub(super) fn bytes(document: &Document) -> u64 {
    total(
        document
            .authored_formulas
            .iter()
            .flat_map(|(entity, formulas)| {
                formulas.iter().map(|(field, text)| {
                    // Includes the object keys, object and array delimiters, and
                    // more than one full manifest member prefix per nonempty map.
                    total([
                        64,
                        string_bytes(entity.as_str()),
                        string_bytes(field.as_str()),
                        string_bytes(text),
                    ])
                })
            }),
    )
}
