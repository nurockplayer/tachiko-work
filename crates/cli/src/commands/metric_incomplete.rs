use serde_json::{Value, json};
use tachiko_workspace_engine::{EntityId, FieldId, analysis_operations::MetricIncompleteReason};

use super::analysis_value_kind_name;

pub(super) fn output(entity: &EntityId, field: &FieldId, reason: &MetricIncompleteReason) -> Value {
    let reason = match reason {
        MetricIncompleteReason::Missing => json!({ "kind": "missing" }),
        MetricIncompleteReason::WrongKind(k) => {
            json!({ "kind": "wrong_kind", "actual": analysis_value_kind_name(*k) })
        }
    };
    json!({ "kind": "metric_incomplete", "entity": entity, "field": field, "reason": reason })
}
