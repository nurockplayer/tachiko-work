use tachiko_semantic_core::{
    ColumnAggregateFunction, ColumnRef, ComparisonOperator, Expression, FieldRef,
};

use super::{
    ColumnAggregateArgsV2, ColumnRefV2, ComparisonArgsV2, ExpressionV2, FieldRefV2, IfArgsV2,
    IfErrorArgsV2, RoundArgsV2,
};

impl FieldRefV2 {
    pub(super) fn from_semantic(reference: &FieldRef) -> Self {
        Self {
            entity: reference.entity.to_string(),
            field: reference.field.to_string(),
        }
    }
}

impl ColumnRefV2 {
    pub(super) fn from_semantic(column: &ColumnRef) -> Self {
        Self {
            schema: column.schema.to_string(),
            field: column.field.to_string(),
        }
    }
}

impl ColumnAggregateArgsV2 {
    pub(super) fn from_semantic(function: ColumnAggregateFunction, column: &ColumnRef) -> Self {
        Self {
            function,
            column: ColumnRefV2::from_semantic(column),
        }
    }
}

impl ComparisonArgsV2 {
    pub(super) fn from_semantic(
        operator: ComparisonOperator,
        left: &Expression,
        right: &Expression,
    ) -> Self {
        Self {
            operator: operator.as_str().to_owned(),
            left: Box::new(ExpressionV2::from_semantic(left)),
            right: Box::new(ExpressionV2::from_semantic(right)),
        }
    }
}

impl IfArgsV2 {
    pub(super) fn from_semantic(
        condition: &Expression,
        then_value: &Expression,
        else_value: &Expression,
    ) -> Self {
        Self {
            condition: Box::new(ExpressionV2::from_semantic(condition)),
            then_value: Box::new(ExpressionV2::from_semantic(then_value)),
            else_value: Box::new(ExpressionV2::from_semantic(else_value)),
        }
    }
}

impl IfErrorArgsV2 {
    pub(super) fn from_semantic(value: &Expression, fallback: &Expression) -> Self {
        Self {
            value: Box::new(ExpressionV2::from_semantic(value)),
            fallback: Box::new(ExpressionV2::from_semantic(fallback)),
        }
    }
}

impl RoundArgsV2 {
    pub(super) fn from_semantic(value: &Expression, digits: u8) -> Self {
        Self {
            value: Box::new(ExpressionV2::from_semantic(value)),
            digits,
        }
    }
}
