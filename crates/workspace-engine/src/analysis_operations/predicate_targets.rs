use crate::{FieldType, Schema};

use super::{
    AnalysisFailure, AnalysisFieldRole, AnalysisPredicate, AnalysisPredicateOperator,
    PredicateOperand,
};

pub(super) fn validate(
    schema: &Schema,
    predicates: &[AnalysisPredicate],
) -> Result<(), AnalysisFailure> {
    for predicate in predicates {
        let Some(field) = schema.fields.get(&predicate.field) else {
            return Err(AnalysisFailure::UnresolvedField {
                role: AnalysisFieldRole::Predicate,
                field: predicate.field.clone(),
            });
        };
        if !predicate_is_typed(field.field_type.clone(), predicate) {
            return Err(AnalysisFailure::InvalidPredicateType {
                field: predicate.field.clone(),
                declared: field.field_type.clone(),
            });
        }
    }
    Ok(())
}

fn predicate_is_typed(field_type: FieldType, predicate: &AnalysisPredicate) -> bool {
    let operand_matches = matches!(
        (field_type, &predicate.operand),
        (FieldType::Number, PredicateOperand::Number(_))
            | (FieldType::Text, PredicateOperand::Text(_))
            | (FieldType::Boolean, PredicateOperand::Boolean(_))
            | (FieldType::Date, PredicateOperand::Date(_))
            | (FieldType::Reference { .. }, PredicateOperand::Reference(_))
    );
    operand_matches
        && (matches!(
            predicate.operator,
            AnalysisPredicateOperator::Equal | AnalysisPredicateOperator::NotEqual
        ) || matches!(
            predicate.operand,
            PredicateOperand::Number(_) | PredicateOperand::Date(_)
        ))
}
