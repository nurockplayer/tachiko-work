//! Issue #617: header detection below a title row and summary-row recognition.
use std::fs;

use tachiko_designer_runtime::interop_adapter::{
    CellStyle, FidelityCategory, ImportOptions, InteropError, SourceCell, SourceColumn,
    SourceLayout, SourceSheet, SourceValue, SourceWorkbook, SummaryAggregate, SummaryCell,
    SummaryRow, export_xlsx, import_csv, import_xlsx_with,
};
use tachiko_designer_runtime::{
    CalculationProjection, CapacityExceeded, CapacityLimit, DesignerError, DesignerRequest,
    DesignerResponse, ImportFieldType, ImportSelection, import_workbook,
};

#[path = "support/invoice_metadata.rs"]
mod invoice_metadata;

const OCCURRENCE: &str = "00000000-0000-4000-8000-000000000000";

fn number(value: f64) -> SourceCell {
    SourceCell {
        value: SourceValue::Number { value },
        formula: None,
        style: CellStyle::default(),
    }
}

fn formula(source: &str) -> SourceCell {
    SourceCell {
        value: SourceValue::Number { value: 0.0 },
        formula: Some(source.into()),
        style: CellStyle::default(),
    }
}

fn calculated(value: &CalculationProjection) -> f64 {
    match value {
        CalculationProjection::Value { value, .. } => *value,
        other => panic!("expected a calculated value, got {other:?}"),
    }
}

fn invoice() -> Vec<u8> {
    fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/excel_samples/invoice.xlsx"
    ))
    .unwrap()
}

fn household() -> Vec<u8> {
    fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/excel_samples/household.xlsx"
    ))
    .unwrap()
}

fn contacts() -> Vec<u8> {
    fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/excel_samples/contacts.xlsx"
    ))
    .unwrap()
}

#[test]
fn invoice_header_below_title_and_total_row_are_recognised() {
    let workbook = import_xlsx_with(&invoice(), &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets.len(), 1);
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.name, "Invoice");
    let columns: Vec<&str> = sheet
        .columns
        .iter()
        .map(|column| column.name.as_str())
        .collect();
    assert_eq!(columns, ["Item", "Qty", "Unit price", "Amount"]);
    assert_eq!(sheet.rows.len(), 5);
    assert_eq!(sheet.layout.rows_above_header, 2);
    assert_eq!(
        sheet.layout.summary_row,
        Some(SummaryRow {
            row: 9,
            cells: vec![SummaryCell {
                column: 3,
                aggregate: SummaryAggregate::Total,
                formula: "SUM(D4:D8)".into(),
            }],
        })
    );
    let blocking: Vec<_> = workbook
        .ledger
        .iter()
        .filter(|finding| finding.blocking)
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
    assert!(workbook.ledger.iter().any(|finding| {
        finding.category == FidelityCategory::LossyOnExport
            && finding.code == "rows_above_header_skipped"
            && finding.location == "Invoice!1:2"
            && !finding.blocking
    }));
    assert!(workbook.ledger.iter().any(|finding| {
        finding.category == FidelityCategory::Converted
            && finding.code == "summary_row_excluded"
            && finding.location == "Invoice!9"
            && !finding.blocking
    }));
    assert!(
        !workbook
            .ledger
            .iter()
            .any(|finding| finding.location == "Invoice!D9")
    );
    assert_eq!(sheet.rows[0][3].formula.as_deref(), Some("B4*C4"));
}

#[test]
fn a_title_block_with_a_date_is_separated_from_the_header() {
    for bytes in [
        include_bytes!("excel_samples/11-見積書.xlsx").as_slice(),
        include_bytes!("excel_samples/12-請求書.xlsx").as_slice(),
    ] {
        let workbook = import_xlsx_with(bytes, &ImportOptions::default()).unwrap();
        let blocking: Vec<_> = workbook
            .ledger
            .iter()
            .filter(|entry| entry.blocking)
            .collect();
        assert!(blocking.is_empty(), "{blocking:?}");
        let sheet = &workbook.sheets[0];
        assert_eq!(sheet.layout.rows_above_header, 3);
        assert_eq!(sheet.columns[0].name, "品目");
        assert_eq!(sheet.rows.len(), 2);
        assert_eq!(
            sheet.layout.summary_row,
            Some(SummaryRow {
                row: 7,
                cells: vec![SummaryCell {
                    column: 4,
                    aggregate: SummaryAggregate::Total,
                    formula: "SUM(E5:E6)".into(),
                }],
            })
        );
    }
}

#[test]
fn invoice_metadata_above_the_separator_is_kept_as_title_material() {
    use invoice_metadata::{invoices, records};

    for (columns, lead, bytes) in invoices() {
        let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
        let sheet = &workbook.sheets[0];
        assert_eq!(sheet.layout.rows_above_header, u32::try_from(lead).unwrap());
        assert_eq!(
            sheet
                .columns
                .iter()
                .map(|column| column.name.as_str())
                .collect::<Vec<_>>(),
            columns
        );
        assert_eq!(sheet.rows, records(columns.len()));
        assert!(workbook.ledger.iter().all(|finding| !finding.blocking));
        assert!(workbook.ledger.iter().any(|finding| {
            finding.category == FidelityCategory::LossyOnExport
                && finding.code == "rows_above_header_skipped"
                && finding.location == format!("Invoice!1:{lead}")
        }));
    }
}

#[test]
fn an_ordinary_date_amount_table_keeps_its_header_and_records() {
    let rows = vec![
        vec![text("Date"), text("Amount")],
        vec![text("2026-12-04"), number(12.0)],
        vec![SourceCell::default(); 2],
        vec![text("2026-12-05"), text("Pending")],
    ];
    let bytes = invoice_metadata::xlsx(2, rows.clone());
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.layout.rows_above_header, 0);
    assert_eq!(sheet.columns[0].name, "Date");
    assert_eq!(sheet.columns[1].name, "Amount");
    assert_eq!(sheet.rows[0], rows[1]);
    assert_eq!(sheet.rows.last().unwrap(), &rows[3]);
    assert!(workbook.ledger.iter().all(|finding| !finding.blocking));
}

#[test]
fn an_unmarked_pair_matching_the_data_type_remains_ambiguous() {
    let pair = vec![text("Customer"), text("Acme")];
    let bytes = invoice_metadata::xlsx(
        2,
        vec![
            vec![text("Invoice title")],
            pair.clone(),
            vec![],
            vec![text("Name"), text("Company")],
            vec![text("Alice"), text("Other Co")],
        ],
    );
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 0);
    assert_eq!(workbook.sheets[0].rows[0], pair);
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "invalid_header" && finding.location == "Invoice!B1" && finding.blocking
    }));
}

#[test]
fn an_unmarked_pair_matching_later_data_remains_ambiguous() {
    let pair = vec![text("Customer"), text("Acme")];
    let mut rows = vec![
        vec![text("Contact intake")],
        pair.clone(),
        vec![],
        vec![text("Name"), text("Company")],
    ];
    rows.extend((1..=7).map(|index| vec![text(&format!("Pending contact {index}"))]));
    rows.push(vec![text("Alice"), text("Other Co")]);
    let bytes = invoice_metadata::xlsx(2, rows);
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 0);
    assert_eq!(workbook.sheets[0].rows[0], pair);
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "invalid_header" && finding.location == "Invoice!B1" && finding.blocking
    }));
}

fn customer_invoice_with_footer() -> Vec<u8> {
    let mut rows = vec![
        vec![text("Invoice title")],
        vec![text("Customer"), text("Acme")],
        vec![],
        vec![text("Item"), text("Qty"), text("Amount")],
    ];
    rows.extend((1..=7).map(|value| vec![text("Paper"), number(1.0), number(f64::from(value))]));
    rows.push(vec![
        SourceCell::default(),
        text("Total"),
        formula("SUM(C5:C11)"),
    ]);
    invoice_metadata::xlsx(3, rows)
}

#[test]
fn customer_invoice_keeps_its_header_and_column_b_total() {
    let workbook =
        import_xlsx_with(&customer_invoice_with_footer(), &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.layout.rows_above_header, 3);
    assert_eq!(sheet.rows.len(), 7);
    assert_eq!(
        sheet.layout.summary_row,
        Some(SummaryRow {
            row: 12,
            cells: vec![SummaryCell {
                column: 2,
                aggregate: SummaryAggregate::Total,
                formula: "SUM(C5:C11)".into(),
            }],
        })
    );
    assert!(workbook.ledger.iter().all(|finding| !finding.blocking));
}

#[test]
fn customer_invoice_row_capacity_precedes_a_late_cached_formula_error() {
    let bytes = mutate(
        &customer_invoice_with_footer(),
        "xl/worksheets/sheet1.xml",
        |xml| {
            let (before, footer) = xml.split_once("<row r=\"12\">").unwrap();
            let (_, after) = footer.split_once("</row>").unwrap();
            format!(
                "{before}<row r=\"8420\"><c r=\"B8420\" t=\"e\"><f>1/0</f><v>#DIV/0!</v></c></row>{after}"
            )
        },
    );
    let error = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap_err();
    assert_eq!(
        error,
        InteropError::Capacity(CapacityExceeded {
            limit: CapacityLimit::TableRows,
            maximum: 8_406,
            attempted: 8_416,
            collection: Some("Invoice".into()),
        })
    );
}

#[test]
fn household_totals_are_summary_rows_not_blockers() {
    let workbook = import_xlsx_with(&household(), &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets.len(), 3);
    for sheet in &workbook.sheets[..2] {
        assert_eq!(sheet.rows.len(), 8, "{}", sheet.name);
        assert_eq!(sheet.layout.rows_above_header, 0, "{}", sheet.name);
        assert_eq!(
            sheet.layout.summary_row,
            Some(SummaryRow {
                row: 10,
                cells: vec![SummaryCell {
                    column: 2,
                    aggregate: SummaryAggregate::Total,
                    formula: "SUM(C2:C9)".into(),
                }],
            }),
            "{}",
            sheet.name
        );
    }
    let summary = &workbook.sheets[2];
    assert_eq!(summary.name, "Summary");
    assert_eq!(summary.rows.len(), 2);
    assert_eq!(summary.layout.rows_above_header, 0);
    assert_eq!(
        summary.layout.summary_row,
        Some(SummaryRow {
            row: 4,
            cells: vec![SummaryCell {
                column: 1,
                aggregate: SummaryAggregate::Average,
                formula: "AVERAGE(B2:B3)".into(),
            }],
        })
    );
    assert!(
        !workbook
            .ledger
            .iter()
            .any(|finding| finding.code == "unsupported_formula_function")
    );
    assert!(!workbook.ledger.iter().any(|finding| finding.blocking));
}

#[test]
fn contacts_sheet_keeps_its_layout_and_live_average() {
    let workbook = import_xlsx_with(&contacts(), &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.rows.len(), 5);
    assert_eq!(sheet.layout, SourceLayout::default());
    assert_eq!(sheet.rows[4][3].formula.as_deref(), Some("AVERAGE(D2:D5)"));
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "unsupported_formula_kept_value"
            && finding.location == "Contacts!A6"
            && !finding.blocking
    }));
    assert!(
        workbook
            .ledger
            .iter()
            .all(|finding| finding.location != "Contacts!D6")
    );
    let blocking: Vec<_> = workbook
        .ledger
        .iter()
        .filter(|finding| finding.blocking)
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
}

#[test]
fn explicit_header_rows_override_detection_and_reject_out_of_range() {
    let bytes = invoice();
    let explicit = ImportOptions {
        header_rows: vec![Some(1)],
        ..ImportOptions::default()
    };
    let workbook = import_xlsx_with(&bytes, &explicit).unwrap();
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 0);
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "invalid_header" && finding.location == "Invoice!B1" && finding.blocking
    }));

    let outside = ImportOptions {
        header_rows: vec![Some(99)],
        ..ImportOptions::default()
    };
    let error = import_xlsx_with(&bytes, &outside).unwrap_err();
    assert!(error.to_string().contains("outside worksheet"), "{error}");

    let extra = ImportOptions {
        header_rows: vec![None, None],
        ..ImportOptions::default()
    };
    let error = import_xlsx_with(&bytes, &extra).unwrap_err();
    assert!(error.to_string().contains("more entries"), "{error}");

    let keep = ImportOptions {
        keep_summary_rows: true,
        ..ImportOptions::default()
    };
    let kept = import_xlsx_with(&household(), &keep).unwrap();
    let jan = &kept.sheets[0];
    assert_eq!(jan.rows.len(), 9);
    assert_eq!(jan.layout.summary_row, None);
    assert_eq!(jan.rows[8][2].formula.as_deref(), Some("SUM(C2:C9)"));
    assert!(
        kept.ledger
            .iter()
            .all(|finding| finding.location != "Jan!C10")
    );

    let csv = ImportOptions {
        header_rows: vec![Some(1)],
        ..ImportOptions::default()
    };
    let error = import_csv(b"a,b\n1,2\n", &csv).unwrap_err();
    assert!(error.to_string().contains("XLSX only"), "{error}");
}

#[test]
fn exported_workbook_keeps_the_header_in_row_one() {
    let source = import_csv(b"Name,Amount\nAda,12\n", &ImportOptions::default()).unwrap();
    let bytes = export_xlsx(&source).unwrap();
    let reimported = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert_eq!(reimported.sheets[0].layout, SourceLayout::default());
    assert!(
        !reimported
            .ledger
            .iter()
            .any(|finding| finding.code == "rows_above_header_skipped")
    );
}

#[test]
fn invoice_formulas_bind_and_export_from_the_imported_columns() {
    let source = import_xlsx_with(&invoice(), &ImportOptions::default()).unwrap();
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
        ]],
        extra_columns: vec![Vec::new()],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let amounts: Vec<f64> = imported
        .opened
        .table
        .rows
        .iter()
        .map(|row| calculated(row.fields[3].calculated.as_ref().unwrap()))
        .collect();
    assert_eq!(amounts, [35.0, 96.0, 24.0, 12.9, 30.0]);
    let exported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[0].rows[0][3].formula.as_deref(),
        Some("(B2*C2)")
    );
    export_xlsx(&exported).expect("the exported invoice is an XLSX workbook");
}

fn amount_sheet(source: &str) -> SourceSheet {
    SourceSheet {
        name: "Data".into(),
        has_header: true,
        columns: ["Code", "Qty", "Price", "Amount"]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: vec![
            vec![number(0.0), number(1.0), number(2.0), formula(source)],
            vec![number(0.0), number(3.0), number(4.0), number(0.0)],
        ],
        layout: SourceLayout::default(),
    }
}

fn other_sheet() -> SourceSheet {
    SourceSheet {
        name: "Other".into(),
        has_header: true,
        columns: vec![SourceColumn {
            name: "Value".into(),
            width: None,
            number_format: None,
        }],
        rows: vec![vec![number(5.0)]],
        layout: SourceLayout::default(),
    }
}

/// The stored Amount formula and its exported text for a formula in Data row 2.
fn imported_amount_formula(source: &str, extra_sheets: Vec<SourceSheet>) -> (String, String) {
    let mut sheets = vec![amount_sheet(source)];
    sheets.extend(extra_sheets);
    let column_types = sheets
        .iter()
        .map(|sheet| vec![ImportFieldType::Number; sheet.columns.len()])
        .collect();
    let extra_columns = sheets.iter().map(|_| Vec::new()).collect();
    let workbook = SourceWorkbook {
        sheets,
        ledger: Vec::new(),
    };
    let selection = ImportSelection {
        column_types,
        extra_columns,
    };
    let (runtime, imported) = import_workbook(&workbook, &selection, OCCURRENCE).unwrap();
    let stored = imported.opened.table.rows[0].fields[3]
        .formula
        .as_ref()
        .expect("the Amount formula is stored")
        .source
        .clone();
    let exported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    let exported = exported.sheets[0].rows[0][3]
        .formula
        .clone()
        .expect("the Amount formula is exported");
    (stored, exported)
}

#[test]
fn imported_same_row_relative_references_stay_same_row() {
    for (source, stored, exported) in [
        ("B2*C2", "([.column_2] * [.column_3])", "(B2*C2)"),
        (
            "$B$2*C2",
            "([sheet_1_row_1.$column_2] * [.column_3])",
            "('Data'!$B$2*C2)",
        ),
        ("Data!B2", "[.column_2]", "B2"),
    ] {
        assert_eq!(
            imported_amount_formula(source, Vec::new()),
            (stored.to_owned(), exported.to_owned()),
            "{source}"
        );
    }
}

#[test]
fn imported_other_row_and_other_sheet_references_stay_fixed() {
    assert_eq!(
        imported_amount_formula("B3", Vec::new()),
        (
            "[sheet_1_row_2.column_2]".to_owned(),
            "'Data'!B$3".to_owned()
        )
    );
    assert_eq!(
        imported_amount_formula("'Other'!A2", vec![other_sheet()]),
        (
            "[sheet_2_row_1.column_1]".to_owned(),
            "'Other'!$A$2".to_owned()
        )
    );
}

#[test]
fn household_summary_cells_bind_column_totals_and_export_as_sum_ranges() {
    let source = import_xlsx_with(&household(), &ImportOptions::default()).unwrap();
    let months = vec![
        ImportFieldType::Date,
        ImportFieldType::Text,
        ImportFieldType::Number,
        ImportFieldType::Boolean,
    ];
    let selection = ImportSelection {
        column_types: vec![
            months.clone(),
            months,
            vec![ImportFieldType::Text, ImportFieldType::Number],
        ],
        extra_columns: vec![Vec::new(), Vec::new(), Vec::new()],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let DesignerResponse::Table(summary) = runtime
        .handle(DesignerRequest::QueryTable {
            collection: "sheet_3".into(),
        })
        .unwrap()
    else {
        panic!("expected the Summary table");
    };
    assert_eq!(summary.rows.len(), 2);
    let spent: Vec<f64> = summary
        .rows
        .iter()
        .map(|row| calculated(row.fields[1].calculated.as_ref().unwrap()))
        .collect();
    assert_eq!(spent, [450.0, 450.0]);
    assert_eq!(
        summary.rows[0].fields[1].formula.as_ref().unwrap().source,
        "[sheet_1.column_3:total]"
    );
    assert_eq!(
        summary.rows[1].fields[1].formula.as_ref().unwrap().source,
        "[sheet_2.column_3:total]"
    );
    let exported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    assert_eq!(
        exported.sheets[2].rows[0][1].formula.as_deref(),
        Some("SUM('Jan'!$C$2:$C$9)")
    );
    assert_eq!(
        exported.sheets[2].rows[1][1].formula.as_deref(),
        Some("SUM('Feb'!$C$2:$C$9)")
    );
    export_xlsx(&exported).expect("the exported household workbook is XLSX");

    // The imported footer makes presentation preflight check reopen before
    // publishing. A column minimum has no exact Excel spelling.
    let summary = &imported.metadata.sheets[2];
    let error = runtime
        .handle(DesignerRequest::FormulaUpdate {
            authored: None,
            expected_revision: imported.opened.bootstrap.revision.clone(),
            target: tachiko_designer_runtime::FieldTarget {
                entity: summary.rows[0].entity_id.clone(),
                field: summary.columns[1].field_id.clone(),
            },
            source: "[sheet_1.column_3:min]".into(),
        })
        .unwrap_err();
    assert!(
        matches!(error, DesignerError::ImportedSpreadsheetExport { finding }
            if finding.message.contains("column minimum and maximum are outside the export mapping"))
    );
    runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .expect("the rejected edit leaves the original workbook exportable");
}

#[test]
fn a_summary_row_reference_outside_its_imported_cells_fails() {
    let source = SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Totals".into(),
            has_header: true,
            columns: ["Amount", "Other"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![
                vec![formula("B4"), number(1.0)],
                vec![number(2.0), number(3.0)],
            ],
            layout: SourceLayout {
                rows_above_header: 0,
                summary_row: Some(SummaryRow {
                    row: 4,
                    cells: vec![SummaryCell {
                        column: 0,
                        aggregate: SummaryAggregate::Total,
                        formula: "SUM(A2:A3)".into(),
                    }],
                }),
                ..SourceLayout::default()
            },
        }],
        ledger: Vec::new(),
    };
    let selection = ImportSelection {
        column_types: vec![vec![ImportFieldType::Number, ImportFieldType::Number]],
        extra_columns: vec![Vec::new()],
    };
    let Err(error) = import_workbook(&source, &selection, OCCURRENCE) else {
        panic!("a summary cell outside the imported cells must fail");
    };
    assert!(
        error
            .to_string()
            .contains("summary row that is not imported"),
        "{error}"
    );
}

#[test]
fn import_options_wire_shape_stays_compact_for_existing_callers() {
    let serialized = serde_json::to_string(&ImportOptions::default()).unwrap();
    assert_eq!(serialized, r#"{"delimiter":",","header":true}"#);
    let parsed: ImportOptions =
        serde_json::from_str(r#"{"delimiter":",","header":true,"header_rows":[3]}"#).unwrap();
    assert_eq!(parsed.header_rows, vec![Some(3)]);
    assert!(!parsed.keep_summary_rows);
}

fn text(value: &str) -> SourceCell {
    SourceCell {
        value: SourceValue::Text {
            value: value.into(),
        },
        formula: None,
        style: CellStyle::default(),
    }
}

fn mutate(bytes: &[u8], name: &str, change: impl FnOnce(String) -> String) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut entries = Vec::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        entries.push((file.name().to_owned(), contents));
    }
    let target = entries.iter_mut().find(|(path, _)| path == name).unwrap();
    target.1 = change(target.1.clone());
    let mut result = Cursor::new(Vec::new());
    {
        let mut writer = ZipWriter::new(&mut result);
        for (path, contents) in entries {
            writer
                .start_file(
                    path,
                    SimpleFileOptions::default()
                        .compression_method(zip::CompressionMethod::Deflated),
                )
                .unwrap();
            writer.write_all(contents.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }
    result.into_inner()
}

#[test]
fn a_tachiko_export_of_the_household_workbook_imports_again() {
    let source = import_xlsx_with(&household(), &ImportOptions::default()).unwrap();
    let months = vec![
        ImportFieldType::Date,
        ImportFieldType::Text,
        ImportFieldType::Number,
        ImportFieldType::Boolean,
    ];
    let selection = ImportSelection {
        column_types: vec![
            months.clone(),
            months,
            vec![ImportFieldType::Text, ImportFieldType::Number],
        ],
        extra_columns: vec![Vec::new(), Vec::new(), Vec::new()],
    };
    let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook(&imported.opened.bootstrap.revision, &imported.metadata)
        .unwrap();
    let bytes = export_xlsx(&exported).unwrap();
    let reimported = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    let blocking: Vec<_> = reimported
        .ledger
        .iter()
        .filter(|finding| finding.blocking)
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
    let (mut runtime, _) = import_workbook(&reimported, &selection, OCCURRENCE).unwrap();
    let DesignerResponse::Table(summary) = runtime
        .handle(DesignerRequest::QueryTable {
            collection: "sheet_3".into(),
        })
        .unwrap()
    else {
        panic!("expected the Summary table");
    };
    assert_eq!(summary.rows.len(), 2);
    let spent: Vec<f64> = summary
        .rows
        .iter()
        .map(|row| calculated(row.fields[1].calculated.as_ref().unwrap()))
        .collect();
    assert_eq!(spent, [450.0, 450.0]);
    assert_eq!(
        summary.rows[0].fields[1].formula.as_ref().unwrap().source,
        "[sheet_1.column_3:total]"
    );
    assert_eq!(
        summary.rows[1].fields[1].formula.as_ref().unwrap().source,
        "[sheet_2.column_3:total]"
    );
}

#[test]
fn a_partial_aggregate_range_in_a_data_row_keeps_its_value() {
    // MIN/MAX over a whole column also stay refused: Excel gives 0 for an
    // all-blank range where a Tachiko column min/max fails (review of #621).
    for formula in ["SUM(Jan!C2:C5)", "MIN(Jan!C2:C9)", "MAX(Jan!C2:C9)"] {
        assert_kept_value_at_summary_b2(formula);
    }
}

fn assert_kept_value_at_summary_b2(formula: &str) {
    let bytes = mutate(&household(), "xl/worksheets/sheet3.xml", |xml| {
        xml.replace(">Jan!C10</f>", &format!(">{formula}</f>"))
    });
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert!(
        workbook.ledger.iter().any(|finding| {
            finding.code == "unsupported_formula_kept_value"
                && finding.location == "Summary!B2"
                && !finding.blocking
                && finding.message.contains(&format!("={formula}"))
        }),
        "{:?}",
        workbook.ledger
    );
    // Excel's last calculated value stays as a plain value.
    let cell = &workbook.sheets[2].rows[0][1];
    assert_eq!(cell.value, SourceValue::Number { value: 450.0 });
    assert_eq!(cell.formula, None);
}

#[test]
fn an_unsupported_formula_without_a_calculated_value_stays_refused() {
    // Review of #625: a text-typed (`t="str"`) cell without `<v>` or with an
    // empty `<v/>` placeholder too.
    for cached in ["t=\"n\">", "t=\"str\">", "t=\"str\"><v/>"] {
        assert_refused_without_cache(cached);
    }
}

fn assert_refused_without_cache(cached: &str) {
    let (cell_type, placeholder) = cached.split_at(cached.find('>').unwrap() + 1);
    let bytes = mutate(&household(), "xl/worksheets/sheet3.xml", |xml| {
        xml.replace(
            "t=\"n\"><f aca=\"false\">Jan!C10</f><v>450</v>",
            &format!("{cell_type}<f aca=\"false\">VLOOKUP(1,Jan!B2:C9,2)</f>{placeholder}"),
        )
    });
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert!(
        workbook.ledger.iter().any(|finding| {
            finding.code == "unsupported_formula_function"
                && finding.location == "Summary!B2"
                && finding.blocking
        }),
        "{:?}",
        workbook.ledger
    );
    assert_eq!(workbook.sheets[2].rows[0][1].value, SourceValue::Empty);
}

fn expense_book(last: &str) -> Vec<u8> {
    let sheet = SourceSheet {
        name: "Expenses".into(),
        has_header: true,
        columns: ["Description", "Amount"]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: vec![
            vec![text("Paper"), number(10.0)],
            vec![text("Toner"), number(20.0)],
            vec![text(last), formula("SUM(B2:B3)")],
        ],
        layout: SourceLayout::default(),
    };
    export_xlsx(&SourceWorkbook {
        sheets: vec![sheet],
        ledger: Vec::new(),
    })
    .unwrap()
}

#[test]
fn a_final_record_is_not_taken_for_a_total_row() {
    let workbook =
        import_xlsx_with(&expense_book("Reimbursement"), &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.layout.summary_row, None);
    assert_eq!(sheet.rows.len(), 3);
    assert_eq!(sheet.rows[2][1].formula.as_deref(), Some("SUM(B2:B3)"));
    assert!(
        workbook
            .ledger
            .iter()
            .all(|finding| finding.location != "Expenses!B4"),
        "{:?}",
        workbook.ledger
    );

    // Without any label the row stays data too (review of #621).
    let workbook = import_xlsx_with(&expense_book(""), &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets[0].layout.summary_row, None);
    assert_eq!(workbook.sheets[0].rows.len(), 3);

    let workbook = import_xlsx_with(&expense_book("Total"), &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.rows.len(), 2);
    assert_eq!(
        sheet.layout.summary_row,
        Some(SummaryRow {
            row: 4,
            cells: vec![SummaryCell {
                column: 1,
                aggregate: SummaryAggregate::Total,
                formula: "SUM(B2:B3)".into(),
            }],
        })
    );
}

fn blank_row_before_total(total: &str) -> SourceWorkbook {
    let sheet = SourceSheet {
        name: "Expenses".into(),
        has_header: true,
        columns: ["Description", "Amount"]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: vec![
            vec![text("Paper"), number(10.0)],
            vec![text("Toner"), number(20.0)],
            vec![SourceCell::default(), SourceCell::default()],
            vec![text("Total"), formula(total)],
        ],
        layout: SourceLayout::default(),
    };
    let bytes = export_xlsx(&SourceWorkbook {
        sheets: vec![sheet],
        ledger: Vec::new(),
    })
    .unwrap();
    import_xlsx_with(&bytes, &ImportOptions::default()).unwrap()
}

#[test]
fn blank_rows_before_a_total_row_stay_data_rows() {
    // Review of #621: a formula elsewhere may still read the blank row.
    let workbook = blank_row_before_total("SUM(B2:B4)");
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.rows.len(), 3);
    assert_eq!(
        sheet.layout.summary_row.as_ref().map(|row| row.row),
        Some(5)
    );
    // A total that skips the blank row would mean other rows than the column
    // total it would become, so the row stays data (and the SUM is refused).
    let workbook = blank_row_before_total("SUM(B2:B3)");
    assert_eq!(workbook.sheets[0].layout.summary_row, None);
    assert_eq!(workbook.sheets[0].rows.len(), 4);
}

#[test]
fn a_range_nested_inside_min_is_checked_as_its_own_call() {
    let bytes = mutate(&household(), "xl/worksheets/sheet3.xml", |xml| {
        xml.replace(">Jan!C10</f>", ">MIN(SUM(Jan!C2:C9),1)</f>")
    });
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    let blocking: Vec<_> = workbook
        .ledger
        .iter()
        .filter(|finding| finding.blocking)
        .collect();
    assert!(blocking.is_empty(), "{blocking:?}");
}

#[test]
fn an_incomplete_header_is_not_taken_for_a_title() {
    let sheet = SourceSheet {
        name: "People".into(),
        has_header: false,
        columns: ["A", "B"]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: vec![
            vec![text("Name"), SourceCell::default()],
            vec![text("Alice"), text("Sales")],
            vec![text("Bob"), text("Ops")],
        ],
        layout: SourceLayout::default(),
    };
    let bytes = export_xlsx(&SourceWorkbook {
        sheets: vec![sheet],
        ledger: Vec::new(),
    })
    .unwrap();
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    // Review of #621: only a blank row between them makes row 1 a title.
    assert_eq!(workbook.sheets[0].layout.rows_above_header, 0);
    assert!(
        !workbook
            .ledger
            .iter()
            .any(|finding| finding.code == "rows_above_header_skipped")
    );
}

#[test]
fn a_record_before_a_blank_row_is_not_skipped_as_title_metadata() {
    let sheet = SourceSheet {
        name: "People".into(),
        has_header: false,
        columns: ["A", "B"]
            .into_iter()
            .map(|name| SourceColumn {
                name: name.into(),
                width: None,
                number_format: None,
            })
            .collect(),
        rows: vec![
            vec![text("Name"), SourceCell::default()],
            vec![text("Alice"), number(123.0)],
            vec![SourceCell::default(); 2],
            vec![text("Bob"), text("Active")],
            vec![text("Carol"), text("Pending")],
        ],
        layout: SourceLayout::default(),
    };
    let bytes = export_xlsx(&SourceWorkbook {
        sheets: vec![sheet],
        ledger: Vec::new(),
    })
    .unwrap();
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets[0].rows[0][0].value, text("Alice").value);
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "invalid_header" && finding.location == "People!B1" && finding.blocking
    }));
}

#[test]
fn a_partial_record_before_a_blank_row_stays_in_the_import() {
    assert_partial_record_kept(number(123.0));
}

#[test]
fn a_text_only_record_before_a_blank_row_stays_in_the_import() {
    assert_partial_record_kept(SourceCell::default());
}

fn assert_partial_record_kept(detail: SourceCell) {
    let expected_detail = detail.value.clone();
    let bytes = export_xlsx(&SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "People".into(),
            has_header: false,
            columns: ["A", "B", "C"]
                .into_iter()
                .map(|name| SourceColumn {
                    name: name.into(),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows: vec![
                vec![text("Name"), SourceCell::default(), SourceCell::default()],
                vec![text("Alice"), detail, SourceCell::default()],
                vec![SourceCell::default(); 3],
                vec![text("Bob"), text("Active"), text("Sales")],
            ],
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    })
    .unwrap();
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    let sheet = &workbook.sheets[0];
    assert_eq!(sheet.layout.rows_above_header, 0);
    assert_eq!(sheet.rows[0][0].value, text("Alice").value);
    assert_eq!(sheet.rows[0][1].value, expected_detail);
    assert!(workbook.ledger.iter().any(|finding| {
        finding.code == "invalid_header" && finding.location == "People!B1" && finding.blocking
    }));
}

#[test]
fn a_column_holding_text_keeps_its_total_as_a_value() {
    // Review of #621: Excel's SUM skips the text "3" while a Number column
    // total would count it once converted, so neither shape binds.
    let bytes = mutate(&household(), "xl/worksheets/sheet1.xml", |xml| {
        let start = xml.find("<c r=\"C2\"").unwrap();
        let end = start + xml[start..].find("</c>").unwrap() + 4;
        format!(
            "{}<c r=\"C2\" t=\"inlineStr\"><is><t>3</t></is></c>{}",
            &xml[..start],
            &xml[end..]
        )
    });
    let workbook = import_xlsx_with(&bytes, &ImportOptions::default()).unwrap();
    assert_eq!(workbook.sheets[0].layout.summary_row, None);
    assert!(
        workbook.ledger.iter().any(|finding| {
            finding.code == "unsupported_formula_kept_value"
                && finding.location == "Jan!C10"
                && !finding.blocking
        }),
        "{:?}",
        workbook.ledger
    );
}
