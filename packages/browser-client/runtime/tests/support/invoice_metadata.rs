use tachiko_designer_runtime::interop_adapter::{
    SourceCell, SourceColumn, SourceLayout, SourceSheet, SourceValue, SourceWorkbook,
    export_xlsx,
};

pub(super) fn text(value: &str) -> SourceCell {
    cell(SourceValue::Text {
        value: value.into(),
    })
}

pub(super) fn number(value: f64) -> SourceCell {
    cell(SourceValue::Number { value })
}

fn cell(value: SourceValue) -> SourceCell {
    SourceCell {
        value,
        ..SourceCell::default()
    }
}

pub(super) fn xlsx(width: usize, mut rows: Vec<Vec<SourceCell>>) -> Vec<u8> {
    for row in &mut rows {
        row.resize(width, SourceCell::default());
    }
    export_xlsx(&SourceWorkbook {
        sheets: vec![SourceSheet {
            name: "Invoice".into(),
            has_header: false,
            columns: (0..width)
                .map(|index| SourceColumn {
                    name: format!("Column {}", index + 1),
                    width: None,
                    number_format: None,
                })
                .collect(),
            rows,
            layout: SourceLayout::default(),
        }],
        ledger: Vec::new(),
    })
    .unwrap()
}

pub(super) fn invoices() -> impl Iterator<Item = (&'static [&'static str], usize, Vec<u8>)> {
    [
        (
            ["Item", "Amount"].as_slice(),
            vec![vec![text("Date"), text("2026-12-04")]],
        ),
        (
            ["Item", "Qty", "Unit price", "Tax", "Amount"].as_slice(),
            vec![
                vec![text("Customer"), text("Acme")],
                vec![text("Reference:"), number(42.0)],
            ],
        ),
    ]
    .into_iter()
    .map(|(columns, metadata)| (columns, metadata.len() + 2, invoice(columns, metadata)))
}

fn invoice(columns: &[&str], metadata: Vec<Vec<SourceCell>>) -> Vec<u8> {
    let mut rows = vec![vec![text("Invoice title")]];
    rows.extend(metadata);
    rows.push(vec![]);
    rows.push(columns.iter().map(|name| text(name)).collect());
    rows.extend(records(columns.len()));
    xlsx(columns.len(), rows)
}

pub(super) fn records(width: usize) -> Vec<Vec<SourceCell>> {
    [("Paper", 12.0), ("Ink", 24.0)]
        .into_iter()
        .map(|(item, amount)| {
            let mut row = vec![number(amount); width];
            row[0] = text(item);
            row
        })
        .collect()
}
