use crate::{FieldConstraint, FieldType};

pub(super) fn constraint_declaration_is_invalid(
    field_type: &FieldType,
    constraint: &FieldConstraint,
) -> bool {
    match (field_type, constraint) {
        (_, FieldConstraint::None) => false,
        (FieldType::Text, FieldConstraint::TextLiteralSet { values }) => {
            let total_bytes = values.iter().map(String::len).sum::<usize>();
            values.is_empty()
                || values.len() > 256
                || values.iter().any(|value| value.len() > 1024)
                || total_bytes > 65_536
                || values
                    .windows(2)
                    .any(|pair| pair[0].as_bytes() >= pair[1].as_bytes())
        }
        (FieldType::Number, FieldConstraint::NumberInclusiveRange { min, max }) => min > max,
        _ => true,
    }
}
