use super::{
    DesignerError, DesignerRequest, DesignerResponse, DesignerRuntime, FieldTarget,
    NewTableColumnInput, RowInitializer, ScalarEditInput, open_project,
};
use tachiko_workspace_engine::{
    NumberFormat, NumberFormatError, NumberFormatKind, TimeFormatPattern,
};

const OCCURRENCE: &str = "00000000-0000-4000-8000-000000000583";

pub(super) fn time_format(pattern: TimeFormatPattern) -> NumberFormat {
    NumberFormat {
        decimals: 0,
        kind: NumberFormatKind::Time { pattern },
        thousands_separator: false,
    }
}

#[test]
fn time_formats_control_scalar_entry_at_column_and_cell_levels() {
    let (mut runtime, collection, field) = fixture();
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row((None, 1), &revision, &collection, &[])
        .unwrap();
    let target = FieldTarget {
        entity: runtime.query_table(&collection).unwrap().rows[0].id.clone(),
        field: field.clone(),
    };
    let edit = |runtime: &mut DesignerRuntime, input: &str| {
        runtime.handle(DesignerRequest::EditScalar {
            expected_revision: runtime.current_revision().into(),
            target: target.clone(),
            input: ScalarEditInput::Number {
                input: input.into(),
            },
        })
    };
    assert!(matches!(
        edit(&mut runtime, "9:00"),
        Err(DesignerError::InvalidNumberInput { .. })
    ));
    set(
        &mut runtime,
        &collection,
        &field,
        Some(time_format(TimeFormatPattern::PaddedClockMinutes)),
    )
    .unwrap();
    edit(&mut runtime, "9:00").unwrap();
    assert_time_cell(&mut runtime, &collection, 0.375, "09:00");
    runtime
        .handle(DesignerRequest::SetCellStyle {
            expected_revision: runtime.current_revision().into(),
            collection: collection.clone(),
            entities: vec![target.entity.clone()],
            fields: vec![field.clone()],
            changes: vec![super::CellStyleChange::NumberFormat {
                format: time_format(TimeFormatPattern::ElapsedSeconds),
            }],
        })
        .unwrap();
    edit(&mut runtime, "40:15:30").unwrap();
    assert_time_cell(&mut runtime, &collection, 144_930.0 / 86400.0, "40:15:30");
    edit(&mut runtime, "9:00:30").unwrap();
    assert_time_cell(&mut runtime, &collection, 32430.0 / 86400.0, "9:00:30");
}

fn assert_time_cell(runtime: &mut DesignerRuntime, collection: &str, value: f64, display: &str) {
    let revision = runtime.current_revision().to_owned();
    let window = runtime
        .query_table_window(
            &revision,
            collection,
            &super::TableView::default(),
            0,
            1,
            true,
        )
        .unwrap();
    assert_eq!(
        window.rows[0].fields[0].stored,
        Some(super::StoredValueProjection::Number { value })
    );
    assert_eq!(window.rows[0].fields[0].display.as_deref(), Some(display));
}

fn auto_time_table() -> (DesignerRuntime, String, FieldTarget) {
    let mut runtime = DesignerRuntime::new_table(
        OCCURRENCE,
        "Shifts",
        &[NewTableColumnInput {
            name: "Time".into(),
            field_type: "auto".into(),
            required: false,
        }],
    )
    .unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row((None, 1), &revision, &collection, &[])
        .unwrap();
    let table = runtime.query_table(&collection).unwrap();
    let target = FieldTarget {
        field: table.columns[0].id.clone(),
        entity: table.rows[0].id.clone(),
    };
    (runtime, collection, target)
}

fn auto_time(input: &str) -> ScalarEditInput {
    ScalarEditInput::Auto {
        input: input.into(),
        date_order: None,
    }
}

fn set_time_cell(
    runtime: &mut DesignerRuntime,
    collection: &str,
    target: &FieldTarget,
    format: NumberFormat,
) -> Result<DesignerResponse, DesignerError> {
    runtime.handle(DesignerRequest::SetCellStyle {
        expected_revision: runtime.current_revision().into(),
        collection: collection.into(),
        entities: vec![target.entity.clone()],
        fields: vec![target.field.clone()],
        changes: vec![super::CellStyleChange::NumberFormat { format }],
    })
}

#[test]
fn time_format_entry_into_auto_stores_a_number() {
    let (mut runtime, collection, target) = auto_time_table();
    set(
        &mut runtime,
        &collection,
        &target.field,
        Some(time_format(TimeFormatPattern::PaddedClockMinutes)),
    )
    .unwrap();
    runtime
        .handle(DesignerRequest::EditScalar {
            expected_revision: runtime.current_revision().into(),
            target,
            input: auto_time("9:00"),
        })
        .unwrap();
    assert_time_cell(&mut runtime, &collection, 0.375, "09:00");
}

#[test]
fn time_format_positional_paste_and_write_resolve_cell_over_column() {
    let (mut runtime, collection, target) = auto_time_table();
    set(
        &mut runtime,
        &collection,
        &target.field,
        Some(time_format(TimeFormatPattern::PaddedClockMinutes)),
    )
    .unwrap();
    for has_override in [false, true] {
        if has_override {
            set_time_cell(
                &mut runtime,
                &collection,
                &target,
                time_format(TimeFormatPattern::ElapsedSeconds),
            )
            .unwrap();
        }
        let (paste, paste_value, paste_display, write, write_value, write_display) = if has_override
        {
            ("30:00", 1.25, "30:00:00", "36:00", 1.5, "36:00:00")
        } else {
            ("9:00", 0.375, "09:00", "12:00", 0.5, "12:00")
        };
        runtime
            .handle(DesignerRequest::PasteCellsAt {
                expected_revision: runtime.current_revision().into(),
                collection: collection.clone(),
                row: 1,
                column: 1,
                rows: vec![vec![paste.into()]],
            })
            .unwrap();
        assert_time_cell(&mut runtime, &collection, paste_value, paste_display);
        runtime
            .handle(DesignerRequest::WriteCellAt {
                expected_revision: runtime.current_revision().into(),
                collection: collection.clone(),
                row: 1,
                column: 1,
                input: auto_time(write),
            })
            .unwrap();
        assert_time_cell(&mut runtime, &collection, write_value, write_display);
    }
}

#[test]
fn time_format_options_are_refused_at_both_layers() {
    let (mut runtime, collection, target) = auto_time_table();
    let revision = runtime.current_revision().to_owned();
    for (decimals, thousands_separator) in [(1, false), (0, true)] {
        let invalid = NumberFormat {
            decimals,
            thousands_separator,
            ..time_format(TimeFormatPattern::ElapsedMinutes)
        };
        for result in [
            set(
                &mut runtime,
                &collection,
                &target.field,
                Some(invalid.clone()),
            ),
            set_time_cell(&mut runtime, &collection, &target, invalid),
        ] {
            assert!(matches!(
                result,
                Err(DesignerError::InvalidNumberFormat {
                    source: NumberFormatError::InvalidTimeOptions,
                })
            ));
        }
        assert_eq!(runtime.current_revision(), revision);
    }
}

#[test]
fn time_formats_keep_a1_arithmetic_numeric() {
    let columns = ["Label", "Start", "End", "Result"].map(|name| NewTableColumnInput {
        name: name.into(),
        field_type: "number".into(),
        required: false,
    });
    let mut runtime = DesignerRuntime::new_table(OCCURRENCE, "Shifts", &columns).unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let spec = runtime.query_table(&collection).unwrap();
    let ids = spec
        .columns
        .into_iter()
        .map(|column| column.id)
        .collect::<Vec<_>>();
    let inputs: Vec<_> = ids[1..3]
        .iter()
        .zip(["9:00", "17:30"])
        .map(|(field, input)| {
            set(
                &mut runtime,
                &collection,
                field,
                Some(time_format(TimeFormatPattern::PaddedClockMinutes)),
            )
            .unwrap();
            RowInitializer {
                field: field.clone(),
                input: ScalarEditInput::Number {
                    input: input.into(),
                },
            }
        })
        .collect();
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row((None, 1), &revision, &collection, &inputs)
        .unwrap();
    let row = runtime.query_table(&collection).unwrap().rows[0].id.clone();
    for (text, expected) in [("C2-B2", 8.5 / 24.0), ("(C2-B2)*24", 8.5)] {
        assert_numeric_formula(&mut runtime, &collection, &ids, &row, (text, expected));
    }
}

fn assert_numeric_formula(
    runtime: &mut DesignerRuntime,
    collection: &str,
    columns: &[String],
    row: &str,
    (text, expected): (&str, f64),
) {
    let revision = runtime.current_revision().to_owned();
    let target = FieldTarget {
        entity: row.into(),
        field: columns[3].clone(),
    };
    let table = runtime.query_table(collection).unwrap();
    let translation = runtime
        .translate_a1_formula(&super::TranslateA1FormulaInput {
            expected_revision: revision.clone(),
            collection_id: table.collection.id,
            row_entity_id: row.into(),
            target_field_id: target.field.clone(),
            text: text.into(),
            geometry: super::A1GeometryInput {
                header_row: 1,
                rows: vec![row.into()],
                columns: columns.to_vec(),
                sheets: std::collections::BTreeMap::new(),
            },
        })
        .unwrap();
    runtime
        .update_formula(&revision, &target, &translation.source)
        .unwrap();
    let table = runtime.query_table(collection).unwrap();
    let result = table.rows[0]
        .fields
        .iter()
        .find(|field| field.target == target)
        .unwrap();
    let calculated = result
        .calculated
        .as_ref()
        .and_then(super::CalculationProjection::number)
        .unwrap();
    assert!(
        (calculated - expected).abs() < 1e-12,
        "{text} yielded {calculated}"
    );
}

#[test]
fn time_formats_refuse_unknown_wire_patterns() {
    let (runtime, collection, field) = fixture();
    let mut request = serde_json::to_value(DesignerRequest::SetColumnNumberFormat {
        expected_revision: runtime.current_revision().into(),
        collection,
        field,
        number_format: Some(time_format(TimeFormatPattern::PaddedClockMinutes)),
    })
    .unwrap();
    request["number_format"]["kind"]["pattern"] = "mm:ss".into();
    let request = serde_json::to_vec(&request).unwrap();
    let reply = super::process_wire_request(&mut Some(runtime), &request);
    let super::DesignerWireReply::Error { error } = serde_json::from_slice(&reply).unwrap() else {
        panic!("an unknown time pattern must be refused");
    };
    assert_eq!(error.code, "invalid_request");
}

fn format() -> NumberFormat {
    NumberFormat {
        decimals: 2,
        kind: NumberFormatKind::Percent,
        thousands_separator: true,
    }
}

fn fixture() -> (DesignerRuntime, String, String) {
    let columns = [
        NewTableColumnInput {
            name: "Label".into(),
            field_type: "text".into(),
            required: false,
        },
        NewTableColumnInput {
            name: "Amount".into(),
            field_type: "number".into(),
            required: false,
        },
    ];
    let runtime = DesignerRuntime::new_table(OCCURRENCE, "Formats", &columns).unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let field = runtime
        .query_table(&collection)
        .unwrap()
        .columns
        .iter()
        .find(|column| column.field_type == "number")
        .unwrap()
        .id
        .clone();
    (runtime, collection, field)
}

fn set(
    runtime: &mut DesignerRuntime,
    collection: &str,
    field: &str,
    number_format: Option<NumberFormat>,
) -> Result<DesignerResponse, DesignerError> {
    runtime.handle(DesignerRequest::SetColumnNumberFormat {
        expected_revision: runtime.current_revision().into(),
        collection: collection.into(),
        field: field.into(),
        number_format,
    })
}

fn projected(runtime: &DesignerRuntime, collection: &str, field: &str) -> Option<NumberFormat> {
    runtime
        .query_table(collection)
        .unwrap()
        .columns
        .into_iter()
        .find(|column| column.id == field)
        .unwrap()
        .number_format
}

#[test]
fn number_format_set_clear_undo_redo_uses_normal_lifecycle() {
    let (mut runtime, collection, field) = fixture();
    assert_eq!(projected(&runtime, &collection, &field), None);
    let DesignerResponse::Published(publication) =
        set(&mut runtime, &collection, &field, Some(format())).unwrap()
    else {
        panic!("expected publication")
    };
    assert_eq!(publication.schema_fields.len(), 1);
    assert_eq!(projected(&runtime, &collection, &field), Some(format()));
    let expected_revision = runtime.current_revision().into();
    runtime
        .handle(DesignerRequest::Undo { expected_revision })
        .unwrap();
    assert_eq!(projected(&runtime, &collection, &field), None);
    let expected_revision = runtime.current_revision().into();
    runtime
        .handle(DesignerRequest::Redo { expected_revision })
        .unwrap();
    assert_eq!(projected(&runtime, &collection, &field), Some(format()));
    set(&mut runtime, &collection, &field, None).unwrap();
    assert_eq!(projected(&runtime, &collection, &field), None);
    let expected_revision = runtime.current_revision().into();
    runtime
        .handle(DesignerRequest::Undo { expected_revision })
        .unwrap();
    assert_eq!(projected(&runtime, &collection, &field), Some(format()));
}

#[test]
fn number_format_errors_and_stale_revisions_publish_nothing() {
    let (mut runtime, collection, field) = fixture();
    let original = runtime.session.export_snapshot().into_document();
    let revision = runtime.current_revision().to_owned();
    let mut invalid = format();
    invalid.decimals = 11;
    let error = set(&mut runtime, &collection, &field, Some(invalid)).unwrap_err();
    assert!(matches!(
        error,
        DesignerError::InvalidNumberFormat {
            source: NumberFormatError::DecimalsOutOfRange
        }
    ));
    assert_eq!(
        error.failure_projection(&revision).code,
        "invalid_number_format"
    );
    let mut invalid = format();
    invalid.kind = NumberFormatKind::Currency { code: "usd".into() };
    assert!(matches!(
        set(&mut runtime, &collection, &field, Some(invalid)),
        Err(DesignerError::InvalidNumberFormat {
            source: NumberFormatError::InvalidCurrencyCode
        })
    ));
    let text = runtime
        .query_table(&collection)
        .unwrap()
        .columns
        .into_iter()
        .find(|column| column.field_type == "text")
        .unwrap()
        .id;
    assert!(matches!(
        set(&mut runtime, &collection, &text, Some(format())),
        Err(DesignerError::InvalidNumberFormat {
            source: NumberFormatError::NonNumberField
        })
    ));
    assert!(matches!(
        runtime.handle(DesignerRequest::SetColumnNumberFormat {
            expected_revision: "resident/999".into(),
            collection: collection.clone(),
            field: field.clone(),
            number_format: Some(format()),
        }),
        Err(DesignerError::StaleQuery { .. })
    ));
    assert_eq!(runtime.current_revision(), revision);
    assert_eq!(runtime.session.export_snapshot().document(), &original);
}

#[test]
fn number_format_save_reopen_duplicate_and_remove() {
    let (mut runtime, collection, field) = fixture();
    set(&mut runtime, &collection, &field, Some(format())).unwrap();
    let expected = runtime.session.export_snapshot().into_document();
    let revision = runtime.current_revision().to_owned();
    assert!(matches!(
        runtime.export_project(&revision),
        Err(DesignerError::LegacyExportUnsupported { .. })
    ));
    let export = runtime.export_project_v3(&revision).unwrap();
    let mut reopened = None;
    open_project(&mut reopened, &export.bytes, OCCURRENCE).unwrap();
    let reopened = reopened.unwrap();
    assert_eq!(reopened.session.export_snapshot().document(), &expected);
    let copy = runtime
        .duplicate_collection(
            &revision,
            &collection,
            "Copy",
            &std::collections::BTreeMap::new(),
            None,
        )
        .unwrap();
    let copied = runtime
        .query_table(&copy.collection.key)
        .unwrap()
        .columns
        .into_iter()
        .find(|column| column.field_type == "number")
        .unwrap();
    assert_ne!(copied.id, field);
    assert_eq!(copied.number_format, Some(format()));
    let revision = runtime.current_revision().to_owned();
    runtime
        .remove_column(&revision, &collection, &field)
        .unwrap();
    assert_eq!(
        runtime
            .query_table(&collection)
            .unwrap()
            .columns
            .into_iter()
            .filter_map(|column| column.number_format)
            .collect::<Vec<_>>(),
        [] as [NumberFormat; 0]
    );
    let revision = runtime.current_revision().to_owned();
    runtime
        .add_column_with_requiredness(&revision, &collection, "Amount", "text", false, &[])
        .unwrap();
    assert_eq!(
        runtime
            .query_table(&collection)
            .unwrap()
            .columns
            .into_iter()
            .filter_map(|column| column.number_format)
            .collect::<Vec<_>>(),
        [] as [NumberFormat; 0]
    );
}

#[test]
fn number_format_does_not_scale_stored_or_calculated_values() {
    let (mut runtime, collection, field) = fixture();
    let revision = runtime.current_revision().to_owned();
    runtime
        .insert_row(
            (None, 1),
            &revision,
            &collection,
            &[RowInitializer {
                field: field.clone(),
                input: ScalarEditInput::Number {
                    input: "0.125".into(),
                },
            }],
        )
        .unwrap();
    let before = runtime.query_table(&collection).unwrap().rows;
    set(&mut runtime, &collection, &field, Some(format())).unwrap();
    assert_eq!(runtime.query_table(&collection).unwrap().rows, before);
    let revision = runtime.current_revision().to_owned();
    runtime
        .update_formula(
            &revision,
            &FieldTarget {
                entity: before[0].id.clone(),
                field: field.clone(),
            },
            "0.125*2",
        )
        .unwrap();
    let calculated = runtime.query_table(&collection).unwrap().rows;
    set(&mut runtime, &collection, &field, None).unwrap();
    assert_eq!(runtime.query_table(&collection).unwrap().rows, calculated);
}

#[test]
fn changing_date_column_type_clears_format_and_undo_restores_it() {
    use tachiko_workspace_engine::{
        DateFormat, FieldType, resident_session::ResidentWorkspaceSession,
    };
    let columns = [NewTableColumnInput {
        name: "When".into(),
        field_type: "date".into(),
        required: false,
    }];
    let mut runtime = DesignerRuntime::new_table(OCCURRENCE, "Formats", &columns).unwrap();
    let collection = runtime.collection_specs.keys().next().unwrap().clone();
    let field = runtime.query_table(&collection).unwrap().columns[0]
        .id
        .clone();
    let snapshot = runtime.session.export_snapshot();
    let scope = snapshot.document_scope().clone();
    let mut document = snapshot.into_document();
    let definition = document
        .schemas
        .values_mut()
        .find_map(|schema| schema.fields.get_mut(field.as_str()))
        .unwrap();
    definition.date_format = Some(DateFormat::YmdCjk);
    runtime.session = ResidentWorkspaceSession::new(scope, document.clone());
    let expected_revision = runtime.current_revision().into();
    runtime
        .handle(DesignerRequest::ChangeColumnType {
            expected_revision,
            collection,
            field: field.clone(),
            field_type: "text".into(),
        })
        .unwrap();
    let changed = runtime.session.export_snapshot().into_document();
    let definition = changed
        .schemas
        .values()
        .find_map(|schema| schema.fields.get(field.as_str()))
        .unwrap();
    assert_eq!(definition.field_type, FieldType::Text);
    assert_eq!(definition.date_format, None);
    let expected_revision = runtime.current_revision().into();
    runtime
        .handle(DesignerRequest::Undo { expected_revision })
        .unwrap();
    assert_eq!(runtime.session.export_snapshot().document(), &document);
}
