use super::core_diagnostic;
use crate::{
    ColumnCriterion, ComparisonOperator, Diagnostic, DiagnosticCode, Expression, FieldRef,
    FormulaExpressionType, SemanticSubject,
};

pub(super) fn validate_conditional_operand(
    criterion: &ColumnCriterion,
    owner: &FieldRef,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let valid = match (&criterion.operator, criterion.value.as_deref()) {
        (ComparisonOperator::Equal | ComparisonOperator::NotEqual, None)
        | (_, Some(Expression::Number(_))) => true,
        (ComparisonOperator::Equal, Some(expression)) => {
            matches!(
                expression,
                Expression::Reference(_)
                    | Expression::SameRowReference(_)
                    | Expression::AnchoredReference(_)
                    | Expression::AnchoredSameRowReference(_)
            ) || matches!(
                expression.expression_type(),
                Some(FormulaExpressionType::Number | FormulaExpressionType::Any)
            )
        }
        (_, Some(_) | None) => false,
    };
    if !valid {
        let message = if criterion.value.is_none() {
            "a blank criterion admits only '=' or '<>'"
        } else if criterion.operator == ComparisonOperator::Equal {
            "a conditional criterion value must be a number or a cell reference"
        } else {
            "a relational criterion requires a number literal"
        };
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
            message,
            vec![SemanticSubject::EntityField(owner.clone())],
        ));
    }
}
