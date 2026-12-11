//! Outbound scalar projection for native tables. Stored presentation supplies
//! supported formatting; the resident snapshot owns every value.
use std::collections::{BTreeMap, BTreeSet};

use tachiko_workspace_engine::{ColumnRef, Document, FieldId, FieldRef, FieldType, Value};

use crate::interop_adapter::xlsx_cells::CachedErrors;
use crate::interop_adapter::{
    FidelityCategory, FidelityFinding, NativeTablesCheck, OutputProfile, SourceColumn, SourceSheet,
    SourceWorkbook, csv_formula_text, export_csv_for_profile, export_xlsx_for_profile,
    native_tables_caseless_key, native_tables_compatibility, native_tables_trim_worksheet_name,
    native_tables_xlsx_number_findings, st_xstring, validate_native_tables_csv,
    validate_native_tables_xlsx, validate_output_for_profile,
};
use crate::interop_document::{ExportCell, ExportColumn, column_letters, criterion_type};
use crate::{
    CollectionSpec, DesignerError, DesignerResponse, DesignerRuntime, DesignerWireReply,
    SpreadsheetExportProjection,
};

mod formula_fidelity;
mod projected_rows;
pub(crate) use formula_fidelity::lookup_recalculates;
use formula_fidelity::{export_formula, retain_unique_lookup_keys};
use projected_rows::{ProjectedFormulas, ProjectionFormat, project_rows};

fn finding(
    category: FidelityCategory,
    code: &str,
    location: &str,
    message: String,
) -> FidelityFinding {
    FidelityFinding {
        category,
        code: code.into(),
        location: location.into(),
        message,
        blocking: false,
    }
}

fn refused(code: &str, location: &str, message: impl Into<String>) -> DesignerError {
    let mut finding = finding(
        FidelityCategory::UnsupportedSafeDisabled,
        code,
        location,
        message.into(),
    );
    finding.blocking = true;
    DesignerError::NativeTablesExport { finding }
}

fn scalar_mapping(document: &Document, spec: &CollectionSpec, format: ProjectionFormat) -> bool {
    !spec.columns.is_empty()
        && spec.columns.iter().all(|column| {
            matches!(
                column.field_type,
                FieldType::Text | FieldType::Number | FieldType::Boolean | FieldType::Date
            ) || (format == ProjectionFormat::Xlsx && column.field_type == FieldType::Auto)
        })
        && spec.entities.iter().all(|id| {
            let entity = &document.entities[id];
            spec.columns
                .iter()
                .all(|column| scalar_cell_mapping(entity.fields.get(&column.id), column))
        })
}

fn scalar_cell_mapping(value: Option<&Value>, column: &crate::ColumnSpec) -> bool {
    if column.field_type == FieldType::Auto {
        return !matches!(value, Some(Value::Reference(_)));
    }
    match value {
        None => !column.required,
        Some(Value::Text(_)) => column.field_type == FieldType::Text,
        Some(Value::Number(_)) => column.field_type == FieldType::Number,
        Some(Value::Formula(_)) => matches!(
            column.field_type,
            FieldType::Number | FieldType::Date | FieldType::Text
        ),
        Some(Value::Boolean(_)) => column.field_type == FieldType::Boolean,
        Some(Value::Date(_)) => column.field_type == FieldType::Date,
        Some(Value::Reference(_)) => false,
    }
}

/// Disclose every constrained field whose rule has no native spreadsheet
/// mapping. Values still export; nothing validates them after the transfer.
fn constraint_findings(
    document: &Document,
    spec: &CollectionSpec,
    ledger: &mut Vec<FidelityFinding>,
) {
    for field in document.schemas[spec.summary.id.as_str()].fields.values() {
        let requirement = match &field.constraint {
            tachiko_workspace_engine::FieldConstraint::None => continue,
            tachiko_workspace_engine::FieldConstraint::TextLiteralSet { values } => {
                format!("allowed values: {}", values.join(", "))
            }
            tachiko_workspace_engine::FieldConstraint::NumberInclusiveRange { min, max } => {
                format!("allowed range: {} to {}", min.get(), max.get())
            }
        };
        ledger.push(finding(
            FidelityCategory::LossyOnExport,
            "native_tables_field_constraint_excluded",
            &format!("collection {}/field {}", spec.summary.id, field.id),
            format!(
                "Field constraint ({requirement}) has no native spreadsheet mapping; its values export unchanged and the spreadsheet does not validate them."
            ),
        ));
    }
}

/// Workbook-wide exclusions that no native spreadsheet mapping carries.
fn exclusion_findings(ledger: &mut Vec<FidelityFinding>) {
    for (code, message) in [
        (
            "native_tables_grouped_sum_definitions_excluded",
            "Keyed-grouped-sum definitions are excluded; retain the Tachiko source to preserve bindings.",
        ),
        (
            "native_tables_grouped_sum_results_excluded",
            "Keyed-grouped-sum calculated results are excluded; no calculated snapshots are emitted.",
        ),
        (
            "native_tables_reports_charts_excluded",
            "Reports and charts are excluded; this export contains native source tables only.",
        ),
        (
            "native_tables_session_history_excluded",
            "Session Undo/Redo history is excluded.",
        ),
        (
            "native_tables_sheet_presentation_excluded",
            "Stored bold, italic, fill, border sides, date formats, alignment, wrap and column widths are exported; other presentation and view sorting/filtering are excluded.",
        ),
    ] {
        ledger.push(finding(
            FidelityCategory::LossyOnExport,
            code,
            "workbook",
            message.into(),
        ));
    }
}

/// Disclose excluded constraints and the format's formula conversion.
fn collection_findings(
    document: &Document,
    spec: &CollectionSpec,
    ledger: &mut Vec<FidelityFinding>,
    csv: bool,
) {
    constraint_findings(document, spec, ledger);
    if csv
        && spec.entities.iter().any(|id| {
            spec.columns.iter().any(|column| {
                matches!(
                    document.entities[id].fields.get(&column.id),
                    Some(Value::Formula(_))
                )
            })
        })
    {
        ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_formula_values_only", &spec.summary.id,
                "Formula cells export their current computed value values; formula definitions are not written to the spreadsheet. Retain the Tachiko source to keep the formulas.".into()));
    }
}

fn xlsx_column_mapping(
    sheet: &SourceSheet,
    index: usize,
    quoted: &str,
    header_rows: usize,
    field_type: &FieldType,
) -> (String, ExportColumn) {
    let letters = column_letters(index);
    let has_footer = sheet
        .layout
        .export_footer
        .get(index)
        .is_some_and(|cell| cell.formula.is_some());
    let rows = sheet.rows.len();
    let mapping = ExportColumn::for_grid(
        quoted,
        &letters,
        (header_rows, rows),
        Some(field_type.clone()),
    )
    .with_footer(rows, has_footer);
    (letters, mapping)
}

fn write_formulas(
    document: &Document,
    specs: &[&CollectionSpec],
    (sheets, formulas): (&mut [SourceSheet], &mut [ProjectedFormulas]),
    ledger: &mut Vec<FidelityFinding>,
    max_formulas: usize,
) {
    let mut addresses = BTreeMap::new();
    let mut columns = BTreeMap::new();
    let mut formula_counts = vec![0; specs.len()];
    for ((spec, sheet), count) in specs.iter().zip(sheets.iter()).zip(&mut formula_counts) {
        let quoted = sheet.name.replace('\'', "''");
        let header_rows = usize::from(sheet.has_header) + sheet.layout.rows_above_header as usize;
        for (j, column) in spec.columns.iter().enumerate() {
            let (letters, mapping) =
                xlsx_column_mapping(sheet, j, &quoted, header_rows, &column.field_type);
            let reference = ColumnRef::new(spec.summary.id.clone(), column.id.clone());
            columns.insert(reference, mapping);
            for (i, entity) in spec.entities.iter().enumerate() {
                let value = document.entities[entity].fields.get(&column.id);
                addresses.insert(
                    FieldRef::new(entity.clone(), column.id.clone()),
                    ExportCell::new(
                        quoted.clone(),
                        letters.clone(),
                        i + 1 + header_rows,
                        criterion_type(Some(&column.field_type), value),
                        column.field_type == FieldType::Date && !column.required,
                    )
                    .with_collection(&spec.summary.id),
                );
                *count += usize::from(matches!(value, Some(Value::Formula(_))));
            }
        }
    }
    if formula_counts.iter().sum::<usize>() > max_formulas {
        for (spec, count) in specs.iter().zip(formula_counts) {
            if count > 0 {
                ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_formula_value_only", &spec.summary.id,
                    format!("The workbook holds more than {} formulas, so they export as computed values. Retain the Tachiko source to keep the formulas.", crate::interop_adapter::MAX_FORMULAS)));
            }
        }
        return;
    }
    retain_unique_lookup_keys(document, specs, sheets, formulas);
    for ((spec, sheet), formulas) in specs.iter().zip(sheets.iter_mut()).zip(formulas) {
        let mut written = false;
        for (i, entity) in spec.entities.iter().enumerate() {
            for (j, column) in spec.columns.iter().enumerate() {
                let Some(Value::Formula(expression)) =
                    document.entities[entity].fields.get(&column.id)
                else {
                    continue;
                };
                let target = FieldRef::new(entity.clone(), column.id.clone());
                let location = format!(
                    "collection {}/field {}/row {entity}",
                    spec.summary.id, column.id
                );
                let reason = match export_formula(
                    expression,
                    &target,
                    document,
                    (&addresses, &columns),
                    (&location, formulas.live_lookups.contains(&(i, j))),
                ) {
                    Ok(text) => {
                        sheet.rows[i][j].formula = Some(text);
                        written = true;
                        continue;
                    }
                    Err(reason) => reason,
                };
                ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_formula_value_only", &location,
                    format!("Formula cell exports its current computed value only and will not recalculate in Excel: {reason}. Retain the Tachiko source to keep the formula.")));
            }
        }
        if written {
            ledger.push(finding(FidelityCategory::Converted, "native_tables_formulas_written", &spec.summary.id,
                "Formula cells export as Excel formulas over the exported cells, with their current computed value kept as the cached value.".into()));
        }
    }
}

fn safe_character(c: char) -> bool {
    c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')
}

fn mapped_base_name(source: &str, worksheet: bool) -> String {
    let cleaned: String = source
        .chars()
        .map(|c| {
            if !safe_character(c) || (worksheet && "[]:*?/\\".contains(c)) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = if worksheet {
        native_tables_trim_worksheet_name(&cleaned).to_owned()
    } else {
        cleaned
    };
    if cleaned.trim().is_empty() || (worksheet && st_xstring(&cleaned)) {
        if worksheet { "Table" } else { "Column" }.to_owned()
    } else {
        cleaned
    }
}

/// Reserve suffix space before truncating, and always test the complete name.
/// `BTreeSet` membership is only a lookup; allocation follows canonical order.
fn mapped_name(source: &str, worksheet: bool, used: &mut BTreeSet<String>) -> String {
    let base = mapped_base_name(source, worksheet);
    for serial in 1.. {
        let suffix = if serial == 1 {
            String::new()
        } else {
            format!(" ({serial})")
        };
        let prefix: String = if worksheet {
            base.chars()
                .take(31 - suffix.chars().count())
                .collect::<String>()
                .trim_end_matches('\'')
                .to_owned()
        } else {
            base.clone()
        };
        let candidate = format!("{prefix}{suffix}");
        if used.insert(native_tables_caseless_key(&candidate)) {
            return candidate;
        }
    }
    unreachable!("the finite export profile cannot exhaust name suffixes")
}

#[allow(clippy::too_many_lines)] // One sheet: names, columns with stored widths, and styled rows.
fn project_sheet(
    runtime: &DesignerRuntime,
    document: &Document,
    spec: &CollectionSpec,
    format: ProjectionFormat,
    names: &mut BTreeSet<String>,
    ledger: &mut Vec<FidelityFinding>,
) -> Result<(SourceSheet, ProjectedFormulas), DesignerError> {
    let csv = format == ProjectionFormat::Csv;
    let name = if csv {
        mapped_name(&spec.summary.display_name, true, names)
    } else {
        native_tables_compatibility(
            NativeTablesCheck::Name {
                value: &spec.summary.display_name,
                worksheet: true,
                used: names,
                allocate: true,
            },
            &format!("collection {}/sheet-name", spec.summary.id),
        )
        .map_err(|finding| DesignerError::NativeTablesExport { finding })?
        .name
    };
    // CSV has no worksheet name, but keeping this deterministic internal name
    // lets the same rectangular validator check both projections.
    if !csv {
        ledger.push(finding(
            FidelityCategory::Converted,
            "native_tables_worksheet_name",
            &spec.summary.id,
            format!(
                "Worksheet name {:?} mapped to {name:?}.",
                spec.summary.display_name
            ),
        ));
    }
    let mut headers = BTreeSet::new();
    let source_layout = runtime.xlsx_source_layout(&spec.summary.id);
    let columns = spec
        .columns
        .iter()
        .map(|column| {
            if csv {
                native_tables_compatibility(
                    NativeTablesCheck::CsvText(&column.display_name),
                    &format!("collection {}/header/field {}", spec.summary.id, column.id),
                )
                .map_err(|finding| DesignerError::NativeTablesExport { finding })?;
            }
            // Test the source too: sanitization must never bypass injection refusal.
            if csv && csv_formula_text(&column.display_name) {
                return Err(refused(
                    "native_tables_csv_formula_text",
                    column.id.as_str(),
                    "CSV header could be interpreted as a spreadsheet formula; use typed XLSX.",
                ));
            }
            let label = source_layout
                .filter(|_| !csv && !column.display_name_explicit)
                .and_then(|layout| layout.headers.get(&column.id))
                .unwrap_or(&column.display_name);
            let name = if csv {
                mapped_name(label, false, &mut headers)
            } else {
                xlsx_header(label, &mut headers, &spec.summary.id, &column.id)?
            };
            if name != *label {
                ledger.push(finding(
                    FidelityCategory::Converted,
                    "native_tables_header_name",
                    &format!("{}/{}", spec.summary.id, column.id),
                    format!("Header {label:?} mapped to {name:?}; headers are never truncated."),
                ));
            }
            Ok(SourceColumn {
                name,
                width: if csv {
                    None
                } else {
                    crate::interop_date_format::column_width(
                        &runtime.presentation,
                        &document.schemas[spec.summary.id.as_str()].id,
                        &column.id,
                        None,
                    )
                },
                number_format: document.schemas[spec.summary.id.as_str()].fields[&column.id]
                    .number_format
                    .clone(),
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    project_sheet_rows(runtime, document, spec, format, (name, columns))
}

fn xlsx_header(
    label: &str,
    headers: &mut BTreeSet<String>,
    collection: &str,
    field: &FieldId,
) -> Result<String, DesignerError> {
    native_tables_compatibility(
        NativeTablesCheck::Name {
            value: label,
            worksheet: false,
            used: headers,
            allocate: true,
        },
        &format!("collection {collection}/header/field {field}"),
    )
    .map(|checked| checked.name)
    .map_err(|finding| DesignerError::NativeTablesExport { finding })
}

fn project_sheet_rows(
    runtime: &DesignerRuntime,
    document: &Document,
    spec: &CollectionSpec,
    format: ProjectionFormat,
    (name, columns): (String, Vec<SourceColumn>),
) -> Result<(SourceSheet, ProjectedFormulas), DesignerError> {
    let has_header =
        format != ProjectionFormat::Xlsx || !document.schemas[spec.summary.id.as_str()].headerless;
    let (rows, mut formulas) = project_rows(runtime, document, spec, format, has_header)?;
    let mut sheet = SourceSheet {
        name,
        has_header,
        columns,
        rows,
        layout: runtime.export_native_visibility(spec, format == ProjectionFormat::Csv),
    };
    if format == ProjectionFormat::Xlsx {
        let schema = &spec.summary.id;
        runtime.add_xlsx_table_rows(
            schema,
            spec.columns.iter().map(|column| &column.id),
            &mut sheet,
            &mut formulas.errors,
        );
    }
    Ok((sheet, formulas))
}

impl DesignerRuntime {
    /// Export every native scalar collection in the order clients see.
    /// Fields and rows use the runtime's canonical stable-identity order.
    ///
    /// # Errors
    /// Refuses stale revisions, unknown active collections, mixed documents,
    /// formula cells without a current Number and output bounds. Reference
    /// collections have no native mapping.
    pub fn export_native_tables_workbook(
        &self,
        expected_revision: &str,
        collection: &str,
    ) -> Result<SourceWorkbook, DesignerError> {
        self.native_tables_workbook(expected_revision, collection, ProjectionFormat::Workbook)
            .map(|(workbook, _)| workbook)
    }

    /// Export only the selected collection, including absent optional scalars.
    ///
    /// # Errors
    /// Refuses stale revisions, unknown/non-scalar collections and output bounds.
    /// The CSV encoder additionally refuses formula-leading Text and headers.
    pub fn export_native_tables_csv_workbook(
        &self,
        expected_revision: &str,
        collection: &str,
    ) -> Result<SourceWorkbook, DesignerError> {
        self.native_tables_workbook(expected_revision, collection, ProjectionFormat::Csv)
            .map(|(workbook, _)| workbook)
    }

    #[allow(clippy::too_many_lines)] // One ordered projection, including working-size preflight.
    fn native_tables_workbook(
        &self,
        expected_revision: &str,
        collection: &str,
        format: ProjectionFormat,
    ) -> Result<(SourceWorkbook, Vec<CachedErrors>), DesignerError> {
        self.check_revision(expected_revision)?;
        let csv = format == ProjectionFormat::Csv;
        let selected = self.collection_spec(collection).map_err(|_| {
            refused(
                "native_tables_unknown_collection",
                collection,
                "Requested collection is unavailable.",
            )
        })?;
        let snapshot = self.session.export_snapshot();
        let document = snapshot.document();
        let working = self.profile == crate::capacity::SessionProfile::WorkingSize;
        let profile = if working {
            OutputProfile::WorkingSize
        } else {
            OutputProfile::NativeTables
        };
        if working {
            let specs = self
                .collection_specs
                .values()
                .filter(|spec| !csv || spec.summary.id == selected.summary.id)
                .collect::<Vec<_>>();
            let limits = self.capacity_limits();
            crate::capacity::check_limit(
                crate::CapacityLimit::Collections,
                limits.collections,
                specs.len(),
                None,
            )?;
            let mut rows = 0;
            let mut formulas = 0;
            for spec in specs {
                crate::capacity::check_limit(
                    crate::CapacityLimit::TableFields,
                    limits.table_fields,
                    spec.columns.len(),
                    Some(&spec.summary.id),
                )?;
                crate::capacity::check_limit(
                    crate::CapacityLimit::TableRows,
                    limits.table_rows,
                    spec.entities.len(),
                    Some(&spec.summary.id),
                )?;
                rows += spec.entities.len();
                formulas += spec
                    .entities
                    .iter()
                    .map(|id| {
                        document.entities[id]
                            .fields
                            .values()
                            .filter(|value| matches!(value, Value::Formula(_)))
                            .count()
                    })
                    .sum::<usize>();
            }
            crate::capacity::check_limit(
                crate::CapacityLimit::TotalEntities,
                limits.total_entities,
                rows,
                None,
            )?;
            crate::capacity::check_limit(
                crate::CapacityLimit::Formulas,
                limits.formulas,
                formulas,
                None,
            )?;
        }
        let mut ledger = vec![finding(FidelityCategory::NativeEquivalent, "native_tables_outbound_profile", "workbook",
            if working { "Native scalar output uses the working-size geometry, with 8 MiB encoded and 24 MiB expanded XLSX bounds." } else { "Native scalar output: at most 32 collections, 32 columns, 128 rows per collection, 1,024 total rows, 8 MiB encoded bytes and 24 MiB expanded XLSX. The shared incoming geometry is 32 sheets, 32 columns, 128 rows per sheet and 1,024 total rows, with separate 2 MiB source/8 MiB expanded bounds; its restricted Text-capacity exception is unchanged. Larger output is not promised reimportable." }.into())];
        let (mut sheets, mut formulas) = (Vec::new(), Vec::new());
        let mut exported = Vec::new();
        let mut names = BTreeSet::new();
        for collection in &self.collections {
            let key = &collection.key;
            let spec = &self.collection_specs[key];
            if csv && spec.summary.id != selected.summary.id {
                ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_csv_collection_excluded", &spec.summary.id,
                    format!("CSV excludes collection {:?} ({key}); only the requested collection is exported.", spec.summary.display_name)));
                continue;
            }
            if !scalar_mapping(document, spec, format) {
                return Err(refused(
                    "native_tables_unmapped_collection",
                    &spec.summary.id,
                    format!(
                        "Collection {key:?} has no native scalar mapping; XLSX refuses mixed documents, and CSV requires an eligible selected collection."
                    ),
                ));
            }
            collection_findings(document, spec, &mut ledger, csv);
            // Canonical specs are Rust-derived; the client supplies no names,
            // identity mapping, row order or values.
            let (sheet, projected) =
                project_sheet(self, document, spec, format, &mut names, &mut ledger)?;
            sheets.push(sheet);
            formulas.push(projected);
            exported.push(spec);
        }
        if !csv {
            write_formulas(
                document,
                &exported,
                (&mut sheets, &mut formulas),
                &mut ledger,
                if working {
                    crate::capacity::WORKING_LIMITS.formulas
                } else {
                    crate::interop_adapter::MAX_FORMULAS
                },
            );
        }
        exclusion_findings(&mut ledger);
        for id in document.keyed_grouped_sum_definitions.keys() {
            ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_saved_grouped_sum_excluded", id.as_str(),
                format!("Saved keyed-grouped-sum definition {id} and its calculated results are excluded.")));
        }
        if csv {
            ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_csv_values_only", collection,
                "CSV exports scalar lexical values only: typing and per-column number formats are not carried. Formula-leading Text or headers are refused; use typed XLSX.".into()));
            // Either state alone is ambiguous on readback. Populated nonempty
            // Text and empty tables have no value-level loss to disclose.
            if selected.columns.iter().any(|column| {
                !column.required
                    && column.field_type == FieldType::Text
                    && selected.entities.iter().any(|id| {
                        match document.entities[id].fields.get(&column.id) {
                            None => true,
                            Some(Value::Text(value)) => value.is_empty(),
                            _ => false,
                        }
                    })
            }) {
                ledger.push(finding(FidelityCategory::LossyOnExport, "native_tables_csv_blank_empty_text", &selected.summary.id,
                    "CSV cannot distinguish an absent optional Text value from present empty Text; both export as an empty field. Retain the Tachiko source to preserve presence.".into()));
            }
            ledger.push(finding(FidelityCategory::NativeEquivalent, "native_tables_csv_number_precision", collection,
                "CSV keeps full binary64 Number precision in shortest round-trip decimal text, including subnormal values. A spreadsheet application may infer types or round values when opening CSV.".into()));
        }
        let mut workbook = SourceWorkbook { sheets, ledger };
        if csv {
            validate_native_tables_csv(&workbook.sheets[0])
                .map_err(|finding| DesignerError::NativeTablesExport { finding })?;
        } else {
            (if working {
                crate::interop_adapter::validate_xlsx_compatibility(&workbook)
            } else {
                validate_native_tables_xlsx(&workbook)
            })
            .map_err(|finding| DesignerError::NativeTablesExport { finding })?;
            let precision_findings = native_tables_xlsx_number_findings(&workbook);
            workbook.ledger.extend(precision_findings);
        }
        validate_output_for_profile(&workbook, profile).map_err(|error| {
            if let (true, crate::interop_adapter::InteropError::Capacity(capacity)) =
                (working, &error)
            {
                return DesignerError::CapacityExceeded(capacity.clone());
            }
            refused(
                "native_tables_output_refused",
                "workbook",
                error.to_string(),
            )
        })?;
        let errors = formulas.into_iter().map(|sheet| sheet.errors).collect();
        Ok((workbook, errors))
    }
}

/// Both transports call the same encoder and return its exact receipt/ledger.
pub(crate) fn encode_native_tables_spreadsheet(
    runtime: &DesignerRuntime,
    revision: &str,
    collection: &str,
    csv: bool,
) -> Result<(DesignerResponse, Vec<u8>), DesignerError> {
    let format = if csv {
        ProjectionFormat::Csv
    } else {
        ProjectionFormat::Xlsx
    };
    let (workbook, errors) = runtime.native_tables_workbook(revision, collection, format)?;
    let profile = if runtime.profile == crate::capacity::SessionProfile::WorkingSize {
        OutputProfile::WorkingSize
    } else {
        OutputProfile::NativeTables
    };
    let bytes = if csv {
        export_csv_for_profile(&workbook.sheets[0], profile)
    } else {
        export_xlsx_for_profile((&workbook, errors.as_slice()), profile)
    }
    .map_err(|error| {
        if let (
            OutputProfile::WorkingSize,
            crate::interop_adapter::InteropError::Capacity(capacity),
        ) = (profile, &error)
        {
            return DesignerError::CapacityExceeded(capacity.clone());
        }
        refused(
            "native_tables_output_refused",
            collection,
            error.to_string(),
        )
    })?;
    crate::enforce_project_transfer_limit(bytes.len())?;
    let reply = DesignerWireReply::Ok {
        response: DesignerResponse::SpreadsheetExported(SpreadsheetExportProjection {
            revision: revision.into(),
            byte_length: bytes.len(),
            ledger: workbook.ledger,
        }),
    };
    // Keep the existing complete receipt envelope bound. Refuse with a native
    // finding before either transport can return a generic size failure.
    crate::ensure_wire_reply_size(&reply, runtime.profile).map_err(|error| {
        refused(
            "native_tables_receipt_bounds",
            "workbook",
            error.to_string(),
        )
    })?;
    let DesignerWireReply::Ok { response } = reply else {
        unreachable!("constructed success receipt")
    };
    Ok((response, bytes))
}
