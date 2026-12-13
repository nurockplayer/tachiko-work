use std::collections::BTreeMap;
use tachiko_designer_runtime::{
    CleanupOperation, CleanupPreview, DesignerRequest, DesignerResponse, DesignerRuntime,
    FieldTarget, ScalarEditInput,
};
use tachiko_workspace_engine::{
    Document, Entity, EntityId, EntityKey, Expression, FieldDefinition, FieldId, FieldKey,
    FieldRef, FieldType, Number, NumberFormat, NumberFormatKind, Schema, SchemaId, SchemaKey,
    Value,
};
const OCCURRENCE: &str = "00000000-0000-4000-8000-000000000000";

fn fixture(dependent: bool) -> DesignerRuntime {
    let mut document = Document::empty("cleanup", "Cleanup");
    let schema = SchemaId::from("items");
    document.schemas.insert(
        schema.clone(),
        Schema {
            headerless: false,
            field_order: None,
            id: schema.clone(),
            key: SchemaKey::from("items"),
            display_name: None,
            fields: [
                ("name", FieldType::Text),
                ("first", FieldType::Text),
                ("last", FieldType::Text),
                ("number_text", FieldType::Text),
                ("amount", FieldType::Number),
                ("missing", FieldType::Text),
                ("converted", FieldType::Number),
            ]
            .into_iter()
            .map(|(name, field_type)| {
                let id = FieldId::from(name);
                (
                    id.clone(),
                    FieldDefinition {
                        id,
                        key: FieldKey::from(name),
                        display_name: None,
                        number_format: None,
                        date_format: None,
                        field_type,
                        required: name != "missing" && name != "converted",
                        constraint: tachiko_workspace_engine::FieldConstraint::None,
                    },
                )
            })
            .collect(),
        },
    );
    for index in 1..=3 {
        let id = EntityId::from(format!("r{index}"));
        let amount = if dependent && index == 3 {
            Value::Formula(Expression::Reference(FieldRef::new("r2", "amount")))
        } else {
            Value::Number(Number::new(1.0).unwrap())
        };
        document.entities.insert(
            id.clone(),
            Entity {
                rank: None,
                id: id.clone(),
                key: EntityKey::from(id.to_string()),
                schema: schema.clone(),
                fields: BTreeMap::from([
                    (
                        FieldId::from("name"),
                        Value::Text(
                            if index == 3 {
                                "Other Person"
                            } else {
                                "  Ada Lovelace  "
                            }
                            .into(),
                        ),
                    ),
                    (FieldId::from("first"), Value::Text(String::new())),
                    (FieldId::from("last"), Value::Text(String::new())),
                    (FieldId::from("number_text"), Value::Text("12.5".into())),
                    (FieldId::from("amount"), amount),
                ]),
            },
        );
    }
    DesignerRuntime::from_document(document, OCCURRENCE).unwrap()
}
fn preview(
    runtime: &mut DesignerRuntime,
    revision: u32,
    operation: CleanupOperation,
) -> CleanupPreview {
    let DesignerResponse::CleanupPreview(preview) = runtime
        .handle(DesignerRequest::PreviewCleanup {
            expected_revision: format!("resident/{revision}"),
            operation,
        })
        .unwrap()
    else {
        panic!("expected cleanup preview")
    };
    preview
}
fn commit(runtime: &mut DesignerRuntime, preview: CleanupPreview) {
    runtime
        .handle(DesignerRequest::CommitCleanup {
            expected_revision: preview.revision,
            preview_id: preview.preview_id,
        })
        .unwrap();
}
fn text(runtime: &mut DesignerRuntime, revision: u32, target: &str) -> String {
    let DesignerResponse::Fields(fields) = runtime
        .handle(DesignerRequest::QueryFields {
            expected_revision: format!("resident/{revision}"),
            fields: vec![target.into()],
        })
        .unwrap()
    else {
        panic!("expected fields")
    };
    let Some(tachiko_designer_runtime::StoredValueProjection::Text { value }) =
        &fields.fields[0].stored
    else {
        panic!("expected text")
    };
    value.clone()
}

fn row_ids(runtime: &mut DesignerRuntime, revision: u32) -> Vec<String> {
    let DesignerResponse::Table(table) = runtime
        .handle(DesignerRequest::QueryTable {
            collection: "items".into(),
        })
        .unwrap()
    else {
        panic!("expected table")
    };
    assert_eq!(table.revision, format!("resident/{revision}"));
    table.rows.into_iter().map(|row| row.id).collect()
}
#[test]
fn cleanup_preview_is_read_only_and_trim_replace_split_publish_exact_changes() {
    let mut runtime = fixture(false);
    let before = runtime.export_project("resident/0").unwrap().bytes;
    let trim = preview(
        &mut runtime,
        0,
        CleanupOperation::Trim {
            fields: vec!["r1.name".into(), "r2.name".into()],
        },
    );
    assert_eq!(trim.changes.len(), 2);
    assert_eq!(runtime.export_project("resident/0").unwrap().bytes, before);
    commit(&mut runtime, trim);
    assert_eq!(text(&mut runtime, 1, "r1.name"), "Ada Lovelace");
    let replace = preview(
        &mut runtime,
        1,
        CleanupOperation::Replace {
            fields: vec!["r1.name".into()],
            find: "Ada".into(),
            replacement: "Augusta".into(),
        },
    );
    commit(&mut runtime, replace);
    let split = preview(
        &mut runtime,
        2,
        CleanupOperation::Split {
            source: "r1.name".into(),
            destinations: vec!["r1.first".into(), "r1.last".into()],
            separator: " ".into(),
        },
    );
    assert_eq!(split.changes.len(), 2);
    commit(&mut runtime, split);
    assert_eq!(text(&mut runtime, 3, "r1.name"), "Augusta Lovelace");
    assert_eq!(text(&mut runtime, 3, "r1.first"), "Augusta");
    assert_eq!(text(&mut runtime, 3, "r1.last"), "Lovelace");
}
#[test]
fn explicit_conversion_retains_source_and_updates_formula_dependencies() {
    let mut runtime = fixture(true);
    let converted = preview(
        &mut runtime,
        0,
        CleanupOperation::Convert {
            source: "r2.number_text".into(),
            destination: "r2.amount".into(),
        },
    );
    commit(&mut runtime, converted);
    assert_eq!(text(&mut runtime, 1, "r2.number_text"), "12.5");
    let DesignerResponse::Fields(fields) = runtime
        .handle(DesignerRequest::QueryFields {
            expected_revision: "resident/1".into(),
            fields: vec!["r3.amount".into()],
        })
        .unwrap()
    else {
        panic!("expected fields")
    };
    assert_eq!(
        fields.fields[0]
            .calculated
            .as_ref()
            .and_then(tachiko_designer_runtime::CalculationProjection::number),
        Some(12.5)
    );
}
#[test]
fn deduplication_uses_stable_row_order_and_rejects_dangling_formula_atomically() {
    let operation = CleanupOperation::Deduplicate {
        entities: vec!["r2".into(), "r1".into(), "r3".into()],
        key_fields: vec!["name".into()],
    };
    let mut dependent = fixture(true);
    let before = dependent.export_project("resident/0").unwrap().bytes;
    assert!(
        dependent
            .handle(DesignerRequest::PreviewCleanup {
                expected_revision: "resident/0".into(),
                operation: operation.clone()
            })
            .is_err()
    );
    assert_eq!(
        dependent.export_project("resident/0").unwrap().bytes,
        before
    );
    let mut runtime = fixture(false);
    let dedupe = preview(&mut runtime, 0, operation);
    assert_eq!(dedupe.removed_entities, vec!["r2"]);
    commit(&mut runtime, dedupe);
    let DesignerResponse::Table(table) = runtime
        .handle(DesignerRequest::QueryTable {
            collection: "items".into(),
        })
        .unwrap()
    else {
        panic!("expected table")
    };
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row.id.as_str())
            .collect::<Vec<_>>(),
        vec!["r1", "r3"]
    );
}
#[test]
fn cleanup_preview_identity_cannot_commit_another_occurrences_commands() {
    let mut first = fixture(false);
    let bytes = first.export_project("resident/0").unwrap().bytes;
    let mut second = None;
    tachiko_designer_runtime::open_project(
        &mut second,
        &bytes,
        "00000000-0000-4000-8000-000000000001",
    )
    .unwrap();
    let mut second = second.unwrap();
    let old = preview(
        &mut first,
        0,
        CleanupOperation::Trim {
            fields: vec!["r1.name".into()],
        },
    );
    let fresh = preview(
        &mut second,
        0,
        CleanupOperation::Trim {
            fields: vec!["r2.name".into()],
        },
    );
    assert_ne!(old.preview_id, fresh.preview_id);
    assert_eq!(old.revision, fresh.revision);
    assert!(
        second
            .handle(DesignerRequest::CommitCleanup {
                expected_revision: old.revision,
                preview_id: old.preview_id,
            })
            .is_err()
    );
    assert_eq!(second.export_project("resident/0").unwrap().bytes, bytes);
    assert_eq!(text(&mut second, 0, "r1.name"), "  Ada Lovelace  ");
    assert_eq!(text(&mut second, 0, "r2.name"), "  Ada Lovelace  ");
    commit(&mut second, fresh);
    assert_eq!(text(&mut second, 1, "r1.name"), "  Ada Lovelace  ");
    assert_eq!(text(&mut second, 1, "r2.name"), "Ada Lovelace");
    assert_eq!(first.export_project("resident/0").unwrap().bytes, bytes);
}

#[test]
fn invalid_cleanup_stale_or_replaced_previews_never_publish_partial_changes() {
    let mut runtime = fixture(false);
    let before = runtime.export_project("resident/0").unwrap().bytes;
    for operation in [
        CleanupOperation::Trim {
            fields: vec!["r1.name".into(), "r2.amount".into()],
        },
        CleanupOperation::Trim {
            fields: vec!["r1.name".into(), "r1.name".into()],
        },
        CleanupOperation::Convert {
            source: "r1.name".into(),
            destination: "r1.amount".into(),
        },
        CleanupOperation::Split {
            source: "r1.name".into(),
            destinations: vec!["r1.name".into()],
            separator: " ".into(),
        },
    ] {
        assert!(
            runtime
                .handle(DesignerRequest::PreviewCleanup {
                    expected_revision: "resident/0".into(),
                    operation
                })
                .is_err()
        );
        assert_eq!(runtime.export_project("resident/0").unwrap().bytes, before);
    }
    let old = preview(
        &mut runtime,
        0,
        CleanupOperation::Trim {
            fields: vec![FieldTarget::from("r1.name")],
        },
    );
    let current = preview(
        &mut runtime,
        0,
        CleanupOperation::Trim {
            fields: vec!["r2.name".into()],
        },
    );
    assert!(
        runtime
            .handle(DesignerRequest::CommitCleanup {
                expected_revision: "resident/0".into(),
                preview_id: old.preview_id
            })
            .is_err()
    );
    commit(&mut runtime, current.clone());
    assert!(
        runtime
            .handle(DesignerRequest::CommitCleanup {
                expected_revision: "resident/0".into(),
                preview_id: current.preview_id
            })
            .is_err()
    );
    assert_eq!(text(&mut runtime, 1, "r1.name"), "  Ada Lovelace  ");
}

#[test]
fn optional_missing_fill_and_conversion_use_declared_slots_without_false_placeholders() {
    let mut runtime = fixture(false);
    let initial = runtime.export_project("resident/0").unwrap().bytes;
    let fill = preview(
        &mut runtime,
        0,
        CleanupOperation::Fill {
            fields: vec!["r1.missing".into(), "r2.missing".into(), "r1.name".into()],
            input: tachiko_designer_runtime::ScalarEditInput::Text {
                value: "Unknown".into(),
            },
        },
    );
    assert_eq!(fill.changes.len(), 2);
    assert!(fill.changes.iter().all(|change| change.before.is_none()));
    commit(&mut runtime, fill);
    assert_eq!(text(&mut runtime, 1, "r1.missing"), "Unknown");
    assert_eq!(text(&mut runtime, 1, "r1.name"), "  Ada Lovelace  ");
    let after_fill = runtime.export_project("resident/1").unwrap().bytes;
    let conversion = preview(
        &mut runtime,
        1,
        CleanupOperation::Convert {
            source: "r1.number_text".into(),
            destination: "r1.converted".into(),
        },
    );
    assert!(conversion.changes[0].before.is_none());
    commit(&mut runtime, conversion);
    assert_eq!(text(&mut runtime, 2, "r1.number_text"), "12.5");
    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: "resident/2".into(),
        })
        .unwrap();
    assert_eq!(
        runtime.export_project("resident/3").unwrap().bytes,
        after_fill
    );
    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: "resident/3".into(),
        })
        .unwrap();
    assert_eq!(runtime.export_project("resident/4").unwrap().bytes, initial);
    runtime
        .handle(DesignerRequest::Redo {
            expected_revision: "resident/4".into(),
        })
        .unwrap();
    assert_eq!(
        runtime.export_project("resident/5").unwrap().bytes,
        after_fill
    );
    assert_eq!(text(&mut runtime, 5, "r1.missing"), "Unknown");
    runtime
        .handle(DesignerRequest::Redo {
            expected_revision: "resident/5".into(),
        })
        .unwrap();
    assert_eq!(text(&mut runtime, 6, "r1.number_text"), "12.5");
}

#[test]
fn optional_fill_history_restores_absence_without_a_placeholder() {
    let mut runtime = fixture(false);
    let initial = runtime.export_project("resident/0").unwrap().bytes;
    let fill = preview(
        &mut runtime,
        0,
        CleanupOperation::Fill {
            fields: vec!["r1.missing".into()],
            input: tachiko_designer_runtime::ScalarEditInput::Text {
                value: "filled".into(),
            },
        },
    );
    commit(&mut runtime, fill);
    let filled = runtime.export_project("resident/1").unwrap().bytes;
    assert_ne!(filled, initial);

    let DesignerResponse::Fields(fields) = runtime
        .handle(DesignerRequest::QueryFields {
            expected_revision: "resident/1".into(),
            fields: vec!["r1.missing".into()],
        })
        .unwrap()
    else {
        panic!("expected fields")
    };
    assert!(fields.fields[0].stored.is_some());

    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: "resident/1".into(),
        })
        .unwrap();
    assert_eq!(runtime.export_project("resident/2").unwrap().bytes, initial);

    runtime
        .handle(DesignerRequest::Redo {
            expected_revision: "resident/2".into(),
        })
        .unwrap();
    assert_eq!(runtime.export_project("resident/3").unwrap().bytes, filled);
    let DesignerResponse::Fields(fields) = runtime
        .handle(DesignerRequest::QueryFields {
            expected_revision: "resident/3".into(),
            fields: vec!["r1.missing".into()],
        })
        .unwrap()
    else {
        panic!("expected fields")
    };
    assert!(fields.fields[0].stored.is_some());
}

#[test]
fn deduplicate_history_restores_removed_entity_identity_on_undo_and_redo() {
    let mut runtime = fixture(false);
    let initial = runtime.export_project("resident/0").unwrap().bytes;
    let deduplicate = preview(
        &mut runtime,
        0,
        CleanupOperation::Deduplicate {
            entities: vec!["r2".into(), "r1".into(), "r3".into()],
            key_fields: vec!["name".into()],
        },
    );
    assert_eq!(deduplicate.removed_entities, vec!["r2"]);
    commit(&mut runtime, deduplicate);
    let deduplicated = runtime.export_project("resident/1").unwrap().bytes;
    assert_eq!(row_ids(&mut runtime, 1), vec!["r1", "r3"]);

    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: "resident/1".into(),
        })
        .unwrap();
    assert_eq!(runtime.export_project("resident/2").unwrap().bytes, initial);
    assert_eq!(row_ids(&mut runtime, 2), vec!["r1", "r2", "r3"]);

    runtime
        .handle(DesignerRequest::Redo {
            expected_revision: "resident/2".into(),
        })
        .unwrap();
    assert_eq!(
        runtime.export_project("resident/3").unwrap().bytes,
        deduplicated
    );
    assert_eq!(row_ids(&mut runtime, 3), vec!["r1", "r3"]);
}

use tachiko_designer_runtime::interop_adapter::{
    CellStyle, FidelityCategory, FidelityFinding, SourceCell, SourceColumn, SourceLayout,
    SourceSheet, SourceValue, SourceWorkbook,
};
use tachiko_designer_runtime::{
    ImportFieldType, ImportSelection, ImportedProjection, InteropMetadata,
    KeyedGroupedSumDefinitionInput, KeyedGroupedSumGroupProjection, KeyedGroupedSumProjection,
    import_workbook, inspect_imported_project,
};
fn source_cell(value: SourceValue, formula: Option<&str>) -> SourceCell {
    SourceCell {
        value,
        formula: formula.map(str::to_owned),
        style: CellStyle::default(),
    }
}
fn workbook_fixture() -> (SourceWorkbook, ImportSelection) {
    let row = |value, formula, label: &str| {
        vec![
            source_cell(SourceValue::Number { value }, None),
            source_cell(SourceValue::Number { value: 2.0 }, None),
            source_cell(SourceValue::Number { value: 999.0 }, formula),
            source_cell(
                SourceValue::Date {
                    value: "2026-09-05".into(),
                },
                None,
            ),
            source_cell(
                SourceValue::Text {
                    value: label.into(),
                },
                None,
            ),
        ]
    };
    let workbook = SourceWorkbook {
        ledger: Vec::new(),
        sheets: vec![
            SourceSheet {
                name: "Data".into(),
                has_header: true,
                columns: ["Input", "Divisor", "Result", "Due", "Label"]
                    .into_iter()
                    .map(|name| SourceColumn {
                        name: name.into(),
                        width: None,
                        number_format: None,
                    })
                    .collect(),
                rows: vec![
                    row(8.0, Some("C4*2"), "duplicate"),
                    row(7.0, None, "duplicate"),
                    row(10.0, Some("A4/B4"), "keep"),
                ],
                layout: SourceLayout::default(),
            },
            SourceSheet {
                name: "Calculations".into(),
                has_header: true,
                columns: vec![SourceColumn {
                    name: "Total".into(),
                    width: None,
                    number_format: None,
                }],
                rows: vec![vec![source_cell(
                    SourceValue::Number { value: 9999.0 },
                    Some("'Data'!C2+MIN('Data'!$C$4,5)"),
                )]],
                layout: SourceLayout::default(),
            },
        ],
    };
    let selection = ImportSelection {
        column_types: vec![
            vec![
                ImportFieldType::Number,
                ImportFieldType::Number,
                ImportFieldType::Number,
                ImportFieldType::Date,
                ImportFieldType::Text,
            ],
            vec![ImportFieldType::Number],
        ],
        extra_columns: vec![vec![], vec![]],
    };
    (workbook, selection)
}

#[test]
fn imported_workbook_xlsx_preserves_column_anchors() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};

    for (source_formula, xlsx_formula, copied_value) in [
        ("[sheet_1_row_1.$column_1]", "'Data'!$A$2", 8.0),
        ("[.$column_1]", "$A2", 8.0),
        ("[sheet_1_row_1.column_1]", "'Data'!A$2", 2.0),
        ("[.column_1]", "A2", 2.0),
        ("[sheet_2_row_1.column_1]", "'Calculations'!$A$2", 30.0),
    ] {
        let (mut source, mut selection) = workbook_fixture();
        selection.column_types[0][3] = ImportFieldType::Number;
        for row in &mut source.sheets[0].rows {
            row[2].formula = None;
            row[2].value = SourceValue::Number { value: 0.0 };
            row[3].value = SourceValue::Number { value: 0.0 };
        }
        source.sheets[1].rows[0][0] = source_cell(SourceValue::Number { value: 30.0 }, None);
        let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let sheet = &imported.metadata.sheets[0];
        let target = FieldTarget {
            entity: sheet.rows[0].entity_id.clone(),
            field: sheet.columns[2].field_id.clone(),
        };
        let destination = FieldTarget {
            entity: sheet.rows[0].entity_id.clone(),
            field: sheet.columns[3].field_id.clone(),
        };
        let DesignerResponse::Published(published) = runtime
            .handle(DesignerRequest::FormulaUpdate {
                authored: None,
                expected_revision: "resident/0".into(),
                target: target.clone(),
                source: source_formula.into(),
            })
            .unwrap()
        else {
            panic!("updating a formula publishes")
        };
        let exported = runtime
            .export_workbook(&published.resulting_revision, &imported.metadata)
            .unwrap();
        let reopened = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
        assert_eq!(
            reopened.sheets[0].rows[0][2].formula.as_deref(),
            Some(xlsx_formula),
            "{source_formula}"
        );
        let DesignerResponse::Published(before) = runtime
            .handle(DesignerRequest::CopyFormula {
                expected_revision: published.resulting_revision,
                source: target,
                destinations: vec![destination],
                fixed_references: vec![],
                relative_rows: false,
                relative_columns: true,
            })
            .unwrap()
        else {
            panic!("copying a formula publishes")
        };
        let before = runtime
            .export_workbook(&before.resulting_revision, &imported.metadata)
            .unwrap();
        let (mut runtime, imported) = import_workbook(&reopened, &selection, OCCURRENCE).unwrap();
        let sheet = &imported.metadata.sheets[0];
        let DesignerResponse::Published(copied) = runtime
            .handle(DesignerRequest::CopyFormula {
                expected_revision: "resident/0".into(),
                source: FieldTarget {
                    entity: sheet.rows[0].entity_id.clone(),
                    field: sheet.columns[2].field_id.clone(),
                },
                destinations: vec![FieldTarget {
                    entity: sheet.rows[0].entity_id.clone(),
                    field: sheet.columns[3].field_id.clone(),
                }],
                fixed_references: vec![],
                relative_rows: false,
                relative_columns: true,
            })
            .unwrap()
        else {
            panic!("copying a formula publishes")
        };
        let after = runtime
            .export_workbook(&copied.resulting_revision, &imported.metadata)
            .unwrap();
        assert_eq!(
            before.sheets[0].rows[0][3].formula, after.sheets[0].rows[0][3].formula,
            "{source_formula}"
        );
        assert_eq!(
            after.sheets[0].rows[0][3].value,
            SourceValue::Number {
                value: copied_value
            },
            "{source_formula}"
        );
    }
}

fn extremum_fixture(formula: &str) -> (SourceWorkbook, ImportSelection) {
    let workbook = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: ["Minimum", "Maximum", "Optional C", "Optional D", "Required"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![
                vec![
                    source_cell(SourceValue::Number { value: 5.0 }, Some(formula)),
                    source_cell(SourceValue::Number { value: 0.0 }, Some("=MAX(C2,D2)")),
                    source_cell(SourceValue::Empty, None),
                    source_cell(SourceValue::Empty, None),
                    source_cell(SourceValue::Number { value: 7.0 }, None),
                ],
                vec![source_cell(SourceValue::Number { value: 9.0 }, None); 5],
            ],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 5]],
        extra_columns: vec![vec![]],
    };
    (workbook, selection)
}

#[test]
fn imported_division_uses_guarded_minimum_before_calculation() {
    let (mut source, selection) = extremum_fixture("=1/MIN(C2,5)");
    source.sheets[0].rows[0][0].value = SourceValue::Number { value: 0.2 };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { value: 0.2 }
    );
    assert!(exported.sheets[0].rows[0][0].formula.is_some());
}

#[test]
fn imported_minimum_skips_blank_right_reference() {
    let (source, selection) = extremum_fixture("=MIN(5,C2)");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { value: 5.0 }
    );
    assert!(
        exported.sheets[0].rows[0][0]
            .formula
            .as_ref()
            .unwrap()
            .starts_with("IF(ISBLANK(")
    );
}

#[test]
fn guard_depth_overflow_and_deep_chains_keep_numeric_cache() {
    let depth_overflow = format!("=MIN(C2,5){}", "+1".repeat(62));
    let chain = (0..20).fold("5".to_owned(), |inner, _| format!("MIN(C2,{inner})"));
    // A cached zero equals the temporary formula slot and needs no edit.
    let zero_chain = (0..20).fold("0".to_owned(), |inner, _| format!("MAX(C2,{inner})"));
    for (formula, value) in [(depth_overflow, 67.0), (chain, 5.0), (zero_chain, 0.0)] {
        let (mut source, selection) = extremum_fixture(&formula);
        source.sheets[0].rows[0][0].value = SourceValue::Number { value };
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        assert!(
            imported.ledger.iter().any(
                |finding| finding.code == "unsupported_formula_kept_value" && !finding.blocking
            )
        );
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(
            exported.sheets[0].rows[0][0].value,
            SourceValue::Number { value }
        );
        assert!(exported.sheets[0].rows[0][0].formula.is_none());
    }
}

/// One A2 formula of `terms` copies of MIN(J13,K13) over an 11×12 sheet.
#[test]
fn guarded_formula_over_the_parser_node_limit_keeps_numeric_cache() {
    // 19 ROUND(MIN(C2,D2),0) terms guard to 247 bound nodes, but the parser
    // also counts each ROUND digit literal: 265 parsed nodes (limit 256).
    let formula = format!("={}", vec!["ROUND(MIN(C2,D2),0)"; 19].join("+"));
    let (source, selection) = extremum_fixture(&formula);
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        imported
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_kept_value" && !finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { value: 5.0 }
    );
    assert!(exported.sheets[0].rows[0][0].formula.is_none());
}

fn repeated_extremum_import(sheet: &str, terms: usize) -> (DesignerRuntime, ImportedProjection) {
    let formula = format!("={}", vec!["MIN(J13,K13)"; terms].join("+"));
    let mut rows = vec![vec![source_cell(SourceValue::Empty, None); 11]; 12];
    let cached = f64::from(u32::try_from(terms).unwrap());
    rows[0][0] = source_cell(SourceValue::Number { value: cached }, Some(&formula));
    rows[11][9] = source_cell(SourceValue::Number { value: 1.0 }, None);
    rows[11][10] = source_cell(SourceValue::Number { value: 2.0 }, None);
    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: sheet.into(),
            has_header: true,
            columns: (0..11)
                .map(|index| SourceColumn {
                    name: format!("Column {index}"),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows,
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 11]],
        extra_columns: vec![vec![]],
    };
    import_workbook(&source, &selection, OCCURRENCE).unwrap()
}

#[test]
fn guarded_formulas_past_a_text_limit_keep_numeric_cache() {
    // 21 terms ([sheet_1_row_12.column_10]) guard to 251 nodes, inside the
    // node and depth limits, but render 4,237 canonical bytes (limit 4,096).
    // 16 terms on a long sheet name fit the canonical limit, but their A1
    // export ('Monthly Financial Forecast 2026'!$J$13) runs past 4,096 bytes.
    for (sheet, terms) in [("Data", 21), ("Monthly Financial Forecast 2026", 16)] {
        let (runtime, imported) = repeated_extremum_import(sheet, terms);
        assert!(
            imported.ledger.iter().any(
                |finding| finding.code == "unsupported_formula_kept_value" && !finding.blocking
            ),
            "{sheet}: {:?}",
            imported.ledger
        );
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(
            exported.sheets[0].rows[0][0].value,
            SourceValue::Number {
                value: f64::from(u32::try_from(terms).unwrap())
            }
        );
        assert!(exported.sheets[0].rows[0][0].formula.is_none());
    }
    // A short chain still imports as a guarded live formula.
    let (runtime, imported) = repeated_extremum_import("Data", 2);
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert!(exported.sheets[0].rows[0][0].formula.is_some());
}

#[test]
fn oversized_blank_guards_keep_numeric_cache_and_refuse_without_cache() {
    let formula = "=MIN(C2,MIN(D2,MIN(E2,MIN(F2,MIN(G2,MIN(H2,5))))))";
    let (mut source, mut selection) = extremum_fixture(formula);
    let sheet = &mut source.sheets[0];
    sheet.columns.extend((5..8).map(|index| SourceColumn {
        name: format!("Optional {index}"),
        width: None,
        number_format: None,
    }));
    for row in &mut sheet.rows {
        row.resize(8, source_cell(SourceValue::Empty, None));
    }
    sheet.rows[0][4].value = SourceValue::Empty;
    sheet.rows[0][1] = source_cell(SourceValue::Number { value: 10.0 }, Some("=A2*2"));
    selection.column_types[0].resize(8, ImportFieldType::Number);
    for cached in [SourceValue::Number { value: 5.0 }, SourceValue::Empty] {
        source.sheets[0].rows[0][0].value = cached.clone();
        let result = import_workbook(&source, &selection, OCCURRENCE);
        if cached == SourceValue::Empty {
            let Err(error) = result else {
                panic!("expected missing-cache refusal")
            };
            assert!(
                matches!(error, tachiko_designer_runtime::DesignerError::ImportedSpreadsheetExport { finding }
                if finding.blocking && finding.code == "unsupported_formula_function")
            );
            continue;
        }
        let (runtime, imported) = result.unwrap();
        let finding = imported
            .ledger
            .iter()
            .find(|finding| finding.code == "unsupported_formula_kept_value")
            .unwrap();
        assert_eq!(finding.category, FidelityCategory::LossyOnExport);
        assert!(!finding.blocking);
        assert_eq!(finding.location, "Data!A2");
        assert!(finding.message.contains(
            "guarding blank cells for MIN/MAX makes the formula larger than Tachiko allows"
        ));
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(exported.sheets[0].rows[0][0].value, cached);
        assert!(exported.sheets[0].rows[0][0].formula.is_none());
        assert_eq!(
            exported.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 10.0 }
        );
    }
}

#[test]
fn imported_minimum_skips_blank_optional_reference_and_recalculates_after_edit() {
    use tachiko_designer_runtime::{CellEdit, ScalarEditInput};
    let (source, selection) = extremum_fixture("=MIN('Data'!C2,5)");
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        source.sheets[0].rows[0][0].value
    );
    assert!(
        exported.sheets[0].rows[0][0]
            .formula
            .as_ref()
            .unwrap()
            .starts_with("IF(")
    );
    runtime
        .handle(DesignerRequest::EditCells {
            expected_revision: "resident/0".into(),
            edits: vec![CellEdit {
                target: FieldTarget {
                    entity: imported.metadata.sheets[0].rows[0].entity_id.clone(),
                    field: imported.metadata.sheets[0].columns[2].field_id.clone(),
                },
                input: ScalarEditInput::Number { input: "3".into() },
            }],
        })
        .unwrap();
    let exported = runtime
        .export_workbook("resident/1", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { value: 3.0 }
    );
}

#[test]
fn imported_maximum_of_two_blank_references_calculates_zero() {
    let (source, selection) = extremum_fixture("=MIN('Data'!C2,5)");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][1].value,
        SourceValue::Number { value: 0.0 }
    );
}

#[test]
fn imported_minimum_of_populated_optional_reference_keeps_blank_guard() {
    let (source, selection) = extremum_fixture("=MIN(E2,5)");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].formula.as_deref(),
        Some("IF(ISBLANK(E2),5,MIN(E2,5))")
    );
}

#[test]
fn imported_extremum_formula_text_is_stable_across_xlsx_cycles() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    // Exercise recursive conversion below arithmetic, IF, and another extremum.
    let (source, selection) = extremum_fixture("=IF(ISBLANK(C2),MIN(5,MAX(C2,-5))+0,MIN(C2,5))");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let once = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        once.sheets[0].rows[0][0].value,
        SourceValue::Number { value: -5.0 }
    );
    let source = import_xlsx(&export_xlsx(&once).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let twice = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for column in [0, 1] {
        assert_eq!(
            once.sheets[0].rows[0][column].formula,
            twice.sheets[0].rows[0][column].formula
        );
        assert_eq!(
            once.sheets[0].rows[0][column].value,
            twice.sheets[0].rows[0][column].value
        );
    }
}

#[test]
fn guarded_extremum_exports_without_growth_and_reimports_as_a_formula() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    // Twenty guarded MIN(C2,D2) terms fill 239 of 256 nodes. A `+0` around
    // each guarded argument would push the exported formula past the limit.
    let formula = format!("={}", vec!["MIN(C2,D2)"; 20].join("+"));
    let (source, selection) = extremum_fixture(&formula);
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let once = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    let text = once.sheets[0].rows[0][0].formula.clone().unwrap();
    assert!(!text.contains("+0)"), "{text}");
    let source = import_xlsx(&export_xlsx(&once).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_kept_value")
    );
    let twice = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        twice.sheets[0].rows[0][0].formula.as_deref(),
        Some(text.as_str())
    );
}

fn grouped_export_fixture() -> (SourceWorkbook, ImportSelection) {
    (
        SourceWorkbook {
            ledger: vec![],
            sheets: vec![SourceSheet {
                name: "Items".into(),
                has_header: true,
                columns: ["Code", "Category", "Quantity", "Price"]
                    .into_iter()
                    .map(|name| SourceColumn {
                        name: name.into(),
                        width: None,
                        number_format: None,
                    })
                    .collect(),
                rows: vec![vec![
                    source_cell(
                        SourceValue::Text {
                            value: "P-100".into(),
                        },
                        None,
                    ),
                    source_cell(
                        SourceValue::Text {
                            value: "hardware".into(),
                        },
                        None,
                    ),
                    source_cell(SourceValue::Number { value: 2.0 }, None),
                    source_cell(SourceValue::Number { value: 3.0 }, None),
                ]],
                layout: SourceLayout::default(),
            }],
        },
        ImportSelection {
            column_types: vec![vec![
                ImportFieldType::Text,
                ImportFieldType::Text,
                ImportFieldType::Number,
                ImportFieldType::Number,
            ]],
            extra_columns: vec![vec![]],
        },
    )
}

#[test]
fn xlsx_number_format_import_is_stored_and_reexported_by_column() {
    let format = NumberFormat {
        decimals: 2,
        kind: NumberFormatKind::Currency { code: "USD".into() },
        thousands_separator: true,
    };
    let source = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Amounts".into(),
            has_header: true,
            columns: vec![SourceColumn {
                name: "Amount".into(),
                width: None,
                number_format: Some(format.clone()),
            }],
            rows: vec![vec![source_cell(SourceValue::Number { value: 12.5 }, None)]],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert_eq!(
        imported.opened.table.columns[0].number_format,
        Some(format.clone())
    );
    let reexported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    assert_eq!(reexported.sheets[0].columns[0].number_format, Some(format));
}

#[test]
fn cleared_promoted_xlsx_format_stays_cleared_on_export() {
    let percent = NumberFormat {
        decimals: 1,
        kind: NumberFormatKind::Percent,
        thousands_separator: false,
    };
    let authored = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Rates".into(),
            has_header: true,
            columns: vec![SourceColumn {
                name: "Rate".into(),
                width: None,
                number_format: Some(percent.clone()),
            }],
            rows: vec![
                vec![source_cell(SourceValue::Number { value: 0.125 }, None)],
                vec![source_cell(SourceValue::Number { value: 0.5 }, None)],
                vec![SourceCell {
                    value: SourceValue::Empty,
                    formula: None,
                    style: CellStyle {
                        number_format: Some("0.0%".into()),
                        ..CellStyle::default()
                    },
                }],
            ],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    };
    let bytes = tachiko_designer_runtime::interop_adapter::export_xlsx(&authored).unwrap();
    let source = tachiko_designer_runtime::interop_adapter::import_xlsx(&bytes).unwrap();
    assert_eq!(source.sheets[0].columns[0].number_format, Some(percent));
    assert!(
        source.sheets[0].rows[2][0].style.number_format.is_some(),
        "the styled blank survives the XLSX round trip, so the test covers it"
    );
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let cleared = runtime
        .handle(DesignerRequest::SetColumnNumberFormat {
            expected_revision: imported.opened.bootstrap.revision.clone(),
            collection: imported.opened.bootstrap.default_collection.clone(),
            field: imported.metadata.sheets[0].columns[0].field_id.clone(),
            number_format: None,
        })
        .unwrap();
    let DesignerResponse::Published(published) = cleared else {
        panic!("clearing the format publishes");
    };
    let reexported = runtime
        .export_workbook(&published.resulting_revision, &imported.metadata)
        .unwrap();
    let sheet = &reexported.sheets[0];
    assert_eq!(sheet.columns[0].number_format, None);
    assert!(
        sheet
            .rows
            .iter()
            .all(|row| row[0].style.number_format.is_none()),
        "a cleared promoted format must not return from retained cell styles"
    );
    let reimported = tachiko_designer_runtime::interop_adapter::import_xlsx(
        &tachiko_designer_runtime::interop_adapter::export_xlsx(&reexported).unwrap(),
    )
    .unwrap();
    assert_eq!(reimported.sheets[0].columns[0].number_format, None);
}

#[test]
fn unpromoted_mixed_formats_survive_row_removal_and_export() {
    let styled = |value: f64, format: &str| SourceCell {
        value: SourceValue::Number { value },
        formula: None,
        style: CellStyle {
            number_format: Some(format.into()),
            ..CellStyle::default()
        },
    };
    let source = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Mixed".into(),
            has_header: true,
            columns: vec![SourceColumn {
                name: "Value".into(),
                width: None,
                number_format: None,
            }],
            rows: vec![vec![styled(0.5, "0%")], vec![styled(2.0, "0.00")]],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let removed = runtime
        .handle(DesignerRequest::RemoveTableRows {
            expected_revision: imported.opened.bootstrap.revision.clone(),
            collection: imported.opened.bootstrap.default_collection.clone(),
            entities: vec![imported.metadata.sheets[0].rows[1].entity_id.clone()],
        })
        .unwrap();
    let DesignerResponse::Published(published) = removed else {
        panic!("removing a row publishes");
    };
    let reexported = runtime
        .export_workbook(&published.resulting_revision, &imported.metadata)
        .unwrap();
    let sheet = &reexported.sheets[0];
    assert_eq!(sheet.columns[0].number_format, None);
    assert_eq!(sheet.rows.len(), 1);
    assert_eq!(sheet.rows[0][0].style.number_format.as_deref(), Some("0%"));
}

fn export_summary_definition(
    metadata: &InteropMetadata,
    id: &str,
    missing_lookup: bool,
) -> KeyedGroupedSumDefinitionInput {
    let sheet = &metadata.sheets[0];
    KeyedGroupedSumDefinitionInput {
        id: id.into(),
        orders_schema: sheet.schema_id.clone(),
        order_lookup_key_field: sheet.columns[usize::from(missing_lookup)].field_id.clone(),
        order_quantity_field: sheet.columns[2].field_id.clone(),
        products_schema: sheet.schema_id.clone(),
        product_key_field: sheet.columns[0].field_id.clone(),
        product_category_field: sheet.columns[1].field_id.clone(),
        product_price_field: sheet.columns[3].field_id.clone(),
    }
}

fn expected_summary_export_ledger(has_definitions: bool) -> Vec<FidelityFinding> {
    let mut ledger = vec![FidelityFinding {
        category: FidelityCategory::Converted,
        code: "bound_formula_absolute_a1".into(),
        location: "workbook".into(),
        message: "Export is rebuilt from current stable identities and authoritative values. Same-row references export as relative A1 so a spreadsheet fill-down follows the row; other formula references use current absolute worksheet coordinates. Deleted rows are omitted.".into(),
        blocking: false,
    }];
    if has_definitions {
        ledger.push(FidelityFinding {
            category: FidelityCategory::LossyOnExport,
            code: "saved_keyed_grouped_sum_definitions_not_exported".into(),
            location: "workbook".into(),
            message: "Saved grouped-summary definitions are not included in this spreadsheet export. Keep a Tachiko saved copy to preserve their bindings and recomputation.".into(),
            blocking: false,
        });
    }
    ledger
}

fn assert_summary_native_reopen(
    bytes: &[u8],
    metadata: &InteropMetadata,
    expected: &SourceWorkbook,
    results: Vec<KeyedGroupedSumProjection>,
) {
    let mut reopened = None;
    let opened = tachiko_designer_runtime::open_project(
        &mut reopened,
        bytes,
        "00000000-0000-4000-8000-000000000001",
    )
    .unwrap();
    assert_eq!(opened.bootstrap.revision, "resident/0");
    assert_eq!(
        opened.bootstrap.keyed_grouped_sum_definition_ids,
        results
            .iter()
            .map(|result| result.definition_id.clone())
            .collect::<Vec<_>>()
    );
    let mut reopened = reopened.unwrap();
    assert_eq!(
        reopened
            .export_project("resident/0")
            .unwrap()
            .bytes
            .as_slice(),
        bytes
    );
    assert_eq!(
        &reopened.export_workbook("resident/0", metadata).unwrap(),
        expected
    );
    for mut result in results {
        result.revision = "resident/0".into();
        assert_eq!(
            reopened
                .handle(DesignerRequest::QueryKeyedGroupedSum {
                    definition_id: result.definition_id.clone(),
                })
                .unwrap(),
            DesignerResponse::KeyedGroupedSum(result)
        );
    }
}

#[test]
fn spreadsheet_export_discloses_saved_definition_inventory_without_mutation() {
    // Empty control, complete-only, unavailable-only, multiple unavailable, mixed.
    let cases: &[&[bool]] = &[&[], &[false], &[true], &[true, true], &[false, true]];
    for missing_lookups in cases {
        let (source, selection) = grouped_export_fixture();
        let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let mut results = Vec::new();
        for (index, missing_lookup) in missing_lookups.iter().enumerate() {
            let definition = export_summary_definition(
                &imported.metadata,
                &format!("summary-{index}"),
                *missing_lookup,
            );
            let expected_revision = runtime.observe_occurrence().revision;
            let DesignerResponse::KeyedGroupedSumPublished(published) = runtime
                .handle(DesignerRequest::CreateKeyedGroupedSum {
                    expected_revision,
                    definition,
                })
                .unwrap()
            else {
                panic!("expected saved summary publication")
            };
            assert_eq!(published.result.definition_id, format!("summary-{index}"));
            assert_eq!(
                published.result.revision,
                published.publication.resulting_revision
            );
            if *missing_lookup {
                assert_eq!(published.result.groups.as_slice(), []);
                assert_eq!(published.result.diagnostics.len(), 1);
                assert_eq!(published.result.diagnostics[0].code, "lookup.missing_key");
                assert_eq!(
                    published.result.diagnostics[0].lookup_key.as_deref(),
                    Some("hardware")
                );
            } else {
                assert_eq!(published.result.diagnostics.as_slice(), []);
                assert_eq!(
                    published.result.groups,
                    vec![KeyedGroupedSumGroupProjection {
                        category: "hardware".into(),
                        value: 6.0,
                    }]
                );
            }
            results.push(published.result);
        }
        let occurrence = runtime.observe_occurrence();
        let native = runtime.export_project(&occurrence.revision).unwrap();
        let expected = SourceWorkbook {
            sheets: source.sheets,
            ledger: expected_summary_export_ledger(!missing_lookups.is_empty()),
        };
        for _ in 0..2 {
            assert_eq!(
                runtime
                    .export_workbook(&occurrence.revision, &imported.metadata)
                    .unwrap(),
                expected
            );
        }
        assert_eq!(runtime.observe_occurrence(), occurrence);
        assert_eq!(
            runtime.export_project(&occurrence.revision).unwrap(),
            native
        );
        for result in &mut results {
            result.revision.clone_from(&occurrence.revision);
            assert_eq!(
                runtime
                    .handle(DesignerRequest::QueryKeyedGroupedSum {
                        definition_id: result.definition_id.clone(),
                    })
                    .unwrap(),
                DesignerResponse::KeyedGroupedSum(result.clone())
            );
        }

        assert_summary_native_reopen(&native.bytes, &imported.metadata, &expected, results);
    }
}

#[test]
fn spreadsheet_export_with_saved_definition_keeps_existing_refusals() {
    let (source, selection) = grouped_export_fixture();
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    runtime
        .handle(DesignerRequest::CreateKeyedGroupedSum {
            expected_revision: "resident/0".into(),
            definition: export_summary_definition(&imported.metadata, "summary", false),
        })
        .unwrap();
    let occurrence = runtime.observe_occurrence();
    let native = runtime.export_project(&occurrence.revision).unwrap();
    assert!(matches!(
        runtime.export_workbook("resident/0", &imported.metadata),
        Err(tachiko_designer_runtime::DesignerError::StaleQuery { requested, current })
            if requested == "resident/0" && current == occurrence.revision
    ));
    for invalid in [
        "version",
        "duplicate_row",
        "foreign_schema",
        "duplicate_field",
        "missing_field",
        "foreign_field",
        "style_shape",
        "number_format",
        "worksheet_name",
    ] {
        let mut metadata = imported.metadata.clone();
        match invalid {
            "version" => metadata.version = 0,
            "duplicate_row" => {
                let row = metadata.sheets[0].rows[0].clone();
                metadata.sheets[0].rows.push(row);
            }
            "foreign_schema" => metadata.sheets[0].schema_id = "foreign".into(),
            "duplicate_field" => {
                metadata.sheets[0].columns[1].field_id =
                    metadata.sheets[0].columns[0].field_id.clone();
            }
            "missing_field" => {
                metadata.sheets[0].columns.pop();
            }
            "foreign_field" => metadata.sheets[0].columns[0].field_id = "foreign".into(),
            "style_shape" => metadata.sheets[0].rows[0].styles.clear(),
            "number_format" => {
                metadata.sheets[0].rows[0].styles[0].number_format =
                    Some("unsupported_builtin_5".into());
            }
            "worksheet_name" => metadata.sheets[0].name = "Bad:name".into(),
            _ => unreachable!(),
        }
        assert!(
            runtime
                .export_workbook(&occurrence.revision, &metadata)
                .is_err(),
            "{invalid}"
        );
        assert_eq!(runtime.observe_occurrence(), occurrence, "{invalid}");
        assert_eq!(
            runtime.export_project(&occurrence.revision).unwrap(),
            native,
            "{invalid}"
        );
    }
    assert_eq!(
        runtime
            .export_workbook(&occurrence.revision, &imported.metadata)
            .unwrap(),
        SourceWorkbook {
            sheets: source.sheets,
            ledger: expected_summary_export_ledger(true),
        }
    );
}

#[test]
fn native_metadata_row_gaps_export_current_values_with_default_presentation() {
    let (source, selection) = grouped_export_fixture();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    for tombstone in [false, true] {
        let mut metadata = imported.metadata.clone();
        if tombstone {
            metadata.sheets[0].rows[0].entity_id = "deleted-source-slot".into();
        } else {
            metadata.sheets[0].rows.clear();
        }
        let exported = runtime.export_workbook("resident/0", &metadata).unwrap();
        // This fixture has default presentation. All authoritative values and
        // headers survive; unmapped current rows now append just like insertion.
        assert_eq!(exported.sheets, source.sheets);
        assert!(
            exported
                .ledger
                .iter()
                .any(|finding| finding.code == "imported_current_structure"
                    && finding.location.contains(&metadata.sheets[0].schema_id))
        );
    }
}

#[test]
fn direct_import_rejects_unrepresentable_source_and_selected_column_text() {
    for invalid in ["bad\0text", "bad\u{b}text", "bad\u{fffe}text"] {
        for location in ["value", "header", "extra_column", "sheet"] {
            let (mut source, mut selection) = workbook_fixture();
            match location {
                "value" => {
                    source.sheets[0].rows[0][4].value = SourceValue::Text {
                        value: invalid.into(),
                    };
                }
                "header" => source.sheets[0].columns[4].name = invalid.into(),
                "extra_column" => {
                    selection.extra_columns[0].push(tachiko_designer_runtime::ImportColumnSpec {
                        name: invalid.into(),
                        field_type: ImportFieldType::Text,
                    });
                }
                "sheet" => source.sheets[1].name = invalid.into(),
                _ => unreachable!(),
            }
            assert!(
                import_workbook(&source, &selection, OCCURRENCE).is_err(),
                "unrepresentable {location}: {invalid:?}"
            );
        }
    }
}

#[test]
fn candidate_admission_preserves_legal_xml_whitespace_and_unicode() {
    let (mut source, mut selection) = workbook_fixture();
    let text = "legal\tTAB\nLF\rCR 🦀";
    source.sheets[0].rows[0][4].value = SourceValue::Text { value: text.into() };
    source.sheets[0].columns[4].name = text.into();
    selection.extra_columns[0].push(tachiko_designer_runtime::ImportColumnSpec {
        name: format!("Extra {text}"),
        field_type: ImportFieldType::Text,
    });
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][4].value,
        source.sheets[0].rows[0][4].value
    );
    assert_eq!(exported.sheets[0].columns[4].name, text);
    assert_eq!(exported.sheets[0].columns[5].name, format!("Extra {text}"));
    assert_eq!(exported.sheets[0].rows[0][5].value, SourceValue::Empty);
    tachiko_designer_runtime::interop_adapter::export_xlsx(&exported).unwrap();
}

#[test]
fn direct_source_admission_keeps_shape_and_blocking_guards_before_candidate_build() {
    use tachiko_designer_runtime::interop_adapter::{FidelityCategory, FidelityFinding};
    let (mut source, selection) = workbook_fixture();
    source.sheets[0].rows[0].push(source_cell(SourceValue::Empty, None));
    assert!(import_workbook(&source, &selection, OCCURRENCE).is_err());
    let (mut source, selection) = workbook_fixture();
    source.ledger.push(FidelityFinding {
        category: FidelityCategory::UnsupportedSafeDisabled,
        code: "unknown_source_semantics".into(),
        location: "workbook".into(),
        message: "Unknown source semantics are blocking.".into(),
        blocking: true,
    });
    assert!(import_workbook(&source, &selection, OCCURRENCE).is_err());
    let (mut source, selection) = workbook_fixture();
    source.sheets[0].rows[0].truncate(4);
    // A short source row represents a missing optional trailing field.
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(exported.sheets[0].rows[0][4].value, SourceValue::Empty);
}
#[test]
fn imported_forward_and_cross_sheet_formulas_rebind_and_export_from_live_ids_after_dedupe() {
    let (source, selection) = workbook_fixture();
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let metadata = imported.metadata;
    let exported = runtime.export_workbook("resident/0", &metadata).unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 10.0 }
    );
    assert_eq!(
        exported.sheets[1].rows[0][0].value,
        SourceValue::Number { value: 15.0 }
    );
    assert_eq!(
        exported.sheets[0].rows[2][3].value,
        SourceValue::Date {
            value: "2026-09-05".into()
        }
    );
    let sheet = &metadata.sheets[0];
    let dedupe = preview(
        &mut runtime,
        0,
        CleanupOperation::Deduplicate {
            entities: sheet.rows.iter().map(|row| row.entity_id.clone()).collect(),
            key_fields: vec![sheet.columns[4].field_id.clone()],
        },
    );
    commit(&mut runtime, dedupe);
    let exported = runtime.export_workbook("resident/1", &metadata).unwrap();
    assert_eq!(exported.sheets[0].rows.len(), 2);
    assert_eq!(
        exported.sheets[0].rows[0][2].formula.as_deref(),
        Some("('Data'!C$3*2)")
    );
    assert_eq!(
        exported.sheets[1].rows[0][0].formula.as_deref(),
        Some("('Data'!$C$2+IF(ISBLANK('Data'!$C$3),5,MIN('Data'!$C$3,5)))")
    );
    let bytes = runtime.export_project("resident/1").unwrap().bytes;
    let inspected = inspect_imported_project(&bytes, &metadata).unwrap();
    assert_eq!(inspected.bootstrap.revision, "resident/0");
    let (reimported, _) = import_workbook(
        &exported,
        &selection,
        "00000000-0000-4000-8000-000000000001",
    )
    .unwrap();
    assert!(reimported.export_project("resident/0").is_ok());
}

#[test]
fn conditional_formula_runtime_exports_excel_functions_and_comparisons() {
    let (source, selection) = workbook_fixture();
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let metadata = imported.metadata;
    let result = &metadata.sheets[0].rows[0];
    let formula_source = "IF(AND([sheet_1_row_1.column_1]>7,OR([sheet_1_row_1.column_1]<20,[sheet_1_row_1.column_1]=10),NOT(ISBLANK([sheet_1_row_1.column_1]))),ROUND([sheet_1_row_1.column_1]*50%,0),0)".to_owned();
    runtime
        .handle(DesignerRequest::FormulaUpdate {
            authored: None,
            expected_revision: "resident/0".into(),
            target: tachiko_designer_runtime::FieldTarget {
                entity: result.entity_id.clone(),
                field: metadata.sheets[0].columns[2].field_id.clone(),
            },
            source: formula_source,
        })
        .unwrap();
    let exported = runtime.export_workbook("resident/1", &metadata).unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].formula.as_deref(),
        Some(
            "IF(AND(('Data'!A$2>7),OR(('Data'!A$2<20),('Data'!A$2=10)),NOT(ISBLANK('Data'!A$2))),ROUND(('Data'!A$2*0.5),0),0)"
        )
    );
    let xlsx = tachiko_designer_runtime::interop_adapter::export_xlsx(&exported)
        .expect("new formula syntax must pass XLSX compatibility and export");
    let inspected = tachiko_designer_runtime::interop_adapter::import_xlsx(&xlsx).unwrap();
    let (reopened, imported) = import_workbook(&inspected, &selection, OCCURRENCE).unwrap();
    let round_trip = reopened
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        round_trip.sheets[0].rows[0][2].formula,
        exported.sheets[0].rows[0][2].formula
    );
    assert_eq!(
        round_trip.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 4.0 }
    );
}

#[test]
fn saved_metadata_preflight_uses_the_same_output_format_and_name_validation() {
    let (source, selection) = workbook_fixture();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let bytes = runtime.export_project("resident/0").unwrap().bytes;
    assert!(inspect_imported_project(&bytes, &imported.metadata).is_ok());
    for pattern in [
        "0;[Red]-0;yyyy-mm-dd",
        "0\"unfinished",
        "unsupported_builtin_5",
    ] {
        let mut metadata = imported.metadata.clone();
        metadata.sheets[0].rows[0].styles[0].number_format = Some(pattern.into());
        assert!(runtime.export_workbook("resident/0", &metadata).is_err());
        assert!(inspect_imported_project(&bytes, &metadata).is_err());
    }
    for name in ["Bad:name".to_owned(), "名".repeat(32), "data".into()] {
        let mut metadata = imported.metadata.clone();
        metadata.sheets[1].name = name;
        assert!(runtime.export_workbook("resident/0", &metadata).is_err());
        assert!(inspect_imported_project(&bytes, &metadata).is_err());
    }
    assert_eq!(runtime.export_project("resident/0").unwrap().bytes, bytes);
    assert!(inspect_imported_project(&bytes, &imported.metadata).is_ok());
}

#[test]
fn imported_formula_cycles_invalid_selection_and_foreign_metadata_fail_closed() {
    let (mut source, selection) = workbook_fixture();
    source.sheets[0].rows[2][2].formula = Some("C2".into());
    assert!(import_workbook(&source, &selection, OCCURRENCE).is_err());
    let (source, mut selection) = workbook_fixture();
    selection.column_types[0][2] = ImportFieldType::Text;
    assert!(import_workbook(&source, &selection, OCCURRENCE).is_err());
    let (source, selection) = workbook_fixture();
    let (runtime, mut imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let before = runtime.export_project("resident/0").unwrap().bytes;
    imported.metadata.sheets[1].rows[0].entity_id =
        imported.metadata.sheets[0].rows[0].entity_id.clone();
    assert!(
        runtime
            .export_workbook("resident/0", &imported.metadata)
            .is_err()
    );
    assert!(inspect_imported_project(&before, &imported.metadata).is_err());
    assert_eq!(runtime.export_project("resident/0").unwrap().bytes, before);
}

#[test]
fn import_keeps_text_and_true_absence_until_explicit_selection_and_extra_output_slots() {
    let workbook = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Raw CSV".into(),
            has_header: true,
            columns: vec![
                SourceColumn {
                    name: "Identifier".into(),
                    width: None,
                    number_format: None,
                },
                SourceColumn {
                    name: "Ambiguous".into(),
                    width: None,
                    number_format: None,
                },
            ],
            rows: vec![
                vec![
                    source_cell(
                        SourceValue::Text {
                            value: "0012".into(),
                        },
                        None,
                    ),
                    source_cell(
                        SourceValue::Text {
                            value: "03/04/2026".into(),
                        },
                        None,
                    ),
                ],
                vec![source_cell(SourceValue::Empty, None)],
            ],
            layout: SourceLayout::default(),
        }],
    };
    let mut selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Text, ImportFieldType::Text]],
        extra_columns: vec![vec![tachiko_designer_runtime::ImportColumnSpec {
            name: "Converted".into(),
            field_type: ImportFieldType::Number,
        }]],
    };
    let (runtime, imported) = import_workbook(&workbook, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Text {
            value: "0012".into()
        }
    );
    assert_eq!(
        exported.sheets[0].rows[0][1].value,
        SourceValue::Text {
            value: "03/04/2026".into()
        }
    );
    assert_eq!(exported.sheets[0].rows[0][2].value, SourceValue::Empty);
    assert_eq!(exported.sheets[0].rows[1][0].value, SourceValue::Empty);
    selection.column_types[0][1] = ImportFieldType::Date;
    assert!(import_workbook(&workbook, &selection, OCCURRENCE).is_err());
}

#[test]
fn formula_coordinate_translation_handles_unicode_quotes_scientific_literals_and_headers() {
    let (mut source, selection) = workbook_fixture();
    source.sheets[0].name = "資料".into();
    source.sheets[0].rows[0][2].formula = Some("1e1+C4".into());
    source.sheets[1].rows[0][0].formula = Some("資料!C2+'資料'!C4".into());
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[1].rows[0][0].value,
        SourceValue::Number { value: 20.0 }
    );

    source.sheets[0].rows[0][2].formula = Some("SUM(A2:A3)".into());
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    let result = &exported.sheets[0].rows[0][2];
    assert_eq!(result.formula.as_deref(), Some("SUM(A2:A3)"));
    assert_eq!(result.value, SourceValue::Number { value: 15.0 });

    for invalid in [
        "A1",
        "A10000",
        "SUM(A1:A3)",
        "'Missing'!A2",
        "'unfinished!A2",
    ] {
        source.sheets[0].rows[0][2].formula = Some(invalid.into());
        assert!(
            import_workbook(&source, &selection, OCCURRENCE).is_err(),
            "{invalid}"
        );
    }
    source.sheets[0].name = "O'Brien".into();
    source.sheets[0].rows[0][2].formula = Some("C4*2".into());
    source.sheets[1].rows[0][0].formula = Some("'O''Brien'!C2".into());
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert_eq!(
        runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap()
            .sheets[1]
            .rows[0][0]
            .formula
            .as_deref(),
        Some("'O''Brien'!$C$2")
    );
}

fn rewrite_formula_caches(bytes: &[u8], cache: Option<&str>, replacement: Option<&str>) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let mut input = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    let mut changed = 0;
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let mut xml = String::new();
        entry.read_to_string(&mut xml).unwrap();
        if name.starts_with("xl/worksheets/") {
            let mut rewritten = String::new();
            let mut rest = xml.as_str();
            while let Some(start) = rest.find("<c ") {
                rewritten.push_str(&rest[..start]);
                let end = start + rest[start..].find("</c>").unwrap() + 4;
                let cell = &rest[start..end];
                if cell.contains("<f>") {
                    changed += 1;
                    let value_start = cell.find("<v>").unwrap();
                    let value_end = cell.find("</v>").unwrap() + 4;
                    let mut cell = format!("{}{}", &cell[..value_start], &cell[value_end..]);
                    if let Some(value) = cache {
                        cell = cell.replace("t=\"n\"", "t=\"e\"");
                        cell = cell.replace("</f>", &format!("</f><v>{value}</v>"));
                    }
                    if let Some(formula) = replacement {
                        cell = cell.replace("<f>C4*2</f>", &format!("<f>{formula}</f>"));
                    }
                    rewritten.push_str(&cell);
                } else {
                    rewritten.push_str(cell);
                }
                rest = &rest[end..];
            }
            rewritten.push_str(rest);
            xml = rewritten;
        }
        output
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        output.write_all(xml.as_bytes()).unwrap();
    }
    assert_eq!(changed, 3, "all forward/cross-sheet formula caches changed");
    output.finish().unwrap().into_inner()
}

#[test]
fn missing_or_error_formula_caches_recalculate_in_rust_and_survive_canonical_reopen() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (source, selection) = workbook_fixture();
    let original = export_xlsx(&source).unwrap();
    for cache in [None, Some("#VALUE!")] {
        let bytes = rewrite_formula_caches(&original, cache, None);
        let inspected = import_xlsx(&bytes).unwrap();
        assert!(!inspected.ledger.iter().any(|finding| finding.blocking));
        if cache.is_some() {
            assert!(
                inspected
                    .ledger
                    .iter()
                    .any(|f| f.code == "formula_cache_ignored")
            );
        }
        let (runtime, imported) = import_workbook(&inspected, &selection, OCCURRENCE).unwrap();
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(
            exported.sheets[0].rows[0][2].value,
            SourceValue::Number { value: 10.0 }
        );
        assert_eq!(
            exported.sheets[0].rows[2][2].value,
            SourceValue::Number { value: 5.0 }
        );
        assert_eq!(
            exported.sheets[1].rows[0][0].value,
            SourceValue::Number { value: 15.0 }
        );
        assert!(exported.sheets[0].rows[0][2].formula.is_some());
        let saved = runtime.export_project("resident/0").unwrap().bytes;
        let mut reopened = None;
        tachiko_designer_runtime::open_project(&mut reopened, &saved, OCCURRENCE).unwrap();
        let reopened = reopened.unwrap();
        assert_eq!(reopened.export_project("resident/0").unwrap().bytes, saved);
        assert_eq!(
            reopened
                .export_workbook("resident/0", &imported.metadata)
                .unwrap(),
            exported
        );
    }
}

#[test]
fn ignoring_formula_caches_does_not_admit_invalid_or_unsupported_calculations() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (source, selection) = workbook_fixture();
    let original = export_xlsx(&source).unwrap();
    for formula in ["C2", "1/0", "UNKNOWN(A2)", "1+"] {
        for cache in [None, Some("#VALUE!")] {
            let bytes = rewrite_formula_caches(&original, cache, Some(formula));
            if let Ok(inspected) = import_xlsx(&bytes) {
                assert!(
                    import_workbook(&inspected, &selection, OCCURRENCE).is_err(),
                    "{formula} must not publish"
                );
            }
        }
    }
}

#[test]
fn imported_export_follows_a_moved_column() {
    let source = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Items".into(),
            has_header: true,
            columns: ["Note", "Amount"]
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .to_vec(),
            rows: vec![vec![
                source_cell(
                    SourceValue::Text {
                        value: "pen".into(),
                    },
                    None,
                ),
                source_cell(SourceValue::Number { value: 3.0 }, None),
            ]],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Text, ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let DesignerResponse::Published(published) = runtime
        .handle(DesignerRequest::MoveColumn {
            expected_revision: imported.opened.bootstrap.revision.clone(),
            collection: imported.opened.bootstrap.default_collection.clone(),
            field: imported.metadata.sheets[0].columns[1].field_id.clone(),
            to_index: 0,
        })
        .unwrap()
    else {
        panic!("moving a column publishes");
    };
    let exported = runtime
        .export_workbook(&published.resulting_revision, &imported.metadata)
        .unwrap();
    let headers = exported.sheets[0]
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect::<Vec<_>>();
    assert_eq!(headers, ["Amount", "Note"]);
    assert!(matches!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { .. }
    ));
}

fn conditional_workbook(formulas: [Option<&str>; 3]) -> (SourceWorkbook, ImportSelection) {
    let rows = [
        ("housing", 2.0, "housing"),
        ("housing", 3.0, "food"),
        ("food", 5.0, "housing"),
    ];
    let workbook = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: ["Category", "Amount", "Result", "Filter", "When"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: rows
                .iter()
                .zip(formulas)
                .map(|((category, amount, filter), formula)| {
                    vec![
                        source_cell(
                            SourceValue::Text {
                                value: (*category).into(),
                            },
                            None,
                        ),
                        source_cell(SourceValue::Number { value: *amount }, None),
                        source_cell(SourceValue::Number { value: 99.0 }, formula),
                        source_cell(
                            SourceValue::Text {
                                value: (*filter).into(),
                            },
                            None,
                        ),
                        source_cell(
                            SourceValue::Date {
                                value: "2026-09-05".into(),
                            },
                            None,
                        ),
                    ]
                })
                .collect(),
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Text,
            ImportFieldType::Date,
        ]],
        extra_columns: vec![Vec::new()],
    };
    (workbook, selection)
}

#[test]
fn conditional_aggregate_imports_live_and_editing_updates_values() {
    let (source, selection) =
        conditional_workbook([Some("=SUMIF($A$2:$A$4,$D2,$B$2:$B$4)"), None, None]);
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].formula.as_deref(),
        Some("SUMIFS('Data'!$B$2:$B$4,'Data'!$A$2:$A$4,$D2)")
    );
    assert_eq!(
        exported.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 5.0 }
    );
    let DesignerResponse::Published(published) = runtime
        .handle(DesignerRequest::EditScalar {
            expected_revision: "resident/0".into(),
            target: FieldTarget {
                entity: imported.metadata.sheets[0].rows[2].entity_id.clone(),
                field: imported.metadata.sheets[0].columns[0].field_id.clone(),
            },
            input: ScalarEditInput::Text {
                value: "housing".into(),
            },
        })
        .unwrap()
    else {
        panic!("editing a cell publishes");
    };
    let exported = runtime
        .export_workbook(&published.resulting_revision, &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 10.0 }
    );
}

#[test]
fn a_criterion_on_a_sheet_with_an_apostrophe_imports_live() {
    use tachiko_designer_runtime::interop_adapter::{ImportOptions, export_xlsx, import_xlsx_with};
    let (mut workbook, _) = conditional_workbook([
        Some("=SUMIF($A$2:$A$4,'Owner''s Data'!$D2,$B$2:$B$4)"),
        None,
        None,
    ]);
    workbook.sheets[0].name = "Owner's Data".into();
    let bytes = export_xlsx(&workbook).unwrap();
    let source = import_xlsx_with(
        &bytes,
        &ImportOptions {
            header_rows: vec![Some(1)],
            ..ImportOptions::default()
        },
    )
    .unwrap();
    assert!(source.sheets[0].rows[0][2].formula.is_some());
    assert!(
        !source
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_kept_value"),
        "{:?}",
        source.ledger
    );
}

#[test]
fn export_judges_a_text_cell_criterion_by_its_content() {
    for (filter, refusal) in [
        (
            ">=45000",
            Some("a date column can only be tested against a date"),
        ),
        (
            "9/5/2026",
            Some("a date column can only be tested against a date"),
        ),
        (
            "housing",
            Some("a date column can only be tested against a date"),
        ),
        ("2026-09-05", None),
    ] {
        let (mut workbook, selection) = conditional_workbook([None, None, None]);
        workbook.sheets[0].rows[0][3].value = SourceValue::Text {
            value: filter.into(),
        };
        let (mut runtime, imported) = import_workbook(&workbook, &selection, OCCURRENCE).unwrap();
        let DesignerResponse::Published(published) = runtime
            .handle(DesignerRequest::FormulaUpdate {
                authored: None,
                expected_revision: "resident/0".into(),
                target: FieldTarget {
                    entity: imported.metadata.sheets[0].rows[0].entity_id.clone(),
                    field: imported.metadata.sheets[0].columns[2].field_id.clone(),
                },
                source: "COUNTIFS([sheet_1.column_5:column], [.column_4])".into(),
            })
            .unwrap()
        else {
            panic!("updating a formula publishes");
        };
        let exported = runtime.export_workbook(&published.resulting_revision, &imported.metadata);
        match (exported, refusal) {
            (Err(error), Some(refusal)) => {
                assert!(error.to_string().contains(refusal), "{filter}: {error}");
            }
            (Ok(exported), None) => assert_eq!(
                exported.sheets[0].rows[0][2].formula.as_deref(),
                Some("COUNTIFS('Data'!$E$2:$E$4,D2)"),
                "{filter}"
            ),
            (Err(error), None) => panic!("{filter}: {error}"),
            (Ok(_), Some(_)) => panic!("{filter} has no faithful export"),
        }
    }
}

#[test]
fn a_date_cell_criterion_on_a_date_column_imports_live() {
    let (workbook, selection) = conditional_workbook([Some("=COUNTIF($E$2:$E$4,$E2)"), None, None]);
    let (runtime, imported) = import_workbook(&workbook, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].formula.as_deref(),
        Some("COUNTIFS('Data'!$E$2:$E$4,$E2)")
    );
    assert_eq!(
        exported.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 3.0 }
    );
}

#[test]
fn untranslatable_conditional_aggregates_keep_the_cached_value() {
    use tachiko_designer_runtime::interop_adapter::{ImportOptions, export_xlsx, import_xlsx_with};
    let seventeen_criteria = format!("=COUNTIFS({})", ["$B$2:$B$4,5"; 17].join(","));
    for (formula, filter, reason) in [
        (
            "=SUMIF($A$2:$A$4,\"housing\",$B$2:$B$4)",
            None,
            Some("text criteria can't be written in a Tachiko formula yet"),
        ),
        ("=SUMIF($A$2:$A$3,$D2,$B$2:$B$4)", None, None),
        (
            "=SUMIF($E$2:$E$4,5,$B$2:$B$4)",
            None,
            Some("a date column can only be tested against a date"),
        ),
        // Excel would match the header row, which the column form doesn't read.
        (
            "=COUNTIF($A$1:$A$4,$D2)",
            Some("Category"),
            Some("includes the header row"),
        ),
        // Excel compares a date's serial number with text holding a number.
        (
            "=COUNTIF($E$2:$E$4,$D2)",
            Some(">=45000"),
            Some("a date column can only be tested against a date"),
        ),
        // Excel reads this as a date; Tachiko reads only `YYYY-MM-DD`.
        (
            "=COUNTIF($E$2:$E$4,$D2)",
            Some("9/5/2026"),
            Some("a date column can only be tested against a date"),
        ),
        // Tachiko refuses relational text, so calculating it would fail.
        ("=COUNTIF($A$2:$A$4,$D2)", Some(">abc"), None),
        // Excel matches a number with a date's serial; Tachiko doesn't.
        (
            "=COUNTIF($B$2:$B$4,$E2)",
            None,
            Some("a date criterion only tests a date column"),
        ),
        // A column past the table's own has no field, so it keeps the value too.
        ("=COUNTIF($Z$2:$Z$4,1)", None, None),
        // The formula parser takes sixteen criteria, so a seventeenth keeps the
        // value instead of failing the import.
        (seventeen_criteria.as_str(), None, None),
        // Only a number or one cell survives a round trip.
        (
            "=COUNTIF($B$2:$B$4,$B2*2)",
            None,
            Some("the criterion isn't a cell reference or a writable literal yet"),
        ),
        // A blank cell in a Number column still reads as that column's type.
        (
            "=COUNTIF($E$2:$E$4,$B3)",
            Some("blank B3"),
            Some("a date column can only be tested against a date"),
        ),
    ] {
        let (mut workbook, selection) = conditional_workbook([Some(formula), None, None]);
        if filter == Some("blank B3") {
            workbook.sheets[0].rows[1][1].value = SourceValue::Empty;
        } else if let Some(filter) = filter {
            workbook.sheets[0].rows[0][3].value = SourceValue::Text {
                value: filter.into(),
            };
        }
        // The conditional admission lives in the XLSX reader, so round-trip the
        // source through real workbook bytes before importing the projection.
        let bytes =
            export_xlsx(&workbook).unwrap_or_else(|error| panic!("{formula} exports: {error}"));
        let source = import_xlsx_with(
            &bytes,
            &ImportOptions {
                header_rows: vec![Some(1)],
                ..ImportOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{formula} reimports: {error}"));
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE)
            .unwrap_or_else(|error| panic!("{formula} keeps the import alive: {error}"));
        assert!(
            !imported.ledger.iter().any(|finding| finding.blocking),
            "{formula}: {:?}",
            imported.ledger
        );
        let finding = imported
            .ledger
            .iter()
            .find(|finding| finding.code == "unsupported_formula_kept_value" && !finding.blocking)
            .unwrap_or_else(|| panic!("{formula}: {:?}", imported.ledger));
        if let Some(reason) = reason {
            assert!(finding.message.contains(reason), "{formula}: {finding:?}");
        }
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(exported.sheets[0].rows[0][2].formula, None);
        assert_eq!(
            exported.sheets[0].rows[0][2].value,
            SourceValue::Number { value: 99.0 }
        );
    }
}

#[test]
fn conditional_aggregates_round_trip_through_xlsx() {
    let (source, selection) = conditional_workbook([
        Some("=SUMIFS($B$2:$B$4,$A$2:$A$4,$D2)"),
        Some("=COUNTIFS($A$2:$A$4,$D3)"),
        Some("=AVERAGEIFS($B$2:$B$4,$A$2:$A$4,$D4)"),
    ]);
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (row, formula) in [
        (0, "SUMIFS('Data'!$B$2:$B$4,'Data'!$A$2:$A$4,$D2)"),
        (1, "COUNTIFS('Data'!$A$2:$A$4,$D3)"),
        (2, "AVERAGEIFS('Data'!$B$2:$B$4,'Data'!$A$2:$A$4,$D4)"),
    ] {
        assert_eq!(
            exported.sheets[0].rows[row][2].formula.as_deref(),
            Some(formula)
        );
    }
    for (row, value) in [(0, 5.0), (1, 1.0), (2, 2.5)] {
        assert_eq!(
            exported.sheets[0].rows[row][2].value,
            SourceValue::Number { value }
        );
    }
    let bytes = tachiko_designer_runtime::interop_adapter::export_xlsx(&exported).unwrap();
    let inspected = tachiko_designer_runtime::interop_adapter::import_xlsx(&bytes).unwrap();
    assert!(
        !inspected.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        inspected.ledger
    );
    let (reopened, imported) = import_workbook(&inspected, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let round_trip = reopened
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for row in 0..3 {
        assert_eq!(
            round_trip.sheets[0].rows[row][2].formula,
            exported.sheets[0].rows[row][2].formula
        );
        assert_eq!(
            round_trip.sheets[0].rows[row][2].value,
            exported.sheets[0].rows[row][2].value
        );
    }
}

#[test]
fn export_refuses_a_number_criterion_over_a_date_column() {
    for (source_text, message) in [
        (
            "COUNTIFS([sheet_1.column_4:column], 5)",
            "a date column can only be tested against a date",
        ),
        (
            "COUNTIFS([sheet_1.column_4:column], [.column_2])",
            "a date column can only be tested against a date",
        ),
        (
            "COUNTIFS([sheet_1.column_2:column], [.column_4])",
            "a date criterion only tests a date column",
        ),
        (
            "COUNTIFS([sheet_1.column_2:column], 1+1)",
            "a criterion expression is outside the export mapping",
        ),
    ] {
        let (source, selection) = workbook_fixture();
        let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let DesignerResponse::Published(published) = runtime
            .handle(DesignerRequest::FormulaUpdate {
                authored: None,
                expected_revision: "resident/0".into(),
                target: FieldTarget {
                    entity: imported.metadata.sheets[0].rows[0].entity_id.clone(),
                    field: imported.metadata.sheets[0].columns[2].field_id.clone(),
                },
                source: source_text.into(),
            })
            .unwrap()
        else {
            panic!("updating a formula publishes");
        };
        let error = runtime
            .export_workbook(&published.resulting_revision, &imported.metadata)
            .expect_err("this criterion has no faithful export");
        assert!(
            error.to_string().contains(message),
            "{source_text}: {error}"
        );
    }
}

#[test]
fn import_binds_the_same_document_as_per_formula_updates() {
    let guard = format!("=MIN(F2,5){}", "+1".repeat(62));
    let columns = [
        "Value", "Double", "Fixed", "Sum", "Guard", "Optional", "Chain", "Kept",
    ]
    .into_iter()
    .map(|name| SourceColumn {
        name: name.into(),
        width: None,
        number_format: None,
    })
    .collect();
    let workbook = SourceWorkbook {
        ledger: Vec::new(),
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns,
            rows: vec![
                vec![
                    source_cell(SourceValue::Number { value: 10.0 }, None),
                    source_cell(SourceValue::Number { value: 20.0 }, Some("=A2*2")),
                    source_cell(SourceValue::Number { value: 5.0 }, Some("=$A$3+1")),
                    source_cell(SourceValue::Number { value: 14.0 }, Some("=SUM(A2:A3)")),
                    source_cell(SourceValue::Number { value: 0.0 }, Some("=MIN(F2,5)")),
                    source_cell(SourceValue::Empty, None),
                    source_cell(SourceValue::Number { value: 25.0 }, Some("=B2+D2+1")),
                    source_cell(SourceValue::Number { value: 67.0 }, Some(&guard)),
                ],
                vec![source_cell(SourceValue::Number { value: 4.0 }, None)],
            ],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 8]],
        extra_columns: vec![vec![]],
    };
    let (mut runtime, imported) = import_workbook(&workbook, &selection, OCCURRENCE).unwrap();
    let imported_bytes = runtime.export_project_v3("resident/0").unwrap().bytes;
    let row = &imported.metadata.sheets[0].rows[0];
    let mut sources = Vec::new();
    for (column, metadata) in imported.metadata.sheets[0]
        .columns
        .iter()
        .enumerate()
        .take(8)
    {
        let DesignerResponse::FieldExplanation(explanation) = runtime
            .handle(DesignerRequest::ExplainField {
                expected_revision: "resident/0".into(),
                target: FieldTarget {
                    entity: row.entity_id.clone(),
                    field: metadata.field_id.clone(),
                },
            })
            .unwrap()
        else {
            panic!("explaining a field returns its explanation");
        };
        if let Some(source) = explanation.formula_source {
            sources.push((column, source));
        }
    }
    // The same Number-slot document with every formula stripped is what the
    // former per-formula path started from.
    let mut reference_workbook = workbook;
    for cell in &mut reference_workbook.sheets[0].rows[0] {
        cell.formula = None;
    }
    let (mut reference, reference_imported) =
        import_workbook(&reference_workbook, &selection, OCCURRENCE).unwrap();
    let mut revision = "resident/0".to_owned();
    for (column, source) in sources {
        let DesignerResponse::Published(published) = reference
            .handle(DesignerRequest::FormulaUpdate {
                authored: None,
                expected_revision: revision,
                target: FieldTarget {
                    entity: row.entity_id.clone(),
                    field: reference_imported.metadata.sheets[0].columns[column]
                        .field_id
                        .clone(),
                },
                source,
            })
            .unwrap()
        else {
            panic!("each imported formula publishes");
        };
        revision = published.resulting_revision;
    }
    let reference_bytes = reference.export_project_v3(&revision).unwrap().bytes;
    assert_eq!(reference_bytes, imported_bytes);
}

#[test]
fn absolute_and_directed_rounding_round_trip_through_xlsx() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let columns = ["Input", "Absolute", "Up", "Down"]
        .into_iter()
        .map(|name| SourceColumn {
            name: name.into(),
            width: None,
            number_format: None,
        })
        .collect();
    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns,
            rows: vec![vec![
                source_cell(SourceValue::Number { value: -1.29 }, None),
                source_cell(SourceValue::Number { value: 1.29 }, Some("=ABS(A2)")),
                source_cell(SourceValue::Number { value: -1.3 }, Some("=ROUNDUP(A2,1)")),
                source_cell(
                    SourceValue::Number { value: -1.2 },
                    Some("=ROUNDDOWN(A2,1)"),
                ),
            ]],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 4]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (index, formula, value) in [
        (1, "ABS(A2)", 1.29),
        (2, "ROUNDUP(A2,1)", -1.3),
        (3, "ROUNDDOWN(A2,1)", -1.2),
    ] {
        assert_eq!(
            exported.sheets[0].rows[0][index].formula.as_deref(),
            Some(formula)
        );
        assert_eq!(
            exported.sheets[0].rows[0][index].value,
            SourceValue::Number { value }
        );
    }
    let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for index in 1..4 {
        assert_eq!(
            reopened.sheets[0].rows[0][index].formula,
            exported.sheets[0].rows[0][index].formula
        );
        assert_eq!(
            reopened.sheets[0].rows[0][index].value,
            exported.sheets[0].rows[0][index].value
        );
    }
}

#[test]
fn iferror_round_trips_through_xlsx_with_success_and_caught_failure() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: ["Numerator", "Denominator", "Result"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![
                vec![
                    source_cell(SourceValue::Number { value: 8.0 }, None),
                    source_cell(SourceValue::Number { value: 0.0 }, None),
                    source_cell(
                        SourceValue::Number { value: 0.0 },
                        Some("=IFERROR(A2/B2,0)"),
                    ),
                ],
                vec![
                    source_cell(SourceValue::Number { value: 8.0 }, None),
                    source_cell(SourceValue::Number { value: 2.0 }, None),
                    source_cell(
                        SourceValue::Number { value: 4.0 },
                        Some("=IFERROR(A3/B3,0)"),
                    ),
                ],
            ],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number; 3]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][2].formula.as_deref(),
        Some("IFERROR((A2/B2),0)")
    );
    assert_eq!(
        exported.sheets[0].rows[0][2].value,
        SourceValue::Number { value: 0.0 }
    );
    assert_eq!(
        exported.sheets[0].rows[1][2].value,
        SourceValue::Number { value: 4.0 }
    );
    let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    assert!(
        !source.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        source.ledger
    );
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for index in 0..2 {
        assert_eq!(
            reopened.sheets[0].rows[index][2].formula,
            exported.sheets[0].rows[index][2].formula
        );
        assert_eq!(
            reopened.sheets[0].rows[index][2].value,
            exported.sheets[0].rows[index][2].value
        );
    }
}

#[test]
#[allow(clippy::too_many_lines, reason = "One import, export and reopen walk.")]
fn date_functions_round_trip_through_xlsx() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};

    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: [
                "Start",
                "End",
                "Year",
                "Weekday",
                "Days",
                "Month",
                "Day",
                "Default weekday",
            ]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
            rows: vec![vec![
                source_cell(
                    SourceValue::Date {
                        value: "2026-09-05".into(),
                    },
                    None,
                ),
                source_cell(
                    SourceValue::Date {
                        value: "2026-09-08".into(),
                    },
                    None,
                ),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=YEAR(A2)")),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=WEEKDAY(A2,2)")),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=DAYS(B2,A2)")),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=MONTH(A2)")),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=DAY(A2)")),
                source_cell(SourceValue::Number { value: 0.0 }, Some("=WEEKDAY(A2)")),
            ]],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Date,
            ImportFieldType::Date,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
        ]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (index, formula, value) in [
        (2, "YEAR(IF(ISBLANK(A2),NA(),A2))", 2026.0),
        (3, "WEEKDAY(IF(ISBLANK(A2),NA(),A2),2)", 6.0),
        (
            4,
            "DAYS(IF(ISBLANK(B2),NA(),B2),IF(ISBLANK(A2),NA(),A2))",
            3.0,
        ),
        (5, "MONTH(IF(ISBLANK(A2),NA(),A2))", 9.0),
        (6, "DAY(IF(ISBLANK(A2),NA(),A2))", 5.0),
        (7, "WEEKDAY(IF(ISBLANK(A2),NA(),A2))", 7.0),
    ] {
        assert_eq!(
            exported.sheets[0].rows[0][index].formula.as_deref(),
            Some(formula)
        );
        assert_eq!(
            exported.sheets[0].rows[0][index].value,
            SourceValue::Number { value }
        );
    }
    let bytes = export_xlsx(&exported).unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    assert!(
        xml.contains("<f>_xlfn.DAYS(IF(ISBLANK(B2),NA(),B2),IF(ISBLANK(A2),NA(),A2))</f>"),
        "{xml}"
    );
    let reopened_source = import_xlsx(&bytes).unwrap();
    assert_eq!(
        reopened_source.sheets[0].rows[0][4].formula.as_deref(),
        Some("DAYS(IF(ISBLANK(B2),NA(),B2),IF(ISBLANK(A2),NA(),A2))")
    );
    let (runtime, imported) = import_workbook(&reopened_source, &selection, OCCURRENCE).unwrap();
    assert!(
        !imported.ledger.iter().any(|finding| finding.blocking),
        "{:?}",
        imported.ledger
    );
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for index in 2..8 {
        assert_eq!(
            reopened.sheets[0].rows[0][index].formula,
            exported.sheets[0].rows[0][index].formula
        );
        assert_eq!(
            reopened.sheets[0].rows[0][index].value,
            exported.sheets[0].rows[0][index].value
        );
    }
}

fn typed_xlsx_formula_source() -> (SourceWorkbook, ImportSelection) {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let cells = [
        ("Bulk", None),
        ("Bulk", Some(r#"=IF(B2>=4,A2,"Retail")"#)),
        ("4.00", Some(r#"=TEXT(B2,"0.00")"#)),
    ]
    .map(|(value, formula)| {
        source_cell(
            SourceValue::Text {
                value: value.into(),
            },
            formula,
        )
    });
    let [category, tier, formatted] = cells;
    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Orders".into(),
            has_header: true,
            columns: ["Category", "Quantity", "Tier", "Formatted", "Delivery"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![vec![
                category,
                source_cell(SourceValue::Number { value: 4.0 }, None),
                tier,
                formatted,
                source_cell(
                    SourceValue::Date {
                        value: "2026-12-04".into(),
                    },
                    Some("=DATE(2026,12,B2)"),
                ),
            ]],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Text,
            ImportFieldType::Text,
            ImportFieldType::Date,
        ]],
        extra_columns: vec![vec![]],
    };
    (
        import_xlsx(&export_xlsx(&source).unwrap()).unwrap(),
        selection,
    )
}

#[test]
fn typed_xlsx_formula_columns_import_and_recalculate() {
    use tachiko_designer_runtime::CellEdit;

    let (source, selection) = typed_xlsx_formula_source();
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (cell, cached) in exported.sheets[0].rows[0][2..]
        .iter()
        .zip(&source.sheets[0].rows[0][2..])
    {
        assert!(cached.formula.is_some(), "{cached:?}");
        assert!(cell.formula.is_some(), "{cell:?}");
        assert_eq!(cell.value, cached.value);
    }
    let sheet = &imported.metadata.sheets[0];
    runtime
        .handle(DesignerRequest::EditCells {
            expected_revision: "resident/0".into(),
            edits: vec![CellEdit {
                target: FieldTarget {
                    entity: sheet.rows[0].entity_id.clone(),
                    field: sheet.columns[1].field_id.clone(),
                },
                input: ScalarEditInput::Number { input: "3".into() },
            }],
        })
        .unwrap();
    let updated = runtime
        .export_workbook("resident/1", &imported.metadata)
        .unwrap();
    for (cell, expected) in updated.sheets[0].rows[0][2..].iter().zip([
        SourceValue::Text {
            value: "Retail".into(),
        },
        SourceValue::Text {
            value: "3.00".into(),
        },
        SourceValue::Date {
            value: "2026-12-03".into(),
        },
    ]) {
        assert!(cell.formula.is_some(), "{cell:?}");
        assert_eq!(cell.value, expected);
    }
}

#[test]
fn typed_xlsx_formula_rejects_incompatible_column_selection() {
    use tachiko_designer_runtime::DesignerError;
    use tachiko_formula_engine::FormulaBindError;
    use tachiko_workspace_engine::WorkspaceError;

    let (source, mut selection) = typed_xlsx_formula_source();
    selection.column_types[0][3] = ImportFieldType::Number;
    assert!(matches!(
        import_workbook(&source, &selection, OCCURRENCE),
        Err(DesignerError::Workspace(WorkspaceError::FormulaBinding { source, .. }))
            if matches!(*source, FormulaBindError::TypeMismatch { .. })
    ));
}

#[test]
fn unsupported_date_calls_keep_cached_values() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};

    for (input, input_type, formula, cached) in [
        (
            SourceValue::Date {
                value: "1900-01-01".into(),
            },
            ImportFieldType::Date,
            "=WEEKDAY(A2)",
            1.0,
        ),
        (
            SourceValue::Empty,
            ImportFieldType::Date,
            "=IFERROR(YEAR(A2),0)",
            1900.0,
        ),
        (
            SourceValue::Date {
                value: "2026-09-05".into(),
            },
            ImportFieldType::Date,
            "=WEEKDAY(A2,11)",
            6.0,
        ),
        (
            SourceValue::Number { value: 46270.0 },
            ImportFieldType::Number,
            "=YEAR(A2)",
            2026.0,
        ),
    ] {
        let source = SourceWorkbook {
            ledger: vec![],
            sheets: vec![SourceSheet {
                name: "Data".into(),
                has_header: true,
                columns: ["Input", "Result"]
                    .into_iter()
                    .map(|name| SourceColumn {
                        name: name.into(),
                        width: None,
                        number_format: None,
                    })
                    .collect(),
                rows: vec![vec![
                    source_cell(input, None),
                    source_cell(SourceValue::Number { value: cached }, Some(formula)),
                ]],
                layout: SourceLayout::default(),
            }],
        };
        let selection = ImportSelection {
            column_types: vec![vec![input_type, ImportFieldType::Number]],
            extra_columns: vec![vec![]],
        };
        let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        assert!(
            imported.ledger.iter().any(
                |finding| finding.code == "unsupported_formula_kept_value" && !finding.blocking
            ),
            "{:?}",
            imported.ledger
        );
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        let cell = &exported.sheets[0].rows[0][1];
        assert_eq!(cell.value, SourceValue::Number { value: cached });
        assert_eq!(cell.formula, None);
    }
}

#[test]
fn optional_date_formulas_round_trip_with_blank_and_filled_rows() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};

    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: ["Date", "Year"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![
                vec![
                    source_cell(SourceValue::Empty, None),
                    source_cell(SourceValue::Number { value: 0.0 }, None),
                ],
                vec![
                    source_cell(
                        SourceValue::Date {
                            value: "1900-03-01".into(),
                        },
                        None,
                    ),
                    source_cell(SourceValue::Number { value: 0.0 }, None),
                ],
            ],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Date, ImportFieldType::Number]],
        extra_columns: vec![vec![]],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let mut revision = "resident/0".to_owned();
    for row in &imported.metadata.sheets[0].rows {
        let DesignerResponse::Published(published) = runtime
            .handle(DesignerRequest::FormulaUpdate {
                authored: None,
                expected_revision: revision,
                target: FieldTarget {
                    entity: row.entity_id.clone(),
                    field: imported.metadata.sheets[0].columns[1].field_id.clone(),
                },
                source: "IFERROR(YEAR([.column_1]),0)".into(),
            })
            .unwrap()
        else {
            panic!("formula update publishes")
        };
        revision = published.resulting_revision;
    }
    let exported = runtime
        .export_workbook(&revision, &imported.metadata)
        .unwrap();
    for (index, value) in [0.0, 1900.0].into_iter().enumerate() {
        let cell = &exported.sheets[0].rows[index][1];
        assert_eq!(
            cell.formula.as_deref(),
            Some(
                format!(
                    "IFERROR(YEAR(IF(ISBLANK(A{}),NA(),A{})),0)",
                    index + 2,
                    index + 2
                )
                .as_str()
            )
        );
        assert_eq!(cell.value, SourceValue::Number { value });
    }
    let reopened = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&reopened, &selection, OCCURRENCE).unwrap();
    let findings: Vec<_> = imported
        .ledger
        .iter()
        .filter(|finding| finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let reexported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for index in 0..2 {
        assert_eq!(
            reexported.sheets[0].rows[index][1].formula,
            exported.sheets[0].rows[index][1].formula
        );
        assert_eq!(
            reexported.sheets[0].rows[index][1].value,
            exported.sheets[0].rows[index][1].value
        );
    }
}

#[test]
fn march_1900_date_imports_as_live_formula() {
    let source = SourceWorkbook {
        ledger: vec![],
        sheets: vec![SourceSheet {
            name: "Data".into(),
            has_header: true,
            columns: ["Date", "Year"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![vec![
                source_cell(
                    SourceValue::Date {
                        value: "1900-03-01".into(),
                    },
                    None,
                ),
                source_cell(SourceValue::Number { value: 1900.0 }, Some("=YEAR(A2)")),
            ]],
            layout: SourceLayout::default(),
        }],
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Date, ImportFieldType::Number]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let findings: Vec<_> = imported
        .ledger
        .iter()
        .filter(|finding| finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][1].formula.as_deref(),
        Some("YEAR(IF(ISBLANK(A2),NA(),A2))")
    );
}

#[test]
fn bare_na_import_keeps_cached_value() {
    use std::io::{Cursor, Read, Write};
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

    let (mut source, selection) = extremum_fixture("=1+1");
    source.sheets[0].rows[0][0].value = SourceValue::Number { value: 42.0 };
    let bytes = export_xlsx(&source).unwrap();
    let mut input = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..input.len() {
        let mut entry = input.by_index(index).unwrap();
        let name = entry.name().to_owned();
        let mut content = Vec::new();
        entry.read_to_end(&mut content).unwrap();
        if name == "xl/worksheets/sheet1.xml" {
            let xml = String::from_utf8(content).unwrap();
            assert!(xml.contains("<f>1+1</f>"), "{xml}");
            content = xml.replace("<f>1+1</f>", "<f>NA()</f>").into_bytes();
        }
        output
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        output.write_all(&content).unwrap();
    }
    let source = import_xlsx(&output.finish().unwrap().into_inner()).unwrap();
    assert!(
        source
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_kept_value"),
        "{:?}",
        source.ledger
    );
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][0].value,
        SourceValue::Number { value: 42.0 }
    );
    assert_eq!(exported.sheets[0].rows[0][0].formula, None);
}

fn lookup_workbook(formulas: [Option<&str>; 3]) -> (SourceWorkbook, ImportSelection) {
    let columns = |names: &[&str]| {
        names
            .iter()
            .map(|name| SourceColumn {
                name: (*name).into(),
                width: None,
                number_format: None,
            })
            .collect()
    };
    let text = |value: &str| {
        source_cell(
            SourceValue::Text {
                value: value.into(),
            },
            None,
        )
    };
    let workbook = SourceWorkbook {
        ledger: vec![],
        sheets: vec![
            SourceSheet {
                name: "Orders".into(),
                has_header: true,
                columns: columns(&["Key", "Price"]),
                rows: ["widget", "gadget", "widget"]
                    .into_iter()
                    .zip(formulas)
                    .map(|(key, formula)| {
                        vec![
                            text(key),
                            source_cell(SourceValue::Number { value: 99.0 }, formula),
                        ]
                    })
                    .collect(),
                layout: SourceLayout::default(),
            },
            SourceSheet {
                name: "Products".into(),
                has_header: true,
                columns: columns(&["Key", "Label", "Price"]),
                rows: [("widget", 10.0), ("gadget", 20.0), ("other", 30.0)]
                    .into_iter()
                    .map(|(key, price)| {
                        vec![
                            text(key),
                            text("Product"),
                            source_cell(SourceValue::Number { value: price }, None),
                        ]
                    })
                    .collect(),
                layout: SourceLayout::default(),
            },
        ],
    };
    let selection = ImportSelection {
        column_types: vec![
            vec![ImportFieldType::Text, ImportFieldType::Number],
            vec![
                ImportFieldType::Text,
                ImportFieldType::Text,
                ImportFieldType::Number,
            ],
        ],
        extra_columns: vec![vec![], vec![]],
    };
    (workbook, selection)
}

fn lookup_sheet_xml(bytes: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(
        &mut archive.by_name("xl/worksheets/sheet1.xml").unwrap(),
        &mut xml,
    )
    .unwrap();
    xml
}

#[test]
fn lookup_spellings_import_live_and_round_trip_through_xlsx() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (source, selection) = lookup_workbook([
        Some("=VLOOKUP(A2,Products!A2:C4,3,FALSE)"),
        Some("=XLOOKUP(A3,Products!A2:A4,Products!C2:C4,0)"),
        Some("=INDEX(Products!C2:C4,MATCH(A4,Products!A2:A4,0))"),
    ]);
    let bytes = export_xlsx(&source).unwrap();
    let xml = lookup_sheet_xml(&bytes);
    assert!(
        xml.contains("_xlfn.XLOOKUP(A3,Products!A2:A4,Products!C2:C4,0)"),
        "{xml}"
    );
    let source = import_xlsx(&bytes).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let findings: Vec<_> = imported
        .ledger
        .iter()
        .filter(|finding| finding.blocking || finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (row, value) in [10.0, 20.0, 10.0].into_iter().enumerate() {
        let address = format!("A{}", row + 2);
        let key = format!(
            "SUBSTITUTE(SUBSTITUTE(SUBSTITUTE(IF(ISBLANK({address}),1/0,{address}),\"~\",\"~~\"),\"*\",\"~*\"),\"?\",\"~?\")"
        );
        let formula = format!("INDEX('Products'!$C$2:$C$4,MATCH({key},'Products'!$A$2:$A$4,0))");
        let formula = if row == 1 {
            format!("IFNA({formula},0)")
        } else {
            formula
        };
        assert_eq!(
            exported.sheets[0].rows[row][1].formula.as_deref(),
            Some(formula.as_str())
        );
        assert_eq!(
            exported.sheets[0].rows[row][1].value,
            SourceValue::Number { value }
        );
    }
    let bytes = export_xlsx(&exported).unwrap();
    let xml = lookup_sheet_xml(&bytes);
    assert!(xml.contains("<f>_xlfn.IFNA(INDEX("), "{xml}");
    let source = import_xlsx(&bytes).unwrap();
    let findings: Vec<_> = source
        .ledger
        .iter()
        .filter(|finding| finding.blocking || finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for row in 0..3 {
        assert_eq!(
            reopened.sheets[0].rows[row][1].formula,
            exported.sheets[0].rows[row][1].formula
        );
        assert_eq!(
            reopened.sheets[0].rows[row][1].value,
            exported.sheets[0].rows[row][1].value
        );
    }
}

#[test]
fn unsupported_lookup_shapes_keep_cached_values_and_the_workbook() {
    use tachiko_designer_runtime::interop_adapter::{ImportOptions, export_xlsx, import_xlsx_with};
    for formula in [
        "=VLOOKUP(A2,Products!A2:C4,3,TRUE)",
        "=VLOOKUP(A2,Products!A2:C3,3,TRUE)",
        "=VLOOKUP(A2,Products!A2:C4,3)",
        "=VLOOKUP(A2,Products!A2:C4,0,FALSE)",
        "=VLOOKUP(A2,Products!A2:C4,4,FALSE)",
        "=VLOOKUP(A2,Products!A1:C4,3,FALSE)",
        "=VLOOKUP(A2,Products!A2:D4,3,FALSE)",
        "=MATCH(A2,Products!A2:A4,1)",
        "=INDEX(Products!C2:C4,2)",
        "=INDEX(Products!C2:C4,MATCH(A2,Products!A2:A4,1))",
        "=XLOOKUP(A2,Products!A2:A4,Products!C2:C4,0,0)",
        "=XLOOKUP(A2,Products!A2:A3,Products!C2:C4)",
    ] {
        let (source, selection) = lookup_workbook([Some(formula), None, None]);
        let source = import_xlsx_with(
            &export_xlsx(&source).unwrap(),
            &ImportOptions {
                header_rows: vec![Some(1), Some(1)],
                ..ImportOptions::default()
            },
        )
        .unwrap_or_else(|error| panic!("{formula}: {error}"));
        assert!(source.sheets[0].rows[0][1].formula.is_none(), "{formula}");
        assert_eq!(
            source.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 99.0 }
        );
        let finding = source
            .ledger
            .iter()
            .find(|finding| finding.code == "unsupported_formula_kept_value")
            .unwrap();
        assert!(!finding.blocking, "{formula}: {finding:?}");
        assert!(finding.message.contains("lookup requires"), "{finding:?}");
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert!(exported.sheets[0].rows[0][1].formula.is_none(), "{formula}");
        assert_eq!(
            exported.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 99.0 }
        );
    }
}

#[test]
fn incompatible_lookup_values_keep_the_cache_with_a_finding() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    for case in [
        "wildcard_key",
        "wildcard_column",
        "tilde",
        "question",
        "match",
        "date",
        "text_result",
        "blank",
    ] {
        let formula = if case == "match" {
            "=INDEX(Products!C2:C4,MATCH(A2,Products!A2:A4,0))"
        } else {
            "=VLOOKUP(A2,Products!A2:C4,3,FALSE)"
        };
        let (mut source, mut selection) = lookup_workbook([Some(formula), None, None]);
        match case {
            "wildcard_key" | "match" => {
                source.sheets[0].rows[0][0].value = SourceValue::Text { value: "w*".into() }
            }
            "wildcard_column" | "tilde" | "question" => {
                source.sheets[1].rows[2][0].value = SourceValue::Text {
                    value: match case {
                        "tilde" => "x~",
                        "question" => "x?",
                        _ => "x*",
                    }
                    .into(),
                }
            }
            "date" => {
                source.sheets[0].rows[0][0].value = SourceValue::Number { value: 46000.0 };
                selection.column_types[0][0] = ImportFieldType::Number;
                selection.column_types[1][0] = ImportFieldType::Date;
                // Keep each selected column homogeneous for the real import.
                for row in &mut source.sheets[0].rows {
                    row[0].value = SourceValue::Number { value: 46000.0 };
                }
                for row in &mut source.sheets[1].rows {
                    row[0].value = SourceValue::Date {
                        value: "2026-01-01".into(),
                    };
                }
            }
            "text_result" => {
                selection.column_types[1][2] = ImportFieldType::Text;
                for row in &mut source.sheets[1].rows {
                    row[2].value = SourceValue::Text {
                        value: "ten".into(),
                    };
                }
            }
            "blank" => source.sheets[0].rows[0][0].value = SourceValue::Empty,
            _ => unreachable!(),
        }
        let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
        let finding = source
            .ledger
            .iter()
            .find(|finding| finding.code == "unsupported_formula_kept_value")
            .unwrap_or_else(|| panic!("{case}: {:?}", source.ledger));
        assert!(!finding.blocking, "{case}: {finding:?}");
        assert!(finding.message.contains("lookup requires"), "{finding:?}");
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert!(exported.sheets[0].rows[0][1].formula.is_none(), "{case}");
        assert_eq!(
            exported.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 99.0 }
        );
    }
}

#[test]
fn number_lookup_keys_export_without_text_escaping_and_keep_lazy_fallbacks() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (mut source, mut selection) = lookup_workbook([
        Some("=VLOOKUP(A2,Products!A2:C4,3,0)"),
        Some("=XLOOKUP(A3,Products!A2:A4,Products!C2:C4,42)"),
        Some("=XLOOKUP(A4+0,Products!A2:A4,Products!C2:C4,1/0)"),
    ]);
    selection.column_types[0][0] = ImportFieldType::Number;
    selection.column_types[1][0] = ImportFieldType::Number;
    for (row, value) in source.sheets[0].rows.iter_mut().zip([1.0, 9.0, 2.0]) {
        row[0].value = SourceValue::Number { value };
    }
    for (row, value) in source.sheets[1].rows.iter_mut().zip([1.0, 2.0, 3.0]) {
        row[0].value = SourceValue::Number { value };
    }
    let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for (row, value) in [10.0, 42.0, 20.0].into_iter().enumerate() {
        let cell = &exported.sheets[0].rows[row][1];
        let formula = cell.formula.as_deref().unwrap();
        assert!(!formula.contains("SUBSTITUTE"), "{formula}");
        if row < 2 {
            let address = format!("A{}", row + 2);
            assert!(
                formula.contains(&format!("IF(ISBLANK({address}),1/0,{address})")),
                "{formula}"
            );
        }
        assert_eq!(cell.value, SourceValue::Number { value });
    }
    let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    for row in 0..3 {
        assert_eq!(
            reopened.sheets[0].rows[row][1].formula,
            exported.sheets[0].rows[row][1].formula
        );
        assert_eq!(
            reopened.sheets[0].rows[row][1].value,
            exported.sheets[0].rows[row][1].value
        );
    }
}

#[test]
fn xlookup_wildcards_are_literal_and_the_escaped_match_reimports_live() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (mut source, selection) = lookup_workbook([
        Some("=XLOOKUP(A2,Products!A2:A4,Products!C2:C4)"),
        None,
        None,
    ]);
    for sheet in &mut source.sheets {
        sheet.rows[0][0].value = SourceValue::Text {
            value: "w*?~".into(),
        };
    }
    let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][1].value,
        SourceValue::Number { value: 10.0 }
    );
    let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    let findings: Vec<_> = source
        .ledger
        .iter()
        .filter(|finding| finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(
        reopened.sheets[0].rows[0][1].formula,
        exported.sheets[0].rows[0][1].formula
    );
    assert_eq!(
        reopened.sheets[0].rows[0][1].value,
        exported.sheets[0].rows[0][1].value
    );
}

#[test]
fn blank_optional_lookup_keys_fail_outside_ifna_and_round_trip_inside_iferror() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (mut source, selection) = lookup_workbook([None, None, None]);
    source.sheets[0].rows[0][0].value = SourceValue::Empty;
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let revision = if let DesignerResponse::Published(published) = runtime.handle(DesignerRequest::FormulaUpdate {
        authored: None,
        expected_revision: "resident/0".into(),
        target: FieldTarget {
            entity: imported.metadata.sheets[0].rows[0].entity_id.clone(),
            field: imported.metadata.sheets[0].columns[1].field_id.clone(),
        },
        source: "IFERROR(LOOKUP([.column_1],[sheet_2.column_1:column],[sheet_2.column_3:column],42),7)".into(),
    }).unwrap() { published.resulting_revision } else { panic!("formula update publishes") };
    let exported = runtime
        .export_workbook(&revision, &imported.metadata)
        .unwrap();
    let cell = &exported.sheets[0].rows[0][1];
    assert_eq!(cell.value, SourceValue::Number { value: 7.0 });
    let formula = cell.formula.as_deref().unwrap();
    assert!(formula.starts_with("IFERROR(IFNA(INDEX("), "{formula}");
    assert!(formula.contains("IF(ISBLANK(A2),1/0,A2)"), "{formula}");
    let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
    let findings: Vec<_> = source
        .ledger
        .iter()
        .filter(|finding| finding.code == "unsupported_formula_kept_value")
        .collect();
    assert!(findings.is_empty(), "{findings:?}");
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert_eq!(reopened.sheets[0].rows[0][1].formula, cell.formula);
    assert_eq!(reopened.sheets[0].rows[0][1].value, cell.value);
}

#[test]
fn date_and_boolean_lookup_keys_stay_unescaped() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    for (kind, value) in [
        (
            ImportFieldType::Date,
            SourceValue::Date {
                value: "2026-01-01".into(),
            },
        ),
        (
            ImportFieldType::Boolean,
            SourceValue::Boolean { value: true },
        ),
    ] {
        let (mut source, mut selection) = lookup_workbook([
            Some("=INDEX(Products!C2:C4,MATCH(A2,Products!A2:A4,0))"),
            None,
            None,
        ]);
        selection.column_types[0][0] = kind;
        selection.column_types[1][0] = kind;
        for sheet in &mut source.sheets {
            for row in &mut sheet.rows {
                row[0].value = value.clone();
            }
        }
        let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let exported = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(
            exported.sheets[0].rows[0][1].formula.as_deref(),
            Some(
                "INDEX('Products'!$C$2:$C$4,MATCH(IF(ISBLANK(A2),1/0,A2),'Products'!$A$2:$A$4,0))"
            )
        );
        assert_eq!(
            exported.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 10.0 }
        );
        let source = import_xlsx(&export_xlsx(&exported).unwrap()).unwrap();
        let findings: Vec<_> = source
            .ledger
            .iter()
            .filter(|finding| finding.code == "unsupported_formula_kept_value")
            .collect();
        assert!(findings.is_empty(), "{findings:?}");
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let reopened = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        assert_eq!(
            reopened.sheets[0].rows[0][1].value,
            SourceValue::Number { value: 10.0 }
        );
    }
}

#[test]
fn lookup_export_omits_the_blank_guard_for_a_key_already_proved_present() {
    let (source, selection) = lookup_workbook([None, None, None]);
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let DesignerResponse::Published(published) = runtime.handle(DesignerRequest::FormulaUpdate {
        authored: None,
        expected_revision: "resident/0".into(),
        target: FieldTarget {
            entity: imported.metadata.sheets[0].rows[0].entity_id.clone(),
            field: imported.metadata.sheets[0].columns[1].field_id.clone(),
        },
        source: "IF(ISBLANK([.column_1]),0,LOOKUP([.column_1],[sheet_2.column_1:column],[sheet_2.column_3:column]))".into(),
    }).unwrap() else { panic!("formula update publishes") };
    let exported = runtime
        .export_workbook(&published.resulting_revision, &imported.metadata)
        .unwrap();
    let formula = exported.sheets[0].rows[0][1].formula.as_deref().unwrap();
    assert!(formula.starts_with("IF(ISBLANK(A2),0,INDEX("), "{formula}");
    assert!(
        formula.contains("SUBSTITUTE(SUBSTITUTE(SUBSTITUTE(A2,"),
        "{formula}"
    );
    assert!(!formula.contains("1/0"), "{formula}");
}

#[test]
fn lookup_binding_refusals_keep_cached_values_for_the_selected_column_types() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};
    let (mut source, mut selection) = lookup_workbook([
        Some("=XLOOKUP(A2+0,Products!A2:A4,Products!C2:C4,0)"),
        None,
        None,
    ]);
    // Excel coerces numeric Text in arithmetic; Tachiko requires Number operands.
    for row in &mut source.sheets[0].rows {
        row[0].value = SourceValue::Text { value: "1".into() };
    }
    for row in &mut source.sheets[1].rows {
        row[0].value = SourceValue::Number { value: 1.0 };
    }
    selection.column_types[1][0] = ImportFieldType::Number;
    let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let finding = imported
        .ledger
        .iter()
        .find(|finding| finding.code == "unsupported_formula_kept_value")
        .unwrap();
    assert!(
        finding.message.contains("lookup key, columns or fallback"),
        "{finding:?}"
    );
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    assert!(
        exported.sheets[0].rows[0][1].formula.is_none(),
        "{:?}",
        exported.sheets[0].rows[0][1]
    );
    assert_eq!(
        exported.sheets[0].rows[0][1].value,
        SourceValue::Number { value: 99.0 }
    );
}

#[test]
fn finite_exact_lookup_round_trips_live_through_xlsx() {
    use tachiko_designer_runtime::interop_adapter::{export_xlsx, import_xlsx};

    let vlookup = "VLOOKUP(A2,Products!A2:C3,3,FALSE)";
    let (source, selection) = lookup_workbook([
        Some(vlookup),
        Some("=XLOOKUP(A3,Products!A2:A3,Products!C2:C3,0)"),
        Some("=INDEX(Products!C2:C3,MATCH(A4,Products!A2:A3,0))"),
    ]);
    let source = import_xlsx(&export_xlsx(&source).unwrap()).unwrap();
    let cached = &source.sheets[0].rows[0][1];
    assert_eq!(cached.formula.as_deref(), Some(vlookup));
    assert_eq!(cached.value, SourceValue::Number { value: 99.0 });
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let workbook = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    let bytes = export_xlsx(&workbook).unwrap();
    let xml = lookup_sheet_xml(&bytes);
    assert!(xml.contains("$C$2:$C$3,MATCH("), "{xml}");
    assert!(xml.contains("$A$2:$A$3,0))</f><v>10</v>"), "{xml}");
    let source = import_xlsx(&bytes).unwrap();
    let (runtime, reopened) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let reopened = runtime
        .export_workbook("resident/0", &reopened.metadata)
        .unwrap();
    for (index, value) in [10.0, 20.0, 10.0].into_iter().enumerate() {
        let before = &workbook.sheets[0].rows[index][1];
        let after = &reopened.sheets[0].rows[index][1];
        assert!(before.formula.is_some());
        assert_eq!(before.value, SourceValue::Number { value });
        assert_eq!(after.formula, before.formula);
        assert_eq!(after.value, SourceValue::Number { value });
    }
}
