use tachiko_workspace_engine::{
    EntityId, FieldId, SchemaId, analysis_operations::AnalysisDefinition,
};

use super::{AnalysisQueryInput, CommandError, parse_analysis_predicate, parse_analysis_result};

pub(super) fn parse_definition(
    input: AnalysisQueryInput<'_>,
) -> Result<AnalysisDefinition, CommandError> {
    let schema = SchemaId::from(parse_analysis_id("schema", input.schema)?);
    let narrowing = if input.entities.is_empty() {
        None
    } else {
        Some(
            input
                .entities
                .iter()
                .map(|entity| parse_analysis_id("entity", entity).map(EntityId::from))
                .collect::<Result<Vec<_>, _>>()?,
        )
    };
    let predicates = input
        .predicates
        .iter()
        .map(|predicate| parse_analysis_predicate(predicate))
        .collect::<Result<Vec<_>, _>>()?;
    let group_by = input
        .group_by
        .map(|field| parse_analysis_id("group-by", field).map(FieldId::from))
        .transpose()?;
    let results = input
        .results
        .iter()
        .map(|result| parse_analysis_result(result))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(AnalysisDefinition::new(
        schema, narrowing, predicates, group_by, results,
    ))
}

fn parse_analysis_id(kind: &'static str, value: &str) -> Result<String, CommandError> {
    if value.is_empty() {
        return Err(CommandError::InvalidAnalysisSyntax {
            kind,
            value: value.to_owned(),
            expected: "a non-empty stable ID",
        });
    }
    Ok(value.to_owned())
}
