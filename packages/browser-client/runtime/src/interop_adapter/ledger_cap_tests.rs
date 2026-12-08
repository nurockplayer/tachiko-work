use super::{FidelityCategory, FidelityFinding, cap_ledger, ledger_summary_total};

fn findings(location: &str, code: &str, count: usize) -> Vec<FidelityFinding> {
    (1..=count)
        .map(|row| FidelityFinding {
            category: FidelityCategory::Converted,
            code: code.into(),
            location: format!("{location}!A{row}"),
            message: format!("finding {row}"),
            blocking: false,
        })
        .collect()
}

#[test]
fn first_hundred_keep_their_order_and_summary_has_exact_total() {
    let original = findings("Sheet1", "conversion", 250);
    let mut ledger = original.clone();
    // Another key between the 100th and first omitted entry stays after
    // the summary; its position relative to every retained finding is kept.
    let other = findings("Other", "conversion", 1).remove(0);
    ledger.insert(100, other.clone());
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 102);
    assert_eq!(&ledger[..100], &original[..100]);
    assert_eq!(ledger[100].code, "conversion");
    assert_eq!(ledger[100].category, FidelityCategory::Converted);
    assert_eq!(ledger[100].location, "Sheet1");
    assert_eq!(
        ledger[100].message,
        "250 findings of this kind on Sheet1; the first 100 are listed"
    );
    assert!(!ledger[100].blocking);
    assert_eq!(ledger[101], other);
}

#[test]
fn each_sheet_and_code_has_its_own_cap_and_hundred_is_untouched() {
    let mut ledger = Vec::new();
    for sheet in ["Sheet1", "Sheet2"] {
        for code in ["date", "conversion"] {
            ledger.extend(findings(sheet, code, 150));
        }
    }
    let uncapped = findings("Sheet3", "date", 100);
    ledger.extend(uncapped.clone());
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 504);
    for (index, (sheet, code)) in [
        ("Sheet1", "date"),
        ("Sheet1", "conversion"),
        ("Sheet2", "date"),
        ("Sheet2", "conversion"),
    ]
    .into_iter()
    .enumerate()
    {
        let start = index * 101;
        assert_eq!(&ledger[start..start + 100], findings(sheet, code, 100));
        let summary = &ledger[start + 100];
        assert_eq!(summary.location, sheet);
        assert_eq!(summary.code, code);
        assert_eq!(ledger_summary_total(summary), Some(150));
    }
    assert_eq!(&ledger[404..], uncapped);
}

#[test]
fn worksheet_names_with_exclamation_marks_keep_their_own_cap() {
    let mut ledger = findings("Sales!East", "conversion", 150);
    ledger.extend(findings("Sales!West", "conversion", 150));
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 202);
    for (start, sheet) in [(0, "Sales!East"), (101, "Sales!West")] {
        assert_eq!(
            &ledger[start..start + 100],
            findings(sheet, "conversion", 100)
        );
        let summary = &ledger[start + 100];
        assert_eq!(summary.location, sheet);
        assert_eq!(ledger_summary_total(summary), Some(150));
    }
    // A re-read summary keeps its key, and appended findings join it.
    ledger.extend(findings("Sales!West", "conversion", 10));
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 202);
    assert_eq!(ledger_summary_total(&ledger[201]), Some(160));
}

#[test]
fn sheet_names_ending_like_a_cell_keep_their_summary_on_recap() {
    let mut ledger = findings("Sales!Q1", "conversion", 150);
    ledger.extend(findings("Sales", "conversion", 150));
    cap_ledger(&mut ledger);
    ledger.extend(findings("Sales!Q1", "conversion", 10));
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 202);
    assert_eq!(ledger[100].location, "Sales!Q1");
    assert_eq!(ledger_summary_total(&ledger[100]), Some(160));
    assert_eq!(ledger[201].location, "Sales");
    assert_eq!(ledger_summary_total(&ledger[201]), Some(150));
}

#[test]
fn ordinary_worksheet_findings_keep_a1_shaped_names() {
    // #831: ordinary findings, not just generated recap messages.
    for code in [
        "hidden_sheet",
        "hidden_default_rows",
        "inherited_row_style",
        "inherited_column_style",
        "duplicate_header",
    ] {
        let mut ledger = Vec::new();
        for sheet in ["Sales!Q1", "Sales"] {
            for _ in 0..150 {
                ledger.push(FidelityFinding {
                    category: FidelityCategory::UnsupportedSafeDisabled,
                    code: code.into(),
                    location: sheet.into(),
                    message: "worksheet finding".into(),
                    blocking: true,
                });
            }
        }
        cap_ledger(&mut ledger);
        assert_eq!(ledger.len(), 202, "{code}");
        assert_eq!(ledger[100].location, "Sales!Q1");
        assert_eq!(ledger_summary_total(&ledger[100]), Some(150));
        assert_eq!(ledger[201].location, "Sales");
        assert_eq!(ledger_summary_total(&ledger[201]), Some(150));
        cap_ledger(&mut ledger);
        assert_eq!(ledger.len(), 202);
    }
}

#[test]
fn row_and_column_locations_share_their_sheet_cap() {
    for sheet in ["Sheet1", "Sales!East"] {
        let mut ledger: Vec<_> = (1..=150)
            .map(|row| FidelityFinding {
                category: FidelityCategory::Converted,
                code: "hidden_row".into(),
                location: format!("{sheet}:row {row}"),
                message: format!("row {row} is hidden"),
                blocking: false,
            })
            .collect();
        ledger.extend(findings(sheet, "hidden_row", 1));
        cap_ledger(&mut ledger);
        assert_eq!(ledger.len(), 101);
        assert_eq!(ledger[100].location, sheet);
        assert_eq!(ledger_summary_total(&ledger[100]), Some(151));
    }
}

#[test]
fn column_range_locations_share_their_sheet_cap() {
    for sheet in ["Sheet1", "Sales!East"] {
        let mut ledger: Vec<_> = (1..=150)
            .map(|column| FidelityFinding {
                category: FidelityCategory::Converted,
                code: "hidden_column".into(),
                location: format!("{sheet}:columns {column}..{column}"),
                message: format!("column {column} is hidden"),
                blocking: false,
            })
            .collect();
        cap_ledger(&mut ledger);
        assert_eq!(ledger.len(), 101);
        assert_eq!(ledger[100].location, sheet);
        assert_eq!(ledger_summary_total(&ledger[100]), Some(150));
    }
}

#[test]
fn lowercase_ranges_and_detail_suffixes_share_the_sheet_cap() {
    let mut ledger: Vec<_> = (1..=150)
        .map(|row| FidelityFinding {
            category: FidelityCategory::Converted,
            code: "conversion".into(),
            location: match row % 3 {
                0 => format!("Sheet1!a{row}"),
                1 => format!("Sheet1!$B${row}:C{row}"),
                _ => format!("Sheet1!D{row}/number-format"),
            },
            message: format!("finding {row}"),
            blocking: false,
        })
        .collect();
    ledger.push(FidelityFinding {
        location: "Sheet1!Q1:column 3".into(),
        ..ledger[0].clone()
    });
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 102);
    assert_eq!(ledger[100].location, "Sheet1");
    assert_eq!(ledger_summary_total(&ledger[100]), Some(150));
    assert_eq!(ledger[101].location, "Sheet1!Q1:column 3");
}

#[test]
fn summary_blocking_is_exactly_the_omitted_findings_blocking() {
    for omitted_blocking in [false, true] {
        let mut ledger = findings("Sheet1", "conversion", 250);
        ledger[179].blocking = omitted_blocking;
        cap_ledger(&mut ledger);
        assert_eq!(ledger[100].blocking, omitted_blocking);
        assert!(ledger[..100].iter().all(|finding| !finding.blocking));
    }
    let mut ledger = findings("Sheet1", "conversion", 250);
    ledger[0].blocking = true;
    cap_ledger(&mut ledger);
    assert!(ledger[0].blocking);
    assert!(!ledger[100].blocking);
}

#[test]
fn repeated_capping_and_appends_keep_one_exact_summary() {
    let mut ledger = findings("Sheet1", "conversion", 250);
    cap_ledger(&mut ledger);
    let capped = ledger.clone();
    cap_ledger(&mut ledger);
    assert_eq!(ledger, capped);
    // Recognition survives serialization using the unchanged wire fields.
    ledger = serde_json::from_slice(&serde_json::to_vec(&ledger).unwrap()).unwrap();
    let mut appended = findings("Sheet1", "conversion", 50);
    appended[49].blocking = true;
    ledger.extend(appended);
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 101);
    assert_eq!(&ledger[..100], &capped[..100]);
    assert_eq!(ledger_summary_total(&ledger[100]), Some(300));
    assert!(ledger[100].blocking);
    let capped = ledger.clone();
    cap_ledger(&mut ledger);
    assert_eq!(ledger, capped);
}

#[test]
fn workbook_locations_without_bang_are_independent_keys() {
    let mut ledger = findings("unused", "inventory", 150);
    for finding in &mut ledger {
        finding.location = "workbook".into();
    }
    let mut source = findings("unused", "inventory", 100);
    for finding in &mut source {
        finding.location = "source".into();
    }
    ledger.extend(source.clone());
    cap_ledger(&mut ledger);
    assert_eq!(ledger.len(), 201);
    assert!(
        ledger[..101]
            .iter()
            .all(|finding| finding.location == "workbook")
    );
    assert_eq!(ledger_summary_total(&ledger[100]), Some(150));
    assert_eq!(&ledger[101..], source);
}
