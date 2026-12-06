use tachiko_formula_engine::{CalculationOutcome, calculate_complete};
use tachiko_workspace_engine::{
    ColumnCriterion, ComparisonOperator, ConditionalAggregate, FieldRef, RowRank,
};

use super::{ColumnRef, Date, Document, Expression, FieldType, Number, Value};
use super::{add_table, export, field, host_for, xml};

fn number(value: f64) -> Expression {
    Expression::Number(Number::new(value).unwrap())
}

fn numeric(value: f64) -> Value {
    Value::Number(Number::new(value).unwrap())
}

fn reference(field: &str) -> Expression {
    Expression::SameRowReference(field.into())
}

#[test]
fn number_iferror_catches_countif_auto_criterion_cell_error() {
    let mut document = Document::empty("auto-formulas", "Auto formulas");
    add_table(
        &mut document,
        "auto",
        "auto",
        "Auto",
        vec![
            field("criterion", FieldType::Auto, false),
            field("result", FieldType::Number, true),
        ],
        vec![vec![
            Some(Value::Formula(Expression::Divide {
                left: Box::new(number(1.0)),
                right: Box::new(number(0.0)),
            })),
            Some(Value::Formula(Expression::IfError {
                value: Box::new(Expression::ColumnConditional {
                    aggregate: Box::new(ConditionalAggregate::Count),
                    criteria: vec![ColumnCriterion {
                        column: ColumnRef::new("auto", "criterion"),
                        operator: ComparisonOperator::Equal,
                        value: Some(Box::new(number(1.0))),
                    }],
                }),
                fallback: Box::new(number(77.0)),
            })),
        ]],
    );
    let outcome = calculate_complete(&document);
    let CalculationOutcome::Complete(calculation) = outcome else {
        panic!("IFERROR must catch the criterion cell error: {outcome:?}");
    };
    assert_eq!(
        calculation.value(&FieldRef::new("auto-r000", "result")),
        Number::new(77.0).ok()
    );
}

fn lookup(key: Box<Expression>, result: &str, fallback: Option<Box<Expression>>) -> Expression {
    Expression::Lookup {
        rows: None,
        key,
        key_column: ColumnRef::new("auto", "a-key"),
        result_column: ColumnRef::new("auto", result),
        if_missing: fallback,
    }
}

fn assert_value_only(document: Document, expected: &[(&str, &str)]) {
    let mut host = host_for(document);
    let (reply, bytes) = export(&mut host, "resident/0", "auto", "xlsx");
    assert_eq!(reply["status"], "ok", "{reply}");
    let sheet = xml(&bytes.unwrap(), "xl/worksheets/sheet1.xml");
    let ledger = reply["response"]["payload"]["ledger"].as_array().unwrap();
    for (field, cell) in expected {
        assert!(sheet.contains(cell), "{cell} absent from {sheet}");
        let location = format!("collection auto/field {field}/row auto-r000");
        assert!(
            ledger.iter().any(|finding| {
                finding["code"] == "native_tables_formula_value_only"
                    && finding["location"] == location
                    && finding["message"]
                        .as_str()
                        .unwrap()
                        .contains("will not recalculate")
            }),
            "missing value-only disclosure for {field}: {ledger:?}"
        );
    }
}

#[test]
fn native_xlsx_auto_lookup_preserves_literal_wildcard_and_typed_errors() {
    let missing = || Value::Formula(lookup(Box::new(number(999.0)), "e-support", None));
    let divide_by_zero = Value::Formula(Expression::Divide {
        left: Box::new(number(1.0)),
        right: Box::new(number(0.0)),
    });
    for (keys, results, needle, fallback, cell) in [
        (
            [Value::Text("before".into()), Value::Text("*".into())],
            [numeric(4.0), numeric(9.0)],
            Value::Text("*".into()),
            None,
            r#"<c r="D2" s="0" t="n"><v>9</v></c>"#,
        ),
        (
            [numeric(1.0), numeric(2.0)],
            [Value::Text("9".into()), numeric(4.0)],
            numeric(1.0),
            None,
            r#"<c r="D2" s="0" t="e"><v>#VALUE!</v></c>"#,
        ),
        (
            [numeric(1.0), numeric(2.0)],
            [numeric(9.0), divide_by_zero],
            numeric(1.0),
            None,
            r#"<c r="D2" s="0" t="e"><v>#DIV/0!</v></c>"#,
        ),
        (
            [numeric(1.0), numeric(2.0)],
            [missing(), numeric(4.0)],
            numeric(1.0),
            Some(Box::new(number(77.0))),
            r#"<c r="D2" s="0" t="e"><v>#N/A</v></c>"#,
        ),
    ] {
        let [first_key, second_key] = keys;
        let [first_result, second_result] = results;
        let mut document = Document::empty("auto-formulas", "Auto formulas");
        add_table(
            &mut document,
            "auto",
            "auto",
            "Auto",
            ["a-key", "b-result", "c-needle", "d-lookup", "e-support"]
                .map(|id| field(id, FieldType::Auto, false))
                .to_vec(),
            vec![
                vec![
                    Some(first_key),
                    Some(first_result),
                    Some(needle),
                    Some(Value::Formula(lookup(
                        Box::new(reference("c-needle")),
                        "b-result",
                        fallback,
                    ))),
                    Some(numeric(1.0)),
                ],
                vec![
                    Some(second_key),
                    Some(second_result),
                    None,
                    None,
                    Some(numeric(2.0)),
                ],
            ],
        );
        assert_value_only(document, &[("d-lookup", cell)]);
    }
}

#[test]
fn native_xlsx_auto_lookup_with_reordered_duplicate_keys_exports_cached_value() {
    let mut document = Document::empty("duplicate-keys", "Duplicate keys");
    add_table(
        &mut document,
        "auto",
        "auto",
        "Auto",
        ["a-key", "b-result", "c-lookup"]
            .map(|id| field(id, FieldType::Auto, false))
            .to_vec(),
        vec![
            vec![
                Some(numeric(2.0)),
                Some(numeric(10.0)),
                Some(Value::Formula(lookup(
                    Box::new(number(2.0)),
                    "b-result",
                    None,
                ))),
            ],
            vec![Some(Value::Formula(number(2.0))), Some(numeric(20.0)), None],
        ],
    );
    document.entities.get_mut("auto-r001").unwrap().rank = Some(RowRank::new("a1").unwrap());
    assert_value_only(
        document,
        &[("c-lookup", r#"<c r="C3" s="0" t="n"><v>10</v></c>"#)],
    );
}

#[test]
fn native_xlsx_numeric_lookup_miss_against_date_key_exports_cached_error() {
    let mut document = Document::empty("date-key", "Date key");
    add_table(
        &mut document,
        "auto",
        "auto",
        "Auto",
        ["a-key", "b-result", "c-lookup"]
            .map(|id| field(id, FieldType::Auto, false))
            .to_vec(),
        vec![vec![
            Some(Value::Date(Date::parse("2011-07-05").unwrap())),
            Some(numeric(20.0)),
            Some(Value::Formula(lookup(
                Box::new(number(40729.0)),
                "b-result",
                None,
            ))),
        ]],
    );
    assert_value_only(
        document,
        &[("c-lookup", r#"<c r="C2" s="0" t="e"><v>#N/A</v></c>"#)],
    );
}

#[test]
fn native_xlsx_auto_comparison_and_extrema_preserve_work_results() {
    let guarded = |operand, extremum| {
        Value::Formula(Expression::If {
            condition: Box::new(Expression::IsBlank(Box::new(reference(operand)))),
            then_value: Box::new(number(0.0)),
            else_value: Box::new(extremum),
        })
    };
    let mut document = Document::empty("auto-formulas", "Auto formulas");
    add_table(
        &mut document,
        "auto",
        "auto",
        "Auto",
        ["a-text", "b-bool", "c-compare", "d-min", "e-max"]
            .map(|id| field(id, FieldType::Auto, false))
            .to_vec(),
        vec![vec![
            Some(Value::Text("2".into())),
            Some(Value::Boolean(true)),
            Some(Value::Formula(Expression::Compare {
                operator: ComparisonOperator::Equal,
                left: Box::new(reference("a-text")),
                right: Box::new(reference("a-text")),
            })),
            Some(guarded(
                "a-text",
                Expression::Minimum {
                    left: Box::new(reference("a-text")),
                    right: Box::new(number(10.0)),
                },
            )),
            Some(guarded(
                "b-bool",
                Expression::Maximum {
                    left: Box::new(reference("b-bool")),
                    right: Box::new(number(0.0)),
                },
            )),
        ]],
    );
    assert_value_only(
        document,
        &[
            ("c-compare", r#"<c r="C2" s="0" t="e"><v>#VALUE!</v></c>"#),
            ("d-min", r#"<c r="D2" s="0" t="n"><v>2</v></c>"#),
            ("e-max", r#"<c r="E2" s="0" t="n"><v>1</v></c>"#),
        ],
    );
}
