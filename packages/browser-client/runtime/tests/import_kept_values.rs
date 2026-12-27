//! Issue #1418: one formula Tachiko cannot read keeps Excel's value, not a refused workbook.
use std::io::{Cursor, Read, Write};

use tachiko_designer_runtime::interop_adapter::{
    FidelityFinding, ImportOptions, SourceCell, SourceValue, SourceWorkbook, export_xlsx,
    import_csv, import_xlsx,
};
use tachiko_designer_runtime::{ImportFieldType, ImportSelection, import_workbook};
use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};

const OCCURRENCE: &str = "00000000-0000-4000-8000-000000001418";
const KEPT: &str = "unsupported_formula_kept_value";

/// Rewrites the first worksheet of an XLSX file.
fn edit_sheet(bytes: &[u8], edit: impl Fn(String) -> String) -> Vec<u8> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        let mut contents = String::new();
        file.read_to_string(&mut contents).unwrap();
        if file.name() == "xl/worksheets/sheet1.xml" {
            contents = edit(contents);
        }
        writer
            .start_file(file.name(), SimpleFileOptions::default())
            .unwrap();
        writer.write_all(contents.as_bytes()).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn date(value: &str, formula: Option<&str>) -> SourceCell {
    let mut cell = SourceCell {
        value: SourceValue::Date {
            value: value.into(),
        },
        formula: formula.map(str::to_owned),
        ..SourceCell::default()
    };
    cell.style.number_format = Some("yyyy-mm-dd".into());
    cell
}

/// `Item, Qty, Due` and one formula column, with the date result stored as Excel stores it.
fn orders(result: SourceCell) -> Vec<u8> {
    let mut book = import_csv(
        b"Item,Qty,Due,Result\nPaper,4,,\n",
        &ImportOptions::default(),
    )
    .unwrap();
    let row = &mut book.sheets[0].rows[0];
    row[1].value = SourceValue::Number { value: 4.0 };
    row[2] = date("2026-11-01", None);
    row[3] = result;
    edit_sheet(&export_xlsx(&book).unwrap(), |xml| {
        xml.replace(
            r#"t="d"><f>C2+30</f><v>2026-12-01"#,
            r#"t="n"><f>C2+30</f><v>46357"#,
        )
    })
}

fn calculated(value: SourceValue, formula: &str) -> SourceCell {
    SourceCell {
        value,
        formula: Some(formula.into()),
        ..SourceCell::default()
    }
}

fn blocking(book: &SourceWorkbook) -> Vec<&FidelityFinding> {
    book.ledger
        .iter()
        .filter(|finding| finding.blocking)
        .collect()
}

/// Imports the file and returns the exported result cell and the kept-value findings.
fn import(source: &SourceWorkbook, result: ImportFieldType) -> (SourceCell, Vec<FidelityFinding>) {
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Date,
            result,
        ]],
        extra_columns: vec![vec![]],
    };
    let (runtime, imported) = import_workbook(source, &selection, OCCURRENCE).unwrap();
    let exported = runtime
        .export_workbook("resident/0", &imported.metadata)
        .unwrap();
    let row = &exported.sheets[0].rows[0];
    assert_eq!(row[1].value, SourceValue::Number { value: 4.0 });
    assert_eq!(row[2].value, date("2026-11-01", None).value);
    let kept = imported
        .ledger
        .into_iter()
        .filter(|finding| finding.code == KEPT)
        .collect();
    (row[3].clone(), kept)
}

#[test]
fn an_unsupported_formula_keeps_its_value_from_inspection_on() {
    let text = |value: &str| SourceValue::Text {
        value: value.into(),
    };
    for (cell, kind) in [
        (
            calculated(text("Paper-4"), r#"A2&"-"&B2"#),
            ImportFieldType::Text,
        ),
        (
            calculated(SourceValue::Number { value: 16.0 }, "B2^2"),
            ImportFieldType::Number,
        ),
        (
            calculated(SourceValue::Number { value: 0.04 }, "B2%"),
            ImportFieldType::Number,
        ),
        (
            calculated(SourceValue::Number { value: 0.08 }, "(B2+4)%"),
            ImportFieldType::Number,
        ),
        (
            calculated(SourceValue::Number { value: 0.0004 }, "4%%"),
            ImportFieldType::Number,
        ),
        (date("2026-12-01", Some("C2+30")), ImportFieldType::Date),
    ] {
        let formula = cell.formula.clone().unwrap();
        let source = import_xlsx(&orders(cell.clone())).unwrap();
        assert!(
            blocking(&source).is_empty(),
            "{formula}: {:?}",
            source.ledger
        );
        assert_eq!(source.sheets[0].rows[0][3].value, cell.value, "{formula}");
        assert_eq!(source.sheets[0].rows[0][3].formula, None, "{formula}");
        let (exported, kept) = import(&source, kind);
        assert_eq!(exported.value, cell.value, "{formula}");
        assert_eq!(kept.len(), 1, "{formula}: {kept:?}");
        assert!(kept[0].location.ends_with("!D2"), "{:?}", kept[0]);
        assert!(
            kept[0].message.contains(&format!("={formula};")),
            "{:?}",
            kept[0]
        );
    }
}

#[test]
fn operators_inside_text_and_percent_literals_stay_live() {
    for (value, formula, kind) in [
        (
            SourceValue::Text {
                value: "a&b^c%".into(),
            },
            r#"IF(B2>1,"a&b^c%","x")"#,
            ImportFieldType::Text,
        ),
        (
            SourceValue::Number { value: 0.3 },
            "B2*5%+.5%*20",
            ImportFieldType::Number,
        ),
    ] {
        let source = import_xlsx(&orders(calculated(value.clone(), formula))).unwrap();
        assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
        let (exported, kept) = import(&source, kind);
        assert!(kept.is_empty(), "{formula}: {kept:?}");
        assert!(exported.formula.is_some(), "{formula}");
    }
}

#[test]
fn an_unsupported_formula_without_a_usable_value_stays_one_refusal() {
    let date_cell = date("2026-12-01", Some("C2+30"));
    let number = calculated(SourceValue::Number { value: 16.0 }, "B2^2");
    for (cell, stored, replacement) in [
        (number, "<v>16</v>", ""),
        (date_cell.clone(), "<v>46357</v>", ""),
        // A time of day is not a Tachiko date.
        (date_cell, "<v>46357</v>", "<v>46357.5</v>"),
    ] {
        let bytes = edit_sheet(&orders(cell), |xml| {
            assert!(xml.contains(stored), "{xml}");
            xml.replace(stored, replacement)
        });
        let source = import_xlsx(&bytes).unwrap();
        assert_eq!(blocking(&source).len(), 1, "{:?}", source.ledger);
        assert!(!source.ledger.iter().any(|finding| finding.code == KEPT));
    }
}

#[test]
fn excel_numeric_date_constructor_stays_live() {
    assert_live_date("DATE(2026,12,B2)");
}

#[test]
fn grouped_date_constructor_stays_live() {
    assert_live_date("(DATE(2026,12,B2))");
    assert_live_date("( ( DATE(2026,12,B2) ) )");
}

fn numeric_date_formula(formula: &str) -> SourceWorkbook {
    let bytes = edit_sheet(&orders(date("2026-12-04", Some(formula))), |xml| {
        let formula = formula.replace('>', "&gt;");
        let original = format!(r#"t="d"><f>{formula}</f><v>2026-12-04"#);
        assert!(xml.contains(&original), "{xml}");
        xml.replace(&original, &format!(r#"t="n"><f>{formula}</f><v>46360"#))
    });
    import_xlsx(&bytes).unwrap()
}

#[test]
fn date_arithmetic_keeps_serial_result() {
    for formula in ["DATE(2026,11,B2)+30", "(DATE(2026,11,B2))+(30)"] {
        let source = numeric_date_formula(formula);
        assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
        let (cell, kept) = import(&source, ImportFieldType::Date);
        assert_eq!(cell.value, date("2026-12-04", None).value);
        assert_eq!(cell.formula, None);
        assert_eq!(kept.len(), 1);
        assert!(kept[0].message.contains(&format!("={formula};")));
    }
}

fn assert_live_date(formula: &str) {
    use tachiko_designer_runtime::{DesignerRequest, FieldTarget, ScalarEditInput};
    let source = numeric_date_formula(formula);
    assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
    assert_eq!(
        source.sheets[0].rows[0][3].formula.as_deref(),
        Some(formula)
    );
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Date,
            ImportFieldType::Date,
        ]],
        extra_columns: vec![vec![]],
    };
    let (mut runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
    assert!(!imported.ledger.iter().any(|finding| finding.code == KEPT));
    let sheet = &imported.metadata.sheets[0];
    runtime
        .handle(DesignerRequest::EditScalar {
            expected_revision: "resident/0".into(),
            target: FieldTarget {
                entity: sheet.rows[0].entity_id.clone(),
                field: sheet.columns[1].field_id.clone(),
            },
            input: ScalarEditInput::Number { input: "3".into() },
        })
        .unwrap();
    let exported = runtime
        .export_workbook("resident/1", &imported.metadata)
        .unwrap();
    let result = &exported.sheets[0].rows[0][3];
    assert!(result.formula.is_some());
    assert_eq!(result.value, date("2026-12-03", None).value);
}

fn assert_disclosure(
    source: &SourceWorkbook,
    imported: &[FidelityFinding],
    formula: &str,
    address: &str,
) {
    for ledger in [&source.ledger[..], imported] {
        let kept: Vec<_> = ledger.iter().filter(|f| f.code == KEPT).collect();
        assert_eq!(kept.len(), 1, "{ledger:?}");
        let f = kept[0];
        assert_eq!(
            f.category,
            tachiko_designer_runtime::interop_adapter::FidelityCategory::LossyOnExport
        );
        assert!(!f.blocking && f.location.ends_with(address), "{f:?}");
        assert!(f.message.contains(&format!("={formula};")), "{f:?}");
        assert!(
            f.message.contains("will not recalculate")
                && f.message.contains("export writes the value")
        );
    }
}

#[test]
fn amber_unsupported_date_argument_keeps_excel_date() {
    for formula in ["(DATE(2026,12,IF(B2>0,B2)))", "DATE(2026,12,IF(B2>0,B2))"] {
        let source = numeric_date_formula(formula);
        assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
        let (out, ledger) = import(&source, ImportFieldType::Date);
        assert_disclosure(&source, &ledger, formula, "!D2");
        for cell in [&source.sheets[0].rows[0][3], &out] {
            assert_eq!(cell.value, date("2026-12-04", None).value);
            assert_eq!(cell.formula, None);
        }
    }
}

#[test]
fn amber_unary_plus_date_stays_live() {
    assert_live_date("+DATE(2026,12,B2)");
    assert_live_date("( + ( +DATE(2026,12,IF(B2>0,B2,1)) ) )");
}

#[test]
fn amber_date_argument_controls() {
    assert_live_date("DATE(2026,12,IF(B2>0,B2,1))");
    let bytes = orders(date("2026-12-04", Some("DATE(2026,12,IF(B2>0,B2))")));
    for cache in ["", "<v/>", "<v>46360.5</v>"] {
        let edited = edit_sheet(&bytes, |xml| {
            let original = r#"t="d"><f>DATE(2026,12,IF(B2&gt;0,B2))</f><v>2026-12-04</v>"#;
            assert!(xml.contains(original), "{xml}");
            xml.replace(
                original,
                &format!(r#"t="n"><f>DATE(2026,12,IF(B2&gt;0,B2))</f>{cache}"#),
            )
        });
        let source = import_xlsx(&edited).unwrap();
        assert!(!blocking(&source).is_empty(), "{:?}", source.ledger);
        assert!(!source.ledger.iter().any(|f| f.code == KEPT));
    }
}

fn text_formula(formula: &str, value: SourceValue) -> SourceWorkbook {
    let bytes = edit_sheet(&orders(calculated(value, "A2")), |xml| {
        assert!(xml.contains("<f>A2</f>"));
        xml.replace(
            "<f>A2</f>",
            &format!("<f>{}</f>", formula.replace('&', "&amp;")),
        )
    });
    import_xlsx(&bytes).unwrap()
}

#[test]
fn amber_brackets_in_text_keep_concatenation() {
    for (formula, text) in [
        (r#""["&A2&"]""#, "[Paper]"),
        (r#""a""["&A2&"]""#, "a\"[Paper]"),
    ] {
        let value = SourceValue::Text { value: text.into() };
        let source = text_formula(formula, value.clone());
        assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
        let (out, ledger) = import(&source, ImportFieldType::Text);
        assert_disclosure(&source, &ledger, formula, "!D2");
        for cell in [&source.sheets[0].rows[0][3], &out] {
            assert_eq!(cell.value, value);
            assert_eq!(cell.formula, None);
        }
    }
}

#[test]
fn amber_external_references_stay_blocked() {
    for formula in [
        r#""["&[Other.xlsx]Rates!A2"#,
        r#""a""["&'[Other.xlsx]Rates'!A2"#,
        "'[Other.xlsx]Rates'!A2",
        r#""["&DDE("a","b","c")"#,
        r#""unterminated[Other.xlsx]Rates!A2"#,
        r#"'a"[Other.xlsx]Rates'!A2"#,
    ] {
        let source = text_formula(
            formula,
            SourceValue::Text {
                value: "Paper".into(),
            },
        );
        assert!(
            blocking(&source)
                .iter()
                .any(|f| f.code == "external_or_dde_formula"),
            "{formula}: {:?}",
            source.ledger
        );
        assert!(!source.ledger.iter().any(|f| f.code == KEPT));
    }
}

#[test]
fn amber_future_function_retains_original_operator_source() {
    use ImportFieldType::{Date, Number};
    let mut book = import_csv(b"End,Start,Result\n,,9\n", &ImportOptions::default()).unwrap();
    let selection = ImportSelection {
        column_types: vec![vec![Date, Date, Number]],
        extra_columns: vec![vec![]],
    };
    for (formula, value) in [("DAYS(A2,B2)^2", 9.0), ("DAYS(A2,B2)", 3.0)] {
        let row = &mut book.sheets[0].rows[0];
        row[0] = date("2026-12-04", None);
        row[1] = date("2026-12-01", None);
        row[2] = calculated(SourceValue::Number { value }, formula);
        let raw = format!("_xlfn.{formula}");
        let bytes = edit_sheet(&export_xlsx(&book).unwrap(), |xml| {
            assert!(
                xml.contains(&format!("<f>{raw}</f><v>{value}</v>")),
                "{xml}"
            );
            xml
        });
        let source = import_xlsx(&bytes).unwrap();
        assert!(blocking(&source).is_empty(), "{:?}", source.ledger);
        let (runtime, imported) = import_workbook(&source, &selection, OCCURRENCE).unwrap();
        let out = runtime
            .export_workbook("resident/0", &imported.metadata)
            .unwrap();
        let result = &out.sheets[0].rows[0][2];
        assert_eq!(result.value, SourceValue::Number { value });
        let inspected = &source.sheets[0].rows[0][2];
        if formula.contains('^') {
            assert_disclosure(&source, &imported.ledger, &raw, "!C2");
            assert_eq!(inspected.formula, None);
            assert_eq!(result.formula, None);
        } else {
            assert_eq!(inspected.formula.as_deref(), Some(formula));
            assert!(result.formula.is_some());
            assert!(
                !source
                    .ledger
                    .iter()
                    .chain(&imported.ledger)
                    .any(|f| f.code == KEPT)
            );
        }
    }
}

#[test]
fn amber_serial_cache_does_not_mask_bad_references_or_parser_limits() {
    let selection = ImportSelection {
        column_types: vec![vec![
            ImportFieldType::Text,
            ImportFieldType::Number,
            ImportFieldType::Date,
            ImportFieldType::Date,
        ]],
        extra_columns: vec![vec![]],
    };
    let nested = format!("{}DATE(2026,12,B2)", "+".repeat(65));
    for formula in ["DATE(2026,12,IF(Z99>0,B2))", nested.as_str()] {
        let source = numeric_date_formula(formula);
        assert!(!source.ledger.iter().any(|f| f.code == KEPT), "{formula}");
        assert!(
            import_workbook(&source, &selection, OCCURRENCE).is_err(),
            "{formula}"
        );
    }
}

fn recovery_orders(
    column: usize,
    cell: SourceCell,
    serial: Option<u32>,
    name: Option<(&str, &str)>,
) -> SourceWorkbook {
    let mut book = import_csv(
        b"Item,Qty,Price,Due,Label,Square,Extended,Note,Live\nPaper,4,5,,,,,,\nPen,2,5,,,,,,\n",
        &ImportOptions::default(),
    )
    .unwrap();
    let sheet = &mut book.sheets[0];
    sheet.name = "Orders".into();
    for (row, qty) in sheet.rows.iter_mut().zip([4., 2.]) {
        row[1].value = SourceValue::Number { value: qty };
        row[2].value = SourceValue::Number { value: 5. };
        row[3] = date("2026-11-01", None);
    }
    sheet.rows[0][column] = cell;
    if column == 7 {
        sheet.rows[0][column] = calculated(SourceValue::Text { value: "x".into() }, "A2");
    }
    let mut bytes = export_xlsx(&book).unwrap();
    if column == 7 {
        bytes = edit_sheet(&bytes, |xml| {
            assert!(xml.contains("<f>A2</f><v>x</v>"));
            xml.replace("<f>A2</f><v>x</v>", r#"<f>IF(B2&gt;0,"[","x")</f><v>[</v>"#)
        });
    }
    if let Some(n) = serial {
        bytes = edit_sheet(&bytes, |xml| {
            let start = xml.find(r#"t="d"><f>"#).unwrap();
            let end = start + xml[start..].find("</v>").unwrap();
            let value = start + xml[start..].find("<v>").unwrap() + 3;
            format!(
                "{}{}{n}{}",
                &xml[..start],
                xml[start..value].replacen("t=\"d\"", "t=\"n\"", 1),
                &xml[end..]
            )
        });
    }
    if let Some((key, reference)) = name {
        let mut archive = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..archive.len() {
            let mut file = archive.by_index(i).unwrap();
            writer
                .start_file(file.name(), SimpleFileOptions::default())
                .unwrap();
            if file.name() == "xl/workbook.xml" {
                let mut xml = String::new();
                file.read_to_string(&mut xml).unwrap();
                let names = format!(
                    r#"<definedNames><definedName name="{key}">Orders!{reference}</definedName></definedNames></workbook>"#
                );
                writer
                    .write_all(xml.replace("</workbook>", &names).as_bytes())
                    .unwrap();
            } else {
                std::io::copy(&mut file, &mut writer).unwrap();
            }
        }
        bytes = writer.finish().unwrap().into_inner();
    }
    import_xlsx(&bytes).unwrap()
}

fn recovery_check(
    source: &SourceWorkbook,
    column: usize,
    kept: Option<&str>,
    edit: &str,
    expected: &SourceValue,
) {
    use tachiko_designer_runtime::{
        DesignerRequest, FieldTarget,
        ImportFieldType::{Date, Number, Text},
        ScalarEditInput, import_workbook_working_size,
    };
    assert!(blocking(source).is_empty(), "{:?}", source.ledger);
    let selection = ImportSelection {
        column_types: vec![vec![
            Text, Number, Number, Date, Text, Number, Date, Text, Date,
        ]],
        extra_columns: vec![vec![]],
    };
    for working in [false, true] {
        let (mut runtime, metadata, ledger, entity) = if working {
            let (rt, p) = import_workbook_working_size(source, &selection, OCCURRENCE).unwrap();
            (rt, p.metadata, p.ledger, p.opened.window.rows[0].id.clone())
        } else {
            let (rt, p) = import_workbook(source, &selection, OCCURRENCE).unwrap();
            let entity = p.metadata.sheets[0].rows[0].entity_id.clone();
            (rt, p.metadata, p.ledger, entity)
        };
        if let Some(formula) = kept {
            assert_disclosure(source, &ledger, formula, "Orders!G2");
        } else {
            assert!(source.ledger.iter().chain(&ledger).all(|f| f.code != KEPT));
        }
        let original = &source.sheets[0].rows[0][column];
        assert_eq!(original.formula.is_some(), kept.is_none());
        let before = runtime.export_workbook("resident/0", &metadata).unwrap();
        assert_eq!(before.sheets[0].rows[0][column].value, original.value);
        let sheet = &metadata.sheets[0];
        runtime
            .handle(DesignerRequest::EditScalar {
                expected_revision: "resident/0".into(),
                target: FieldTarget {
                    entity,
                    field: sheet.columns[1].field_id.clone(),
                },
                input: ScalarEditInput::Number { input: edit.into() },
            })
            .unwrap();
        let out = runtime.export_workbook("resident/1", &metadata).unwrap();
        let reloaded = import_xlsx(&export_xlsx(&out).unwrap()).unwrap();
        assert!(blocking(&reloaded).is_empty(), "{:?}", reloaded.ledger);
        for book in [&out, &reloaded] {
            let cell = &book.sheets[0].rows[0][column];
            assert_eq!(&cell.value, expected);
            assert_eq!(cell.formula.is_some(), kept.is_none());
        }
    }
}

fn offset_case(formula: &str, serial: u32, name: Option<(&str, &str)>) {
    let iso = if serial == 46357 {
        "2026-12-01"
    } else {
        "2026-11-05"
    };
    let source = recovery_orders(6, date(iso, Some(formula)), Some(serial), name);
    recovery_check(&source, 6, Some(formula), "0", &date(iso, None).value);
}
#[test]
fn recovery_range_arity() {
    offset_case("D2+IF(SUM(B2:B3)>0,30)", 46357, None);
}
#[test]
fn recovery_range_offset() {
    offset_case("D2+IF(SUM(B2:B3)>0,30,1)", 46357, None);
}
#[test]
fn recovery_missing_operand() {
    offset_case("D2+IF(B2>0,B2,)", 46331, None);
}
#[test]
fn recovery_due() {
    offset_case("DueDate+30", 46357, Some(("DueDate", "$D$2")));
}
#[test]
fn recovery_grace() {
    offset_case("D2+GraceDays", 46331, Some(("GraceDays", "$B$2")));
}
fn conditional_date(serial: Option<u32>) {
    let source = recovery_orders(
        8,
        date(
            "2026-12-04",
            Some("IF(B2>0,DATE(2026,12,B2),DATE(2026,12,1))"),
        ),
        serial,
        None,
    );
    recovery_check(&source, 8, None, "3", &date("2026-12-03", None).value);
}
#[test]
fn recovery_serial() {
    conditional_date(Some(46360));
}
#[test]
fn recovery_iso() {
    conditional_date(None);
}
#[test]
fn recovery_bracket() {
    let text = |s: &str| SourceValue::Text { value: s.into() };
    let source = recovery_orders(7, calculated(text("["), r#"IF(B2>0,"[","x")"#), None, None);
    recovery_check(&source, 7, None, "0", &text("x"));
}
