use super::{Expression, FormulaExpressionType};
impl Expression {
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
