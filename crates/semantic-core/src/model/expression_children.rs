use super::Expression;

impl Expression {
    pub(crate) fn child_reference_uses(
        &self,
        numeric: bool,
    ) -> impl Iterator<Item = (&Self, bool)> {
        let scalar_operands = matches!(
            self,
            Self::Compare { .. }
                | Self::If { .. }
                | Self::TextFormat { .. }
                | Self::DateConstructor(_)
        );
        self.children().into_iter().rev().map(move |child| {
            (
                child,
                numeric && !(scalar_operands && child.is_reference_operand()),
            )
        })
    }

    /// Direct children in evaluation order, including both conditional branches.
    #[must_use]
    pub fn children(&self) -> Vec<&Self> {
        match self {
            Self::Number(_)
            | Self::TextLiteral(_)
            | Self::DeletedReference {}
            | Self::Reference(_)
            | Self::SameRowReference(_)
            | Self::AnchoredReference(_)
            | Self::AnchoredSameRowReference(_)
            | Self::ColumnTotal(_)
            | Self::ColumnAggregate { .. }
            | Self::RangeAggregate { .. } => Vec::new(),
            Self::Lookup {
                key, if_missing, ..
            } => std::iter::once(key.as_ref())
                .chain(if_missing.as_deref())
                .collect(),
            Self::ColumnConditional { criteria, .. } => criteria
                .iter()
                .filter_map(|criterion| criterion.value.as_deref())
                .collect(),
            Self::Add { left, right }
            | Self::Subtract { left, right }
            | Self::Multiply { left, right }
            | Self::Divide { left, right }
            | Self::Minimum { left, right }
            | Self::Maximum { left, right }
            | Self::Compare { left, right, .. } => vec![left, right],
            Self::If {
                condition,
                then_value,
                else_value,
            } => vec![condition, then_value, else_value],
            Self::IfError { value, fallback } => vec![value, fallback],
            Self::Days { end, start } => vec![end, start],
            Self::DateConstructor(arguments) => arguments.iter().collect(),
            Self::And(arguments) | Self::Or(arguments) => arguments.iter().collect(),
            Self::Not(value)
            | Self::Abs(value)
            | Self::Round { value, .. }
            | Self::RoundUp { value, .. }
            | Self::RoundDown { value, .. }
            | Self::DatePart { operand: value, .. }
            | Self::Weekday { operand: value, .. }
            | Self::IsBlank(value)
            | Self::TextFormat { value, .. } => vec![value],
        }
    }

    /// Mutable children for identity-preserving formula remapping.
    pub fn children_mut(&mut self) -> Vec<&mut Self> {
        match self {
            Self::Number(_)
            | Self::TextLiteral(_)
            | Self::DeletedReference {}
            | Self::Reference(_)
            | Self::SameRowReference(_)
            | Self::AnchoredReference(_)
            | Self::AnchoredSameRowReference(_)
            | Self::ColumnTotal(_)
            | Self::ColumnAggregate { .. }
            | Self::RangeAggregate { .. } => Vec::new(),
            Self::Lookup {
                key, if_missing, ..
            } => std::iter::once(key.as_mut())
                .chain(if_missing.as_deref_mut())
                .collect(),
            Self::ColumnConditional { criteria, .. } => criteria
                .iter_mut()
                .filter_map(|criterion| criterion.value.as_deref_mut())
                .collect(),
            Self::Add { left, right }
            | Self::Subtract { left, right }
            | Self::Multiply { left, right }
            | Self::Divide { left, right }
            | Self::Minimum { left, right }
            | Self::Maximum { left, right }
            | Self::Compare { left, right, .. } => vec![left, right],
            Self::If {
                condition,
                then_value,
                else_value,
            } => vec![condition, then_value, else_value],
            Self::IfError { value, fallback } => vec![value, fallback],
            Self::Days { end, start } => vec![end, start],
            Self::DateConstructor(arguments) => arguments.iter_mut().collect(),
            Self::And(arguments) | Self::Or(arguments) => arguments.iter_mut().collect(),
            Self::Not(value)
            | Self::Abs(value)
            | Self::Round { value, .. }
            | Self::RoundUp { value, .. }
            | Self::RoundDown { value, .. }
            | Self::DatePart { operand: value, .. }
            | Self::Weekday { operand: value, .. }
            | Self::IsBlank(value)
            | Self::TextFormat { value, .. } => vec![value],
        }
    }
    pub(super) const fn is_reference_operand(&self) -> bool {
        matches!(
            self,
            Self::Reference(_)
                | Self::SameRowReference(_)
                | Self::AnchoredReference(_)
                | Self::AnchoredSameRowReference(_)
                | Self::DeletedReference {}
        )
    }
}
