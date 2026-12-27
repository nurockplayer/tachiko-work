//! Public import, mutation and portable-source qualification under Work #1426.
use serde_json::{Value, json};
use tachiko_designer_runtime::{
    DesignerRequest, DesignerResponse, DesignerRuntime, FieldTarget, ImportFieldType,
    ImportSelection, ScalarEditInput, import_workbook, interop_adapter::import_xlsx,
    open_portable_ro,
};
use tachiko_storage::decode_portable_package_v1;

fn records(runtime: &DesignerRuntime, rev: &str) -> Value {
    let bytes = runtime.export_portable_ro(rev).unwrap().bytes;
    let package = decode_portable_package_v1(&bytes).unwrap();
    let m: Value = serde_json::from_slice(package.tree().file("manifest.json").unwrap()).unwrap();
    m.get("retained_excel_formulas")
        .cloned()
        .unwrap_or(json!([]))
}

fn publish(runtime: &mut DesignerRuntime, request: DesignerRequest) -> String {
    let DesignerResponse::Published(result) = runtime.handle(request).unwrap() else {
        panic!("expected publication")
    };
    result.resulting_revision
}

#[test]
fn retained_excel_history_is_bound_to_the_actual_write() {
    let book = import_xlsx(include_bytes!("fixtures/retained-excel/orders.xlsx")).unwrap();
    let types = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Number,
            ImportFieldType::Number,
        ]],
        extra_columns: vec![vec![]],
    };
    let (mut runtime, projection) =
        import_workbook(&book, &types, "00000000-0000-4000-8000-000000001426").unwrap();
    let sheet = &projection.metadata.sheets[0];
    let entity = sheet.rows[0].entity_id.clone();
    let field = sheet.columns[3].field_id.clone();
    let expected = json!([{"entity":entity,"field":field,"text":r#"IF(B2="","",B2*C2)"#}]);
    let mut rev = String::from("resident/0");
    assert_eq!(records(&runtime, &rev), expected);
    let edit = |rev: &str, col: usize, input: &str| DesignerRequest::EditScalar {
        expected_revision: rev.to_owned(),
        target: FieldTarget {
            entity: entity.clone(),
            field: sheet.columns[col].field_id.clone(),
        },
        input: ScalarEditInput::Number {
            input: input.into(),
        },
    };
    rev = publish(&mut runtime, edit(&rev, 1, "999"));
    assert_eq!(records(&runtime, &rev), expected);
    let mut fresh = None;
    open_portable_ro(
        &mut fresh,
        &runtime.export_portable_ro(&rev).unwrap().bytes,
        "00000000-0000-4000-8000-000000001427",
    )
    .unwrap();
    assert_eq!(records(&fresh.unwrap(), "resident/0"), expected);
    rev = publish(&mut runtime, edit(&rev, 3, "10"));
    assert_eq!(records(&runtime, &rev), json!([]));
    rev = publish(
        &mut runtime,
        DesignerRequest::Undo {
            expected_revision: rev,
        },
    );
    assert_eq!(records(&runtime, &rev), expected);
    rev = publish(
        &mut runtime,
        DesignerRequest::Redo {
            expected_revision: rev,
        },
    );
    assert_eq!(records(&runtime, &rev), json!([]));
    rev = publish(
        &mut runtime,
        DesignerRequest::Undo {
            expected_revision: rev,
        },
    );
    rev = publish(&mut runtime, edit(&rev, 3, "55"));
    rev = publish(&mut runtime, edit(&rev, 3, "10"));
    assert_eq!(records(&runtime, &rev), json!([]));
}

fn working_sources(source: &[u8], count: usize) {
    let mut host = tachiko_designer_runtime::host_bridge::DesignerHost::new();
    let request = json!({
        "type":"import","format":"xlsx","csv_options":{"delimiter":",","header":true},
        "selection":{"column_types":[["text","number","number","number"]],"extra_columns":[[]]},
        "occurrence_id":"00000000-0000-4000-8000-000000001431","install":true,"profile":"working_size"
    });
    let reply = host.spreadsheet(&serde_json::to_vec(&request).unwrap(), source);
    let msg: Value = serde_json::from_slice(&reply.reply).unwrap();
    assert_eq!(msg["status"], "ok", "{msg}");
    let window = &msg["response"]["payload"]["opened"]["window"];
    assert_eq!(window["total_rows"], count);
    let export = host.export_portable_ro(window["revision"].as_str().unwrap().as_bytes());
    let package = decode_portable_package_v1(&export.bytes.unwrap()).unwrap();
    let tree = package.tree();
    let manifest: Value = serde_json::from_slice(tree.file("manifest.json").unwrap()).unwrap();
    let schemas: Value = serde_json::from_slice(tree.file("schemas.json").unwrap()).unwrap();
    let field = |key: &str| {
        schemas[0]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["key"] == key)
            .unwrap()["id"]
            .as_str()
            .unwrap()
    };
    let mut expected = Vec::new();
    for file in tree
        .files()
        .iter()
        .filter(|f| f.path().starts_with("entities/"))
    {
        for line in std::str::from_utf8(file.bytes()).unwrap().lines() {
            let row: Value = serde_json::from_str(line).unwrap();
            let qty = row["fields"][field("column_2")]["value"].as_u64().unwrap();
            assert_eq!(row["fields"][field("column_4")]["value"], qty * 10);
            let i = qty + 1;
            expected.push(json!({"entity":row["id"],"field":field("column_4"),"text":format!("IF(B{i}=\"\",\"\",B{i}*C{i})")}));
        }
    }
    expected.sort_by(|a, b| a["entity"].as_str().cmp(&b["entity"].as_str()));
    assert_eq!(expected.len(), count);
    let actual = &manifest["retained_excel_formulas"];
    assert_eq!(actual.as_array().map(Vec::len), Some(count));
    for (i, record) in expected.iter().enumerate() {
        assert_eq!(&actual[i], record);
    }
}

#[test]
fn working_101() {
    working_sources(include_bytes!("fixtures/retained-excel/hundred.xlsx"), 101);
}
#[test]
fn working_300() {
    working_sources(include_bytes!("fixtures/retained-excel/many.xlsx"), 300);
}

// Replace D2 only. Keep all surrounding workbook data identical to the positive control.
fn workbook_with_cell(cell: &str) -> Vec<u8> {
    use std::io::{Cursor, Read, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let bytes = include_bytes!("fixtures/retained-excel/orders.xlsx");
    let mut input = ZipArchive::new(Cursor::new(bytes.as_slice())).unwrap();
    let mut output = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..input.len() {
        let mut file = input.by_index(i).unwrap();
        if file.name() == "xl/worksheets/sheet1.xml" {
            let mut xml = String::new();
            file.read_to_string(&mut xml).unwrap();
            let start = xml.find(r#"<c r="D2""#).unwrap();
            let end = start + xml[start..].find("</c>").unwrap() + 4;
            xml.replace_range(start..end, cell);
            output
                .start_file(file.name(), SimpleFileOptions::default())
                .unwrap();
            output.write_all(xml.as_bytes()).unwrap();
        } else {
            output.raw_copy_file(file).unwrap();
        }
    }
    output.finish().unwrap().into_inner()
}

#[test]
fn blocked_inputs_never_acquire_a_retained_result() {
    for (cell, reason) in [
        (
            r#"<c r="D2"><f t="shared" si="0"/><v>10</v></c>"#,
            "shared_array_dynamic_formula",
        ),
        (
            r#"<c r="D2"><f/><v>10</v></c>"#,
            "shared_array_dynamic_formula",
        ),
        (
            r#"<c r="D2"><f>[1]Orders!C2</f><v>10</v></c>"#,
            "external_or_dde_formula",
        ),
        (
            r#"<c r="D2"><f>UNSUPPORTED(B2)</f></c>"#,
            "unsupported_formula_function",
        ),
        (
            r#"<c r="D2" t="str"><f>UNSUPPORTED(B2)</f><v></v></c>"#,
            "unsupported_formula_function",
        ),
    ] {
        let book = import_xlsx(&workbook_with_cell(cell)).unwrap();
        assert!(
            book.ledger.iter().any(|f| f.blocking && f.code == reason),
            "{cell}: {:?}",
            book.ledger
        );
        assert!(
            !book
                .ledger
                .iter()
                .any(|f| f.code == "unsupported_formula_kept_value")
        );
        let selection = ImportSelection {
            column_types: vec![vec![
                ImportFieldType::Text,
                ImportFieldType::Number,
                ImportFieldType::Number,
                ImportFieldType::Number,
            ]],
            extra_columns: vec![vec![]],
        };
        assert!(
            import_workbook(&book, &selection, "00000000-0000-4000-8000-000000001431").is_err()
        );
    }
}
