use std::cell::Cell;

use serde_json::json;

use super::{DesignerResponse, ImportOptions, SourceValue, SpreadsheetImport};
use crate::interop_adapter::import_csv;
use crate::{
    DesignerError, DesignerWireReply, MAX_PROJECTION_BYTES, capacity::SessionProfile,
    encode_sized_reply, serialized_projection_bytes,
};

thread_local! {
    static FAIL_ROUND_TRIP: Cell<bool> = const { Cell::new(false) };
}

pub(super) fn round_trip_input(bytes: &[u8]) -> &[u8] {
    if FAIL_ROUND_TRIP.replace(false) {
        &[]
    } else {
        bytes
    }
}

#[test]
fn xlsx_mixed_auto_reports_unexpected_round_trip_error() {
    let mut source = import_csv(b"Score\n80\nlow\n", &ImportOptions::default()).unwrap();
    source.sheets[0].rows[0][0].value = SourceValue::Number { value: 80.0 };
    let mut request = serde_json::from_value::<SpreadsheetImport>(json!({
        "format": "xlsx",
        "csv_options": ImportOptions::default(),
        "selection": {"column_types": [["text"]], "extra_columns": [[]]},
        "occurrence_id": "00000000-0000-4000-8000-000000000859",
        "install": true,
    }))
    .unwrap();
    let (_, legacy) = request.candidate(source.clone()).unwrap();
    let DesignerResponse::Imported(legacy) = legacy else {
        panic!("expected legacy import");
    };

    request.selection.column_types[0][0] = crate::ImportFieldType::Auto;
    FAIL_ROUND_TRIP.set(true);
    let (_, imported) = request.candidate(source).unwrap();
    let DesignerResponse::Imported(mut imported) = imported else {
        panic!("expected successful fallback import");
    };
    assert_eq!(imported.opened, legacy.opened);
    assert_eq!(imported.ledger.len(), legacy.ledger.len() + 1);
    let finding = imported.ledger.pop().unwrap();
    assert!(!finding.blocking);
    assert_eq!(finding.code, "xlsx_auto_promotion_round_trip_failed");
    assert_eq!(
        finding.message,
        "XLSX Auto promotion round-trip re-import failed: Source must contain 1..=2097152 bytes"
    );
    assert_eq!(imported, legacy);
}

#[test]
fn xlsx_mixed_auto_keeps_fallback_within_wire_budget() {
    let mut source = import_csv(
        format!("Score\n80\n{}", "v\n".repeat(40)).as_bytes(),
        &ImportOptions::default(),
    )
    .unwrap();
    source.sheets[0].rows[0][0].value = SourceValue::Number { value: 80.0 };
    source.sheets[0].columns[0].width = Some(12.0);
    let mut request = serde_json::from_value::<SpreadsheetImport>(json!({
        "format": "xlsx",
        "csv_options": ImportOptions::default(),
        "selection": {"column_types": [["text"]], "extra_columns": [[]]},
        "occurrence_id": "00000000-0000-4000-8000-000000000859",
        "install": true,
    }))
    .unwrap();
    let legacy_size = |source: &super::SourceWorkbook| {
        let (runtime, response) = request.candidate(source.clone()).unwrap();
        assert_eq!(runtime.profile, SessionProfile::Ordinary);
        serialized_projection_bytes(&DesignerWireReply::Ok { response }).unwrap()
    };
    let seed_size = legacy_size(&source);
    source.sheets[0].rows[1][0].value = SourceValue::Text { value: "vv".into() };
    let bytes_per_character = legacy_size(&source) - seed_size;
    let rows = &mut source.sheets[0].rows[1..];
    let extra = (MAX_PROJECTION_BYTES - 96 - seed_size) / bytes_per_character;
    let per_row = extra / rows.len();
    let remainder = extra % rows.len();
    for (index, row) in rows.iter_mut().enumerate() {
        row[0].value = SourceValue::Text {
            value: "v".repeat(1 + per_row + usize::from(index < remainder)),
        };
    }
    assert!(legacy_size(&source) >= MAX_PROJECTION_BYTES - 100);
    let (_, legacy) = request.candidate(source.clone()).unwrap();

    request.selection.column_types[0][0] = crate::ImportFieldType::Auto;
    FAIL_ROUND_TRIP.set(true);
    let (runtime, response) = request.candidate(source.clone()).unwrap();
    assert!(
        !FAIL_ROUND_TRIP.replace(false),
        "expected a promotion round trip"
    );
    encode_sized_reply(
        &DesignerWireReply::Ok {
            response: response.clone(),
        },
        runtime.profile,
        Vec::new(),
    )
    .expect("the host must be able to install the fallback");
    assert_eq!(response, legacy);

    source.sheets[0].rows[1][0].value = SourceValue::Text {
        value: "v".repeat(1 + per_row + 256),
    };
    request.selection.column_types[0][0] = crate::ImportFieldType::Text;
    let Err(legacy_error @ DesignerError::ImportCapacityExceeded { .. }) =
        request.candidate(source.clone())
    else {
        panic!("expected over-budget legacy content to be refused");
    };
    request.selection.column_types[0][0] = crate::ImportFieldType::Auto;
    FAIL_ROUND_TRIP.set(true);
    let Err(mixed_error) = request.candidate(source) else {
        panic!("expected over-budget mixed content to be refused");
    };
    assert!(
        !FAIL_ROUND_TRIP.replace(false),
        "expected a promotion round trip"
    );
    assert_eq!(legacy_error.to_string(), mixed_error.to_string());
}
