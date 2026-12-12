use std::cell::Cell;

use serde_json::json;

use super::{DesignerResponse, ImportOptions, SourceValue, SpreadsheetImport};
use crate::interop_adapter::import_csv;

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
