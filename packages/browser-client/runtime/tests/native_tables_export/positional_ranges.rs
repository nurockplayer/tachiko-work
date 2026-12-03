use super::{
    DesignerHost, ImportOptions, Json, NEXT, OCCURRENCE, SourceValue, SourceWorkbook,
    assert_finding, export, export_xlsx, import_csv, request_json, xml,
};
use serde_json::json;

fn workbook(data: &[u8], formulas: &[(&str, SourceValue)]) -> SourceWorkbook {
    let mut source = import_csv(data, &ImportOptions::default()).unwrap();
    let sheet = &mut source.sheets[0];
    for row in &mut sheet.rows {
        if let SourceValue::Text { value } = &row[1].value {
            row[1].value = SourceValue::Number {
                value: value.parse().unwrap(),
            };
        }
    }
    for (row, (formula, cached)) in sheet.rows.iter_mut().skip(8).zip(formulas) {
        row[1].formula = Some((*formula).into());
        row[1].value = cached.clone();
    }
    source
}

fn import(host: &mut DesignerHost, bytes: &[u8], sheet_count: usize) -> Json {
    let reply = host.spreadsheet(
        &serde_json::to_vec(&json!({
            "type":"import", "format":"xlsx", "install":true, "occurrence_id":OCCURRENCE,
            "csv_options":{"delimiter":",", "header":true},
            "selection":{"column_types":vec![["text","number","number"]; sheet_count],
                "extra_columns":vec![Vec::<Json>::new(); sheet_count]},
        }))
        .unwrap(),
        bytes,
    );
    let reply: Json = serde_json::from_slice(&reply.reply).unwrap();
    assert_eq!(reply["status"], "ok", "{reply}");
    reply["response"]["payload"].clone()
}

fn collection(imported: &Json) -> &str {
    imported["opened"]["bootstrap"]["default_collection"]
        .as_str()
        .unwrap()
}

fn assert_formula(host: &mut DesignerHost, table: &Json, row: usize, (text, value): (&str, f64)) {
    let fields = table["columns"].as_array().unwrap();
    let rows = table["rows"].as_array().unwrap();
    let target = &rows[row]["fields"][1]["target"];
    assert_eq!(
        rows[row]["fields"][1]["calculated"]["value"].as_f64(),
        Some(value)
    );
    let rendered = request_json(
        host,
        &json!({
            "type":"render_a1_formula", "expected_revision":"resident/0",
            "collection_id":table["collection"]["id"], "row_entity_id":target["entity"],
            "target_field_id":target["field"],
            "geometry":{"header_row":1,
                "rows": rows.iter().map(|row| &row["id"]).collect::<Vec<_>>(),
                "columns": fields.iter().map(|field| &field["id"]).collect::<Vec<_>>(),
            },
        }),
    );
    assert_eq!(
        format!(
            "={}",
            rendered["response"]["payload"]["source"].as_str().unwrap()
        ),
        text
    );
}

fn assert_export(bytes: &[u8], address: &str, body: &str) {
    let sheet = xml(bytes, "xl/worksheets/sheet1.xml");
    let (_, cell) = sheet.split_once(&format!("<c r=\"{address}\"")).unwrap();
    assert!(
        cell.split_once("</c>").unwrap().0.contains(body),
        "{address}: {sheet}"
    );
}

fn edit_qty(host: &mut DesignerHost, revision: &str, target: &Json, value: &str) {
    request_json(
        host,
        &json!({
            "type":"edit_cells", "expected_revision":revision,
            "edits":[{"target":target, "input":{"kind":"number","input":value}}],
        }),
    );
}

fn assert_value(host: &mut DesignerHost, revision: &str, target: &Json, value: f64) {
    let reply = request_json(
        host,
        &json!({
            "type":"query_fields", "expected_revision":revision, "fields":[target],
        }),
    );
    assert_eq!(
        reply["response"]["payload"]["fields"][0]["calculated"]["value"].as_f64(),
        Some(value)
    );
}

const DATA: &[u8] = b"Item,Qty,Other\na,1,1\nb,2,1\nc,3,1\nd,4,1\ne,5,1\nf,6,1\ng,7,1\nh,8,1\nResult,,1\nOutside,0,1\n";

#[test]
fn uncached_sum_tracks_edits_and_insertion_through_native_reopen_and_xlsx() {
    let bytes = export_xlsx(&workbook(DATA, &[("SUM(B2:B9)", SourceValue::Empty)])).unwrap();
    assert_export(&bytes, "B10", "<f>SUM(B2:B9)</f>");
    assert!(!xml(&bytes, "xl/worksheets/sheet1.xml").contains("<f>SUM(B2:B9)</f><v>"));
    let mut host = DesignerHost::new();
    let imported = import(&mut host, &bytes, 1);
    let table = &imported["opened"]["table"];
    let rows = &table["rows"];
    assert_formula(&mut host, table, 8, ("=SUM(B2:B9)", 36.0));

    let target = &rows[8]["fields"][1]["target"];
    edit_qty(
        &mut host,
        "resident/0",
        &rows[1]["fields"][1]["target"],
        "20",
    );
    assert_value(&mut host, "resident/1", target, 54.0);
    edit_qty(
        &mut host,
        "resident/1",
        &rows[9]["fields"][1]["target"],
        "100",
    );
    assert_value(&mut host, "resident/2", target, 54.0);
    request_json(
        &mut host,
        &json!({
            "type":"insert_row", "expected_revision":"resident/2", "collection":collection(&imported),
            "position":{"before":rows[3]["id"]},
            "initializers":[{"field":target["field"], "input":{"kind":"number","input":"7"}}],
        }),
    );
    let saved = host.export_portable_ro(b"resident/3");
    let saved = saved
        .bytes
        .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&saved.reply)));
    assert!(xml(&saved, "package.json").contains("\"payload_format_version\": 4"));
    let opened: Json =
        serde_json::from_slice(&host.open_portable_ro(&saved, NEXT.as_bytes())).unwrap();
    assert_eq!(opened["status"], "ok", "{opened}");
    assert_formula(
        &mut host,
        &opened["response"]["payload"]["table"],
        9,
        ("=SUM(B2:B10)", 61.0),
    );

    let (reply, bytes) = export(&mut host, "resident/0", collection(&imported), "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    assert_export(&bytes, "B11", "<f>SUM(B2:B10)</f><v>61</v>");
    let reimported = import(&mut host, &bytes, 1);
    assert_formula(
        &mut host,
        &reimported["opened"]["table"],
        9,
        ("=SUM(B2:B10)", 61.0),
    );
}

#[test]
fn untouched_and_sorted_imports_export_same_positions_with_current_cache() {
    let mut host = DesignerHost::new();
    let bytes = export_xlsx(&workbook(DATA, &[("SUM(B2:B9)", SourceValue::Empty)])).unwrap();
    let imported = import(&mut host, &bytes, 1);
    let collection = collection(&imported);
    let reply = host.spreadsheet(
        &serde_json::to_vec(&json!({
            "type":"export", "format":"xlsx", "expected_revision":"resident/0",
            "collection":collection, "metadata":imported["metadata"],
        }))
        .unwrap(),
        &[],
    );
    let bytes = reply
        .bytes
        .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&reply.reply)));
    assert_export(&bytes, "B10", "<f>SUM(B2:B9)</f><v>36</v>");

    request_json(
        &mut host,
        &json!({
            "type":"sort_table", "expected_revision":"resident/0", "collection":collection,
            "sort":[{"field":imported["opened"]["table"]["columns"][1]["id"], "direction":"asc"}],
        }),
    );
    let (reply, bytes) = export(&mut host, "resident/1", collection, "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    assert_export(&bytes.unwrap(), "B11", "<f>SUM(B2:B9)</f><v>28</v>");
}

#[test]
fn all_five_functions_round_trip_with_a_blank_in_the_span() {
    let functions = [
        ("SUM", 35.0, "35"),
        ("AVERAGE", 5.0, "5"),
        ("COUNT", 7.0, "7"),
        ("MIN", 1.0, "1"),
        ("MAX", 9.0, "9"),
    ];
    let formulas = functions.map(|(name, _, _)| (format!("{name}(B2:B9)"), SourceValue::Empty));
    let formulas = formulas
        .each_ref()
        .map(|(formula, cached)| (formula.as_str(), cached.clone()));
    let source = workbook(
        b"Item,Qty,Other\na,1,1\nb,2,1\nc,3,1\nd,,1\ne,5,1\nf,7,1\ng,9,1\nh,8,1\nSum,,1\nMean,,1\nCount,,1\nMin,,1\nMax,,1\n",
        &formulas,
    );
    let bytes = export_xlsx(&source).unwrap();
    let mut host = DesignerHost::new();
    let imported = import(&mut host, &bytes, 1);
    let (reply, bytes) = export(&mut host, "resident/0", collection(&imported), "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    let reimported = import(&mut host, &bytes, 1);
    for (index, (formula, (_, value, cache))) in formulas.iter().zip(functions).enumerate() {
        let formula = formula.0;
        assert_export(
            &bytes,
            &format!("B{}", 10 + index),
            &format!("<f>{formula}</f><v>{cache}</v>"),
        );
        assert_formula(
            &mut host,
            &reimported["opened"]["table"],
            8 + index,
            (&format!("={formula}"), value),
        );
    }
}

#[test]
fn empty_positional_extrema_export_zero_and_reimport_live() {
    let source = workbook(
        b"Item,Qty,Other\na,5,1\nb,,1\nc,,1\nd,,1\ne,,1\nf,,1\ng,,1\nh,,1\nMin,,1\nMax,,1\n",
        &[
            ("MIN(B2:B3)", SourceValue::Empty),
            ("MAX(B2:B3)", SourceValue::Empty),
        ],
    );
    let mut host = DesignerHost::new();
    let imported = import(&mut host, &export_xlsx(&source).unwrap(), 1);
    let table = &imported["opened"]["table"];
    assert_formula(&mut host, table, 8, ("=MIN(B2:B3)", 5.0));
    assert_formula(&mut host, table, 9, ("=MAX(B2:B3)", 5.0));

    request_json(
        &mut host,
        &json!({
            "type":"edit_cells", "expected_revision":"resident/0",
            "edits":[{"target": table["rows"][0]["fields"][1]["target"], "input":{"kind":"clear"}}],
        }),
    );
    let (reply, bytes) = export(&mut host, "resident/1", collection(&imported), "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let bytes = bytes.unwrap();
    assert_export(&bytes, "B10", "<f>MIN(B2:B3)</f><v>0</v>");
    assert_export(&bytes, "B11", "<f>MAX(B2:B3)</f><v>0</v>");

    let reimported = import(&mut host, &bytes, 1);
    let table = &reimported["opened"]["table"];
    assert_formula(&mut host, table, 8, ("=MIN(B2:B3)", 0.0));
    assert_formula(&mut host, table, 9, ("=MAX(B2:B3)", 0.0));
}

#[test]
fn positional_sum_does_not_read_the_exported_presentation_footer() {
    let mut source = workbook(b"Item,Qty,Other\na,1,1\nb,2,1\nc,3,1\nTotal,6,\n", &[]);
    source.sheets[0].rows[3][1].formula = Some("SUM(B2:B4)".into());
    let mut host = DesignerHost::new();
    let imported = import(&mut host, &export_xlsx(&source).unwrap(), 1);
    let table = &imported["opened"]["table"];
    let rows = table["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let target = &rows[0]["fields"][2]["target"];
    let schema = table["collection"]["key"].as_str().unwrap();
    let qty = table["columns"][1]["key"].as_str().unwrap();
    request_json(
        &mut host,
        &json!({
            "type":"formula_update", "expected_revision":"resident/0", "target":target,
            "source":format!("[{schema}.{qty}:sum:1:9]"),
        }),
    );
    assert_value(&mut host, "resident/1", target, 6.0);
    let empty_target = &rows[1]["fields"][2]["target"];
    request_json(
        &mut host,
        &json!({
            "type":"formula_update", "expected_revision":"resident/1", "target":empty_target,
            "source":format!("[{schema}.{qty}:sum:4:9]"),
        }),
    );

    let (native_reply, native_bytes) =
        export(&mut host, "resident/2", collection(&imported), "xlsx");
    assert_finding(
        &native_reply,
        "native_tables_formula_value_only",
        "lossy_on_export",
    );
    let imported_export = host.spreadsheet(
        &serde_json::to_vec(&json!({
            "type":"export", "format":"xlsx", "expected_revision":"resident/2",
            "collection":collection(&imported), "metadata":imported["metadata"],
        }))
        .unwrap(),
        &[],
    );
    let imported_reply: Json = serde_json::from_slice(&imported_export.reply).unwrap();
    assert_finding(
        &imported_reply,
        "positional_range_footer_value_only",
        "lossy_on_export",
    );
    for bytes in [native_bytes.unwrap(), imported_export.bytes.unwrap()] {
        assert_export(&bytes, "B5", "<f>SUM(B2:B4)</f><v>6</v>");
        assert_export(&bytes, "C2", "<f>SUM(B2:B4)</f><v>6</v>");
        assert_export(&bytes, "C3", "t=\"n\"><v>0</v>");
    }
}

#[test]
fn positional_extrema_stay_live_after_deletion_makes_the_range_exact() {
    for (name, value, cache) in [
        ("MIN", 1.0, "1"),
        ("MAX", 3.0, "3"),
        ("SUM", 6.0, "6"),
        ("AVERAGE", 2.0, "2"),
        ("COUNT", 3.0, "3"),
    ] {
        let formula = format!("{name}(B2:B4)");
        let mut source = workbook(b"Item,Qty,Other\na,1,1\nb,2,1\nc,3,1\nd,4,1\n", &[]);
        source.sheets[0].rows[0][2].formula = Some(formula.clone());
        source.sheets[0].rows[0][2].value = SourceValue::Empty;
        let mut host = DesignerHost::new();
        let imported = import(&mut host, &export_xlsx(&source).unwrap(), 1);
        request_json(
            &mut host,
            &json!({
                "type":"remove_table_rows", "expected_revision":"resident/0",
                "collection":imported["opened"]["table"]["collection"]["id"],
                "entities":[imported["opened"]["table"]["rows"][3]["id"]],
            }),
        );

        let (reply, bytes) = export(&mut host, "resident/1", collection(&imported), "xlsx");
        assert_eq!(reply["status"], "ok", "{reply}");
        let bytes = bytes.unwrap();
        assert_export(&bytes, "C2", &format!("<f>{formula}</f><v>{cache}</v>"));
        let reimported = import(&mut host, &bytes, 1);
        let cell = &reimported["opened"]["table"]["rows"][0]["fields"][2];
        assert!(cell["formula"]["source"].is_string(), "{formula}: {cell}");
        assert_eq!(
            cell["calculated"]["value"].as_f64(),
            Some(value),
            "{formula}"
        );
    }
}

#[test]
fn unsupported_range_shapes_keep_their_cache_and_existing_finding() {
    let mut host = DesignerHost::new();
    for formula in ["SUM(B2:C9)", "SUM('Other'!B2:B9)", "SUM(B1:B9)"] {
        let mut source = workbook(DATA, &[(formula, SourceValue::Number { value: 77.0 })]);
        let mut other = workbook(DATA, &[]).sheets.remove(0);
        other.name = "Other".into();
        source.sheets.push(other);
        let imported = import(&mut host, &export_xlsx(&source).unwrap(), 2);
        let table = &imported["opened"]["table"];
        assert_eq!(
            table["rows"][8]["fields"][1]["stored"]["value"].as_f64(),
            Some(77.0)
        );
        assert!(
            imported["ledger"]
                .as_array()
                .unwrap()
                .iter()
                .any(
                    |finding| finding["code"] == "unsupported_formula_kept_value"
                        && finding["message"].as_str().unwrap().contains(formula)
                ),
            "{imported}"
        );
        let saved = host.export_portable_ro(b"resident/0");
        let saved = saved
            .bytes
            .unwrap_or_else(|| panic!("{}", String::from_utf8_lossy(&saved.reply)));
        assert!(xml(&saved, "package.json").contains("\"payload_format_version\": 3"));
    }
}
