use super::{
    BinaryArgumentsV2, COLUMN_TOTAL_REFUSAL, CONDITIONAL_EXPRESSION_REFUSAL, Expression,
    ExpressionV2, FieldRefV2, FormatError, LOOKUP_EXPRESSION_REFUSAL, NumberV2,
    SAME_ROW_REFERENCE_REFUSAL, invalid_representation,
};

impl ExpressionV2 {
    pub(super) fn from_semantic(expression: &Expression) -> Result<Self, FormatError> {
        Ok(match expression {
            Expression::Number(number) => Self::Number(NumberV2(number.get())),
            Expression::Reference(target) => Self::Reference(FieldRefV2::from_semantic(target)),
            Expression::SameRowReference(_)
            | Expression::AnchoredReference(_)
            | Expression::AnchoredSameRowReference(_) => {
                return invalid_representation(SAME_ROW_REFERENCE_REFUSAL.to_owned());
            }
            Expression::Compare { .. }
            | Expression::If { .. }
            | Expression::And(_)
            | Expression::Or(_)
            | Expression::Not(_)
            | Expression::Round { .. }
            | Expression::IfError { .. }
            | Expression::Abs(_)
            | Expression::RoundUp { .. }
            | Expression::RoundDown { .. }
            | Expression::DatePart { .. }
            | Expression::Weekday { .. }
            | Expression::Days { .. }
            | Expression::IsBlank(_) => {
                return invalid_representation(CONDITIONAL_EXPRESSION_REFUSAL.to_owned());
            }
            Expression::Lookup { .. }
            | Expression::ColumnConditional { .. }
            | Expression::TextLiteral(_)
            | Expression::TextFormat { .. }
            | Expression::DateConstructor(_)
            | Expression::RangeAggregate { .. }
            | Expression::DeletedReference {} => {
                return invalid_representation(LOOKUP_EXPRESSION_REFUSAL.to_owned());
            }
            Expression::ColumnTotal(_) | Expression::ColumnAggregate { .. } => {
                return invalid_representation(COLUMN_TOTAL_REFUSAL.to_owned());
            }
            Expression::Add { left, right } => {
                Self::Add(BinaryArgumentsV2::from_semantic(left, right)?)
            }
            Expression::Subtract { left, right } => {
                Self::Subtract(BinaryArgumentsV2::from_semantic(left, right)?)
            }
            Expression::Multiply { left, right } => {
                Self::Multiply(BinaryArgumentsV2::from_semantic(left, right)?)
            }
            Expression::Divide { left, right } => {
                Self::Divide(BinaryArgumentsV2::from_semantic(left, right)?)
            }
            Expression::Minimum { left, right } => {
                Self::Minimum(BinaryArgumentsV2::from_semantic(left, right)?)
            }
            Expression::Maximum { left, right } => {
                Self::Maximum(BinaryArgumentsV2::from_semantic(left, right)?)
            }
        })
    }
}
