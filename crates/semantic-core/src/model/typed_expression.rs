use super::{ComparisonOperator, Expression, FormulaExpressionType};

pub(super) fn comparison_type(
    operator: ComparisonOperator,
    left: &Expression,
    right: &Expression,
    auto: bool,
) -> Option<FormulaExpressionType> {
    use FormulaExpressionType::{Condition, Number};
    let left_type = left.expression_type_with_auto(auto)?;
    let right_type = right.expression_type_with_auto(auto)?;
    let text = |node: &Expression| node.is_text_comparison_operand() || node.is_reference_operand();
    (auto
        || (left_type == Number && right_type == Number)
        || (matches!(
            operator,
            ComparisonOperator::Equal | ComparisonOperator::NotEqual
        ) && text(left)
            && text(right)))
    .then_some(Condition)
}

impl Expression {
    /// A node that explicitly produces Text in a scalar comparison.
    #[must_use]
    pub const fn is_text_comparison_operand(&self) -> bool {
        matches!(self, Self::TextLiteral(_) | Self::TextFormat { .. })
    }

    pub(super) fn typed_expression_type(&self, auto: bool) -> Option<FormulaExpressionType> {
        use FormulaExpressionType::{Condition, Date, Number, Text};
        let valid = |operand: &Self, expected| {
            operand
                .expression_type_with_auto(auto)
                .is_some_and(|kind| auto || kind == expected)
        };
        match self {
            Self::TextLiteral(_) => Some(Text),
            Self::TextFormat { value, .. } => value
                .expression_type_with_auto(auto)
                .filter(|kind| auto || matches!(kind, Number | Date))
                .map(|_| Text),
            Self::DateConstructor(arguments) => arguments
                .iter()
                .all(|argument| valid(argument, Number))
                .then_some(Date),
            Self::If {
                condition,
                then_value,
                else_value,
            } => {
                let selected = then_value.expression_type_with_auto(auto)?;
                let alternative = else_value.expression_type_with_auto(auto)?;
                (valid(condition, Condition)
                    && (auto || selected == alternative && selected != Condition))
                    .then_some(if auto { Number } else { selected })
            }
            _ => unreachable!("typed formula node"),
        }
    }
}
