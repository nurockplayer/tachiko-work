use tachiko_semantic_core::{FieldId, Schema};

use super::order_edited;

pub(super) fn select(base: &Schema, left: &Schema, right: &Schema) -> Option<Vec<FieldId>> {
    let (pick, other) = if order_edited(base, right) && !order_edited(base, left) {
        (right, left)
    } else {
        (left, right)
    };
    // Fields the other side added follow, in that side's order.
    pick.field_order.clone().map(|mut order| {
        for definition in other.ordered_fields() {
            if !order.contains(&definition.id) {
                order.push(definition.id.clone());
            }
        }
        order
    })
}
