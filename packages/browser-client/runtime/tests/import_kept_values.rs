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
