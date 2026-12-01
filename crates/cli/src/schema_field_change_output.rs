use serde_json::{Value, json};
use tachiko_workspace_engine::{FieldDefinition, FieldId, SchemaId};

pub(super) fn output(
    kind: &str,
    schema: &SchemaId,
    field: &FieldId,
    definition: &FieldDefinition,
) -> Value {
    json!({
        "kind": kind,
        "schema": schema,
        "field": field,
        "definition": definition,
    })
}
