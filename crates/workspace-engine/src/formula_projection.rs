use tachiko_formula_engine::{project_expression, project_expression_with_index};
use tachiko_semantic_core::{AddressIndex, Document, Expression, FieldRef};

use super::WorkspaceError;

pub(super) fn indexed(
    document: &Document,
    index: &AddressIndex,
    field: FieldRef,
    expression: &Expression,
) -> Result<(), WorkspaceError> {
    project_expression_with_index(document, index, &field, expression)
        .map_err(|source| WorkspaceError::FormulaProjection { field, source })?;
    Ok(())
}

pub(super) fn unindexed(
    document: &Document,
    field: FieldRef,
    expression: &Expression,
) -> Result<(), WorkspaceError> {
    project_expression(document, &field, expression)
        .map_err(|source| WorkspaceError::FormulaProjection { field, source })?;
    Ok(())
}

pub(super) fn primary_failure_diagnostic(
    document: &Document,
    formula: &FieldRef,
    failure: &super::CalculationFailure,
    path: String,
    blockers: &super::FormulaPrerequisiteBlockers,
) -> Option<super::Diagnostic> {
    use super::{
        CalculationFailure, DiagnosticFact, SemanticSubject, diagnostic_codes, formula_diagnostic,
    };
    let subject = SemanticSubject::EntityField(formula.clone());
    let diagnostic = match failure {
        CalculationFailure::TypeMismatch => formula_diagnostic(
            diagnostic_codes::FORMULA_TYPE_MISMATCH,
            vec![subject],
            path,
            "formula has incompatible Number and condition types".to_owned(),
        ),
        CalculationFailure::InvalidExpression { error } => formula_diagnostic(
            diagnostic_codes::FORMULA_STRUCTURAL,
            vec![subject],
            path,
            format!("formula '{formula}' violates the bound expression contract"),
        )
        .with_fact(DiagnosticFact::new("limit", complexity_limit(*error))),
        CalculationFailure::InvalidReferences { targets } => {
            return super::project_invalid_reference_diagnostic(
                document, formula, path, targets, blockers,
            );
        }
        CalculationFailure::InvalidColumn { columns } => {
            super::invalid_column_diagnostic(formula, path, columns)
        }
        CalculationFailure::Cycle { members } => formula_diagnostic(
            diagnostic_codes::FORMULA_CYCLE,
            members
                .iter()
                .cloned()
                .map(SemanticSubject::EntityField)
                .collect(),
            path,
            format!("formula dependency cycle contains {} values", members.len()),
        ),
        CalculationFailure::FailedDependencies { .. } => {
            unreachable!("failed dependencies are projected after primary failures")
        }
        local => local_failure_diagnostic(local, formula, subject, path),
    };
    Some(diagnostic)
}

fn complexity_limit(error: super::ExpressionComplexityError) -> &'static str {
    use super::ExpressionComplexityError;
    match error {
        ExpressionComplexityError::NodeLimit => "node_limit",
        ExpressionComplexityError::DepthLimit => "depth_limit",
        ExpressionComplexityError::CanonicalLengthLimit => "canonical_length_limit",
    }
}

pub(super) fn local_failure_diagnostic(
    failure: &super::CalculationFailure,
    formula: &super::FieldRef,
    subject: super::SemanticSubject,
    path: String,
) -> super::Diagnostic {
    use super::{CalculationFailure, diagnostic_codes, formula_diagnostic};
    let (code, message) = match failure {
        CalculationFailure::DeletedReference => (
            diagnostic_codes::FORMULA_INVALID_REFERENCES,
            "reads a deleted reference",
        ),
        CalculationFailure::LookupMissingKey => (
            diagnostic_codes::FORMULA_LOOKUP_MISSING_KEY,
            "has no matching lookup key",
        ),
        CalculationFailure::EmptyAggregate => (
            diagnostic_codes::FORMULA_AGGREGATE_EMPTY,
            "reads an empty aggregate",
        ),
        CalculationFailure::DivisionByZero => (
            diagnostic_codes::FORMULA_DIVISION_BY_ZERO,
            "divided by zero",
        ),
        CalculationFailure::NonFiniteResult => (
            diagnostic_codes::FORMULA_NON_FINITE_RESULT,
            "produced a non-finite result",
        ),

        _ => unreachable!("structural and dependency failures are projected separately"),
    };
    formula_diagnostic(
        code,
        vec![subject],
        path,
        format!("formula '{formula}' {message}"),
    )
}

pub(super) fn drop_expression_iteratively(expression: Expression) {
    let mut stack = vec![expression];
    while let Some(expression) = stack.pop() {
        match expression {
            Expression::Add { left, right }
            | Expression::Subtract { left, right }
            | Expression::Multiply { left, right }
            | Expression::Divide { left, right }
            | Expression::Minimum { left, right }
            | Expression::Maximum { left, right }
            | Expression::Compare { left, right, .. }
            | Expression::Days {
                end: left,
                start: right,
            }
            | Expression::IfError {
                value: left,
                fallback: right,
            } => stack.extend([*right, *left]),
            Expression::If {
                condition,
                then_value,
                else_value,
            } => stack.extend([*else_value, *then_value, *condition]),
            Expression::And(arguments) | Expression::Or(arguments) => stack.extend(arguments),
            Expression::DateConstructor(arguments) => stack.extend(*arguments),
            Expression::Not(value)
            | Expression::Abs(value)
            | Expression::Round { value, .. }
            | Expression::RoundUp { value, .. }
            | Expression::RoundDown { value, .. }
            | Expression::DatePart { operand: value, .. }
            | Expression::Weekday { operand: value, .. }
            | Expression::IsBlank(value)
            | Expression::TextFormat { value, .. } => stack.push(*value),
            Expression::Lookup {
                key, if_missing, ..
            } => stack.extend(std::iter::once(*key).chain(if_missing.map(|value| *value))),
            Expression::ColumnConditional { criteria, .. } => {
                stack.extend(
                    criteria
                        .into_iter()
                        .filter_map(|criterion| criterion.value.map(|expression| *expression)),
                );
            }
            Expression::Number(_)
            | Expression::TextLiteral(_)
            | Expression::DeletedReference {}
            | Expression::Reference(_)
            | Expression::SameRowReference(_)
            | Expression::AnchoredReference(_)
            | Expression::AnchoredSameRowReference(_)
            | Expression::ColumnTotal(_)
            | Expression::ColumnAggregate { .. }
            | Expression::RangeAggregate { .. } => {}
        }
    }
}
