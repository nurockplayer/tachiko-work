use tachiko_formula_engine::CellFailureCode;
use tachiko_workspace_engine::{
    DateFormat, FieldDefinition, FieldId, FooterAggregate, PresentationStore, SchemaId,
    TablePresentation, XlsxSourceLayout,
};

use crate::interop_adapter::xlsx_cells::CachedErrors;
use crate::interop_adapter::{
    OutputProfile, SourceCell, SourceColumn, SourceSheet, SourceTitle, SourceValue,
    SummaryAggregate, column_name,
};
use crate::interop_document::InteropSheetMetadata;
use crate::{DesignerError, DesignerRuntime, SessionProfile};

impl DesignerRuntime {
    pub(super) fn xlsx_source_layout(&self, schema: &str) -> Option<&XlsxSourceLayout> {
        self.presentation
            .tables
            .get(schema)?
            .xlsx_source_layout
            .as_ref()
    }

    pub(super) fn imported_xlsx_offset(&self, sheet: &InteropSheetMetadata) -> usize {
        self.xlsx_offset(&sheet.schema_id) as usize
    }

    fn xlsx_offset(&self, schema: &str) -> u32 {
        self.xlsx_source_layout(schema).map_or_else(
            || {
                u32::from(
                    self.presentation
                        .tables
                        .get(schema)
                        .is_some_and(|table| table.title.is_some()),
                )
            },
            |layout| layout.header_row - 1,
        )
    }

    fn xlsx_title(&self, schema: &str) -> Option<SourceTitle> {
        let text = self.presentation.tables.get(schema)?.title.clone()?;
        let row = self
            .xlsx_source_layout(schema)
            .and_then(|layout| layout.title_row)
            .unwrap_or(1);
        Some(SourceTitle { row, text })
    }

    pub(super) fn add_xlsx_table_rows<'a>(
        &self,
        schema: &str,
        fields: impl Iterator<Item = &'a FieldId>,
        sheet: &mut SourceSheet,
        errors: &mut CachedErrors,
    ) {
        sheet.layout.title = self.xlsx_title(schema);
        sheet.layout.rows_above_header = self.xlsx_offset(schema);
        let Some(table) = self
            .presentation
            .tables
            .get(schema)
            .filter(|table| !table.footer.is_empty())
        else {
            return;
        };
        let header = usize::from(sheet.has_header);
        let footer_row = sheet.rows.len() + header;
        sheet.layout.export_footer = fields
            .enumerate()
            .map(|(column, field)| {
                let Some(aggregate) = table.footer.get(field).copied() else {
                    return footer_label(column);
                };
                let result = footer_value(sheet, errors, column, aggregate);
                let value = match result {
                    Ok(value) => SourceValue::Number { value },
                    Err(error) => {
                        errors.insert((footer_row, column), error);
                        SourceValue::Empty
                    }
                };
                let mut cell = SourceCell {
                    value,
                    formula: Some(footer_formula(sheet, column, aggregate)),
                    ..SourceCell::default()
                };
                if aggregate == FooterAggregate::Count {
                    // A count is not a measurement in the column's unit.
                    cell.style.number_format = Some("General".into());
                }
                cell
            })
            .collect();
    }

    pub(super) fn imported_output_columns(
        &self,
        sheet: &InteropSheetMetadata,
        fields: &[&FieldDefinition],
        (values_only, profile): (bool, OutputProfile),
    ) -> Vec<SourceColumn> {
        let schema = SchemaId::from(sheet.schema_id.clone());
        sheet
            .columns
            .iter()
            .zip(fields)
            .map(|(column, field)| SourceColumn {
                name: column.name.clone(),
                width: if values_only {
                    None
                } else {
                    crate::interop_date_format::column_width(
                        &self.presentation,
                        &schema,
                        &field.id,
                        column.width,
                    )
                },
                number_format: if values_only || profile == OutputProfile::TextCapacity {
                    None
                } else {
                    field.number_format.clone()
                },
            })
            .collect()
    }
}

fn footer_label(column: usize) -> SourceCell {
    let value = if column == 0 {
        SourceValue::Text {
            value: "Total".into(),
        }
    } else {
        SourceValue::Empty
    };
    SourceCell {
        value,
        ..SourceCell::default()
    }
}

fn footer_formula(sheet: &SourceSheet, column: usize, aggregate: FooterAggregate) -> String {
    if sheet.rows.is_empty() {
        return match aggregate {
            FooterAggregate::Average => "0/0",
            _ => "0",
        }
        .into();
    }
    let function = match aggregate {
        FooterAggregate::Sum => "SUM",
        FooterAggregate::Average => "AVERAGE",
        FooterAggregate::Count => "COUNT",
        FooterAggregate::Minimum => "MIN",
        FooterAggregate::Maximum => "MAX",
    };
    let letter = column_name(column);
    let first = sheet.layout.rows_above_header as usize + usize::from(sheet.has_header) + 1;
    let last = first + sheet.rows.len() - 1;
    format!("{function}({letter}{first}:{letter}{last})")
}

fn footer_value(
    sheet: &SourceSheet,
    errors: &CachedErrors,
    column: usize,
    aggregate: FooterAggregate,
) -> Result<f64, CellFailureCode> {
    if aggregate != FooterAggregate::Count {
        let header = usize::from(sheet.has_header);
        if let Some(error) =
            (0..sheet.rows.len()).find_map(|row| errors.get(&(row + header, column)))
        {
            return Err(*error);
        }
    }
    let numbers = sheet.rows.iter().filter_map(|row| match row[column].value {
        SourceValue::Number { value } => Some(value),
        _ => None,
    });
    let value = match aggregate {
        FooterAggregate::Sum => numbers.sum(),
        FooterAggregate::Count => {
            f64::from(u32::try_from(numbers.count()).expect("XLSX row bound"))
        }
        FooterAggregate::Average => {
            let (sum, count) =
                numbers.fold((0.0, 0.0), |(sum, count), value| (sum + value, count + 1.0));
            if count == 0.0 {
                return Err(CellFailureCode::DivisionByZero);
            }
            sum / count
        }
        FooterAggregate::Minimum => numbers.reduce(f64::min).unwrap_or(0.0),
        FooterAggregate::Maximum => numbers.reduce(f64::max).unwrap_or(0.0),
    };
    value
        .is_finite()
        .then_some(value)
        .ok_or(CellFailureCode::Number)
}

pub(super) fn install_import_presentation(
    runtime: DesignerRuntime,
    store: PresentationStore,
    date_formats: Vec<(SchemaId, FieldId, DateFormat)>,
    occurrence_id: &str,
) -> Result<DesignerRuntime, DesignerError> {
    // Palette and cell bounds are enforced before the store is admitted.
    // A field date format changes the document, so only then is the import
    // admitted again; otherwise the admitted runtime takes the store as is.
    let profile = runtime.profile;
    let mut runtime = if date_formats.is_empty() {
        runtime
    } else {
        let mut document = runtime.session.export_snapshot().into_document();
        drop(runtime);
        for (schema, field, format) in date_formats {
            document
                .schemas
                .get_mut(&schema)
                .expect("import schema")
                .fields
                .get_mut(&field)
                .expect("import field")
                .date_format = Some(format);
        }
        match profile {
            SessionProfile::WorkingSize => {
                DesignerRuntime::from_document_working_size(document, occurrence_id)?
            }
            SessionProfile::Ordinary => DesignerRuntime::from_document(document, occurrence_id)?,
            SessionProfile::TextCapacity => {
                unreachable!("capacity presentation remains in metadata")
            }
        }
    };
    runtime.set_presentation(store)?;
    Ok(runtime)
}

pub(super) fn import_xlsx_table(
    source: &SourceSheet,
    sheet: &InteropSheetMetadata,
    table: &mut TablePresentation,
) {
    table.title = source.layout.title.as_ref().map(|title| title.text.clone());
    if let Some(summary) = &source.layout.summary_row {
        table.footer.extend(summary.cells.iter().filter_map(|cell| {
            let field = sheet.columns.get(cell.column as usize)?;
            let aggregate = match cell.aggregate {
                SummaryAggregate::Total => FooterAggregate::Sum,
                SummaryAggregate::Average => FooterAggregate::Average,
                SummaryAggregate::Count => FooterAggregate::Count,
            };
            Some((FieldId::from(field.field_id.clone()), aggregate))
        }));
    }
    if source.layout.rows_above_header > 0 || !table.footer.is_empty() {
        table.xlsx_source_layout = Some(XlsxSourceLayout {
            header_row: source.layout.rows_above_header + 1,
            title_row: source.layout.title.as_ref().map(|title| title.row),
            total_row: source
                .layout
                .summary_row
                .as_ref()
                .map(|summary| summary.row),
            headers: sheet
                .columns
                .iter()
                .zip(&source.columns)
                .map(|(column, original)| {
                    (
                        FieldId::from(column.field_id.clone()),
                        original.name.clone(),
                    )
                })
                .collect(),
        });
    }
}

pub(super) fn normalize_import_fill(fill: &str) -> Option<String> {
    if !matches!(fill.len(), 6 | 8) || !fill.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let rgb = if fill.len() == 8 { &fill[2..] } else { fill };
    Some(format!("#{}", rgb.to_ascii_uppercase()))
}
