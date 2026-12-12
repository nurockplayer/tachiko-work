use crate::{
    CalculationProjection, DesignerRequest, DesignerResponse, DesignerRuntime, ScalarEditInput,
    ScalarKind, StoredValueProjection, TableView, blank_workbook, open_portable_ro_working_size,
    open_project_working_size,
};

fn blank() -> DesignerRuntime {
    blank_workbook::candidate("00000000-0000-4000-8000-000000000899")
        .unwrap()
        .0
}

fn write(runtime: &mut DesignerRuntime, row: usize, column: usize, text: &str) {
    let revision = runtime.current_revision().to_owned();
    let response = runtime
        .handle(DesignerRequest::WriteCellAt {
            expected_revision: revision.clone(),
            collection: "sheet".into(),
            row,
            column,
            input: ScalarEditInput::Auto {
                input: text.into(),
                date_order: None,
            },
        })
        .unwrap();
    let DesignerResponse::Published(publication) = response else {
        panic!("published expected")
    };
    assert_eq!(publication.base_revision, revision);
    assert_ne!(publication.resulting_revision, revision);
}

fn window(runtime: &mut DesignerRuntime) -> crate::TableWindowProjection {
    let revision = runtime.current_revision().to_owned();
    runtime
        .query_table_window(&revision, "sheet", &TableView::default(), 0, 10, true)
        .unwrap()
}

fn filled() -> DesignerRuntime {
    let mut runtime = blank();
    for (row, column, input) in [
        (1, 1, "Item"),
        (1, 2, "Price"),
        (2, 1, "Tea"),
        (2, 2, "120"),
    ] {
        write(&mut runtime, row, column, input);
    }
    runtime
}

fn paste(
    runtime: &mut DesignerRuntime,
    row: usize,
    column: usize,
    rows: &[Vec<&str>],
) -> crate::PublicationProjection {
    let expected_revision = runtime.current_revision().to_owned();
    let DesignerResponse::Published(publication) = runtime
        .handle(DesignerRequest::PasteCellsAt {
            expected_revision,
            collection: "sheet".into(),
            row,
            column,
            rows: rows
                .iter()
                .map(|row| row.iter().map(|text| (*text).into()).collect())
                .collect(),
        })
        .unwrap()
    else {
        panic!("published expected")
    };
    publication
}

#[test]
fn positional_block_paste_into_blank_a1_is_one_revision_and_one_undo() {
    let mut runtime = blank();
    let before = runtime.session.document().clone();
    let publication = paste(
        &mut runtime,
        1,
        1,
        &[vec!["Item", "Price"], vec!["00123", "$12.50"]],
    );
    assert_eq!(publication.base_revision, "resident/0");
    assert_eq!(publication.resulting_revision, "resident/1");
    assert_eq!(runtime.undo.len(), 1);
    let after = runtime.session.document().clone();
    let table = window(&mut runtime);
    assert_eq!(table.total_rows, 2);
    assert_eq!(table.columns.len(), 2);
    assert_eq!(table.columns[0].display_name, "Column A");
    let spec = &runtime.collection_specs["sheet"];
    assert_eq!(
        after.entities[&spec.entities[1]].fields[&spec.columns[0].id],
        crate::Value::Text("00123".into())
    );
    assert_eq!(
        after.entities[&spec.entities[1]].fields[&spec.columns[1].id],
        crate::Value::Number(12.5.try_into().unwrap())
    );
    let presentation = runtime.presentation.clone();
    runtime.history_edit("resident/1", false).unwrap();
    assert_eq!(runtime.session.document(), &before);
    assert!(runtime.presentation.cells.is_empty());
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, true).unwrap();
    assert_eq!(runtime.session.document(), &after);
    assert_eq!(runtime.presentation, presentation);
}

#[test]
fn positional_block_paste_overwrites_and_extends_both_axes_or_skips_to_distant_rows() {
    for (row, column) in [(1, 1), (40, 3)] {
        let mut runtime = blank();
        write(&mut runtime, 1, 1, "original");
        let before = runtime.session.document().clone();
        let first_field = runtime.collection_specs["sheet"].columns[0].id.clone();
        let first_entity = runtime.collection_specs["sheet"].entities[0].clone();
        let publication = paste(
            &mut runtime,
            row,
            column,
            &[vec!["10", "20"], vec!["30", "40"]],
        );
        assert_eq!(publication.base_revision, "resident/1");
        assert_eq!(publication.resulting_revision, "resident/2");
        assert_eq!(runtime.undo.len(), 2);
        let spec = &runtime.collection_specs["sheet"];
        assert_eq!(spec.entities.len(), row + 1);
        assert_eq!(spec.columns.len(), column + 1);
        assert_eq!(spec.entities[0], first_entity);
        assert_eq!(spec.columns[0].id, first_field);
        for (r, c, number) in [(0, 0, 10.0), (0, 1, 20.0), (1, 0, 30.0), (1, 1, 40.0)] {
            assert_eq!(
                runtime.session.document().entities[&spec.entities[row - 1 + r]].fields
                    [&spec.columns[column - 1 + c].id],
                crate::Value::Number(number.try_into().unwrap())
            );
        }
        if row > 1 {
            assert_eq!(
                runtime.session.document().entities[&first_entity].fields[&first_field],
                crate::Value::Text("original".into())
            );
            for id in &spec.entities[1..row - 1] {
                assert!(runtime.session.document().entities[id].fields.is_empty());
            }
        }
        let after = runtime.session.document().clone();
        runtime.history_edit("resident/2", false).unwrap();
        assert_eq!(runtime.session.document(), &before);
        let revision = runtime.current_revision().to_owned();
        runtime.history_edit(&revision, true).unwrap();
        assert_eq!(runtime.session.document(), &after);
    }
}

#[test]
fn positional_block_paste_refuses_shape_capacity_stale_and_bad_last_cell_atomically() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "original");
    for (row, column, expected, rows) in [
        (10_000, 1, "resident/1", vec![vec!["1"], vec!["2"]]),
        (1, 32, "resident/1", vec![vec!["1", "2"]]),
        (
            1,
            1,
            "resident/1",
            vec![vec!["1", "$2.00"], vec!["3", "=X99"]],
        ),
        (1, 1, "resident/1", vec![vec!["1"], vec!["2", "3"]]),
        (0, 1, "resident/1", vec![vec!["1"]]),
        (1, 1, "resident/0", vec![vec!["1"]]),
    ] {
        let before = runtime.session.document().clone();
        let presentation = runtime.presentation.clone();
        let serial = runtime.row_serial;
        let error = runtime
            .handle(DesignerRequest::PasteCellsAt {
                expected_revision: expected.into(),
                collection: "sheet".into(),
                row,
                column,
                rows: rows
                    .iter()
                    .map(|r| r.iter().map(|text| (*text).into()).collect())
                    .collect(),
            })
            .unwrap_err();
        if row == 10_000 || column == 32 {
            assert_eq!(error.generic_failure().0, "capacity_exceeded");
        }
        assert_eq!(runtime.current_revision(), "resident/1");
        assert_eq!(runtime.session.document(), &before);
        assert_eq!(runtime.presentation, presentation);
        assert_eq!(runtime.row_serial, serial);
        assert_eq!(runtime.undo.len(), 1);
        assert!(runtime.redo.is_empty());
    }
}

#[test]
fn delete_then_expand_preserves_surviving_names_and_generates_unique_labels() {
    for (count, deleted, row, column, names) in [
        (2, 0, 1, 2, vec!["Column B", "Column B (2)"]),
        (2, 1, 1, 2, vec!["Column A", "Column B"]),
        (
            3,
            0,
            40,
            6,
            vec![
                "Column B",
                "Column C",
                "Column C (2)",
                "Column D",
                "Column E",
                "Column F",
            ],
        ),
        (
            3,
            1,
            40,
            6,
            vec![
                "Column A",
                "Column C",
                "Column C (2)",
                "Column D",
                "Column E",
                "Column F",
            ],
        ),
        (
            3,
            2,
            40,
            6,
            vec![
                "Column A", "Column B", "Column C", "Column D", "Column E", "Column F",
            ],
        ),
    ] {
        let mut runtime = blank();
        write(&mut runtime, 1, count, "survivor");
        let before = window(&mut runtime);
        runtime
            .remove_column(&before.revision, "sheet", &before.columns[deleted].id)
            .unwrap();
        let retained = window(&mut runtime).columns;
        write(&mut runtime, row, column, "919");
        let after = window(&mut runtime);
        assert_eq!(&after.columns[..retained.len()], retained.as_slice());
        assert_eq!(
            after
                .columns
                .iter()
                .map(|c| c.display_name.as_str())
                .collect::<Vec<_>>(),
            names
        );
        assert_eq!(after.total_rows, row);
        let written = &runtime.session.document().entities
            [&runtime.collection_specs["sheet"].entities[row - 1]];
        assert_eq!(
            written.fields[after.columns[column - 1].id.as_str()],
            crate::Value::Number(919.0.try_into().unwrap())
        );
    }
}

#[test]
fn blank_workbook_clear_unallocated_cells_is_no_change_and_write_still_undoes() {
    let mut runtime = blank();
    let blank_document = runtime.session.document().clone();
    let revision = runtime.current_revision().to_owned();
    let error = runtime
        .handle(DesignerRequest::WriteCellAt {
            expected_revision: revision.clone(),
            collection: "sheet".into(),
            row: 1,
            column: 1,
            input: ScalarEditInput::Clear,
        })
        .unwrap_err();
    assert_eq!(error.generic_failure().0, "no_change");
    assert_eq!(runtime.session.document(), &blank_document);
    assert_eq!(runtime.current_revision(), revision);
    assert!(runtime.undo.is_empty());
    assert!(runtime.redo.is_empty());
    let table = window(&mut runtime);
    assert_eq!(table.total_rows, 0);
    assert_eq!(table.rows.len(), 0);
    assert_eq!(table.columns.len(), 0);

    write(&mut runtime, 1, 1, "Tea");
    let written = runtime.session.document().clone();
    let revision = runtime.current_revision().to_owned();
    for (row, column) in [(1, 2), (2, 1), (2, 2)] {
        runtime
            .write_cell_at(&revision, "sheet", row, column, &ScalarEditInput::Clear)
            .unwrap_err();
        assert_eq!(error.generic_failure().0, "no_change");
        assert_eq!(runtime.session.document(), &written);
        assert_eq!(runtime.current_revision(), revision);
        assert_eq!(runtime.undo.len(), 1);
    }
    runtime.history_edit(&revision, false).unwrap();
    assert_eq!(runtime.session.document(), &blank_document);
    assert_eq!(window(&mut runtime).columns.len(), 0);
    assert_eq!(window(&mut runtime).rows.len(), 0);
}

#[test]
fn required_number_clear_unallocated_cell_does_not_create_a_record() {
    let mut runtime = DesignerRuntime::new_working_size_table(
        "00000000-0000-4000-8000-000000000899",
        "Numbers",
        &[crate::NewTableColumnInput {
            name: "Amount".into(),
            field_type: "number".into(),
            required: true,
        }],
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let document = runtime.session.document().clone();
    let revision = runtime.current_revision().to_owned();
    let error = runtime
        .write_cell_at(&revision, &collection, 1, 1, &ScalarEditInput::Clear)
        .unwrap_err();
    assert_eq!(error.generic_failure().0, "no_change");
    assert_eq!(runtime.session.document(), &document);
    assert!(runtime.session.document().entities.is_empty());
    assert_eq!(runtime.current_revision(), revision);
    assert!(runtime.undo.is_empty());
    assert!(runtime.redo.is_empty());

    runtime
        .write_cell_at(
            &revision,
            &collection,
            1,
            1,
            &ScalarEditInput::Number { input: "7".into() },
        )
        .unwrap();
    let revision = runtime.current_revision().to_owned();
    let table = runtime
        .query_table_window(&revision, &collection, &TableView::default(), 0, 10, true)
        .unwrap();
    assert_eq!(table.total_rows, 1);
    assert_eq!(
        table.rows[0].fields[0].stored,
        Some(StoredValueProjection::Number { value: 7.0 })
    );
    assert_eq!(runtime.undo.len(), 1);
    runtime.history_edit(&revision, false).unwrap();
    assert_eq!(runtime.session.document(), &document);
}

#[test]
fn blank_workbook_first_adjacent_writes_are_tagged_headerless_and_undo_exactly() {
    let mut runtime = blank();
    let opened = runtime.opened_window().unwrap();
    assert!(opened.window.collection.headerless);
    assert_eq!(opened.window.collection.data_start_row, 1);
    assert_eq!(opened.window.columns, []);
    assert_eq!(opened.window.rows, []);
    let mut states = vec![runtime.session.document().clone()];
    for (row, column, input) in [
        (1, 1, "Item"),
        (1, 2, "Price"),
        (2, 1, "Tea"),
        (2, 2, "120"),
    ] {
        write(&mut runtime, row, column, input);
        states.push(runtime.session.document().clone());
    }
    let table = window(&mut runtime);
    assert_eq!(
        table
            .columns
            .iter()
            .map(|column| column.display_name.as_str())
            .collect::<Vec<_>>(),
        ["Column A", "Column B"]
    );
    assert!(
        table
            .columns
            .iter()
            .all(|column| column.field_type == "auto")
    );
    assert_eq!(
        table.rows[0].fields[0].stored,
        Some(StoredValueProjection::Text {
            value: "Item".into()
        })
    );
    assert_eq!(
        table.rows[0].fields[1].stored,
        Some(StoredValueProjection::Text {
            value: "Price".into()
        })
    );
    assert_eq!(
        table.rows[1].fields[0].stored,
        Some(StoredValueProjection::Text {
            value: "Tea".into()
        })
    );
    assert_eq!(
        table.rows[1].fields[1].stored,
        Some(StoredValueProjection::Number { value: 120.0 })
    );
    assert!(
        table
            .rows
            .iter()
            .flat_map(|row| &row.fields)
            .all(|field| field.editable_scalar == Some(ScalarKind::Auto))
    );
    assert_eq!(runtime.undo.len(), 4);
    for state in states[..4].iter().rev() {
        let revision = runtime.current_revision().to_owned();
        runtime.history_edit(&revision, false).unwrap();
        assert_eq!(runtime.session.document(), state);
    }
    for state in &states[1..] {
        let revision = runtime.current_revision().to_owned();
        runtime.history_edit(&revision, true).unwrap();
        assert_eq!(runtime.session.document(), state);
    }
    assert_eq!(window(&mut runtime).rows, table.rows);
}

#[test]
fn deleted_reference_formula_can_be_resubmitted_after_row_removal() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "2");
    let first_row = window(&mut runtime).rows[0].id.clone();
    let first_key = runtime.session.document().entities[first_row.as_str()]
        .key
        .clone();
    write(&mut runtime, 2, 1, &format!("=[{first_key}.column_1]+1"));
    let revision = runtime.current_revision().to_owned();
    runtime
        .remove_table_rows(&revision, "sheet", &[first_row])
        .unwrap();
    let table = window(&mut runtime);
    let field = &table.rows[0].fields[0];
    let source = &field.formula.as_ref().unwrap().source;
    assert_eq!(source, "(#REF! + 1)");
    assert_eq!(field.display.as_deref(), Some("#REF!"));

    write(&mut runtime, 1, 1, &format!("={source}+2"));
    let table = window(&mut runtime);
    let field = &table.rows[0].fields[0];
    assert_eq!(field.formula.as_ref().unwrap().source, "((#REF! + 1) + 2)");
    assert_eq!(
        field.calculated,
        Some(CalculationProjection::Failure {
            code: "reference".into(),
            message: "#REF!".into(),
        })
    );
}

#[test]
fn blank_workbook_positional_append_stays_below_surviving_row_after_reopen() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "Deleted");
    write(&mut runtime, 2, 1, "Survivor");
    let first_row = window(&mut runtime).rows[0].id.clone();
    let revision = runtime.current_revision().to_owned();
    runtime
        .remove_table_rows(&revision, "sheet", &[first_row])
        .unwrap();
    let bytes = runtime
        .export_project_v3(runtime.current_revision())
        .unwrap()
        .bytes;
    let mut reopened = None;
    open_project_working_size(
        &mut reopened,
        &bytes,
        "00000000-0000-4000-8000-000000000900",
    )
    .unwrap();
    let mut runtime = reopened.unwrap();
    write(&mut runtime, 2, 1, "Appended");
    let table = window(&mut runtime);
    assert_eq!(table.total_rows, 2);
    assert_eq!(
        table
            .rows
            .iter()
            .map(|row| row.fields[0].stored.clone())
            .collect::<Vec<_>>(),
        vec![
            Some(StoredValueProjection::Text {
                value: "Survivor".into()
            }),
            Some(StoredValueProjection::Text {
                value: "Appended".into()
            }),
        ]
    );
}

#[test]
fn blank_workbook_v3_and_portable_reopen_preserve_schema_labels_and_cells() {
    for mut runtime in [blank(), filled()] {
        let table = window(&mut runtime);
        let document = runtime.session.document().clone();
        let revision = runtime.current_revision().to_owned();
        let v3 = runtime.export_project_v3(&revision).unwrap();
        let portable = runtime.export_portable_ro(&revision).unwrap();
        for (portable, bytes) in [(false, v3.bytes), (true, portable.bytes)] {
            let mut reopened = None;
            let occurrence = "00000000-0000-4000-8000-000000000900";
            if portable {
                open_portable_ro_working_size(&mut reopened, &bytes, occurrence).unwrap();
            } else {
                open_project_working_size(&mut reopened, &bytes, occurrence).unwrap();
            }
            let mut reopened = reopened.unwrap();
            assert_eq!(reopened.session.document(), &document);
            let after = window(&mut reopened);
            assert_eq!(after.collection, table.collection);
            assert_eq!(after.columns, table.columns);
            assert_eq!(after.rows, table.rows);
        }
    }
}

#[test]
fn blank_workbook_formulas_publish_tagged_values_and_errors_after_reopen() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "=1+1");
    assert_eq!(
        window(&mut runtime).rows[0].fields[0]
            .calculated
            .as_ref()
            .unwrap()
            .number(),
        Some(2.0)
    );
    runtime.history_edit("resident/1", false).unwrap();
    assert_eq!(window(&mut runtime).rows, []);
    paste(
        &mut runtime,
        1,
        1,
        &[vec![
            "00123",
            "2026-11-20",
            "TRUE",
            "tea",
            "",
            "=[.column_1]+[.column_5]",
            "=[.column_2]+1",
            "=[.column_3]",
            "=[.column_4]",
            "=[.column_4]+1",
            "=[.column_10]+(1/0)",
            "=1/0",
            "=YEAR([.column_12])",
        ]],
    );
    let table = window(&mut runtime);
    let field_at = |column: usize| {
        table.rows[0]
            .fields
            .iter()
            .find(|field| field.target.field == table.columns[column].id)
            .unwrap()
    };
    for (position, expected) in [
        (5, StoredValueProjection::Number { value: 123.0 }),
        (
            6,
            StoredValueProjection::Date {
                value: "2026-11-21".parse().unwrap(),
            },
        ),
        (7, StoredValueProjection::Boolean { value: true }),
        (
            8,
            StoredValueProjection::Text {
                value: "tea".into(),
            },
        ),
    ] {
        let calculated = &field_at(position).calculated;
        let Some(CalculationProjection::Value {
            result: Some(actual),
            ..
        }) = calculated
        else {
            panic!(
                "column {} expected {expected:?}, got {calculated:?}",
                position + 1
            );
        };
        assert_eq!(actual, &expected, "column {}", position + 1);
    }
    for position in [9, 10] {
        let field = field_at(position);
        assert_eq!(field.display.as_deref(), Some("#VALUE!"));
        assert_eq!(
            field.calculated,
            Some(CalculationProjection::Failure {
                code: "value".into(),
                message: "#VALUE!".into(),
            })
        );
    }
    assert_eq!(field_at(12).display.as_deref(), Some("#DIV/0!"));
    let revision = runtime.current_revision().to_owned();
    for (portable, bytes) in [
        (false, runtime.export_project_v3(&revision).unwrap().bytes),
        (true, runtime.export_portable_ro(&revision).unwrap().bytes),
    ] {
        let mut reopened = None;
        let occurrence = "00000000-0000-4000-8000-000000000900";
        if portable {
            open_portable_ro_working_size(&mut reopened, &bytes, occurrence).unwrap();
        } else {
            open_project_working_size(&mut reopened, &bytes, occurrence).unwrap();
        }
        assert_eq!(window(&mut reopened.unwrap()).rows, table.rows);
    }
}

fn assert_live_formula(field: &crate::FieldProjection, expected: f64) {
    assert!(field.formula.is_some());
    assert_eq!(
        field
            .calculated
            .as_ref()
            .and_then(CalculationProjection::number),
        Some(expected)
    );
}

#[test]
fn blank_a1_formula_write_undoes_the_cell_and_its_allocation() {
    let mut runtime = blank();
    let before = runtime.session.document().clone();
    write(&mut runtime, 1, 1, "=1+2");
    assert_live_formula(&window(&mut runtime).rows[0].fields[0], 3.0);
    assert_eq!(runtime.current_revision(), "resident/1");
    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: "resident/1".into(),
        })
        .unwrap();
    assert_eq!(runtime.session.document(), &before);
    assert!(runtime.undo.is_empty());
}

fn grid_field(
    table: &crate::TableWindowProjection,
    row: usize,
    column: usize,
) -> &crate::FieldProjection {
    table.rows[row - 1]
        .fields
        .iter()
        .find(|field| field.target.field == table.columns[column - 1].id)
        .unwrap()
}

fn copy_fixture() -> DesignerRuntime {
    let mut runtime = blank();
    paste(
        &mut runtime,
        1,
        1,
        &[vec!["2", "3", ""], vec!["5", "7", "=A2*2"]],
    );
    runtime
}

fn copy_at(
    runtime: &mut DesignerRuntime,
    row: usize,
    column: usize,
) -> Result<DesignerResponse, crate::DesignerError> {
    let table = window(runtime);
    let request = serde_json::from_str(&format!(
        r#"{{"type":"copy_formula_at","expected_revision":{},"collection":"sheet",
        "source":{},"row":{row},"column":{column},"fixed_references":[],
        "relative_rows":true,"relative_columns":true}}"#,
        serde_json::to_string(runtime.current_revision()).unwrap(),
        serde_json::to_string(&grid_field(&table, 2, 3).target).unwrap(),
    ))
    .expect("positional copy request is supported");
    runtime.handle(request)
}

#[test]
fn copy_formula_at_keeps_text_references_into_auto_destinations() {
    let mut runtime = blank();
    paste(
        &mut runtime,
        1,
        1,
        &[vec!["North", "", ""], vec!["South", "", "=A1"]],
    );
    // C2 =A1 copied to the unallocated C3 reads the Text cell A2, as typing =A2 would.
    copy_at(&mut runtime, 3, 3).expect("an Auto destination accepts a shifted Text reference");
}

#[test]
fn copy_formula_into_allocated_auto_keeps_shifted_text_reference() {
    let mut runtime = blank();
    paste(
        &mut runtime,
        1,
        1,
        &[
            vec!["North", ""],
            vec!["South", "=A1"],
            vec!["allocated", ""],
        ],
    );
    copy_formula_down(&mut runtime, 2, 2);
    let table = window(&mut runtime);
    let destination = grid_field(&table, 3, 2);
    assert!(destination.formula.is_some());
    assert!(matches!(
        &destination.calculated,
        Some(CalculationProjection::Value {
            result: Some(StoredValueProjection::Text { value }),
            ..
        }) if value == "South"
    ));
}

#[test]
fn copy_formula_into_allocated_auto_keeps_cross_sheet_reference() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "10");
    let inputs = runtime
        .duplicate_collection(
            "resident/1",
            "sheet",
            "Inputs",
            &std::collections::BTreeMap::new(),
            None,
        )
        .unwrap();
    let inputs = runtime.query_table(&inputs.collection.key).unwrap();
    write(&mut runtime, 2, 2, "previous");
    let table = window(&mut runtime);
    let target = crate::FieldRef::new(table.rows[0].id.clone(), table.columns[1].id.clone());
    let expression = crate::translate_a1::bound_grid_expression(
        runtime.session.document(),
        (&table.collection.id, &target),
        &crate::A1GeometryInput {
            header_row: 0,
            rows: table.rows.into_iter().map(|row| row.id).collect(),
            columns: table.columns.into_iter().map(|column| column.id).collect(),
            sheets: [(
                "Inputs".into(),
                crate::A1SheetGeometry {
                    collection_id: inputs.collection.id,
                    header_row: 0,
                    rows: inputs.rows.into_iter().map(|row| row.id).collect(),
                    columns: inputs.columns.into_iter().map(|column| column.id).collect(),
                },
            )]
            .into(),
        },
        "Inputs!$A$1*2",
    )
    .unwrap();
    let revision = runtime.current_revision().to_owned();
    runtime
        .publish_commands(
            &revision,
            &[crate::SemanticCommand::formula_restore(target, expression)],
        )
        .unwrap();
    copy_formula_down(&mut runtime, 1, 2);
    assert_live_formula(grid_field(&window(&mut runtime), 2, 2), 20.0);
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, false).unwrap();
    assert_eq!(
        grid_field(&window(&mut runtime), 2, 2).stored,
        Some(StoredValueProjection::Text {
            value: "previous".into()
        })
    );
}

#[test]
fn copy_formula_into_allocated_auto_keeps_lookup() {
    let mut runtime = blank();
    paste(&mut runtime, 1, 1, &[vec!["10", "100"], vec!["20", "200"]]);
    write(&mut runtime, 1, 3, "=XLOOKUP(20,A1:A2,B1:B2)");
    copy_formula_down(&mut runtime, 1, 3);
    assert_live_formula(grid_field(&window(&mut runtime), 2, 3), 200.0);
}

#[test]
fn copy_formula_into_allocated_auto_undo_restores_authored_lookup() {
    let mut runtime = blank();
    let lookup = "=XLOOKUP(20,A1:A2,B1:B2)";
    paste(&mut runtime, 1, 1, &[vec!["10", "100"], vec!["20", "200"]]);
    write(&mut runtime, 1, 3, "=1+2");
    write(&mut runtime, 2, 3, lookup);
    let table = window(&mut runtime);
    let destination = grid_field(&table, 2, 3);
    let render = crate::RenderA1FormulaInput {
        expected_revision: String::new(),
        collection_id: table.collection.id.clone(),
        row_entity_id: destination.target.entity.clone(),
        target_field_id: destination.target.field.clone(),
        geometry: crate::A1GeometryInput {
            header_row: 0,
            rows: table.rows.into_iter().map(|row| row.id).collect(),
            columns: table.columns.into_iter().map(|column| column.id).collect(),
            sheets: std::collections::BTreeMap::new(),
        },
    };
    let assert_destination = |runtime: &mut DesignerRuntime, formula, value| {
        let rendered = runtime
            .render_a1_formula(&crate::RenderA1FormulaInput {
                expected_revision: runtime.current_revision().into(),
                ..render.clone()
            })
            .unwrap();
        assert_eq!(format!("={}", rendered.source), formula);
        assert_live_formula(grid_field(&window(runtime), 2, 3), value);
    };
    assert_destination(&mut runtime, lookup, 200.0);
    copy_formula_down(&mut runtime, 1, 3);
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, false).unwrap();
    assert_destination(&mut runtime, lookup, 200.0);
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, true).unwrap();
    assert_destination(&mut runtime, "=1+2", 3.0);
}

fn copy_formula_down(runtime: &mut DesignerRuntime, row: usize, column: usize) {
    let table = window(runtime);
    runtime
        .handle(DesignerRequest::CopyFormula {
            expected_revision: runtime.current_revision().into(),
            source: grid_field(&table, row, column).target.clone(),
            destinations: vec![crate::FieldTarget {
                entity: table.rows[row].id.clone(),
                field: table.columns[column - 1].id.clone(),
            }],
            fixed_references: vec![],
            relative_rows: true,
            relative_columns: false,
        })
        .unwrap();
}

#[test]
fn copy_formula_at_refuses_the_same_nonnumeric_reference_as_copy_formula() {
    let mut runtime = DesignerRuntime::new_working_size_table(
        "00000000-0000-4000-8000-000000000899",
        "Copy",
        &[
            ("A", "number"),
            ("B", "text"),
            ("C", "number"),
            ("D", "number"),
        ]
        .map(|(name, field_type)| crate::NewTableColumnInput {
            name: name.into(),
            field_type: field_type.into(),
            required: false,
        }),
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let revision = runtime.current_revision().to_owned();
    runtime
        .paste_cells_at(
            &revision,
            &collection,
            1,
            1,
            &[vec!["2".into(), "text".into()], vec!["1".into(), "".into()]],
        )
        .unwrap();
    let revision = runtime.current_revision().to_owned();
    let spec = runtime.collection_spec(&collection).unwrap();
    let target = |column: usize| crate::FieldTarget {
        entity: spec.entities[1].to_string(),
        field: spec.columns[column].id.to_string(),
    };
    let source = target(2);
    let destination = target(3);
    let dependency = crate::FieldRef::new(spec.entities[0].clone(), spec.columns[0].id.clone());
    let publication = runtime
        .publish_commands(
            &revision,
            &[crate::SemanticCommand::formula_restore(
                source.as_field_ref(),
                crate::Expression::Reference(dependency),
            )],
        )
        .unwrap();
    let expected = runtime
        .copy_formula(
            &publication.resulting_revision,
            &source,
            &[destination],
            &[],
            false,
            true,
        )
        .unwrap_err();
    assert!(
        matches!(&expected, crate::DesignerError::InvalidTrackerOperation { message }
        if message == "formula copy requires declared, supported references")
    );

    let actual = runtime
        .copy_formula_at(
            &publication.resulting_revision,
            &crate::PositionalFormulaCopy {
                collection,
                source,
                row: 3,
                column: 4,
                fixed_references: vec![],
                relative_rows: false,
                relative_columns: true,
            },
        )
        .unwrap_err();
    assert!(matches!(
        actual,
        crate::DesignerError::InvalidTrackerOperation { .. }
    ));
    assert_eq!(actual.to_string(), expected.to_string());
}

#[test]
fn positional_formula_copy_allocates_and_undoes_one_step() {
    for (row, column, input_row, input_column) in [(3, 3, 3, 1), (2, 4, 2, 2), (3, 4, 3, 2)] {
        let mut runtime = copy_fixture();
        let before = runtime.session.document().clone();
        let DesignerResponse::Published(publication) = copy_at(&mut runtime, row, column).unwrap()
        else {
            panic!("published expected")
        };
        assert_eq!(publication.base_revision, "resident/1");
        assert_eq!(publication.resulting_revision, "resident/2");
        let table = window(&mut runtime);
        assert!(grid_field(&table, row, column).formula.is_some());
        if row == 2 {
            assert_live_formula(grid_field(&table, row, column), 14.0);
        }
        runtime
            .handle(DesignerRequest::Undo {
                expected_revision: publication.resulting_revision,
            })
            .unwrap();
        assert_eq!(runtime.session.document(), &before);

        copy_at(&mut runtime, row, column).unwrap();
        write(&mut runtime, input_row, input_column, "9");
        assert_live_formula(grid_field(&window(&mut runtime), row, column), 18.0);
    }
}

#[test]
fn positional_formula_copy_survives_native_and_xlsx_reopen() {
    let mut runtime = copy_fixture();
    copy_at(&mut runtime, 3, 3).unwrap();
    copy_at(&mut runtime, 2, 4).unwrap();
    write(&mut runtime, 3, 1, "9");
    let revision = runtime.current_revision();
    let occurrence = "00000000-0000-4000-8000-000000000983";
    let native = runtime.export_project_v3(revision).unwrap();
    let mut native_reopened = None;
    open_project_working_size(&mut native_reopened, &native.bytes, occurrence).unwrap();
    let (_, xlsx) = crate::native_tables_export::encode_native_tables_spreadsheet(
        &runtime, revision, "sheet", false,
    )
    .unwrap();
    let (source, _) = crate::interop_adapter::import_xlsx_profile(
        &xlsx,
        &crate::interop_adapter::ImportOptions {
            header: false,
            ..crate::interop_adapter::ImportOptions::default()
        },
        true,
    )
    .unwrap();
    let selection = crate::ImportSelection {
        column_types: vec![vec![crate::ImportFieldType::Auto; 4]],
        extra_columns: vec![vec![]],
    };
    let (xlsx_reopened, imported) =
        crate::import_workbook_working_size(&source, &selection, occurrence).unwrap();
    for (mut reopened, collection) in [
        (native_reopened.unwrap(), "sheet"),
        (
            xlsx_reopened,
            imported.metadata.sheets[0].schema_id.as_str(),
        ),
    ] {
        let revision = reopened.current_revision().to_owned();
        let table = reopened
            .query_table_window(&revision, collection, &TableView::default(), 0, 10, true)
            .unwrap();
        assert_live_formula(grid_field(&table, 3, 3), 18.0);
        assert_live_formula(grid_field(&table, 2, 4), 14.0);
    }
}

#[test]
fn positional_formula_copy_refuses_off_sheet_references_without_allocating() {
    let mut runtime = copy_fixture();
    let before = runtime.session.document().clone();
    let error = copy_at(&mut runtime, 3, 2).unwrap_err();
    assert!(
        matches!(error, crate::DesignerError::InvalidTrackerOperation { message }
        if message.contains("outside the collection"))
    );
    assert_eq!(runtime.current_revision(), "resident/1");
    assert_eq!(runtime.session.document(), &before);
}

#[test]
fn blank_a1_formula_writes_into_unallocated_c3_and_renders() {
    let mut runtime = blank();
    write(&mut runtime, 2, 2, "5");
    write(&mut runtime, 3, 3, "=B2*2");
    assert_live_formula(grid_field(&window(&mut runtime), 3, 3), 10.0);
    write(&mut runtime, 2, 2, "7");
    let table = window(&mut runtime);
    let cell = grid_field(&table, 3, 3);
    assert_live_formula(cell, 14.0);
    let DesignerResponse::A1Translation(rendered) = runtime
        .handle(DesignerRequest::RenderA1Formula {
            input: crate::RenderA1FormulaInput {
                expected_revision: runtime.current_revision().into(),
                collection_id: table.collection.id.clone(),
                row_entity_id: cell.target.entity.clone(),
                target_field_id: cell.target.field.clone(),
                geometry: crate::A1GeometryInput {
                    header_row: 0,
                    rows: table.rows.into_iter().map(|row| row.id).collect(),
                    columns: table.columns.into_iter().map(|column| column.id).collect(),
                    sheets: std::collections::BTreeMap::new(),
                },
            },
        })
        .unwrap()
    else {
        panic!("expected rendered A1 formula")
    };
    assert_eq!(format!("={}", rendered.source), "=B2*2");
}

#[test]
fn blank_a1_formula_typed_reedit_restores_previous_formula_on_undo() {
    let mut runtime = blank();
    paste(&mut runtime, 1, 1, &[vec!["10"]]);
    write(&mut runtime, 1, 2, "=A1*2");
    assert_live_formula(grid_field(&window(&mut runtime), 1, 2), 20.0);
    write(&mut runtime, 1, 2, "=A1*3");
    assert_b1_formula(&mut runtime, "=A1*3", 30.0);
    undo_typed_formula(&mut runtime);
    assert_b1_formula(&mut runtime, "=A1*2", 20.0);
}

#[test]
fn blank_a1_formula_typed_spelling_only_edit_undo_restores_original_text() {
    let mut runtime = blank();
    paste(&mut runtime, 1, 1, &[vec!["10"]]);
    write(&mut runtime, 1, 2, "=A1*2");
    assert_b1_formula(&mut runtime, "=A1*2", 20.0);
    write(&mut runtime, 1, 2, "=A1 * 2");
    assert_b1_formula(&mut runtime, "=A1 * 2", 20.0);
    undo_typed_formula(&mut runtime);
    assert_b1_formula(&mut runtime, "=A1*2", 20.0);
}

fn assert_b1_formula(runtime: &mut DesignerRuntime, source: &str, result: f64) {
    let table = window(runtime);
    let cell = grid_field(&table, 1, 2);
    assert_live_formula(cell, result);
    let target = crate::FieldRef::new(cell.target.entity.as_str(), cell.target.field.as_str());
    assert_eq!(
        runtime.session.document().authored_formula(&target),
        source.strip_prefix('=')
    );
    let rendered = runtime
        .render_a1_formula(&crate::RenderA1FormulaInput {
            expected_revision: runtime.current_revision().into(),
            collection_id: table.collection.id.clone(),
            row_entity_id: cell.target.entity.clone(),
            target_field_id: cell.target.field.clone(),
            geometry: crate::A1GeometryInput {
                header_row: 0,
                rows: table.rows.into_iter().map(|row| row.id).collect(),
                columns: table.columns.into_iter().map(|column| column.id).collect(),
                sheets: std::collections::BTreeMap::new(),
            },
        })
        .unwrap();
    assert_eq!(format!("={}", rendered.source), source);
}

#[test]
fn blank_a1_formula_typed_over_value_restores_previous_value_on_undo() {
    let mut runtime = blank();
    paste(&mut runtime, 1, 1, &[vec!["10"]]);
    write(&mut runtime, 2, 2, "5");
    let before = grid_field(&window(&mut runtime), 2, 2).clone();
    write(&mut runtime, 2, 2, "=A1+1");
    assert_live_formula(grid_field(&window(&mut runtime), 2, 2), 11.0);
    undo_typed_formula(&mut runtime);
    assert_eq!(grid_field(&window(&mut runtime), 2, 2), &before);
}

fn undo_typed_formula(runtime: &mut DesignerRuntime) {
    runtime
        .handle(DesignerRequest::Undo {
            expected_revision: runtime.current_revision().into(),
        })
        .unwrap();
}

#[test]
fn blank_a1_formula_typed_into_occupied_cell_reports_same_refusal_as_empty() {
    for input in ["=X99*2", "=INDIRECT(\"A1\")"] {
        let mut runtime = blank();
        write(&mut runtime, 1, 3, "7");
        let type_formula = |runtime: &mut DesignerRuntime| {
            let revision = runtime.current_revision().to_owned();
            let error = runtime
                .handle(DesignerRequest::WriteCellAt {
                    expected_revision: revision.clone(),
                    collection: "sheet".into(),
                    row: 1,
                    column: 2,
                    input: ScalarEditInput::Auto {
                        input: input.into(),
                        date_order: None,
                    },
                })
                .unwrap_err();
            assert_eq!(runtime.current_revision(), revision);
            let failure = error.failure_projection(&revision);
            (failure.code, failure.span)
        };
        let empty = type_formula(&mut runtime);
        assert!(
            empty.1.is_some_and(|span| span.start < span.end),
            "{empty:?}"
        );
        write(&mut runtime, 1, 2, "5");
        assert_eq!(type_formula(&mut runtime), empty, "{input}");
    }
}

#[test]
fn blank_a1_formula_paste_survives_native_and_xlsx_reopen() {
    let mut runtime = blank();
    paste(
        &mut runtime,
        1,
        1,
        &[
            vec!["=1+2", "", ""],
            vec!["", "5", ""],
            vec!["", "", "=B2*2"],
        ],
    );
    let table = window(&mut runtime);
    assert_live_formula(grid_field(&table, 1, 1), 3.0);
    assert_live_formula(grid_field(&table, 3, 3), 10.0);
    let revision = runtime.current_revision();
    assert_eq!(revision, "resident/1");
    let occurrence = "00000000-0000-4000-8000-000000000900";
    let native = runtime.export_project_v3(revision).unwrap();
    let mut native_reopened = None;
    open_project_working_size(&mut native_reopened, &native.bytes, occurrence).unwrap();
    let (_, xlsx) = crate::native_tables_export::encode_native_tables_spreadsheet(
        &runtime, revision, "sheet", false,
    )
    .unwrap();
    let (source, _) = crate::interop_adapter::import_xlsx_profile(
        &xlsx,
        &crate::interop_adapter::ImportOptions {
            header: false,
            ..crate::interop_adapter::ImportOptions::default()
        },
        true,
    )
    .unwrap();
    assert!(!source.sheets[0].has_header);
    let selection = crate::ImportSelection {
        column_types: vec![vec![crate::ImportFieldType::Auto; 3]],
        extra_columns: vec![vec![]],
    };
    let (xlsx_reopened, imported) =
        crate::import_workbook_working_size(&source, &selection, occurrence).unwrap();
    for (mut reopened, collection) in [
        (native_reopened.unwrap(), "sheet"),
        (
            xlsx_reopened,
            imported.metadata.sheets[0].schema_id.as_str(),
        ),
    ] {
        let revision = reopened.current_revision().to_owned();
        let table = reopened
            .query_table_window(&revision, collection, &TableView::default(), 0, 10, true)
            .unwrap();
        assert_live_formula(grid_field(&table, 1, 1), 3.0);
        assert_live_formula(grid_field(&table, 3, 3), 10.0);
    }
}

#[test]
fn blank_a1_formula_refusal_leaves_the_workbook_unchanged() {
    let mut runtime = blank();
    let before = runtime.session.document().clone();
    let error = runtime
        .handle(DesignerRequest::PasteCellsAt {
            expected_revision: "resident/0".into(),
            collection: "sheet".into(),
            row: 1,
            column: 1,
            rows: vec![vec!["7".into(), "=X99*2".into()]],
        })
        .unwrap_err();
    assert!(
        matches!(
            error,
            crate::DesignerError::A1Translation {
                code: crate::A1RefusalCode::OutOfBounds,
                ..
            }
        ),
        "{error:?}"
    );
    assert_eq!(runtime.current_revision(), "resident/0");
    assert_eq!(runtime.session.document(), &before);
    assert!(runtime.undo.is_empty());
}

#[test]
fn blank_workbook_zero_stale_and_malformed_formula_writes_refuse_without_publication() {
    let mut runtime = filled();
    write(&mut runtime, 3, 1, "Coffee");
    let before = runtime.session.document().clone();
    let revision = runtime.current_revision().to_owned();
    let history = runtime.undo.len();
    for (row, column, input) in [(0, 1, "1"), (1, 0, "1"), (4, 3, "=1+")] {
        runtime
            .write_cell_at(
                &revision,
                "sheet",
                row,
                column,
                &ScalarEditInput::Auto {
                    input: input.into(),
                    date_order: None,
                },
            )
            .unwrap_err();
        assert_eq!(runtime.session.document(), &before);
        assert_eq!(runtime.current_revision(), revision);
        assert_eq!(runtime.undo.len(), history);
    }
    assert!(
        runtime
            .write_cell_at(
                "resident/0",
                "sheet",
                1,
                1,
                &ScalarEditInput::Auto {
                    input: "stale".into(),
                    date_order: None
                }
            )
            .is_err()
    );
    assert_eq!(runtime.session.document(), &before);
}

#[test]
fn blank_workbook_generated_columns_and_rows_are_one_atomic_formatted_input() {
    let mut runtime = blank();
    write(&mut runtime, 1, 1, "$1,200.00");
    let presentation = runtime.presentation.clone();
    assert_eq!(
        window(&mut runtime).rows[0].fields[0].display.as_deref(),
        Some("$1,200.00")
    );
    runtime.history_edit("resident/1", false).unwrap();
    assert_eq!(window(&mut runtime).columns, []);
    assert_eq!(runtime.presentation.cells.len(), 0);
    runtime.history_edit("resident/2", true).unwrap();
    assert_eq!(runtime.presentation, presentation);
    write(&mut runtime, 2, 2, "00123");
    assert_eq!(
        window(&mut runtime).rows[1].fields[0].stored,
        Some(StoredValueProjection::Text {
            value: "00123".into()
        })
    );
    // Generated labels continue past Z within the existing 32-field profile.
    for column in 3..=27 {
        write(&mut runtime, 1, column, "x");
    }
    assert_eq!(window(&mut runtime).columns[26].display_name, "Column AA");
}

#[test]
fn blank_workbook_written_cells_and_headerless_state_survive_delta_and_merge() {
    use tachiko_workspace_engine::{
        CanonicalDirectFact, WorkspaceMergeOutcomeV2, canonical_delta, merge_documents_v2,
    };
    let base = blank().session.document().clone();
    let written = filled().session.document().clone();
    let delta = canonical_delta("tachiko.semantic-delta/v2", &base, &written).unwrap();
    assert!(
        delta
            .facts()
            .iter()
            .any(|fact| matches!(fact, CanonicalDirectFact::EntityCreated { .. }))
    );
    let mut other = base.clone();
    other.title = "Renamed workbook".into();
    let WorkspaceMergeOutcomeV2::Merged(merged) =
        merge_documents_v2("tachiko.semantic-conflict/v2", &base, &written, &other).unwrap()
    else {
        panic!("independent writes and title must merge")
    };
    assert_eq!(merged.document.schemas, written.schemas);
    assert_eq!(merged.document.entities, written.entities);
    assert_eq!(merged.document.title, other.title);
    assert!(
        merged
            .document
            .schemas
            .values()
            .all(|schema| schema.headerless)
    );
}

fn distant() -> DesignerRuntime {
    let mut runtime = filled();
    write(&mut runtime, 3, 1, "Coffee");
    write(&mut runtime, 40, 6, "923");
    runtime
}

#[test]
fn distant_write_creates_sparse_rows_and_generated_columns() {
    let mut runtime = distant();
    let revision = runtime.current_revision().to_owned();
    let table = runtime
        .query_table_window(&revision, "sheet", &TableView::default(), 0, 40, true)
        .unwrap();
    assert_eq!(table.total_rows, 40);
    assert_eq!(table.columns.len(), 6);
    for (column, letter) in table.columns.iter().zip('A'..='F') {
        assert_eq!(column.display_name, format!("Column {letter}"));
        assert_eq!(column.field_type, "auto");
    }
    assert_eq!(table.rows[39].position, Some(40));
    assert_eq!(
        table.rows[39]
            .fields
            .iter()
            .find(|field| field.target.field == table.columns[5].id)
            .unwrap()
            .stored,
        Some(StoredValueProjection::Number { value: 923.0 })
    );
    let column_ids = table
        .columns
        .iter()
        .map(|column| column.id.clone())
        .collect::<Vec<_>>();
    assert!(
        table.rows[3..39]
            .iter()
            .all(|row| row.fields.is_empty() && row.blank_fields == column_ids)
    );
    assert!(table.rows[..3].iter().all(|row| {
        column_ids[2..]
            .iter()
            .all(|id| row.blank_fields.contains(id))
    }));
    assert_eq!(
        runtime
            .session
            .document()
            .entities
            .values()
            .map(|entity| entity.fields.len())
            .sum::<usize>(),
        6
    );
}

#[test]
fn distant_write_undo_redo_restores_the_entire_structural_edit() {
    let mut runtime = filled();
    let before = runtime.session.document().clone();
    let presentation = runtime.presentation.clone();
    let history = runtime.undo.len();
    write(&mut runtime, 40, 6, "$923.00");
    let after = runtime.session.document().clone();
    let after_presentation = runtime.presentation.clone();
    assert_eq!(runtime.undo.len(), history + 1);
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, false).unwrap();
    assert_eq!(runtime.session.document(), &before);
    assert_eq!(runtime.presentation, presentation);
    let revision = runtime.current_revision().to_owned();
    runtime.history_edit(&revision, true).unwrap();
    assert_eq!(runtime.session.document(), &after);
    assert_eq!(runtime.presentation, after_presentation);
}

#[test]
fn distant_write_v3_and_portable_reopen_preserve_positions() {
    let mut runtime = distant();
    let document = runtime.session.document().clone();
    let revision = runtime.current_revision().to_owned();
    let before = runtime
        .query_table_window(&revision, "sheet", &TableView::default(), 0, 40, true)
        .unwrap();
    let v3 = runtime.export_project_v3(&revision).unwrap();
    let portable = runtime.export_portable_ro(&revision).unwrap();
    for (portable, bytes) in [(false, v3.bytes), (true, portable.bytes)] {
        let mut reopened = None;
        let occurrence = "00000000-0000-4000-8000-000000000923";
        if portable {
            open_portable_ro_working_size(&mut reopened, &bytes, occurrence).unwrap();
        } else {
            open_project_working_size(&mut reopened, &bytes, occurrence).unwrap();
        }
        let mut reopened = reopened.unwrap();
        assert_eq!(reopened.session.document(), &document);
        let revision = reopened.current_revision().to_owned();
        let after = reopened
            .query_table_window(&revision, "sheet", &TableView::default(), 0, 40, true)
            .unwrap();
        assert_eq!(after.rows, before.rows);
        assert_eq!(after.columns, before.columns);
    }
}

#[test]
fn distant_write_capacity_refusals_are_typed_and_atomic() {
    let mut runtime = filled();
    let before = runtime.session.document().clone();
    let presentation = runtime.presentation.clone();
    let revision = runtime.current_revision().to_owned();
    let history = runtime.undo.len();
    let serial = runtime.row_serial;
    for (row, column, limit, maximum, attempted) in [
        (10_001, 6, crate::CapacityLimit::TableRows, 10_000, 10_001),
        (40, 33, crate::CapacityLimit::TableFields, 32, 33),
        (
            usize::MAX,
            1,
            crate::CapacityLimit::TableRows,
            10_000,
            usize::MAX,
        ),
    ] {
        let error = runtime
            .write_cell_at(
                &revision,
                "sheet",
                row,
                column,
                &ScalarEditInput::Auto {
                    input: "923".into(),
                    date_order: None,
                },
            )
            .unwrap_err();
        let crate::DesignerError::CapacityExceeded(capacity) = error else {
            panic!("typed capacity refusal expected")
        };
        assert_eq!(
            (capacity.limit, capacity.maximum, capacity.attempted),
            (limit, maximum, attempted)
        );
        assert_eq!(capacity.collection.as_deref(), Some("sheet"));
        assert_eq!(runtime.session.document(), &before);
        assert_eq!(runtime.presentation, presentation);
        assert_eq!(runtime.current_revision(), revision);
        assert_eq!(runtime.undo.len(), history);
        assert!(runtime.redo.is_empty());
        assert_eq!(runtime.row_serial, serial);
    }
    write(&mut runtime, 10_000, 32, "923");
    let revision = runtime.current_revision().to_owned();
    let edge = runtime
        .query_table_window(&revision, "sheet", &TableView::default(), 9_999, 1, true)
        .unwrap();
    assert_eq!(edge.total_rows, 10_000);
    assert_eq!(edge.columns[31].display_name, "Column AF");
    assert_eq!(edge.rows[0].position, Some(10_000));
    assert_eq!(
        edge.rows[0]
            .fields
            .iter()
            .find(|field| field.target.field == edge.columns[31].id)
            .unwrap()
            .stored,
        Some(StoredValueProjection::Number { value: 923.0 })
    );
}

#[test]
fn distant_write_preserves_declared_type_admission_and_adjacent_writes() {
    let mut runtime = DesignerRuntime::new_working_size_table(
        "00000000-0000-4000-8000-000000000923",
        "Numbers",
        &[crate::NewTableColumnInput {
            name: "Amount".into(),
            field_type: "number".into(),
            required: true,
        }],
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let revision = runtime.current_revision().to_owned();
    let before = runtime.session.document().clone();
    assert!(
        runtime
            .write_cell_at(
                &revision,
                &collection,
                40,
                1,
                &ScalarEditInput::Number {
                    input: "invalid".into()
                }
            )
            .is_err()
    );
    assert_eq!(runtime.session.document(), &before);
    assert_eq!(runtime.current_revision(), revision);
    for row in [1, 2, 40] {
        let revision = runtime.current_revision().to_owned();
        runtime
            .write_cell_at(
                &revision,
                &collection,
                row,
                1,
                &ScalarEditInput::Number { input: "7".into() },
            )
            .unwrap();
    }
    let revision = runtime.current_revision().to_owned();
    let table = runtime
        .query_table_window(&revision, &collection, &TableView::default(), 0, 40, true)
        .unwrap();
    assert_eq!(table.columns[0].field_type, "number");
    assert_eq!(
        table.rows[39].fields[0].stored,
        Some(StoredValueProjection::Number { value: 7.0 })
    );
    assert!(
        table.rows[2..39]
            .iter()
            .all(|row| row.fields[0].stored == Some(StoredValueProjection::Number { value: 0.0 }))
    );
}
