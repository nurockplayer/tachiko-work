mod conditional_operand;
mod constraint_declaration;
mod document_pass;
mod formula_columns;
use formula_columns::{validate_column_operand, validate_formula_column};
#[cfg(feature = "issue-175-research")]
mod issue_175_research;
mod lookup;
mod numeric_target;
mod present_entity_field;
mod reference_diagnostic;
mod schema_fields;
mod stored_value;
use conditional_operand::validate_conditional_operand;
use constraint_declaration::constraint_declaration_is_invalid;
use document_pass::{validate_document_internal, validate_human_key, validate_stable_id};
use lookup::validate_lookup;
use numeric_target::numeric_target_mismatch;
use present_entity_field::{EntityFieldValidation, validate_present_entity_field};

use std::collections::{BTreeMap, BTreeSet};

use crate::{
    ColumnRef, ConditionalAggregate, Diagnostic, DiagnosticCode, DiagnosticFact,
    DiagnosticProvider, DiagnosticSeverity, Document, Expression, FieldConstraint, FieldRef,
    FieldType, MAX_CONDITIONAL_CRITERIA, Number, Schema, SemanticSubject, Value,
};

const CORE_PROVIDER: DiagnosticProvider = DiagnosticProvider::new("tachiko.semantic-core");

impl DiagnosticCode {
    pub const EMPTY_STABLE_ID: Self = Self::new("core.empty_stable_id");
    pub const EMPTY_KEY: Self = Self::new("core.empty_key");
    pub const INVALID_FIELD_ORDER: Self = Self::new("core.invalid_field_order");
    pub const INVALID_KEY: Self = Self::new("core.invalid_key");
    pub const DUPLICATE_KEY: Self = Self::new("core.duplicate_key");
    pub const EMPTY_TITLE: Self = Self::new("core.empty_title");
    pub const EMPTY_DISPLAY_NAME: Self = Self::new("core.empty_display_name");
    pub const DISPLAY_NAME_TOO_LONG: Self = Self::new("core.display_name_too_long");
    pub const FORBIDDEN_DISPLAY_NAME_SCALAR: Self = Self::new("core.forbidden_display_name_scalar");
    pub const UNTRIMMED_DISPLAY_NAME: Self = Self::new("core.untrimmed_display_name");
    pub const DUPLICATE_DISPLAY_NAME: Self = Self::new("core.duplicate_display_name");
    pub const KEY_MISMATCH: Self = Self::new("core.key_mismatch");
    pub const MISSING_SCHEMA: Self = Self::new("core.missing_schema");
    pub const MISSING_REQUIRED_FIELD: Self = Self::new("core.missing_required_field");
    pub const UNEXPECTED_FIELD: Self = Self::new("core.unexpected_field");
    pub const TYPE_MISMATCH: Self = Self::new("core.type_mismatch");
    pub const MISSING_REFERENCE: Self = Self::new("core.missing_reference");
    pub const REFERENCE_TYPE_MISMATCH: Self = Self::new("core.reference_type_mismatch");
    pub const MISSING_FORMULA_REFERENCE: Self = Self::new("core.missing_formula_reference");
    pub const FORMULA_REFERENCE_TYPE_MISMATCH: Self =
        Self::new("core.formula_reference_type_mismatch");
    pub const FIELD_CONSTRAINT_DECLARATION: Self = Self::new("core.field_constraint_declaration");
    pub const FIELD_VALUE_CONSTRAINT_MISMATCH: Self =
        Self::new("core.field_value_constraint_mismatch");
}

/// Return whether a human-facing semantic key follows the authoring grammar.
///
/// Keys are non-empty lowercase ASCII paths. The first character must be a
/// letter or digit; subsequent characters may also contain `_` and `-`.
#[must_use]
pub fn is_valid_identifier(identifier: &str) -> bool {
    let mut characters = identifier.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first.is_ascii_digit())
        && characters.all(|character| {
            character.is_ascii_lowercase()
                || character.is_ascii_digit()
                || matches!(character, '_' | '-')
        })
}

fn core_diagnostic(
    path: impl Into<String>,
    code: DiagnosticCode,
    message: impl Into<String>,
    subjects: Vec<SemanticSubject>,
) -> Diagnostic {
    Diagnostic::new(code, DiagnosticSeverity::Error, subjects, CORE_PROVIDER)
        .with_presentation(path, message)
}

fn key_mismatch_diagnostic(
    path: impl Into<String>,
    message: impl Into<String>,
    subjects: Vec<SemanticSubject>,
    store_id: &str,
    declared_id: &str,
) -> Diagnostic {
    core_diagnostic(path, DiagnosticCode::KEY_MISMATCH, message, subjects)
        .with_fact(DiagnosticFact::new("store_id", store_id))
        .with_fact(DiagnosticFact::new("declared_id", declared_id))
}

#[must_use]
pub fn validate_document(document: &Document) -> Vec<Diagnostic> {
    validate_document_internal(document, true)
}

/// Validate rules owned by semantic-core without duplicating formula-engine's
/// authoritative formula-reference and calculation oracle.
///
/// The legacy [`validate_document`] entry point retains formula reference
/// compatibility for storage and other low-level consumers.
#[must_use]
pub fn validate_document_core(document: &Document) -> Vec<Diagnostic> {
    validate_document_internal(document, false)
}

/// Borrow calculated values without requiring a particular storage representation.
pub trait FormulaValueLookup {
    fn formula_value(&self, field: &FieldRef) -> Option<&Number>;

    fn formula_text(&self, _field: &FieldRef) -> Option<&str> {
        None
    }
}

impl FormulaValueLookup for BTreeMap<FieldRef, Number> {
    fn formula_value(&self, field: &FieldRef) -> Option<&Number> {
        self.get(field)
    }
}

/// Validate formula values against durable constraints after a complete
/// calculation has supplied their final values.
#[must_use]
pub fn validate_complete_formula_constraints(
    document: &Document,
    values: &impl FormulaValueLookup,
) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for (entity_id, entity) in &document.entities {
        let Some(schema) = document.schemas.get(&entity.schema) else {
            continue;
        };
        for (field_id, value) in &entity.fields {
            let (Some(definition), Value::Formula(_)) = (schema.fields.get(field_id), value) else {
                continue;
            };
            let field = FieldRef::new(entity_id.clone(), field_id.clone());
            if let Some(diagnostic) =
                formula_value_constraint_diagnostic(&field, definition, values)
            {
                diagnostics.push(diagnostic);
            }
        }
    }
    diagnostics.sort();
    diagnostics
}

/// Validate one formula field's calculated value against its durable
/// constraint, exactly as [`validate_complete_formula_constraints`] does for it.
///
/// The other formula fields' constraints are independent, so a caller that
/// knows only this field's calculated value can change gets the same
/// diagnostics for it as the whole-document pass.
#[must_use]
pub fn validate_formula_value_constraint(
    document: &Document,
    field: &FieldRef,
    values: &impl FormulaValueLookup,
) -> Vec<Diagnostic> {
    let Some(entity) = document.entities.get(&field.entity) else {
        return Vec::new();
    };
    let Some(schema) = document.schemas.get(&entity.schema) else {
        return Vec::new();
    };
    let Some(Value::Formula(_)) = entity.fields.get(&field.field) else {
        return Vec::new();
    };
    let Some(definition) = schema.fields.get(&field.field) else {
        return Vec::new();
    };
    formula_value_constraint_diagnostic(field, definition, values)
        .into_iter()
        .collect()
}

fn formula_value_constraint_diagnostic(
    field: &FieldRef,
    definition: &crate::FieldDefinition,
    values: &impl FormulaValueLookup,
) -> Option<Diagnostic> {
    let violates = match &definition.constraint {
        FieldConstraint::None => false,
        FieldConstraint::NumberInclusiveRange { min, max } => values
            .formula_value(field)
            .is_some_and(|value| value < min || value > max),
        FieldConstraint::TextLiteralSet { values: allowed } => values
            .formula_text(field)
            .is_some_and(|value| !allowed.iter().any(|entry| entry == value)),
    };
    violates.then(|| {
        core_diagnostic(
            format!("entities.{}.fields.{}", field.entity, field.field),
            DiagnosticCode::FIELD_VALUE_CONSTRAINT_MISMATCH,
            "calculated field value does not satisfy its declared constraint",
            vec![SemanticSubject::EntityField(field.clone())],
        )
    })
}

/// Validate one entity field with the rules [`validate_document_core`] applies
/// to that field alone.
///
/// A present value gets its declared type, stored value constraint, reference
/// target and declaration checked; an absent field gets the required-presence
/// check. The result is exactly the diagnostics whole-document validation
/// raises about this field, so a caller that knows only this field changed can
/// stand in for the whole-document pass when the result is empty.
#[must_use]
pub fn validate_entity_field_core(document: &Document, field: &FieldRef) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let Some(entity) = document.entities.get(&field.entity) else {
        return diagnostics;
    };
    let Some(schema) = document.schemas.get(&entity.schema) else {
        return diagnostics;
    };
    match entity.fields.get(&field.field) {
        Some(value) => validate_present_entity_field(
            EntityFieldValidation {
                document,
                schema,
                entity_id: &field.entity,
            },
            &field.field,
            value,
            false,
            &mut diagnostics,
        ),
        None => {
            if let Some(definition) = schema.fields.get(&field.field) {
                if definition.required {
                    diagnostics.push(missing_required_field_diagnostic(
                        &field.entity,
                        &field.field,
                        definition,
                    ));
                }
            }
        }
    }
    diagnostics
}

/// Run the accepted semantic validator with a research-only cancellation poll.
///
/// This Issue #175 probe is compiled only for the research feature. Ordinary
/// validation continues through the production document pass.
#[cfg(feature = "issue-175-research")]
#[must_use]
pub fn validate_document_cancellable(
    document: &Document,
    cancelled: impl FnMut() -> bool,
) -> Option<Vec<Diagnostic>> {
    issue_175_research::validate_document_cancellable(document, cancelled)
}

fn missing_required_field_diagnostic(
    entity_id: &crate::EntityId,
    field: &crate::FieldId,
    definition: &crate::FieldDefinition,
) -> Diagnostic {
    core_diagnostic(
        format!("entities.{entity_id}.fields.{field}"),
        DiagnosticCode::MISSING_REQUIRED_FIELD,
        format!("required field '{}' is missing", definition.key),
        vec![SemanticSubject::EntityField(FieldRef::new(
            entity_id.clone(),
            field.clone(),
        ))],
    )
}

fn validate_field_constraint(
    definition: &crate::FieldDefinition,
    field_path: &str,
    subject: SemanticSubject,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if definition.field_type == FieldType::Auto && definition.required {
        diagnostics.push(core_diagnostic(
            format!("{field_path}.required"),
            DiagnosticCode::new("core.auto_field_required"),
            "Auto fields must be optional",
            vec![subject.clone()],
        ));
    }
    if let Some(format) = &definition.number_format {
        if let Err(error) = format.validate_for(&definition.field_type) {
            diagnostics.push(core_diagnostic(
                format!("{field_path}.number_format"),
                DiagnosticCode::new("core.field_number_format_declaration"),
                error.to_string(),
                vec![subject.clone()],
            ));
        }
    }
    if definition.date_format.is_some() && definition.field_type != FieldType::Date {
        diagnostics.push(core_diagnostic(
            format!("{field_path}.date_format"),
            DiagnosticCode::new("core.field_date_format_declaration"),
            "date format requires a Date field".to_owned(),
            vec![subject.clone()],
        ));
    }
    if constraint_declaration_is_invalid(&definition.field_type, &definition.constraint) {
        diagnostics.push(core_diagnostic(
            format!("{field_path}.constraint"),
            DiagnosticCode::FIELD_CONSTRAINT_DECLARATION,
            "field constraint is invalid for its declared field type",
            vec![subject],
        ));
    }
}

fn validate_field_order(schema: &Schema, schema_path: &str, diagnostics: &mut Vec<Diagnostic>) {
    let Some(order) = &schema.field_order else {
        return;
    };
    let mut seen = BTreeSet::new();
    let is_permutation = order.len() == schema.fields.len()
        && order
            .iter()
            .all(|id| schema.fields.contains_key(id) && seen.insert(id));
    if !is_permutation {
        diagnostics.push(core_diagnostic(
            format!("{schema_path}.field_order"),
            DiagnosticCode::INVALID_FIELD_ORDER,
            "field order must name every schema field exactly once".to_owned(),
            vec![SemanticSubject::Schema(schema.id.clone())],
        ));
    }
}

fn validate_stored_value_constraint(
    constraint: &FieldConstraint,
    value: &Value,
    context: impl FnOnce() -> (FieldRef, String),
    diagnostics: &mut Vec<Diagnostic>,
) {
    let violates_constraint = match (constraint, value) {
        (FieldConstraint::TextLiteralSet { values }, Value::Text(value)) => {
            !values.iter().any(|allowed| allowed == value)
        }
        (FieldConstraint::NumberInclusiveRange { min, max }, Value::Number(value)) => {
            value < min || value > max
        }
        _ => false,
    };
    if violates_constraint {
        let (field, path) = context();
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::FIELD_VALUE_CONSTRAINT_MISMATCH,
            "stored field value does not satisfy its declared constraint",
            vec![SemanticSubject::EntityField(field)],
        ));
    }
}

#[derive(Clone, Copy)]
struct FormulaValidationContext<'a> {
    document: &'a Document,
    owner: &'a FieldRef,
    path: &'a str,
}

fn validate_expression(
    document: &Document,
    owner: &FieldRef,
    expression: &Expression,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let context = FormulaValidationContext {
        document,
        owner,
        path,
    };
    for (reference, numeric) in expression.reference_uses(owner) {
        validate_formula_reference(context, &reference, numeric, diagnostics);
    }
    let mut pending = vec![expression];
    while let Some(node) = pending.pop() {
        match node {
            Expression::ColumnTotal(_)
            | Expression::ColumnAggregate { .. }
            | Expression::RangeAggregate { .. } => {
                validate_column_operand(document, owner, node, path, diagnostics);
            }
            Expression::DatePart { operand, .. } | Expression::Weekday { operand, .. } => {
                validate_date_operand(document, owner, operand, path, diagnostics);
            }
            Expression::Days { end, start } => {
                validate_date_operand(document, owner, end, path, diagnostics);
                validate_date_operand(document, owner, start, path, diagnostics);
            }
            Expression::Lookup {
                key,
                key_column,
                result_column,
                ..
            } => {
                validate_lookup(
                    document,
                    owner,
                    (key, key_column, result_column),
                    path,
                    diagnostics,
                );
            }
            Expression::ColumnConditional {
                aggregate,
                criteria,
            } => {
                validate_column_conditional(context, aggregate, criteria, diagnostics);
            }
            _ => {}
        }
        pending.extend(node.children());
    }
}

fn validate_column_conditional(
    context: FormulaValidationContext<'_>,
    aggregate: &ConditionalAggregate,
    criteria: &[crate::ColumnCriterion],
    diagnostics: &mut Vec<Diagnostic>,
) {
    let FormulaValidationContext {
        document,
        owner,
        path,
    } = context;
    let mut schemas = std::collections::BTreeSet::new();
    match aggregate {
        ConditionalAggregate::Sum(column) | ConditionalAggregate::Average(column) => {
            validate_formula_column(document, owner, column, path, diagnostics);
            schemas.insert(&column.schema);
        }
        ConditionalAggregate::Count => {}
    }
    if criteria.is_empty() {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
            "a conditional aggregate requires at least one criterion",
            vec![SemanticSubject::EntityField(owner.clone())],
        ));
    }
    if criteria.len() > MAX_CONDITIONAL_CRITERIA {
        diagnostics.push(core_diagnostic(
            path,
            DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
            format!(
                "a conditional aggregate admits at most {MAX_CONDITIONAL_CRITERIA} criteria, found {}",
                criteria.len()
            ),
            vec![SemanticSubject::EntityField(owner.clone())],
        ));
    }
    for criterion in criteria {
        validate_formula_scalar_column(document, owner, &criterion.column, path, diagnostics);
        schemas.insert(&criterion.column.schema);
        validate_conditional_operand(criterion, owner, path, diagnostics);
    }
    if schemas.len() > 1 {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
                "conditional aggregate columns must all belong to one schema",
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_fact(DiagnosticFact::new(
                "schemas",
                schemas
                    .iter()
                    .map(|schema| schema.as_str())
                    .collect::<Vec<_>>()
                    .join(","),
            )),
        );
    }
}

/// Existence checks for a criterion column: any scalar type is readable.
fn validate_formula_scalar_column(
    document: &Document,
    owner: &FieldRef,
    column: &ColumnRef,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let some_definition = document
        .schemas
        .get(&column.schema)
        .and_then(|schema| schema.fields.get(&column.field));
    let Some(definition) = some_definition else {
        // Reuse the numeric check for its missing-schema/missing-field text.
        validate_formula_column(document, owner, column, path, diagnostics);
        return;
    };
    if matches!(definition.field_type, FieldType::Reference { .. }) {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
                format!("criterion column '{column}' targets a reference field"),
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::SchemaField {
                schema: column.schema.clone(),
                field: column.field.clone(),
            }])
            .with_fact(DiagnosticFact::new("actual_kind", "reference")),
        );
    }
}

fn validate_date_operand(
    document: &Document,
    owner: &FieldRef,
    operand: &Expression,
    path: &str,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let reference = match operand {
        Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
            reference.clone()
        }
        Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
            FieldRef::new(owner.entity.clone(), field.clone())
        }
        _ => return,
    };
    let definition = document
        .entities
        .get(&reference.entity)
        .and_then(|entity| document.schemas.get(&entity.schema))
        .and_then(|schema| schema.fields.get(&reference.field));
    if let Some(definition) = definition
        .filter(|definition| !matches!(definition.field_type, FieldType::Auto | FieldType::Date))
    {
        diagnostics.push(
            core_diagnostic(
                path,
                DiagnosticCode::FORMULA_REFERENCE_TYPE_MISMATCH,
                format!("formula reference '{reference}' does not target a Date field"),
                vec![SemanticSubject::EntityField(owner.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::EntityField(reference)])
            .with_fact(DiagnosticFact::new("expected_kind", "date"))
            .with_fact(DiagnosticFact::new(
                "actual_kind",
                field_type_name(&definition.field_type),
            )),
        );
    }
}

fn validate_formula_reference(
    context: FormulaValidationContext<'_>,
    reference: &FieldRef,
    numeric: bool,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let Some(entity) = context.document.entities.get(&reference.entity) else {
        diagnostics.push(
            core_diagnostic(
                context.path,
                DiagnosticCode::MISSING_FORMULA_REFERENCE,
                format!(
                    "formula target entity stable id '{}' does not exist",
                    reference.entity
                ),
                vec![SemanticSubject::EntityField(context.owner.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::EntityField(reference.clone())]),
        );
        return;
    };
    let Some(schema) = context.document.schemas.get(&entity.schema) else {
        diagnostics.push(
            core_diagnostic(
                context.path,
                DiagnosticCode::MISSING_FORMULA_REFERENCE,
                format!(
                    "formula target schema stable id '{}' does not exist",
                    entity.schema
                ),
                vec![SemanticSubject::EntityField(context.owner.clone())],
            )
            .with_related_subjects(vec![
                SemanticSubject::EntityField(reference.clone()),
                SemanticSubject::Schema(entity.schema.clone()),
            ]),
        );
        return;
    };
    let Some(definition) = schema.fields.get(&reference.field) else {
        diagnostics.push(
            core_diagnostic(
                context.path,
                DiagnosticCode::MISSING_FORMULA_REFERENCE,
                format!(
                    "formula target field stable id '{}' does not exist",
                    reference.field
                ),
                vec![SemanticSubject::EntityField(context.owner.clone())],
            )
            .with_related_subjects(vec![SemanticSubject::EntityField(reference.clone())]),
        );
        return;
    };
    let field_type = &definition.field_type;
    if numeric
        && !matches!(
            field_type,
            FieldType::Auto | FieldType::Number | FieldType::Date
        )
    {
        let mismatch = numeric_target_mismatch(context.path, context.owner, reference, field_type);
        diagnostics.push(mismatch);
    }
}

fn field_type_name(field_type: &FieldType) -> &'static str {
    match field_type {
        FieldType::Auto => "auto",
        FieldType::Number => "number",
        FieldType::Text => "text",
        FieldType::Boolean => "boolean",
        FieldType::Date => "date",
        FieldType::Reference { .. } => "reference",
    }
}

fn value_type_name(value: &Value) -> &'static str {
    match value {
        Value::Number(_) => "number",
        Value::Text(_) => "text",
        Value::Boolean(_) => "boolean",
        Value::Date(_) => "date",
        Value::Reference(_) => "reference",
        Value::Formula(_) => "formula",
    }
}
