//! Work #598: optional Date and Boolean fields in native tables admit the same
//! blank, clear, requiredness, export and import authority as optional Text and
//! Number (ADR-0045 amendment). Blank stays distinct from `false` and any date.
use super::interop_adapter::{
    CellStyle, SourceCell, SourceColumn, SourceLayout, SourceSheet, SourceValue, SourceWorkbook,
};
use super::{
    CalculationProjection, Date, DesignerRequest, DesignerResponse, DesignerRuntime, FieldTarget,
    ImportFieldType, ImportSelection, NewTableColumnInput, PasteCellInput, RowInitializer,
    ScalarEditInput, StoredValueProjection, TableProjection, import_workbook,
};

const OCCURRENCE: &str = "00000000-0000-4000-8000-000000000598";
const NEXT: &str = "00000000-0000-4000-8000-000000000599";

fn column(name: &str, field_type: &str, required: bool) -> NewTableColumnInput {
    NewTableColumnInput {
        name: name.into(),
        field_type: field_type.into(),
        required,
    }
}

/// A required Name plus optional Due (Date) and Done (Boolean) columns.
fn fixture() -> (DesignerRuntime, String, Vec<String>) {
    let runtime = DesignerRuntime::new_table(
        OCCURRENCE,
        "Tasks",
        &[
            column("Name", "text", true),
            column("Due", "date", false),
            column("Done", "boolean", false),
        ],
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let columns = runtime.query_table(&collection).unwrap().columns;
    let ids = columns.iter().map(|column| column.id.clone()).collect();
    (runtime, collection, ids)
}

fn insert_named_row(runtime: &mut DesignerRuntime, collection: &str, name_field: &str, name: &str) {
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row(
            (None, 1),
            &revision,
            collection,
            &[RowInitializer {
                field: name_field.into(),
                input: ScalarEditInput::Text { value: name.into() },
            }],
        )
        .unwrap();
}

fn table(runtime: &DesignerRuntime, collection: &str) -> TableProjection {
    runtime.query_table(collection).unwrap()
}

fn row_ids(runtime: &DesignerRuntime, collection: &str) -> Vec<String> {
    table(runtime, collection)
        .rows
        .into_iter()
        .map(|row| row.id)
        .collect()
}

fn blank_fields(runtime: &DesignerRuntime, collection: &str, row: usize) -> Vec<String> {
    table(runtime, collection).rows[row].blank_fields.clone()
}

fn edit(runtime: &mut DesignerRuntime, entity: &str, field: &str, input: ScalarEditInput) {
    let expected_revision = runtime.current_revision().to_owned();
    runtime
        .handle(DesignerRequest::EditScalar {
            expected_revision,
            target: FieldTarget {
                entity: entity.into(),
                field: field.into(),
            },
            input,
        })
        .unwrap();
}

fn history(runtime: &mut DesignerRuntime, redo: bool) {
    let expected_revision = runtime.current_revision().to_owned();
    runtime
        .handle(if redo {
            DesignerRequest::Redo { expected_revision }
        } else {
            DesignerRequest::Undo { expected_revision }
        })
        .unwrap();
}

fn formula_fixture(index: usize, source: &str) -> (DesignerRuntime, String, FieldTarget) {
    let (mut runtime, collection, ids) = fixture();
    insert_named_row(&mut runtime, &collection, &ids[0], "Initial name");
    let target = FieldTarget {
        entity: row_ids(&runtime, &collection)[0].clone(),
        field: ids[index].clone(),
    };
    runtime
        .handle(DesignerRequest::FormulaUpdate {
            authored: None,
            expected_revision: runtime.current_revision().into(),
            target: target.clone(),
            source: source.into(),
        })
        .unwrap();
    (runtime, collection, target)
}

fn assert_formula_overwrite_and_undo(
    runtime: &mut DesignerRuntime,
    collection: &str,
    index: usize,
    request: DesignerRequest,
    replacement: &StoredValueProjection,
    result: &StoredValueProjection,
) {
    let before = table(runtime, collection).rows[0].fields[index].clone();
    assert!(before.formula.is_some());
    assert!(matches!(
        before.calculated.as_ref(),
        Some(CalculationProjection::Value { result: Some(actual), .. }) if actual == result
    ));

    runtime.handle(request).unwrap();
    let after = &table(runtime, collection).rows[0].fields[index];
    assert_eq!(after.stored.as_ref(), Some(replacement));
    assert!(after.formula.is_none());

    history(runtime, false);
    let restored = &table(runtime, collection).rows[0].fields[index];
    assert_eq!(restored.formula, before.formula);
    assert_eq!(restored.calculated, before.calculated);
}

fn overwrite_text_formula(paste: bool) {
    let (mut runtime, collection, target) = formula_fixture(0, "=IF(1=1,\"Bulk\",\"Retail\")");
    let expected_revision = runtime.current_revision().into();
    let request = if paste {
        DesignerRequest::PasteCells {
            expected_revision,
            collection: collection.clone(),
            start_entity: Some(target.entity),
            start_field: target.field,
            rows: vec![vec![PasteCellInput::from("Acme")]],
        }
    } else {
        DesignerRequest::EditScalar {
            expected_revision,
            target,
            input: ScalarEditInput::Text {
                value: "Acme".into(),
            },
        }
    };
    assert_formula_overwrite_and_undo(
        &mut runtime,
        &collection,
        0,
        request,
        &StoredValueProjection::Text {
            value: "Acme".into(),
        },
        &StoredValueProjection::Text {
            value: "Bulk".into(),
        },
    );
}

#[test]
fn typed_formula_overwrite_text_edit() {
    overwrite_text_formula(false);
}

#[test]
fn typed_formula_overwrite_text_paste() {
    overwrite_text_formula(true);
}

#[test]
fn typed_formula_overwrite_date_edit() {
    let (mut runtime, collection, target) = formula_fixture(1, "=DATE(2026,12,1)");
    let expected_revision = runtime.current_revision().to_owned();
    assert!(
        runtime
            .handle(DesignerRequest::EditScalar {
                expected_revision: expected_revision.clone(),
                target: target.clone(),
                input: ScalarEditInput::Date {
                    value: "abc".into(),
                },
            })
            .is_err()
    );
    assert_eq!(runtime.current_revision(), expected_revision);
    assert_formula_overwrite_and_undo(
        &mut runtime,
        &collection,
        1,
        DesignerRequest::EditScalar {
            expected_revision,
            target,
            input: ScalarEditInput::Date {
                value: "2026-12-24".into(),
            },
        },
        &StoredValueProjection::Date {
            value: Date::parse("2026-12-24").unwrap(),
        },
        &StoredValueProjection::Date {
            value: Date::parse("2026-12-01").unwrap(),
        },
    );
}

#[test]
fn optional_date_and_boolean_blank_set_clear_and_undo_redo_restore_exact_blanks() {
    let (mut runtime, collection, ids) = fixture();
    let (name, due, done) = (&ids[0], &ids[1], &ids[2]);
    insert_named_row(&mut runtime, &collection, name, "alpha");
    let row = row_ids(&runtime, &collection)[0].clone();
    assert_eq!(
        blank_fields(&runtime, &collection, 0),
        [due.clone(), done.clone()]
    );

    edit(
        &mut runtime,
        &row,
        due,
        ScalarEditInput::Date {
            value: "2026-10-31".into(),
        },
    );
    edit(
        &mut runtime,
        &row,
        done,
        ScalarEditInput::Boolean { value: false },
    );
    // A stored `false` is present, not blank.
    assert_eq!(blank_fields(&runtime, &collection, 0), Vec::<String>::new());

    edit(&mut runtime, &row, due, ScalarEditInput::Clear);
    assert_eq!(blank_fields(&runtime, &collection, 0), vec![due.clone()]);
    edit(&mut runtime, &row, done, ScalarEditInput::Clear);
    assert_eq!(
        blank_fields(&runtime, &collection, 0),
        vec![due.clone(), done.clone()]
    );

    // Undo walks back through each edit; redo replays them exactly.
    history(&mut runtime, false);
    assert_eq!(blank_fields(&runtime, &collection, 0), vec![due.clone()]);
    history(&mut runtime, false);
    assert_eq!(blank_fields(&runtime, &collection, 0), Vec::<String>::new());
    history(&mut runtime, false);
    assert_eq!(blank_fields(&runtime, &collection, 0), vec![done.clone()]);
    history(&mut runtime, false);
    assert_eq!(
        blank_fields(&runtime, &collection, 0),
        vec![due.clone(), done.clone()]
    );
    history(&mut runtime, true);
    assert_eq!(blank_fields(&runtime, &collection, 0), vec![done.clone()]);
    history(&mut runtime, true);
    assert_eq!(blank_fields(&runtime, &collection, 0), Vec::<String>::new());
}

#[test]
fn optional_date_column_added_to_rows_is_blank_then_requiredness_follows_text_and_number() {
    let (mut runtime, collection, ids) = fixture();
    let name = ids[0].clone();
    insert_named_row(&mut runtime, &collection, &name, "alpha");
    insert_named_row(&mut runtime, &collection, &name, "beta");
    let revision = runtime.current_revision().to_owned();
    runtime
        .handle(DesignerRequest::AddColumn {
            expected_revision: revision,
            collection: collection.clone(),
            name: "Start".into(),
            field_type: "date".into(),
            required: false,
            initializers: Vec::new(),
        })
        .unwrap();
    let projection = table(&runtime, &collection);
    let start = projection.columns[3].id.clone();
    assert!(!projection.columns[3].required);
    // Rows also keep their blank Due and Done cells from the fixture.
    let blank = vec![ids[1].clone(), ids[2].clone(), start.clone()];
    assert_eq!(blank_fields(&runtime, &collection, 0), blank);
    assert_eq!(blank_fields(&runtime, &collection, 1), blank);

    let revision = runtime.current_revision().to_owned();
    let refusal = runtime
        .handle(DesignerRequest::SetColumnRequiredness {
            expected_revision: revision.clone(),
            collection: collection.clone(),
            field: start.clone(),
            required: true,
        })
        .unwrap_err();
    assert_eq!(
        refusal.failure_projection(&revision).code,
        "required_values_missing"
    );
    assert!(!table(&runtime, &collection).columns[3].required);

    let entities = row_ids(&runtime, &collection);
    edit(
        &mut runtime,
        &entities[0],
        &start,
        ScalarEditInput::Date {
            value: "2026-10-01".into(),
        },
    );
    let revision = runtime.current_revision().to_owned();
    let refusal = runtime
        .handle(DesignerRequest::SetColumnRequiredness {
            expected_revision: revision.clone(),
            collection: collection.clone(),
            field: start.clone(),
            required: true,
        })
        .unwrap_err();
    assert_eq!(
        refusal.failure_projection(&revision).code,
        "required_values_missing"
    );
    edit(
        &mut runtime,
        &entities[1],
        &start,
        ScalarEditInput::Date {
            value: "2026-10-02".into(),
        },
    );
    let revision = runtime.current_revision().to_owned();
    runtime
        .handle(DesignerRequest::SetColumnRequiredness {
            expected_revision: revision,
            collection: collection.clone(),
            field: start.clone(),
            required: true,
        })
        .unwrap();
    assert!(table(&runtime, &collection).columns[3].required);
}

#[test]
fn blank_boolean_is_not_zero_and_blank_date_is_probed_by_isblank() {
    let (mut runtime, collection, ids) = fixture();
    let (name, due, done) = (ids[0].clone(), ids[1].clone(), ids[2].clone());
    insert_named_row(&mut runtime, &collection, &name, "alpha");
    let row = row_ids(&runtime, &collection)[0].clone();
    let revision = runtime.current_revision().to_owned();
    runtime
        .handle(DesignerRequest::AddColumn {
            expected_revision: revision,
            collection: collection.clone(),
            name: "Calc".into(),
            field_type: "number".into(),
            required: false,
            initializers: Vec::new(),
        })
        .unwrap();
    let calc = table(&runtime, &collection).columns[3].id.clone();
    let target = FieldTarget {
        entity: row.clone(),
        field: calc.clone(),
    };

    // A blank Boolean is not a Number: arithmetic on it is a type mismatch, never 0.
    let revision = runtime.current_revision().to_owned();
    let error = runtime
        .update_formula(&revision, &target, "[.done] + 1")
        .expect_err("a blank Boolean never reads as 0");
    assert_eq!(
        error.failure_projection(&revision).code,
        "formula_type_mismatch"
    );

    // ISBLANK probes presence on any type; a blank Date and a blank Boolean are blank.
    let revision = runtime.current_revision().to_owned();
    runtime
        .update_formula(&revision, &target, "IF(ISBLANK([.due]), 1, 0)")
        .unwrap();
    let field = table(&runtime, &collection).rows[0]
        .fields
        .iter()
        .find(|f| f.target.field == calc)
        .unwrap()
        .calculated
        .clone();
    assert_eq!(
        field,
        Some(CalculationProjection::Value {
            value: 1.0,
            result: None
        })
    );
    assert_eq!(blank_fields(&runtime, &collection, 0), [due, done]);
}

fn blank_optional_workbook(columns: &[&str], rows: &[Vec<SourceValue>]) -> SourceWorkbook {
    let cell = |value: SourceValue| SourceCell {
        value,
        formula: None,
        style: CellStyle::default(),
    };
    SourceWorkbook {
        ledger: Vec::new(),
        sheets: vec![SourceSheet {
            name: "Tasks".into(),
            has_header: true,
            columns: columns
                .iter()
                .map(|name| SourceColumn {
                    name: (*name).into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().cloned().map(cell).collect())
                .collect(),
            layout: SourceLayout::default(),
        }],
    }
}

#[test]
fn imported_optional_date_and_boolean_columns_project_as_a_native_table() {
    let workbook = blank_optional_workbook(
        &["Name", "Due", "Done"],
        &[
            vec![
                SourceValue::Text {
                    value: "alpha".into(),
                },
                SourceValue::Date {
                    value: "2026-10-01".into(),
                },
                SourceValue::Boolean { value: true },
            ],
            vec![
                SourceValue::Text {
                    value: "beta".into(),
                },
                SourceValue::Empty,
                SourceValue::Empty,
            ],
        ],
    );
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Date,
            ImportFieldType::Boolean,
        ]],
        extra_columns: vec![Vec::new()],
    };
    let (mut runtime, projection) = import_workbook(&workbook, &selection, NEXT).unwrap();
    let collection = projection.opened.bootstrap.default_collection.clone();
    let imported = table(&runtime, &collection);
    assert_eq!(imported.native_table_profile, Some(true));
    assert!(!imported.columns[1].required);
    assert!(!imported.columns[2].required);
    assert_eq!(blank_fields(&runtime, &collection, 1).len(), 2);

    let revision = runtime.current_revision().to_owned();
    runtime
        .handle(DesignerRequest::InsertRow {
            count: None,
            position: None,
            expected_revision: revision,
            collection: collection.clone(),
            initializers: vec![RowInitializer {
                field: imported.columns[0].id.clone(),
                input: ScalarEditInput::Text {
                    value: "gamma".into(),
                },
            }],
        })
        .unwrap();
    assert_eq!(table(&runtime, &collection).rows.len(), 3);

    let revision = runtime.current_revision().to_owned();
    let response = runtime
        .handle(DesignerRequest::AddColumn {
            expected_revision: revision,
            collection: collection.clone(),
            name: "Note".into(),
            field_type: "text".into(),
            required: false,
            initializers: Vec::new(),
        })
        .unwrap();
    assert!(matches!(response, DesignerResponse::Published(_)));
    assert_eq!(table(&runtime, &collection).columns.len(), 4);
}

#[test]
fn native_export_writes_empty_cells_for_blank_date_and_boolean_without_refusal() {
    let (mut runtime, collection, ids) = fixture();
    let name = ids[0].clone();
    insert_named_row(&mut runtime, &collection, &name, "alpha");
    insert_named_row(&mut runtime, &collection, &name, "beta");
    let row = row_ids(&runtime, &collection)[0].clone();
    edit(
        &mut runtime,
        &row,
        &ids[1],
        ScalarEditInput::Date {
            value: "2026-10-31".into(),
        },
    );
    let revision = runtime.current_revision().to_owned();

    for workbook in [
        runtime
            .export_native_tables_workbook(&revision, &collection)
            .unwrap(),
        runtime
            .export_native_tables_csv_workbook(&revision, &collection)
            .unwrap(),
    ] {
        assert!(!workbook.ledger.iter().any(|finding| finding.blocking));
        let sheet = &workbook.sheets[0];
        let blank = sheet
            .rows
            .iter()
            .find(|row| {
                row[0].value
                    == SourceValue::Text {
                        value: "beta".into(),
                    }
            })
            .unwrap();
        assert_eq!(blank[1].value, SourceValue::Empty);
        assert_eq!(blank[2].value, SourceValue::Empty);
        let set = sheet
            .rows
            .iter()
            .find(|row| {
                row[0].value
                    == SourceValue::Text {
                        value: "alpha".into(),
                    }
            })
            .unwrap();
        assert_eq!(
            set[1].value,
            SourceValue::Date {
                value: "2026-10-31".into()
            }
        );
        assert_eq!(set[2].value, SourceValue::Empty);
    }
}

#[test]
fn date_format_lifecycle_refusals_and_v3_roundtrip() {
    use tachiko_workspace_engine::DateFormat;
    let (mut runtime, collection, ids) = fixture();
    insert_named_row(&mut runtime, &collection, &ids[0], "alpha");
    let row = row_ids(&runtime, &collection)[0].clone();
    edit(
        &mut runtime,
        &row,
        &ids[1],
        ScalarEditInput::Date {
            value: "2026-11-07".into(),
        },
    );
    let set = |runtime: &mut DesignerRuntime, revision: String, field: &str, date_format| {
        runtime.handle(DesignerRequest::SetColumnDateFormat {
            expected_revision: revision,
            collection: collection.clone(),
            field: field.into(),
            date_format,
        })
    };
    let revision = runtime.current_revision().to_owned();
    let wrong_type = set(
        &mut runtime,
        revision.clone(),
        &ids[0],
        Some(DateFormat::Mdy),
    )
    .unwrap_err();
    assert_eq!(
        wrong_type.failure_projection(&revision).code,
        "invalid_number_format"
    );
    let no_change = set(&mut runtime, revision.clone(), &ids[1], None).unwrap_err();
    assert_eq!(no_change.failure_projection(&revision).code, "no_change");
    let stale = set(
        &mut runtime,
        "resident/999".into(),
        &ids[1],
        Some(DateFormat::Mdy),
    )
    .unwrap_err();
    assert_eq!(stale.failure_projection(&revision).code, "stale_revision");
    assert_eq!(runtime.current_revision(), revision);
    set(&mut runtime, revision, &ids[1], Some(DateFormat::YmdCjk)).unwrap();
    let projected = |runtime: &DesignerRuntime| table(runtime, &collection).columns[1].date_format;
    assert_eq!(projected(&runtime), Some(DateFormat::YmdCjk));
    history(&mut runtime, false);
    assert_eq!(projected(&runtime), None);
    history(&mut runtime, true);
    assert_eq!(projected(&runtime), Some(DateFormat::YmdCjk));
    let export = runtime
        .export_project_v3(runtime.current_revision())
        .unwrap();
    let mut reopened = None;
    super::open_project(&mut reopened, &export.bytes, OCCURRENCE).unwrap();
    let reopened = reopened.unwrap();
    assert_eq!(projected(&reopened), Some(DateFormat::YmdCjk));
    let projection = table(&reopened, &collection);
    let field = projection.rows[0]
        .fields
        .iter()
        .find(|field| field.target.field == ids[1])
        .unwrap();
    let column = &reopened.collection_specs[&collection].columns[1];
    assert_eq!(
        super::field_display_text(field, column, &reopened.presentation).as_deref(),
        Some("2026年11月7日")
    );
}

#[test]
fn date_formula_authoring_recalculates_and_undo_restores_date() {
    let mut runtime = DesignerRuntime::new_table(
        OCCURRENCE,
        "Tasks",
        &[column("Due", "date", false), column("Later", "date", false)],
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let ids: Vec<_> = runtime
        .query_table(&collection)
        .unwrap()
        .columns
        .iter()
        .map(|c| c.id.clone())
        .collect();
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row(
            (None, 1),
            &revision,
            &collection,
            &[
                RowInitializer {
                    field: ids[0].clone(),
                    input: ScalarEditInput::Date {
                        value: "2026-01-02".into(),
                    },
                },
                RowInitializer {
                    field: ids[1].clone(),
                    input: ScalarEditInput::Date {
                        value: "2026-02-01".into(),
                    },
                },
            ],
        )
        .unwrap();
    let row = row_ids(&runtime, &collection)[0].clone();
    let target = FieldTarget {
        entity: row.clone(),
        field: ids[1].clone(),
    };
    let revision = runtime.current_revision().to_owned();
    runtime
        .update_formula(&revision, &target, "=[.due] + 7")
        .unwrap();
    let calculated = |runtime: &DesignerRuntime| {
        table(runtime, &collection).rows[0]
            .fields
            .iter()
            .find(|f| f.target.field == ids[1])
            .unwrap()
            .calculated
            .clone()
    };
    let result = |date: &str| {
        Some(CalculationProjection::Value {
            value: if date == "2026-01-09" {
                20462.0
            } else {
                20463.0
            },
            result: Some(super::StoredValueProjection::Date {
                value: super::Date::parse(date).unwrap(),
            }),
        })
    };
    assert_eq!(calculated(&runtime), result("2026-01-09"));
    history(&mut runtime, false);
    let field = table(&runtime, &collection).rows[0]
        .fields
        .iter()
        .find(|f| f.target.field == ids[1])
        .unwrap()
        .clone();
    assert_eq!(
        field.stored,
        Some(super::StoredValueProjection::Date {
            value: super::Date::parse("2026-02-01").unwrap()
        })
    );
    history(&mut runtime, true);
    edit(
        &mut runtime,
        &row,
        &ids[0],
        ScalarEditInput::Date {
            value: "2026-01-03".into(),
        },
    );
    assert_eq!(calculated(&runtime), result("2026-01-10"));
    history(&mut runtime, false);
    assert_eq!(calculated(&runtime), result("2026-01-09"));
    assert_date_formula_exports(&mut runtime, &collection);
}

fn assert_date_formula_exports(runtime: &mut DesignerRuntime, collection: &str) {
    let revision = runtime.current_revision().to_owned();
    for workbook in [
        runtime
            .export_native_tables_workbook(&revision, collection)
            .unwrap(),
        runtime
            .export_native_tables_csv_workbook(&revision, collection)
            .unwrap(),
    ] {
        assert_eq!(
            workbook.sheets[0].rows[0][1].value,
            SourceValue::Date {
                value: "2026-01-09".into()
            }
        );
    }
    let workbook = runtime
        .export_native_tables_workbook(&revision, collection)
        .unwrap();
    assert!(
        workbook
            .ledger
            .iter()
            .any(|finding| finding.code == "native_tables_formula_value_only")
    );
    let csv_workbook = runtime
        .export_native_tables_csv_workbook(&revision, collection)
        .unwrap();
    let csv = super::interop_adapter::export_csv(&csv_workbook.sheets[0]).unwrap();
    assert!(String::from_utf8(csv).unwrap().contains("2026-01-09"));
    let xlsx = super::interop_adapter::export_xlsx(&workbook).unwrap();
    let reopened = super::interop_adapter::import_xlsx(&xlsx).unwrap();
    assert_eq!(
        reopened.sheets[0].rows[0][1].value,
        SourceValue::Date {
            value: "2026-01-09".into()
        }
    );
    runtime
        .insert_row((None, 1), &revision, collection, &[])
        .unwrap();
    assert_eq!(row_ids(runtime, collection).len(), 2);
}
