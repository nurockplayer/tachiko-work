use tachiko_semantic_core::Document;

use super::{ConflictFacetV2, ConflictFactsV2, ConflictTarget, MergeConflictV2, MergeValueV2};

pub(super) fn add_new_schema_field_order_conflicts(
    base: &Document,
    left: &Document,
    right: &Document,
    conflicts: &mut Vec<MergeConflictV2>,
) {
    // Both sides adding the same schema with different orders: the subject
    // conflict alone does not show the orders, so report the facet too.
    for (schema_id, l) in &left.schemas {
        if base.schemas.contains_key(schema_id) {
            continue;
        }
        if let Some(r) = right.schemas.get(schema_id) {
            if l.field_order != r.field_order {
                conflicts.push(MergeConflictV2::new(
                    &base.id,
                    ConflictTarget::Schema(schema_id.clone()),
                    ConflictFacetV2::FieldOrder,
                    ConflictFactsV2 {
                        base: None,
                        left: Some(MergeValueV2::FieldOrder(l.field_order.clone())),
                        right: Some(MergeValueV2::FieldOrder(r.field_order.clone())),
                    },
                ));
            }
        }
    }
}
