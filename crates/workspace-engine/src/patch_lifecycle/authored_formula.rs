use std::collections::{BTreeMap, BTreeSet};

use tachiko_formula_engine::extract_dependencies;
use tachiko_semantic_core::compare_row_order;

use super::{
    Document, EntityId, Expression, FieldEditPlanning, FieldId, FieldRef, FormulaRestoreCommand,
    FormulaUpdateCommand, SchemaId, SemanticCommand, Value, WorkspaceError,
    expression_approx_bytes, field_approx_bytes,
};
use crate::{formula_restore_candidate_in_place, formula_update_candidate_in_place};

impl FormulaUpdateCommand {
    pub(crate) fn new(document: &Document, target: FieldRef, expression: Expression) -> Self {
        let references =
            tachiko_formula_engine::extract_dependencies(document, &target, &expression);
        Self {
            target,
            expression,
            references,
            authored_a1: None,
        }
    }

    #[must_use]
    pub fn target(&self) -> &FieldRef {
        &self.target
    }

    #[must_use]
    pub fn expression(&self) -> &Expression {
        &self.expression
    }

    #[must_use]
    pub fn references(&self) -> &BTreeSet<FieldRef> {
        &self.references
    }

    pub(crate) fn with_authored_a1(mut self, text: Option<String>) -> Self {
        self.authored_a1 = text;
        self
    }

    #[must_use]
    pub fn authored_a1(&self) -> Option<&str> {
        self.authored_a1.as_deref()
    }
}

impl FormulaUpdateCommand {
    pub(super) fn apply(
        &self,
        candidate: &mut Document,
        planning: &mut FieldEditPlanning,
    ) -> Result<(), WorkspaceError> {
        let target = self.target();
        let text = self.authored_a1();
        let spelling_changed = candidate.authored_formula(target) != text;
        match formula_update_candidate_in_place(candidate, target, self.expression(), planning) {
            Err(WorkspaceError::NoChange { .. }) if spelling_changed => {}
            result => result?,
        }
        candidate.set_authored_formula(target, text.map(str::to_owned));
        Ok(())
    }
}

impl SemanticCommand {
    /// Attach host-verified A1 text after the commands that establish the
    /// formula and its layout. The expression must match the final cell.
    #[must_use]
    pub fn restore_authored_formula(field: FieldRef, expression: Expression, text: String) -> Self {
        Self::FormulaRestore(FormulaRestoreCommand {
            target: field,
            expression,
            authored_a1: Some(text),
        })
    }
}

impl FormulaRestoreCommand {
    pub(super) fn new(target: FieldRef, expression: Expression) -> Self {
        Self {
            target,
            expression,
            authored_a1: None,
        }
    }

    #[must_use]
    pub fn target(&self) -> &FieldRef {
        &self.target
    }

    #[must_use]
    pub fn expression(&self) -> &Expression {
        &self.expression
    }

    pub(super) fn approx_bytes(&self) -> usize {
        field_approx_bytes(self.target())
            + expression_approx_bytes(self.expression())
            + self.authored_a1.as_deref().map_or(0, str::len)
    }

    pub(super) fn apply(
        &self,
        candidate: &mut Document,
        planning: &mut FieldEditPlanning,
    ) -> Result<(), WorkspaceError> {
        if self.authored_a1.is_none() {
            return formula_restore_candidate_in_place(
                candidate,
                self.target(),
                self.expression(),
                planning,
            );
        }
        Ok(())
    }

    fn restore_spelling(&self, candidate: &mut Document) -> Result<(), WorkspaceError> {
        if let Some(text) = &self.authored_a1 {
            if formula(candidate, self.target()) != Some(self.expression()) {
                return Err(WorkspaceError::FormulaEdit {
                    field: self.target().clone(),
                });
            }
            candidate.set_authored_formula(self.target(), Some(text.clone()));
        }
        Ok(())
    }
}

pub(super) fn finish_batch(
    base: &Document,
    candidate: &mut Document,
    commands: &[SemanticCommand],
) -> Result<(), WorkspaceError> {
    if !base.retained_excel_formulas.is_empty() {
        return Err(WorkspaceError::UnsupportedRetainedExcel);
    }
    invalidate_layout_changes(base, candidate, commands);
    for command in commands {
        if let SemanticCommand::FormulaRestore(command) = command {
            command.restore_spelling(candidate)?;
        }
    }
    Ok(())
}

fn invalidate_layout_changes(
    base: &Document,
    candidate: &mut Document,
    commands: &[SemanticCommand],
) {
    if candidate.authored_formulas.is_empty() || !commands.iter().any(changes_layout) {
        return;
    }
    let mut records = std::mem::take(&mut candidate.authored_formulas);
    let before = Layout::new(base);
    let after = Layout::new(candidate);
    records.retain(|entity, formulas| {
        formulas.retain(|field, _| {
            let target = FieldRef::new(entity.clone(), field.clone());
            same_references(base, candidate, &target, (&before, &after))
        });
        !formulas.is_empty()
    });
    candidate.authored_formulas = records;
}

fn changes_layout(command: &SemanticCommand) -> bool {
    matches!(
        command,
        SemanticCommand::RemoveCollection { .. }
            | SemanticCommand::AppendEntity { .. }
            | SemanticCommand::RemoveEntity { .. }
            | SemanticCommand::SetEntityRank { .. }
            | SemanticCommand::AppendSchemaField { .. }
            | SemanticCommand::RemoveSchemaField { .. }
            | SemanticCommand::SetSchemaFieldOrder { .. }
            | SemanticCommand::SetSchemaHeaderless { .. }
    )
}

fn formula<'a>(document: &'a Document, field: &FieldRef) -> Option<&'a Expression> {
    match document
        .entities
        .get(&field.entity)?
        .fields
        .get(&field.field)?
    {
        Value::Formula(expression) => Some(expression),
        _ => None,
    }
}

fn same_references(
    base: &Document,
    candidate: &Document,
    target: &FieldRef,
    (before, after): (&Layout<'_>, &Layout<'_>),
) -> bool {
    let Some(expression) = formula(candidate, target) else {
        return false;
    };
    if formula(base, target) != Some(expression) {
        return false;
    }
    let old = extract_dependencies(base, target, expression);
    let new = extract_dependencies(candidate, target, expression);
    old == new
        && old
            .iter()
            .all(|field| before.address(field) == after.address(field))
        && expression
            .column_totals()
            .into_iter()
            .chain(
                expression
                    .range_uses()
                    .into_iter()
                    .map(|(column, ..)| column),
            )
            .all(|column| {
                let key = (&column.schema, &column.field);
                before.columns.get(&key) == after.columns.get(&key)
            })
}

struct Layout<'a> {
    rows: BTreeMap<&'a EntityId, (&'a SchemaId, usize)>,
    columns: BTreeMap<(&'a SchemaId, &'a FieldId), usize>,
}

impl<'a> Layout<'a> {
    fn new(document: &'a Document) -> Self {
        let mut ordered = document.entities.values().collect::<Vec<_>>();
        ordered.sort_unstable_by(|left, right| compare_row_order(left, right));
        let mut next_row = BTreeMap::new();
        let rows = ordered
            .into_iter()
            .map(|row| {
                let position = next_row
                    .entry(&row.schema)
                    .or_insert_with(|| usize::from(!document.schemas[&row.schema].headerless));
                *position += 1;
                (&row.id, (&row.schema, *position))
            })
            .collect();
        let columns = document
            .schemas
            .values()
            .flat_map(|schema| {
                schema
                    .ordered_fields()
                    .enumerate()
                    .map(|(position, field)| ((&schema.id, &field.id), position))
            })
            .collect();
        Self { rows, columns }
    }

    fn address(&self, field: &FieldRef) -> Option<(usize, usize)> {
        let (schema, row) = self.rows.get(&field.entity)?;
        Some((*row, *self.columns.get(&(*schema, &field.field))?))
    }
}
