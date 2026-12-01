use super::{AnalyzeCommands, EntityCommands, FormulaCommands, RoProjectCommands, commands};
use commands::{AnalysisQueryInput, CommandError};

pub(super) fn analyze(command: AnalyzeCommands) -> Result<String, CommandError> {
    match command {
        AnalyzeCommands::Document { path, source_state } => {
            commands::analyze_document(&path, source_state)
        }
        AnalyzeCommands::Field {
            path,
            field,
            source_state,
        } => commands::analyze_field(&path, &field, source_state),
        AnalyzeCommands::Changes {
            before,
            after,
            before_state,
            after_state,
        } => commands::analyze_changes(&before, &after, before_state, after_state),
        AnalyzeCommands::Validation { path, source_state } => {
            commands::analyze_validation(&path, source_state)
        }
        AnalyzeCommands::Query {
            path,
            schema,
            schema_flag,
            entities,
            predicates,
            group_by,
            results,
            compare,
        } => {
            let schema = schema_flag
                .as_deref()
                .or(schema.as_deref())
                .ok_or_else(|| CommandError::InvalidAnalysisSyntax {
                    kind: "schema",
                    value: String::new(),
                    expected: "a stable schema ID",
                })?;
            let input = AnalysisQueryInput {
                schema,
                entities: &entities,
                predicates: &predicates,
                group_by: group_by.as_deref(),
                results: &results,
            };
            commands::analyze_query(&path, input, compare.as_deref())
        }
    }
}

pub(super) fn roproj(command: RoProjectCommands) -> Result<String, CommandError> {
    match command {
        RoProjectCommands::Materialize { input, output } => {
            commands::materialize_roproject(&input, &output)
        }
        RoProjectCommands::Validate { path } => commands::validate_roproject(&path),
        RoProjectCommands::Canonicalize { input, output } => {
            commands::canonicalize_roproject(&input, &output)
        }
        RoProjectCommands::Pack { input, output } => commands::pack_roproject(&input, &output),
        RoProjectCommands::Unpack { input, output } => commands::unpack_roproject(&input, &output),
        RoProjectCommands::ComparePackage { package, tracked } => {
            commands::compare_roproject_package(&package, &tracked)
        }
    }
}

pub(super) fn entity(command: EntityCommands) -> Result<String, CommandError> {
    match command {
        EntityCommands::Duplicate {
            input,
            source,
            target,
            output,
        } => commands::duplicate_entity_document(&input, &source, &target, &output),
        EntityCommands::Rename {
            input,
            source,
            target,
            output,
        } => commands::rename_entity_document(&input, &source, &target, &output),
        EntityCommands::Remove {
            input,
            entity,
            output,
        } => commands::remove_entity_document(&input, &entity, &output),
    }
}

pub(super) fn formula(command: FormulaCommands) -> Result<String, CommandError> {
    match command {
        FormulaCommands::Inspect { path, field } => commands::inspect_formula(&path, &field),
        FormulaCommands::Scenario {
            path,
            overrides,
            targets,
        } => commands::run_formula_scenario(&path, &overrides, &targets),
        FormulaCommands::Set {
            input,
            field,
            expression,
            output,
        } => commands::set_formula_document(&input, &field, &expression, &output),
    }
}
