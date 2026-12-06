//! Classifier-backed Auto authoring; values and implied display publish together.
use std::collections::{BTreeMap, BTreeSet};

use tachiko_workspace_engine::{
    ClassifiedDateDisplay, ClassifiedInput, DateFormat, DateOrder, StyleId, classify_input,
};

use crate::{
    AutoDateOrder, CellStyle, ColumnSpec, DesignerError, DesignerRuntime, Document, EntityId,
    FieldId, FieldRef, FieldType, HistoryAction, HistoryEntry, NumberFormat, PresentationStore,
    PublicationProjection, ScalarEditInput, SchemaId, SemanticCommand, SessionProfile,
    prune_presentation, save_size, table_error, validate_presentation,
};

fn classified(input: &str, order: Option<AutoDateOrder>) -> ClassifiedInput {
    classify_input(
        input,
        order.map(|order| match order {
            AutoDateOrder::MonthFirst => DateOrder::MonthFirst,
            AutoDateOrder::DayFirst => DateOrder::DayFirst,
        }),
    )
}

pub(super) fn formula_source(input: &ScalarEditInput) -> Option<&str> {
    match input {
        ScalarEditInput::Auto { input, .. } => input.strip_prefix('='),
        ScalarEditInput::Number { .. }
        | ScalarEditInput::Date { .. }
        | ScalarEditInput::Text { .. }
        | ScalarEditInput::Boolean { .. }
        | ScalarEditInput::Clear => None,
    }
}

pub(super) fn inverse_formula(
    target: &FieldRef,
    previous: Option<&crate::Value>,
) -> SemanticCommand {
    match previous {
        Some(
            value @ (crate::Value::Number(_)
            | crate::Value::Date(_)
            | crate::Value::Text(_)
            | crate::Value::Boolean(_)),
        ) => SemanticCommand::formula_inverse_restore_typed(
            target.clone(),
            crate::Number::default(),
            value.clone(),
        ),
        Some(crate::Value::Formula(_)) | None => crate::value_command(target, previous),
        Some(crate::Value::Reference(_)) => unreachable!("Auto formulas cannot replace References"),
    }
}

pub(super) fn value(
    input: &ScalarEditInput,
    format: Option<&NumberFormat>,
) -> Result<Option<crate::Value>, DesignerError> {
    use crate::Value;
    Ok(match input {
        ScalarEditInput::Auto { input, date_order } => {
            if let Some(number) = crate::time_format::parse(input, format) {
                return Ok(Some(Value::Number(number)));
            }
            return classified_value(classified(input, *date_order));
        }
        // Explicit tagged input keeps empty Text distinct from a clear.
        ScalarEditInput::Text { value } => Some(Value::Text(value.clone())),
        ScalarEditInput::Boolean { value } => Some(Value::Boolean(*value)),
        ScalarEditInput::Number { .. } => {
            Some(crate::initial_value(&FieldType::Number, input, format)?)
        }
        ScalarEditInput::Date { .. } => Some(crate::initial_value(&FieldType::Date, input, None)?),
        ScalarEditInput::Clear => None,
    })
}

fn classified_value(input: ClassifiedInput) -> Result<Option<crate::Value>, DesignerError> {
    use crate::Value;
    Ok(match input {
        ClassifiedInput::Blank => None,
        ClassifiedInput::FormulaSource(_) => {
            return Err(table_error("Auto formula entry requires a cell target"));
        }
        ClassifiedInput::Number { value, .. } => Some(Value::Number(value)),
        ClassifiedInput::Text(value) => Some(Value::Text(value)),
        ClassifiedInput::Boolean(value) => Some(Value::Boolean(value)),
        ClassifiedInput::Date { value, .. } => Some(Value::Date(value)),
    })
}

#[derive(Clone, Debug)]
pub(super) struct CellDisplay {
    pub(super) field: FieldRef,
    pub(super) style: Option<CellStyle>,
}

pub(super) fn collect_display(
    field_type: &FieldType,
    field: &FieldRef,
    input: &ScalarEditInput,
    displays: &mut Vec<CellDisplay>,
) {
    if *field_type != FieldType::Auto {
        return;
    }
    let ScalarEditInput::Auto { input, date_order } = input else {
        return;
    };
    let style = match classified(input, *date_order) {
        ClassifiedInput::Number {
            display: Some(format),
            ..
        } => CellStyle {
            number_format: Some(format),
            ..CellStyle::default()
        },
        ClassifiedInput::Date {
            display: Some(display),
            ..
        } => CellStyle {
            date_format: Some(match display {
                ClassifiedDateDisplay::YmdSlash => DateFormat::YmdSlash,
                ClassifiedDateDisplay::YmdCjk => DateFormat::YmdCjk,
                ClassifiedDateDisplay::MonthFirst => DateFormat::Mdy,
                ClassifiedDateDisplay::DayFirst => DateFormat::Dmy,
            }),
            ..CellStyle::default()
        },
        _ => return,
    };
    displays.push(CellDisplay {
        field: field.clone(),
        style: Some(style),
    });
}

#[derive(Clone, Debug, Default)]
pub(super) struct InputStyles {
    pub(super) cells: Vec<CellDisplay>,
    pub(super) columns: Option<(SchemaId, BTreeMap<FieldId, StyleId>)>,
}

impl InputStyles {
    pub(super) fn approx_bytes(&self) -> usize {
        self.cells
            .iter()
            .map(|cell| cell.field.entity.as_str().len() + cell.field.field.as_str().len() + 256)
            .sum::<usize>()
            + self.columns.as_ref().map_or(0, |(schema, columns)| {
                schema.as_str().len()
                    + columns
                        .iter()
                        .map(|(field, style)| field.as_str().len() + style.as_str().len())
                        .sum::<usize>()
            })
    }
}

/// One cell's stored display record, if it has one.
pub(super) fn stored_style<'a>(
    store: &'a PresentationStore,
    entity: &str,
    field: &FieldId,
) -> Option<&'a CellStyle> {
    store
        .cells
        .get(&(EntityId::from(entity), field.clone()))
        .and_then(|id| store.styles.get(id))
}

/// The Number and Date formats a cell shows: its display record's, layered
/// attribute by attribute over the column's (ADR-0049 §2-§3).
pub(super) fn layered_formats<'a>(
    style: Option<&'a CellStyle>,
    number_format: Option<&'a NumberFormat>,
    date_format: Option<&'a DateFormat>,
    auto: bool,
) -> (Option<&'a NumberFormat>, Option<&'a DateFormat>) {
    (
        style
            .and_then(|style| style.number_format.as_ref())
            .or(number_format),
        style
            .filter(|_| auto)
            .and_then(|style| style.date_format.as_ref())
            .or(date_format),
    )
}

/// A cell's stored number format overrides the column default. Auto cells
/// can also override the column's date format.
pub(super) fn cell_formats<'a>(
    store: &'a PresentationStore,
    column: &'a ColumnSpec,
    entity: &str,
) -> (Option<&'a NumberFormat>, Option<&'a DateFormat>) {
    layered_formats(
        stored_style(store, entity, &column.id),
        column.number_format.as_ref(),
        column.date_format.as_ref(),
        column.field_type == FieldType::Auto,
    )
}

pub(super) fn cell_style(store: &PresentationStore, field: &FieldRef) -> Option<CellStyle> {
    store
        .cells
        .get(&(field.entity.clone(), field.field.clone()))
        .and_then(|id| store.styles.get(id))
        .cloned()
}

pub(super) fn with_displays(
    store: &PresentationStore,
    styles: &InputStyles,
) -> Result<Option<PresentationStore>, DesignerError> {
    if styles.cells.is_empty() && styles.columns.is_none() {
        return Ok(None);
    }
    let mut result = store.clone();
    if let Some((schema, columns)) = &styles.columns {
        if columns.is_empty() {
            result.tables.remove(schema);
        } else {
            result
                .tables
                .entry(schema.clone())
                .or_default()
                .column_styles
                .clone_from(columns);
        }
    }
    for display in &styles.cells {
        let key = (display.field.entity.clone(), display.field.field.clone());
        result.cells.remove(&key);
        if let Some(style) = &display.style {
            let id = tachiko_storage::style_id(style)?;
            result.styles.insert(id.clone(), style.clone());
            result.cells.insert(key, id);
        }
    }
    let used: std::collections::BTreeSet<StyleId> = result
        .cells
        .values()
        .chain(
            result
                .tables
                .values()
                .flat_map(|table| table.column_styles.values()),
        )
        .chain(result.rules.values().map(|rule| &rule.style))
        .cloned()
        .collect();
    result.styles.retain(|id, _| used.contains(id));
    Ok(Some(result))
}

pub(super) fn admit_presentation(
    store: Option<&PresentationStore>,
    document: &Document,
    profile: SessionProfile,
) -> Result<Option<u64>, DesignerError> {
    let Some(store) = store else {
        return Ok(None);
    };
    validate_presentation(&prune_presentation(store, document), document)
        .map_err(|error| table_error(&format!("invalid Auto input presentation: {error:?}")))?;
    Ok(Some(match profile {
        SessionProfile::WorkingSize => save_size::presentation_saved_bytes(store)?,
        SessionProfile::Ordinary | SessionProfile::TextCapacity => 0,
    }))
}

impl DesignerRuntime {
    pub(super) fn publish_input_commands(
        &mut self,
        expected: &str,
        commands: &[SemanticCommand],
        styles: &InputStyles,
        imported: Option<&crate::imported_lifecycle::ImportedState>,
    ) -> Result<PublicationProjection, DesignerError> {
        let Some(presentation) = with_displays(&self.presentation, styles)? else {
            return self.publish_commands_with_imported(expected, commands, imported, None, None);
        };
        if commands.is_empty() {
            validate_presentation(
                &prune_presentation(&presentation, self.session.document()),
                self.session.document(),
            )
            .map_err(|error| table_error(&format!("invalid Auto input presentation: {error:?}")))?;
            let resulting_revision = self.publish_presentation(expected, presentation)?;
            return Ok(crate::bound_publication_targets(PublicationProjection {
                base_revision: expected.to_owned(),
                resulting_revision,
                schemas: Vec::new(),
                schema_fields: Vec::new(),
                entities: Vec::new(),
                fields: styles
                    .cells
                    .iter()
                    .map(|style| crate::field_target(&style.field))
                    .collect(),
                affected_calculations: Vec::new(),
                many: false,
                changed: Vec::new(),
                import_metadata: None,
                header_fallbacks: Vec::new(),
            }));
        }
        let mut publication = self.publish_commands_with_imported(
            expected,
            commands,
            imported,
            None,
            Some(presentation),
        )?;
        if publication.many {
            return Ok(publication);
        }
        // A cell whose value stays while its implied display changes is in no
        // semantic invalidation; list it so its new display republishes.
        publication.fields = std::mem::take(&mut publication.fields)
            .into_iter()
            .chain(
                styles
                    .cells
                    .iter()
                    .map(|style| crate::field_target(&style.field)),
            )
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Ok(match self.profile {
            SessionProfile::WorkingSize => crate::bound_publication_targets(publication),
            SessionProfile::Ordinary | SessionProfile::TextCapacity => publication,
        })
    }

    pub(super) fn record_input_edit(
        &mut self,
        expected: &str,
        forward: Vec<SemanticCommand>,
        mut inverse: Vec<SemanticCommand>,
        displays: Vec<CellDisplay>,
    ) -> Result<PublicationProjection, DesignerError> {
        let mut styles = Vec::new();
        let mut undo = Vec::new();
        for display in displays {
            let old = cell_style(&self.presentation, &display.field);
            let mut style = old.clone().unwrap_or_default();
            let implied = display.style.expect("classifier supplies a display");
            if implied.number_format.is_some() {
                style.number_format = implied.number_format;
            }
            if implied.date_format.is_some() {
                style.date_format = implied.date_format;
            }
            if Some(&style) != old.as_ref() {
                undo.push(CellDisplay {
                    field: display.field.clone(),
                    style: old,
                });
                styles.push(CellDisplay {
                    field: display.field,
                    style: Some(style),
                });
            }
        }
        if styles.is_empty() {
            return self.record_edit(expected, forward, inverse);
        }
        let styles = InputStyles {
            cells: styles,
            columns: None,
        };
        let publication = self.publish_with_authored_undo(&mut inverse, |runtime| {
            runtime.publish_input_commands(expected, &forward, &styles, None)
        })?;
        self.record_history_entry(HistoryEntry::new(
            HistoryAction::InputCommands {
                commands: forward,
                styles,
            },
            HistoryAction::InputCommands {
                commands: inverse,
                styles: InputStyles {
                    cells: undo,
                    columns: None,
                },
            },
        ));
        Ok(publication)
    }
}
