use std::collections::BTreeMap;

use tachiko_formula_engine::{
    CalculatedValue, CalculationOutcome, FormulaBindError, bind_expression, calculate_complete,
    parse_expression, project_expression,
};
use tachiko_semantic_core::{
    Date, Document, DocumentId, Entity, EntityId, EntityKey, FieldConstraint, FieldDefinition,
    FieldId, FieldKey, FieldRef, FieldType, Number, Schema, SchemaId, SchemaKey, Value,
    validate_document,
};

fn definition(id: &str, field_type: FieldType, required: bool) -> FieldDefinition {
    FieldDefinition {
        id: FieldId::from(id),
        key: FieldKey::from(id),
        display_name: None,
        field_type,
        required,
        constraint: FieldConstraint::None,
        number_format: None,
        date_format: None,
    }
}

fn document() -> Document {
    let mut fields = BTreeMap::new();
    let mut values = BTreeMap::new();
    for (id, date) in [
        ("d", "2026-11-12"),
        ("end", "2026-12-01"),
        ("sunday", "2026-11-15"),
        ("min", "0001-01-01"),
        ("max", "9999-12-31"),
        ("leap_start", "2024-02-28"),
        ("leap_end", "2024-03-01"),
        ("old_start", "1900-02-28"),
        ("old_end", "1900-03-01"),
    ] {
        fields.insert(FieldId::from(id), definition(id, FieldType::Date, true));
        values.insert(FieldId::from(id), Value::Date(Date::parse(date).unwrap()));
    }
    fields.insert(
        FieldId::from("opt"),
        definition("opt", FieldType::Date, false),
    );
    fields.insert(
        FieldId::from("text"),
        definition("text", FieldType::Text, false),
    );
    fields.insert(
        FieldId::from("category"),
        definition("category", FieldType::Text, true),
    );
    values.insert(FieldId::from("category"), Value::Text("Bulk".into()));
    fields.insert(
        "quantity".into(),
        definition("quantity", FieldType::Number, true),
    );
    values.insert("quantity".into(), Value::Number(Number::new(4.0).unwrap()));
    fields.insert(
        FieldId::from("output"),
        definition("output", FieldType::Number, true),
    );
    values.insert(
        FieldId::from("output"),
        Value::Number(Number::new(0.0).unwrap()),
    );
    let schema = Schema {
        headerless: false,
        field_order: None,
        id: SchemaId::from("schema"),
        key: SchemaKey::from("row"),
        display_name: None,
        fields,
    };
    let entity = Entity {
        rank: None,
        id: EntityId::from("r"),
        key: EntityKey::from("r"),
        schema: SchemaId::from("schema"),
        fields: values,
    };
    Document {
        id: DocumentId::from("date-parts"),
        title: "Date parts".to_owned(),
        schemas: BTreeMap::from([(SchemaId::from("schema"), schema)]),
        entities: BTreeMap::from([(EntityId::from("r"), entity)]),
        authored_formulas: BTreeMap::new(),
        retained_excel_formulas: BTreeMap::new(),
        keyed_grouped_sum_definitions: BTreeMap::new(),
    }
}

fn calculate(source: &str) -> CalculationOutcome {
    calculate_typed(source, FieldType::Number)
}

fn calculate_typed(source: &str, kind: FieldType) -> CalculationOutcome {
    let mut document = document();
    document
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("output")
        .unwrap()
        .field_type = kind;
    let owner = FieldRef::new("r", "output");
    let expression =
        bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap();
    document
        .entities
        .get_mut("r")
        .unwrap()
        .fields
        .insert(FieldId::from("output"), Value::Formula(expression));
    let diagnostics = validate_document(&document);
    assert!(diagnostics.is_empty(), "{source}: {diagnostics:?}");
    calculate_complete(&document)
}

#[test]
fn typed_excel_functions_calculate_in_declared_columns() {
    for (source, expected) in [
        (r#"IF(4 >= 4, "Bulk", "Retail")"#, "Bulk"),
        (r#"IF(3 >= 4, "Bulk", "Retail")"#, "Retail"),
        (
            r#"IF([.category]="Bulk", "Wholesale", "Retail")"#,
            "Wholesale",
        ),
        (
            r#"IF("RETAIL"=[r.category], "Wholesale", "Retail")"#,
            "Retail",
        ),
        (
            r#"IF([.category]<>"BULK", "Retail", "Wholesale")"#,
            "Wholesale",
        ),
        (r#"IF(4 >= 4, "Got ""it""", "Retail")"#, "Got \"it\""),
        (r#"TEXT([.d], "mmm yyyy")"#, "Nov 2026"),
        (
            r#"TEXT(DATE(2026,11,1), "dddd ddd mmmm mm dd d yy yyyy")"#,
            "Sunday Sun November 11 01 1 26 2026",
        ),
        (r#"TEXT(12.5, "0")"#, "13"),
        (r#"TEXT(12.345, "0.00")"#, "12.35"),
        (r##"TEXT(-1234, "#,##0")"##, "-1,234"),
        (r#"TEXT(0.125, "0%")"#, "13%"),
        (r#"TEXT(10, "0.00"" USD""")"#, "10.00 USD"),
    ] {
        assert_typed_value(
            source,
            FieldType::Text,
            CalculatedValue::Text(expected.into()),
        );
    }
    for source in ["DATE(2026,11,1)", "DATE(126,10,32)"] {
        assert_typed_value(
            source,
            FieldType::Date,
            CalculatedValue::Date(Date::new(2026, 11, 1).unwrap()),
        );
    }
}

#[test]
fn date_constructor_offset_binds_in_a_date_column() {
    assert_typed_value(
        "DATE(2026,11,1)+7",
        FieldType::Date,
        CalculatedValue::Date(Date::new(2026, 11, 8).unwrap()),
    );
}

#[test]
fn date_constructor_difference_binds_in_a_number_column() {
    assert_typed_value(
        "DATE(2026,11,8)-DATE(2026,11,1)",
        FieldType::Number,
        CalculatedValue::Number(Number::new(7.0).unwrap()),
    );
}

#[test]
fn nested_text_if_comparison_binds_in_a_number_column() {
    assert_typed_value(
        r#"IF(IF(1=1,"Bulk","Retail")="Bulk",1,0)"#,
        FieldType::Number,
        CalculatedValue::Number(Number::new(1.0).unwrap()),
    );
}

#[test]
fn if_branches_read_the_referenced_field_type() {
    for (source, expected) in [
        (r#"IF(4>=4,[.category],"Retail")"#, "Bulk"),
        (r#"IF(1=1,[r.category],"Retail")"#, "Bulk"),
        (r#"IF(3>=4,[r.category],"Retail")"#, "Retail"),
    ] {
        assert_typed_value(
            source,
            FieldType::Text,
            CalculatedValue::Text(expected.into()),
        );
    }
    assert_typed_value(
        "IF(4>=4,[.quantity],0)",
        FieldType::Number,
        CalculatedValue::Number(Number::new(4.0).unwrap()),
    );
}

#[test]
fn typed_functions_and_comparisons_use_reference_types() {
    assert_typed_value(
        r#"IF([.category]=[r.category],"Equal","Different")"#,
        FieldType::Text,
        CalculatedValue::Text("Equal".into()),
    );
    assert_typed_value(
        "DATE(2026,11,[.quantity])",
        FieldType::Date,
        CalculatedValue::Date(Date::new(2026, 11, 4).unwrap()),
    );
    let mut document = document();
    let output = document
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .get_mut("output")
        .unwrap();
    output.field_type = FieldType::Text;
    for source in [
        r"IF(4>=4,[.quantity],0)",
        r#"TEXT([.category],"0")"#,
        r#"TEXT(DATE([.d],11,1),"0")"#,
        r#"IF([.category]=[.quantity],"Equal","Different")"#,
    ] {
        let bound = bind_expression(
            &document,
            &FieldRef::new("r", "output"),
            &parse_expression(source).unwrap(),
        );
        assert!(
            matches!(bound, Err(FormulaBindError::TypeMismatch { .. })),
            "{source}: {bound:?}"
        );
    }
}

#[test]
fn if_accepts_unknown_auto_references_and_reads_known_auto_types() {
    let mut document = document();
    let fields = &mut document.schemas.get_mut("schema").unwrap().fields;
    fields.get_mut("category").unwrap().field_type = FieldType::Auto;
    fields.get_mut("opt").unwrap().field_type = FieldType::Auto;
    fields.get_mut("output").unwrap().field_type = FieldType::Text;
    let owner = FieldRef::new("r", "output");
    for source in [
        r#"IF(4>=4,[.category],"Retail")"#,
        r#"IF(3>=4,[.opt],"Bulk")"#,
    ] {
        let expression =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap();
        document
            .entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert("output".into(), Value::Formula(expression));
        let CalculationOutcome::Complete(result) = calculate_complete(&document) else {
            panic!("calculation failed: {source}");
        };
        assert_eq!(
            result.calculated_value(&owner),
            Some(CalculatedValue::Text("Bulk".into()))
        );
    }
}

#[test]
fn blank_optional_text_equals_only_empty_string() {
    for source in [
        r#"IF([.text]="Bulk", "Wholesale", "Retail")"#,
        r#"IF([.text]="", "Retail", "Wholesale")"#,
    ] {
        assert_typed_value(
            source,
            FieldType::Text,
            CalculatedValue::Text("Retail".into()),
        );
    }
}

#[test]
fn blank_optional_text_differs_from_nonempty_text() {
    for source in [
        r#"IF([.text]<>"Bulk", "Retail", "Wholesale")"#,
        r#"IF(""<>[r.text], "Wholesale", "Retail")"#,
    ] {
        assert_typed_value(
            source,
            FieldType::Text,
            CalculatedValue::Text("Retail".into()),
        );
    }
}

fn assert_typed_value(source: &str, kind: FieldType, expected: CalculatedValue) {
    let CalculationOutcome::Complete(result) = calculate_typed(source, kind) else {
        panic!("calculation failed: {source}");
    };
    assert_eq!(
        result.calculated_value(&FieldRef::new("r", "output")),
        Some(expected),
        "{source}"
    );
}

#[test]
fn date_functions_calculate_and_compose() {
    for (source, expected) in [
        ("YEAR([r.d])", 2026.0),
        ("MONTH([r.d])", 11.0),
        ("DAY([r.d])", 12.0),
        ("YEAR([r.min])", 1.0),
        ("MONTH([r.min])", 1.0),
        ("DAY([r.min])", 1.0),
        ("YEAR([r.max])", 9999.0),
        ("MONTH([r.max])", 12.0),
        ("DAY([r.max])", 31.0),
        ("WEEKDAY([r.d])", 5.0),
        ("WEEKDAY([r.d], 2)", 4.0),
        ("WEEKDAY([r.d], 3)", 3.0),
        ("WEEKDAY([r.sunday])", 1.0),
        ("WEEKDAY([r.sunday], 2)", 7.0),
        ("WEEKDAY([r.sunday], 3)", 6.0),
        ("DAYS([r.end], [r.d])", 19.0),
        ("DAYS([r.d], [r.end])", -19.0),
        ("DAYS([r.leap_end], [r.leap_start])", 2.0),
        ("DAYS([r.old_end], [r.old_start])", 1.0),
        ("DAYS([r.end], [r.d]) * 8", 152.0),
        ("IF(MONTH([r.end]) = 12, 1, 0)", 1.0),
    ] {
        let CalculationOutcome::Complete(result) = calculate(source) else {
            panic!("calculation failed: {source}");
        };
        assert_eq!(
            result.value(&FieldRef::new("r", "output")).unwrap(),
            Number::new(expected).unwrap(),
            "{source}"
        );
    }
}

#[test]
fn date_subtraction_composes_with_numeric_operators_and_functions() {
    for (source, expected) in [
        ("([r.end] - [r.d]) * 2", 38.0),
        ("ROUND([r.end] - [r.d], 0)", 19.0),
        ("IFERROR([r.end] - [r.d], 0)", 19.0),
        ("ABS([r.d] - [r.end])", 19.0),
        ("IF([r.end] - [r.d] = 19, 1, 0)", 1.0),
    ] {
        let CalculationOutcome::Complete(result) = calculate(source) else {
            panic!("calculation failed: {source}");
        };
        assert_eq!(
            result.value(&FieldRef::new("r", "output")).unwrap(),
            Number::new(expected).unwrap(),
            "{source}"
        );
    }
}

#[test]
fn date_functions_accept_calculated_dates() {
    for (source, expected) in [
        ("MONTH([.later])", 11.0),
        ("WEEKDAY([.later])", 5.0),
        ("DAYS([.later], [.d])", 7.0),
    ] {
        let mut document = document();
        document
            .schemas
            .get_mut("schema")
            .unwrap()
            .fields
            .insert("later".into(), definition("later", FieldType::Date, true));
        let later = FieldRef::new("r", "later");
        let expression =
            bind_expression(&document, &later, &parse_expression("[.d] + 7").unwrap()).unwrap();
        document
            .entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert("later".into(), Value::Formula(expression));
        let owner = FieldRef::new("r", "output");
        let expression =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap();
        document
            .entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert("output".into(), Value::Formula(expression));
        let CalculationOutcome::Complete(result) = calculate_complete(&document) else {
            panic!("calculation failed: {source}");
        };
        assert_eq!(
            result.value(&owner).unwrap(),
            Number::new(expected).unwrap(),
            "{source}"
        );
    }
}

#[test]
fn date_arguments_are_restricted_and_projection_round_trips() {
    let document = document();
    let owner = FieldRef::new("r", "output");
    for source in [
        "YEAR([r.output])",
        "YEAR(1+2)",
        "YEAR([r.text])",
        "WEEKDAY([r.d], 4)",
        "WEEKDAY([r.d], [r.output])",
    ] {
        let expression = parse_expression(source).unwrap();
        assert!(
            bind_expression(&document, &owner, &expression).is_err(),
            "{source}"
        );
    }
    for source in ["YEAR([r.output])", "YEAR(1+2)", "YEAR([r.text])"] {
        let error =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("YEAR requires a Date field reference")
        );
    }
    for source in [
        "WEEKDAY([r.d], 4)",
        "WEEKDAY([r.d], [r.output])",
        "WEEKDAY([r.d], 11)",
    ] {
        let error =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("WEEKDAY return_type must be 1, 2 or 3")
        );
    }
    let default = bind_expression(
        &document,
        &owner,
        &parse_expression("WEEKDAY([r.d], 1)").unwrap(),
    )
    .unwrap();
    assert_eq!(
        project_expression(&document, &owner, &default).unwrap(),
        "WEEKDAY([r.d])"
    );
    for source in ["DAYS([r.d])", "DAYS([r.d], [r.end], [r.min])"] {
        assert!(parse_expression(source).is_err(), "{source}");
    }
    for source in [
        "YEAR([r.d])",
        "WEEKDAY([r.d])",
        "WEEKDAY([r.d], 2)",
        "DAYS([r.end], [r.d])",
    ] {
        let expression =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap();
        let projected = project_expression(&document, &owner, &expression).unwrap();
        assert_eq!(
            bind_expression(&document, &owner, &parse_expression(&projected).unwrap()).unwrap(),
            expression
        );
    }
}

#[test]
fn optional_blank_date_fails_and_iferror_catches_it() {
    let CalculationOutcome::Failed(failures) = calculate("YEAR([r.opt])") else {
        panic!("blank Date must fail");
    };
    assert!(matches!(
        &failures.failures()[&FieldRef::new("r", "output")],
        tachiko_formula_engine::CalculationFailure::FailedDependencies { dependencies }
            if dependencies.contains(&FieldRef::new("r", "opt"))
    ));
    let CalculationOutcome::Complete(result) = calculate("IFERROR(YEAR([r.opt]), 0)") else {
        panic!("IFERROR did not catch the missing date");
    };
    assert_eq!(
        result.value(&FieldRef::new("r", "output")).unwrap(),
        Number::new(0.0).unwrap()
    );
}

#[test]
fn same_row_date_edits_recalculate_through_retained_state() {
    use std::collections::BTreeSet;
    use tachiko_formula_engine::RetainedCalculationState;

    let mut document = document();
    let owner = FieldRef::new("r", "output");
    let formula =
        bind_expression(&document, &owner, &parse_expression("YEAR([.d])").unwrap()).unwrap();
    document
        .entities
        .get_mut("r")
        .unwrap()
        .fields
        .insert("output".into(), Value::Formula(formula));
    let (mut retained, _) = RetainedCalculationState::rebuild(&document);
    document
        .entities
        .get_mut("r")
        .unwrap()
        .fields
        .insert("d".into(), Value::Date(Date::new(2027, 1, 1).unwrap()));
    let _ = retained.update(&document, &BTreeSet::from([FieldRef::new("r", "d")]));
    let full = calculate_complete(&document);
    assert_eq!(retained.outcome(), full);
    let CalculationOutcome::Complete(calculation) = full else {
        panic!("date update failed");
    };
    assert_eq!(
        calculation.value(&owner).unwrap(),
        Number::new(2027.0).unwrap()
    );
    assert!(calculation.dependencies()[&owner].contains(&FieldRef::new("r", "d")));
}

#[test]
fn date_outcomes_recalculate_through_date_references() {
    use std::collections::BTreeSet;
    use tachiko_formula_engine::{CalculatedValue, RetainedCalculationState};

    let mut doc = document();
    for (field, source) in [
        ("end", "[r.d] + 7"),
        ("sunday", "[r.end]"),
        ("output", "[r.end] - [r.d]"),
    ] {
        let owner = FieldRef::new("r", field);
        let expression = bind_expression(&doc, &owner, &parse_expression(source).unwrap()).unwrap();
        doc.entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert(FieldId::from(field), Value::Formula(expression));
    }
    let (mut retained, _) = RetainedCalculationState::rebuild(&doc);
    assert_eq!(
        retained.calculated_value(&FieldRef::new("r", "sunday")),
        Some(CalculatedValue::Date(Date::parse("2026-11-19").unwrap()))
    );
    assert_eq!(
        retained.value(&FieldRef::new("r", "output")),
        Some(Number::new(7.0).unwrap())
    );
    doc.entities.get_mut("r").unwrap().fields.insert(
        FieldId::from("d"),
        Value::Date(Date::parse("2026-12-26").unwrap()),
    );
    let _ = retained.update(&doc, &BTreeSet::from([FieldRef::new("r", "d")]));
    assert_eq!(
        retained.calculated_value(&FieldRef::new("r", "sunday")),
        Some(CalculatedValue::Date(Date::parse("2027-01-02").unwrap()))
    );
    assert_eq!(retained.outcome(), calculate_complete(&doc));
}

#[test]
fn date_arithmetic_uses_whole_days_and_checks_range() {
    use tachiko_formula_engine::{CalculatedValue, CalculationFailure};

    for (source, expected) in [
        ("[r.d] - 7", "2026-11-05"),
        ("7 + [r.d]", "2026-11-19"),
        ("[r.leap_start] + 1", "2024-02-29"),
    ] {
        let mut doc = document();
        let owner = FieldRef::new("r", "end");
        let expression = bind_expression(&doc, &owner, &parse_expression(source).unwrap()).unwrap();
        doc.entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert(FieldId::from("end"), Value::Formula(expression));
        let CalculationOutcome::Complete(calculation) = calculate_complete(&doc) else {
            panic!("{source} must calculate")
        };
        assert_eq!(
            calculation.calculated_value(&owner),
            Some(CalculatedValue::Date(Date::parse(expected).unwrap()))
        );
    }
    for (source, expected) in [
        ("[r.d] + 0.5", CalculationFailure::TypeMismatch),
        ("[r.max] + 1", CalculationFailure::NonFiniteResult),
        ("[r.min] - 1", CalculationFailure::NonFiniteResult),
    ] {
        let mut doc = document();
        let owner = FieldRef::new("r", "end");
        let expression = bind_expression(&doc, &owner, &parse_expression(source).unwrap()).unwrap();
        doc.entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert(FieldId::from("end"), Value::Formula(expression));
        let CalculationOutcome::Failed(failures) = calculate_complete(&doc) else {
            panic!("{source} must fail")
        };
        assert_eq!(failures.failures().get(&owner), Some(&expected));
    }
}

#[test]
fn iferror_selects_tagged_dates_before_declared_type_checks() {
    for (source, expected) in [
        ("IFERROR([r.d] + 7, [r.d])", "2026-11-19"),
        ("IFERROR([r.d] + 0.5, [r.d])", "2026-11-12"),
        ("IFERROR([r.d], [r.d] + 0.5)", "2026-11-12"),
    ] {
        let mut document = document();
        let owner = FieldRef::new("r", "end");
        let expression =
            bind_expression(&document, &owner, &parse_expression(source).unwrap()).unwrap();
        document
            .entities
            .get_mut("r")
            .unwrap()
            .fields
            .insert("end".into(), Value::Formula(expression));
        let CalculationOutcome::Complete(result) = calculate_complete(&document) else {
            panic!("calculation failed: {source}");
        };
        assert_eq!(
            result.calculated_value(&owner),
            Some(tachiko_formula_engine::CalculatedValue::Date(
                expected.parse().unwrap()
            ))
        );
        let (retained, _) = tachiko_formula_engine::RetainedCalculationState::rebuild(&document);
        assert_eq!(retained.outcome(), CalculationOutcome::Complete(result));
    }
    let CalculationOutcome::Failed(result) = calculate("IFERROR([r.d], 0)") else {
        panic!("a successful Date must not be replaced with numeric fallback");
    };
    assert_eq!(
        result.failures()[&FieldRef::new("r", "output")],
        tachiko_formula_engine::CalculationFailure::TypeMismatch
    );
}
