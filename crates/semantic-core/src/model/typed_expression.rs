use super::{ComparisonOperator, Expression, FormulaExpressionType, MAX_EXPRESSION_DEPTH};
use FormulaExpressionType::{Any, Boolean, Condition, Date, Number, Text};

fn comparison_type(
    operator: ComparisonOperator,
    left: FormulaExpressionType,
    right: FormulaExpressionType,
    auto: bool,
) -> Option<FormulaExpressionType> {
    let equality = matches!(
        operator,
        ComparisonOperator::Equal | ComparisonOperator::NotEqual
    );
    (auto
        || (left == Any && right != Condition)
        || (right == Any && left != Condition)
        || (left == right && (matches!(left, Number | Date | Boolean) || left == Text && equality)))
        .then_some(Condition)
}

fn branch_type(
    selected: FormulaExpressionType,
    alternative: FormulaExpressionType,
    auto: bool,
) -> Option<FormulaExpressionType> {
    match (selected, alternative) {
        _ if auto => Some(Any),
        (Condition, _) | (_, Condition) => None,
        (Any, _) | (_, Any) => Some(Any),
        (left, right) => (left == right).then_some(left),
    }
}

impl Expression {
    /// A node that explicitly produces Text in a scalar comparison.
    #[must_use]
    pub const fn is_text_comparison_operand(&self) -> bool {
        matches!(self, Self::TextLiteral(_) | Self::TextFormat { .. })
    }

    /// Infer formula types using the caller's snapshot for scalar references.
    #[must_use]
    pub fn expression_type_with_references(
        &self,
        auto: bool,
        reference_type: &impl Fn(&Self) -> FormulaExpressionType,
    ) -> Option<FormulaExpressionType> {
        self.infer_type(auto, reference_type, MAX_EXPRESSION_DEPTH)
    }

    fn infer_type(
        &self,
        auto: bool,
        reference_type: &impl Fn(&Self) -> FormulaExpressionType,
        depth: usize,
    ) -> Option<FormulaExpressionType> {
        let remaining = depth.checked_sub(1)?;
        let infer = |operand: &Self| operand.infer_type(auto, reference_type, remaining);
        let valid_condition = |operand: &Self| {
            infer(operand).is_some_and(|kind| auto || matches!(kind, Condition | Boolean | Any))
        };
        match self {
            Self::Reference(_)
            | Self::SameRowReference(_)
            | Self::AnchoredReference(_)
            | Self::AnchoredSameRowReference(_) => Some(reference_type(self)),
            Self::DeletedReference {} => Some(Any),
            Self::TextLiteral(_) => Some(Text),
            Self::TextFormat { value, .. } => infer(value)
                .filter(|kind| auto || matches!(kind, Number | Date | Any))
                .map(|_| Text),
            Self::DateConstructor(arguments) => arguments
                .iter()
                .all(|argument| {
                    infer(argument).is_some_and(|kind| auto || matches!(kind, Number | Any))
                })
                .then_some(Date),
            Self::If {
                condition,
                then_value,
                else_value,
            } => valid_condition(condition)
                .then(|| branch_type(infer(then_value)?, infer(else_value)?, auto))
                .flatten(),
            Self::Compare {
                operator,
                left,
                right,
            } => comparison_type(*operator, infer(left)?, infer(right)?, auto),
            _ => self.operator_type(auto, infer, valid_condition),
        }
    }

    fn operator_type(
        &self,
        auto: bool,
        infer: impl Fn(&Self) -> Option<FormulaExpressionType>,
        valid_condition: impl Fn(&Self) -> bool,
    ) -> Option<FormulaExpressionType> {
        let numeric = |operand: &Self| numeric_operand(operand, auto, &infer);
        match self {
            Self::And(arguments) | Self::Or(arguments) => (!arguments.is_empty()
                && arguments.iter().all(valid_condition))
            .then_some(Condition),
            Self::Not(value) => valid_condition(value).then_some(Condition),
            Self::Add { left, right } | Self::Subtract { left, right } => offset_type(
                infer(left)?,
                infer(right)?,
                matches!(self, Self::Subtract { .. }),
                auto,
            ),
            Self::Multiply { left, right }
            | Self::Divide { left, right }
            | Self::Minimum { left, right }
            | Self::Maximum { left, right } => (numeric(left) && numeric(right)).then_some(Number),
            Self::IfError { value, fallback } => {
                fallback_type(infer(value)?, infer(fallback)?, auto)
            }
            Self::Abs(value) => numeric(value).then_some(Number),
            Self::Round { value, digits }
            | Self::RoundUp { value, digits }
            | Self::RoundDown { value, digits } => {
                (*digits <= 10 && numeric(value)).then_some(Number)
            }
            _ => self.cell_operation_type(numeric),
        }
    }

    fn cell_operation_type(
        &self,
        numeric: impl Fn(&Self) -> bool,
    ) -> Option<FormulaExpressionType> {
        match self {
            Self::RangeAggregate { function, .. } => Some(range_aggregate_type(*function)),
            Self::Number(_) | Self::ColumnTotal(_) | Self::ColumnAggregate { .. } => Some(Number),
            Self::Lookup {
                key,
                if_missing,
                rows,
                ..
            } => {
                lookup_returns_number(key, if_missing.as_deref(), *rows, numeric).then_some(Number)
            }
            Self::ColumnConditional { criteria, .. } => criteria
                .iter()
                .all(|criterion| criterion.value.as_deref().is_none_or(&numeric))
                .then_some(Number),
            Self::IsBlank(value) => value.is_reference_operand().then_some(Condition),
            Self::DatePart { operand, .. } => operand.is_reference_operand().then_some(Number),
            Self::Weekday {
                operand,
                return_type,
            } => {
                ((1..=3).contains(return_type) && operand.is_reference_operand()).then_some(Number)
            }
            Self::Days { end, start } => {
                (end.is_reference_operand() && start.is_reference_operand()).then_some(Number)
            }
            _ => unreachable!("cell operation node"),
        }
    }
}

fn range_aggregate_type(function: super::RangeAggregateFunction) -> FormulaExpressionType {
    match function {
        super::RangeAggregateFunction::Min | super::RangeAggregateFunction::Max => Any,
        _ => Number,
    }
}

fn numeric_operand(
    operand: &Expression,
    auto: bool,
    infer: impl Fn(&Expression) -> Option<FormulaExpressionType>,
) -> bool {
    // Reference validation still checks the legacy numeric target contract.
    operand.is_reference_operand()
        || infer(operand).is_some_and(|kind| auto || matches!(kind, Number | Any))
}

fn fallback_type(
    value: FormulaExpressionType,
    fallback: FormulaExpressionType,
    auto: bool,
) -> Option<FormulaExpressionType> {
    match (value, fallback) {
        _ if auto => Some(Any),
        (Condition, _) | (_, Condition) => None,
        (left, right) if left == right => Some(left),
        _ => Some(Any),
    }
}

fn offset_type(
    left: FormulaExpressionType,
    right: FormulaExpressionType,
    subtract: bool,
    auto: bool,
) -> Option<FormulaExpressionType> {
    match (left, right) {
        _ if auto => Some(Any),
        (Number, Number) => Some(Number),
        (Date, Date) if subtract => Some(Number),
        (Date, Number) => Some(Date),
        (Number, Date) if !subtract => Some(Date),
        (Any, _) | (_, Any) => Some(Any),
        _ => None,
    }
}

fn lookup_returns_number(
    key: &super::Expression,
    fallback: Option<&super::Expression>,
    rows: Option<(u32, u32)>,
    numeric: impl Fn(&super::Expression) -> bool,
) -> bool {
    rows.is_none_or(|(first, last)| crate::valid_row_span(first, last))
        && numeric(key)
        && fallback.is_none_or(numeric)
}
