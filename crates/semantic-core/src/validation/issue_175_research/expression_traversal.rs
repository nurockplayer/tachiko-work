use super::{Diagnostic, Expression, FormulaValidationContext};

pub(super) fn validate_special_operands<'a>(
    context @ FormulaValidationContext {
        document,
        owner,
        path,
    }: FormulaValidationContext<'_>,
    node: &'a Expression,
    pending: &mut Vec<(&'a Expression, bool)>,
    diagnostics: &mut Vec<Diagnostic>,
) -> bool {
    match node {
        Expression::Lookup {
            key,
            key_column,
            result_column,
            if_missing,
            ..
        } => {
            super::super::validate_lookup(
                document,
                owner,
                (key, key_column, result_column),
                path,
                diagnostics,
            );
            pending.push((key, !is_bare_reference(key)));
            pending.extend(if_missing.as_deref().map(|value| (value, true)));
        }
        Expression::ColumnConditional {
            aggregate,
            criteria,
        } => {
            super::super::validate_column_conditional(context, aggregate, criteria, diagnostics);
            for criterion in criteria {
                if let Some(expression) = &criterion.value {
                    pending.push((expression, !is_bare_reference(expression)));
                }
            }
        }
        Expression::DatePart { operand, .. } | Expression::Weekday { operand, .. } => {
            super::super::validate_date_operand(document, owner, operand, path, diagnostics);
            pending.push((operand, false));
        }
        Expression::Days { end, start } => {
            super::super::validate_date_operand(document, owner, end, path, diagnostics);
            super::super::validate_date_operand(document, owner, start, path, diagnostics);
            pending.push((end, false));
            pending.push((start, false));
        }
        _ => return false,
    }
    true
}

fn is_bare_reference(expression: &Expression) -> bool {
    matches!(
        expression,
        Expression::Reference(_)
            | Expression::SameRowReference(_)
            | Expression::AnchoredReference(_)
            | Expression::AnchoredSameRowReference(_)
    )
}
