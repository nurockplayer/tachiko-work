use super::{CellStyle, SourceCell, SourceValue, infer_column_number_format};

fn cell(value: SourceValue, pattern: Option<&str>) -> Vec<SourceCell> {
    vec![SourceCell {
        value,
        formula: None,
        style: CellStyle {
            number_format: pattern.map(str::to_owned),
            ..CellStyle::default()
        },
    }]
}

#[test]
fn a_styled_blank_does_not_veto_a_uniform_numeric_column() {
    let mut rows = (0..3)
        .map(|index| {
            cell(
                SourceValue::Number {
                    value: f64::from(index),
                },
                Some("#,##0.00"),
            )
        })
        .collect::<Vec<_>>();
    rows.push(cell(SourceValue::Empty, Some("General")));
    let inferred = infer_column_number_format(&rows, 0);
    assert!(
        inferred.format.is_some(),
        "the numeric cells agree on #,##0.00"
    );
    assert!(!inferred.rejected);
}

#[test]
fn mixed_numeric_formats_still_drop_the_column_format() {
    let rows = vec![
        cell(SourceValue::Number { value: 1.0 }, Some("#,##0.00")),
        cell(SourceValue::Number { value: 2.0 }, Some("0%")),
    ];
    let inferred = infer_column_number_format(&rows, 0);
    assert!(inferred.format.is_none());
    assert!(inferred.rejected);
}
