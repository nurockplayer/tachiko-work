//! Headerless grid creation and atomic positional writes.
mod formula_copy;

use std::collections::{BTreeMap, BTreeSet};

use crate::translate_a1::{bound_grid_expression, refusal};
use crate::{
    A1GeometryInput, A1RefusalCode, DesignerError, DesignerResponse, DesignerRuntime,
    FieldDefinition, FieldKey, FieldRef, FieldType, IdGenerator, NewTableIds, PasteCellInput,
    PublicationProjection, RowIds, ScalarEditInput, SchemaId, SemanticCommand, SemanticIdKind,
    appended_field_id, auto_input, cell_edit_commands, initial_value, native_table_row,
    pasted_column_input, table_error,
};

pub(super) fn candidate(
    occurrence_id: &str,
) -> Result<(DesignerRuntime, DesignerResponse), DesignerError> {
    let mut ids = NewTableIds::new(occurrence_id);
    let schema_id = SchemaId::from(ids.generate(SemanticIdKind::Schema));
    let schema = crate::Schema {
        id: schema_id.clone(),
        key: "sheet".into(),
        display_name: Some("Sheet 1".into()),
        headerless: true,
        fields: BTreeMap::new(),
        field_order: None,
    };
    let document = crate::Document {
        id: ids.generate(SemanticIdKind::Document).into(),
        title: "Untitled workbook".into(),
        schemas: BTreeMap::from([(schema_id, schema)]),
        entities: BTreeMap::new(),
        authored_formulas: BTreeMap::new(),
        keyed_grouped_sum_definitions: BTreeMap::new(),
    };
    let mut runtime = DesignerRuntime::from_document_working_size(document, occurrence_id)?;
    let opened = runtime.opened_window()?;
    Ok((runtime, DesignerResponse::OpenedWindow(Box::new(opened))))
}

pub(super) fn column_label(mut index: usize, occupied: &mut BTreeSet<String>) -> String {
    let mut letters = Vec::new();
    while index > 0 {
        index -= 1;
        letters.push(char::from(
            b'A' + u8::try_from(index % 26).expect("base 26 digit"),
        ));
        index /= 26;
    }
    let base = format!("Column {}", letters.into_iter().rev().collect::<String>());
    let mut generated = base.clone();
    let mut suffix = 2;
    while !occupied.insert(generated.clone()) {
        generated = format!("{base} ({suffix})");
        suffix += 1;
    }
    generated
}

impl DesignerRuntime {
    /// Resolve a positional block once, then publish its structure and values together.
    pub(super) fn paste_cells_at(
        &mut self,
        expected: &str,
        collection: &str,
        row: usize,
        column: usize,
        rows: &[Vec<PasteCellInput>],
    ) -> Result<PublicationProjection, DesignerError> {
        self.apply_positional_cells(
            expected,
            collection,
            CellPosition { row, column },
            PositionalInput::Paste(rows),
        )
    }

    fn apply_positional_cells(
        &mut self,
        expected: &str,
        collection: &str,
        position: CellPosition,
        input: PositionalInput<'_>,
    ) -> Result<PublicationProjection, DesignerError> {
        let CellPosition { row, column } = position;
        self.check_revision(expected)?;
        let spec = self.collection_spec(collection)?.clone();
        if row == 0 || column == 0 || !spec.native_table_rows {
            return Err(table_error(
                "positional paste requires 1-based positions in a native scalar table",
            ));
        }
        let typed;
        let (rows, typed_edit) = match input {
            PositionalInput::Paste(rows) => (rows, false),
            PositionalInput::TypedFormula(input) => {
                typed = [vec![PasteCellInput::Typed(input.clone())]];
                (typed.as_slice(), true)
            }
        };
        if rows.is_empty() || rows[0].is_empty() || rows.iter().any(|r| r.len() != rows[0].len()) {
            return Err(table_error("paste must be a nonempty rectangular range"));
        }
        let last_row = row.saturating_add(rows.len() - 1);
        let last_column = column.saturating_add(rows[0].len() - 1);
        check_dimensions(self.profile, collection, last_row, last_column)?;
        let snapshot = self.session.export_snapshot();
        let document = snapshot.document();
        let schema_id = SchemaId::from(spec.summary.id.clone());
        let schema = &document.schemas[&schema_id];
        let mut allocation =
            self.allocate_paste_positions(&spec, document, last_row, last_column)?;
        let fields = paste_fields(&spec, schema, &allocation.columns);
        let mut plan = PasteCellPlan::default();
        let row_count = spec.entities.len();
        let command_context = PasteCommandContext {
            document,
            schema,
            spec: &spec,
            typed_edit,
        };
        let context = PasteRowsContext {
            command_context,
            existing_rows: &spec.entities,
            fields: &fields,
            presentation: &self.presentation,
        };
        plan.cells(context, position, rows, &mut allocation.rows)?;
        let commands = plan.into_commands(
            command_context,
            &allocation.columns,
            allocation.rows,
            row_count,
        )?;
        let publication = self.record_input_edit(
            expected,
            commands.forward,
            commands.inverse,
            commands.displays,
        )?;
        self.row_serial = allocation.row_serial;
        Ok(publication)
    }

    fn allocate_paste_positions(
        &self,
        spec: &crate::CollectionSpec,
        document: &crate::Document,
        row: usize,
        column: usize,
    ) -> Result<PasteAllocation, DesignerError> {
        if self.row_serial > usize::MAX - self.row_identity_reserve() {
            return Err(table_error("row identity allocation is exhausted"));
        }
        let schema = &document.schemas[&SchemaId::from(spec.summary.id.clone())];
        let columns = added_columns(
            schema,
            spec.columns.len(),
            column,
            self.proposal_serial,
            &self.row_namespace,
        )?;
        let mut ids = RowIds::new(&self.row_namespace, self.row_serial, "native_table_row");
        let mut allocated = BTreeSet::new();
        let rows = (spec.entities.len()..row)
            .map(|_| native_table_row(document, spec, &mut ids, &mut allocated))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PasteAllocation {
            columns,
            rows,
            row_serial: ids.serial(),
        })
    }

    pub(super) fn write_cell_at(
        &mut self,
        expected: &str,
        collection: &str,
        row: usize,
        column: usize,
        input: &ScalarEditInput,
    ) -> Result<PublicationProjection, DesignerError> {
        self.check_revision(expected)?;
        let spec = self.collection_spec(collection)?.clone();
        self.check_position(&spec, collection, CellPosition { row, column }, input)?;
        let document = self.session.document();
        let schema_id = SchemaId::from(spec.summary.id.clone());
        let schema = &document.schemas[&schema_id];
        let added = added_columns(
            schema,
            spec.columns.len(),
            column,
            self.proposal_serial,
            &self.row_namespace,
        )?;
        let definition = added
            .last()
            .unwrap_or_else(|| &schema.fields[&spec.columns[column - 1].id]);
        if definition.field_type == FieldType::Auto && auto_input::formula_source(input).is_some() {
            return self.apply_positional_cells(
                expected,
                collection,
                CellPosition { row, column },
                PositionalInput::TypedFormula(input),
            );
        }
        let value = paste_cell_value(
            definition,
            input,
            &self.presentation,
            spec.entities.get(row - 1),
        )?;
        let mut row_ids = RowIds::new(&self.row_namespace, self.row_serial, "native_table_row");
        let mut plan = plan_cell_write(
            CellWriteContext {
                document,
                spec: &spec,
                schema_id: &schema_id,
                field_id: &definition.id,
                value: value.as_ref(),
            },
            &added,
            row,
            &mut row_ids,
        )?;
        let target = FieldRef::new(plan.entity_id, definition.id.clone());
        let mut displays = Vec::new();
        auto_input::collect_display(&definition.field_type, &target, input, &mut displays);
        if !added.is_empty() {
            // Remove rows/cells before their columns, then restore the original field order.
            plan.inverse.rotate_left(added.len());
            plan.inverse.push(SemanticCommand::SetSchemaFieldOrder {
                schema: schema_id,
                order: schema.field_order.clone(),
            });
        }
        let publication = self.record_input_edit(expected, plan.forward, plan.inverse, displays)?;
        self.row_serial = row_ids.serial();
        Ok(publication)
    }

    fn check_position(
        &self,
        spec: &crate::CollectionSpec,
        collection: &str,
        CellPosition { row, column }: CellPosition,
        input: &ScalarEditInput,
    ) -> Result<(), DesignerError> {
        if row == 0 || column == 0 {
            return Err(table_error("write_cell_at positions are 1-based"));
        }
        if !spec.native_table_rows {
            return Err(table_error("write_cell_at requires a native scalar table"));
        }
        if matches!(input, ScalarEditInput::Clear)
            && (row > spec.entities.len() || column > spec.columns.len())
        {
            return Err(crate::PatchLifecycleError::NoChange.into());
        }
        check_dimensions(self.profile, collection, row, column)
    }
}

fn paste_fields<'a>(
    spec: &crate::CollectionSpec,
    schema: &'a crate::Schema,
    added: &'a [FieldDefinition],
) -> Vec<&'a FieldDefinition> {
    spec.columns
        .iter()
        .map(|column| &schema.fields[&column.id])
        .chain(added)
        .collect()
}

struct PasteAllocation {
    columns: Vec<FieldDefinition>,
    rows: Vec<crate::Entity>,
    row_serial: usize,
}

#[derive(Clone, Copy)]
struct PasteRowsContext<'a> {
    command_context: PasteCommandContext<'a>,
    existing_rows: &'a [crate::EntityId],
    fields: &'a [&'a FieldDefinition],
    presentation: &'a crate::PresentationStore,
}

#[derive(Clone, Copy)]
struct PasteCellContext<'a> {
    document: &'a crate::Document,
    schema: &'a crate::Schema,
    definition: &'a FieldDefinition,
    entity_id: &'a crate::EntityId,
    presentation: &'a crate::PresentationStore,
}

#[derive(Clone, Copy)]
struct PasteCommandContext<'a> {
    document: &'a crate::Document,
    schema: &'a crate::Schema,
    spec: &'a crate::CollectionSpec,
    typed_edit: bool,
}

#[derive(Clone, Copy)]
enum PositionalInput<'a> {
    Paste(&'a [Vec<PasteCellInput>]),
    TypedFormula(&'a ScalarEditInput),
}

struct PasteCommands {
    forward: Vec<SemanticCommand>,
    inverse: Vec<SemanticCommand>,
    displays: Vec<auto_input::CellDisplay>,
}

#[derive(Default)]
struct PasteCellPlan {
    forward: Vec<SemanticCommand>,
    inverse: Vec<SemanticCommand>,
    added_values: BTreeMap<crate::FieldId, BTreeMap<crate::EntityId, crate::Value>>,
    displays: Vec<auto_input::CellDisplay>,
    formulas: Vec<(FieldRef, String)>,
}

impl PasteCellPlan {
    fn cells(
        &mut self,
        context: PasteRowsContext<'_>,
        position: CellPosition,
        rows: &[Vec<PasteCellInput>],
        new_rows: &mut [crate::Entity],
    ) -> Result<(), DesignerError> {
        for (r, cells) in rows.iter().enumerate() {
            let row = position.row - 1 + r;
            let (entity_id, mut new_row) = if let Some(id) = context.existing_rows.get(row) {
                (id.clone(), None)
            } else {
                let entity = &mut new_rows[row - context.existing_rows.len()];
                (entity.id.clone(), Some(entity))
            };
            for (c, cell) in cells.iter().enumerate() {
                self.cell(
                    PasteCellContext {
                        document: context.command_context.document,
                        schema: context.command_context.schema,
                        definition: context.fields[position.column - 1 + c],
                        entity_id: &entity_id,
                        presentation: context.presentation,
                    },
                    cell,
                    new_row.as_deref_mut(),
                )?;
            }
        }
        Ok(())
    }

    fn cell(
        &mut self,
        context: PasteCellContext<'_>,
        cell: &PasteCellInput,
        new_row: Option<&mut crate::Entity>,
    ) -> Result<(), DesignerError> {
        let field_type = &context.definition.field_type;
        let input = match cell {
            PasteCellInput::Text(text) => pasted_column_input(field_type, text)?,
            PasteCellInput::Typed(input) => input.clone(),
        };
        let target = FieldRef::new(context.entity_id.clone(), context.definition.id.clone());
        if *field_type == FieldType::Auto {
            if let Some(source) = auto_input::formula_source(&input) {
                self.formulas.push((target, source.to_owned()));
                return Ok(());
            }
        }
        let value = paste_cell_value(
            context.definition,
            &input,
            context.presentation,
            Some(context.entity_id),
        )?;
        auto_input::collect_display(field_type, &target, &input, &mut self.displays);
        if let Some(entity) = new_row {
            set_pasted_row_value(entity, &target.field, value);
        } else {
            self.existing_row(context, &target, value);
        }
        Ok(())
    }

    fn existing_row(
        &mut self,
        context: PasteCellContext<'_>,
        target: &FieldRef,
        value: Option<crate::Value>,
    ) {
        if context.schema.fields.contains_key(&target.field) {
            let before = context.document.entities[&target.entity]
                .fields
                .get(&target.field);
            if before != value.as_ref() {
                let (command, undo) = cell_edit_commands(target, before, value.as_ref());
                self.forward.push(command);
                self.inverse.extend(undo);
            }
        } else if let Some(value) = value {
            // AppendSchemaField carries initial values for fields absent from the base.
            self.added_values
                .entry(target.field.clone())
                .or_default()
                .insert(target.entity.clone(), value);
        }
    }

    fn into_commands(
        mut self,
        context: PasteCommandContext<'_>,
        added: &[FieldDefinition],
        mut new_rows: Vec<crate::Entity>,
        existing_row_count: usize,
    ) -> Result<PasteCommands, DesignerError> {
        let formula_commands =
            positional_formula_commands(context, added, &new_rows, self.formulas)?;
        let (document, schema) = (context.document, context.schema);
        let schema_id = &schema.id;
        let mut forward = Vec::new();
        let mut inverse = Vec::new();
        if !added.is_empty() {
            inverse.push(SemanticCommand::SetSchemaFieldOrder {
                schema: schema_id.clone(),
                order: schema.field_order.clone(),
            });
        }
        for field in added {
            let values = self.added_values.remove(&field.id).unwrap_or_default();
            let (append, remove) = column_commands(
                schema_id,
                std::slice::from_ref(field),
                Some((&field.id, &values)),
            );
            forward.extend(append);
            inverse.extend(remove);
        }
        forward.append(&mut self.forward);
        inverse.append(&mut self.inverse);
        if !new_rows.is_empty() {
            let (ranks, restore) = tachiko_workspace_engine::row_order::plan_insertion(
                document,
                schema_id,
                &mut new_rows,
                existing_row_count,
                true,
            );
            forward.extend(ranks);
            inverse.extend(restore);
        }
        for entity in new_rows {
            inverse.push(SemanticCommand::RemoveEntity {
                entity: entity.id.clone(),
            });
            forward.push(SemanticCommand::AppendEntity { entity });
        }
        for (target, commands) in formula_commands {
            if let Some(entity) = document.entities.get(&target.entity) {
                if schema.fields.contains_key(&target.field) {
                    inverse.push(auto_input::inverse_formula(
                        &target,
                        entity.fields.get(&target.field),
                    ));
                }
            }
            forward.extend(commands);
        }
        inverse.reverse();
        Ok(PasteCommands {
            forward,
            inverse,
            displays: self.displays,
        })
    }
}

fn paste_cell_value(
    definition: &FieldDefinition,
    input: &ScalarEditInput,
    presentation: &crate::PresentationStore,
    entity: Option<&crate::EntityId>,
) -> Result<Option<crate::Value>, DesignerError> {
    let style =
        entity.and_then(|id| auto_input::stored_style(presentation, id.as_str(), &definition.id));
    let (format, _) =
        auto_input::layered_formats(style, definition.number_format.as_ref(), None, false);
    if definition.field_type == FieldType::Auto {
        auto_input::value(input, format)
    } else if matches!(input, ScalarEditInput::Clear) {
        Ok(None)
    } else {
        initial_value(&definition.field_type, input, format).map(Some)
    }
}

fn set_pasted_row_value(
    entity: &mut crate::Entity,
    field: &crate::FieldId,
    value: Option<crate::Value>,
) {
    if let Some(value) = value {
        entity.fields.insert(field.clone(), value);
    } else {
        entity.fields.remove(field);
    }
}

#[derive(Clone, Copy)]
struct CellWriteContext<'a> {
    document: &'a crate::Document,
    spec: &'a crate::CollectionSpec,
    schema_id: &'a SchemaId,
    field_id: &'a crate::FieldId,
    value: Option<&'a crate::Value>,
}

struct CellWritePlan {
    entity_id: crate::EntityId,
    forward: Vec<SemanticCommand>,
    inverse: Vec<SemanticCommand>,
}

fn plan_cell_write(
    context: CellWriteContext<'_>,
    added: &[FieldDefinition],
    row: usize,
    row_ids: &mut RowIds,
) -> Result<CellWritePlan, DesignerError> {
    let CellWriteContext {
        document,
        spec,
        schema_id,
        field_id,
        value,
    } = context;
    let added_values = value
        .filter(|_| !added.is_empty() && row <= spec.entities.len())
        .into_iter()
        .map(|value| (spec.entities[row - 1].clone(), value.clone()))
        .collect();
    let (mut forward, mut inverse) =
        column_commands(schema_id, added, Some((field_id, &added_values)));
    let entity_id = if row > spec.entities.len() {
        let mut allocated = BTreeSet::new();
        let mut rows = (spec.entities.len()..row)
            .map(|_| native_table_row(document, spec, row_ids, &mut allocated))
            .collect::<Result<Vec<_>, _>>()?;
        let entity = rows.last_mut().expect("at least one new row");
        if let Some(value) = value {
            entity.fields.insert(field_id.clone(), value.clone());
        }
        let id = entity.id.clone();
        let (ranks, restore) = tachiko_workspace_engine::row_order::plan_insertion(
            document,
            schema_id,
            &mut rows,
            spec.entities.len(),
            true,
        );
        forward.extend(ranks);
        inverse.extend(restore);
        for entity in rows {
            inverse.push(SemanticCommand::RemoveEntity {
                entity: entity.id.clone(),
            });
            forward.push(SemanticCommand::AppendEntity { entity });
        }
        id
    } else {
        let id = spec.entities[row - 1].clone();
        let target = FieldRef::new(id.clone(), field_id.clone());
        let before = document.entities[&id].fields.get(field_id);
        // A new column carries its initial value in AppendSchemaField.
        if added.is_empty() && before != value {
            let (command, undo) = cell_edit_commands(&target, before, value);
            forward.push(command);
            inverse.extend(undo);
        }
        id
    };
    Ok(CellWritePlan {
        entity_id,
        forward,
        inverse,
    })
}

fn positional_formula_commands(
    context: PasteCommandContext<'_>,
    added: &[FieldDefinition],
    new_rows: &[crate::Entity],
    formulas: Vec<(FieldRef, String)>,
) -> Result<Vec<(FieldRef, Vec<SemanticCommand>)>, DesignerError> {
    if formulas.is_empty() {
        return Ok(Vec::new());
    }
    let mut candidate = context.document.clone();
    let schema = candidate
        .schemas
        .get_mut(&context.schema.id)
        .expect("positional schema exists");
    for field in added {
        schema.insert_field(field.clone());
    }
    candidate
        .entities
        .extend(new_rows.iter().map(|row| (row.id.clone(), row.clone())));
    let grid = context.schema.headerless.then(|| A1GeometryInput {
        header_row: 0,
        rows: context
            .spec
            .entities
            .iter()
            .chain(new_rows.iter().map(|row| &row.id))
            .map(ToString::to_string)
            .collect(),
        columns: paste_fields(context.spec, context.schema, added)
            .iter()
            .map(|field| field.id.to_string())
            .collect(),
        sheets: BTreeMap::new(),
    });
    formulas
        .into_iter()
        .map(|(target, source)| {
            let commands = positional_formula(
                &candidate,
                &target,
                grid.as_ref(),
                &source,
                context.typed_edit,
            )?;
            Ok((target, commands))
        })
        .collect()
}

fn positional_formula(
    candidate: &crate::Document,
    target: &FieldRef,
    grid: Option<&A1GeometryInput>,
    source: &str,
    typed_edit: bool,
) -> Result<Vec<SemanticCommand>, DesignerError> {
    let binding = SemanticCommand::bind_formula_update(candidate, target.clone(), source);
    match (binding, grid) {
        (Ok(command), _) => Ok(vec![command]),
        (Err(error @ crate::WorkspaceError::InvalidFormula { .. }), Some(grid))
            if typed_edit
                || !candidate.entities[&target.entity]
                    .fields
                    .contains_key(&target.field) =>
        {
            let entity = &candidate.entities[&target.entity];
            let expression =
                bound_grid_expression(candidate, (entity.schema.as_str(), target), grid, source)
                    .map_err(|refusal| {
                        if entity.fields.contains_key(&target.field) {
                            error.into()
                        } else {
                            refusal
                        }
                    })?;
            let semantic =
                tachiko_formula_engine::project_expression(candidate, target, &expression)
                    .map_err(|_| refusal(A1RefusalCode::FormulaSyntax))?;
            Ok(vec![
                SemanticCommand::bind_formula_update(candidate, target.clone(), &semantic)?,
                SemanticCommand::restore_authored_formula(
                    target.clone(),
                    expression,
                    source.to_owned(),
                ),
            ])
        }
        (Err(error), _) => Err(error.into()),
    }
}

pub(super) fn added_columns(
    schema: &crate::Schema,
    existing: usize,
    column: usize,
    mut serial: u64,
    namespace: &str,
) -> Result<Vec<FieldDefinition>, DesignerError> {
    let mut schema = schema.clone();
    let mut occupied: BTreeSet<String> = schema
        .fields
        .values()
        .map(|field| field.key.to_string())
        .collect();
    let mut names = schema
        .fields
        .values()
        .map(|field| {
            field
                .display_name
                .as_deref()
                .unwrap_or(field.key.as_str())
                .to_owned()
        })
        .collect();
    let mut added = Vec::new();
    for position in existing + 1..=column {
        serial = serial
            .checked_add(1)
            .ok_or_else(|| table_error("column identity allocation is exhausted"))?;
        let id = appended_field_id(&schema, serial, namespace);
        let name = column_label(position, &mut names);
        let key = crate::allocate_key(&name, "column", &occupied)?;
        occupied.insert(key.clone());
        let field = FieldDefinition {
            id: id.clone(),
            key: FieldKey::from(key),
            display_name: Some(name),
            field_type: FieldType::Auto,
            required: false,
            constraint: tachiko_workspace_engine::FieldConstraint::None,
            number_format: None,
            date_format: None,
        };
        schema.fields.insert(id, field.clone());
        added.push(field);
    }
    Ok(added)
}

#[derive(Clone, Copy)]
struct CellPosition {
    row: usize,
    column: usize,
}

pub(super) fn check_dimensions(
    profile: crate::SessionProfile,
    collection: &str,
    row: usize,
    column: usize,
) -> Result<(), DesignerError> {
    let limits = crate::capacity::limits_for_profile(profile);
    crate::capacity::check_limit(
        crate::CapacityLimit::TableRows,
        limits.table_rows,
        row,
        Some(collection),
    )?;
    crate::capacity::check_limit(
        crate::CapacityLimit::TableFields,
        limits.table_fields,
        column,
        Some(collection),
    )?;
    Ok(())
}

pub(super) fn column_commands(
    schema_id: &SchemaId,
    added: &[FieldDefinition],
    initializer: Option<(&crate::FieldId, &BTreeMap<crate::EntityId, crate::Value>)>,
) -> (Vec<SemanticCommand>, Vec<SemanticCommand>) {
    let mut forward = Vec::new();
    let mut inverse = Vec::new();
    for field in added {
        let values = initializer
            .filter(|(id, _)| **id == field.id)
            .map_or_else(BTreeMap::new, |(_, values)| values.clone());
        forward.push(SemanticCommand::AppendSchemaField {
            schema: schema_id.clone(),
            field: field.clone(),
            values: values.clone(),
        });
        inverse.push(SemanticCommand::RemoveSchemaField {
            schema: schema_id.clone(),
            field: field.clone(),
            values,
        });
    }
    (forward, inverse)
}
