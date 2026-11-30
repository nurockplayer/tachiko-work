use super::{
    BTreeMap, Document, Entity, Expression, FieldDefinition, FieldRef, FieldType, Number, Schema,
    Value, excel_extremum,
};

#[test]
fn required_references_stay_plain_and_optional_same_row_references_are_guarded() {
    let mut document = Document::empty("extremum", "Extremum");
    document.schemas.insert(
        "items".into(),
        Schema {
            headerless: false,
            id: "items".into(),
            key: "items".into(),
            display_name: None,
            field_order: None,
            fields: BTreeMap::from([(
                "n".into(),
                FieldDefinition {
                    id: "n".into(),
                    key: "n".into(),
                    display_name: None,
                    number_format: None,
                    date_format: None,
                    field_type: FieldType::Number,
                    required: true,
                    constraint: tachiko_workspace_engine::FieldConstraint::None,
                },
            )]),
        },
    );
    document.entities.insert(
        "row".into(),
        Entity {
            rank: None,
            id: "row".into(),
            key: "row".into(),
            schema: "items".into(),
            fields: BTreeMap::from([("n".into(), Value::Number(Number::new(3.0).unwrap()))]),
        },
    );
    let owner = FieldRef::new("row", "result");
    for reference in [
        Expression::Reference(FieldRef::new("row", "n")),
        Expression::SameRowReference("n".into()),
    ] {
        let expression = Expression::Minimum {
            left: Box::new(reference),
            right: Box::new(Expression::Number(Number::new(5.0).unwrap())),
        };
        assert_eq!(
            excel_extremum(expression.clone(), &owner, &document).unwrap(),
            expression
        );
    }
    document
        .schemas
        .get_mut("items")
        .unwrap()
        .fields
        .get_mut("n")
        .unwrap()
        .required = false;
    let expression = Expression::Maximum {
        left: Box::new(Expression::SameRowReference("n".into())),
        right: Box::new(Expression::Number(Number::new(5.0).unwrap())),
    };
    assert!(matches!(
        excel_extremum(expression, &owner, &document).unwrap(),
        Expression::If { .. }
    ));
}

#[test]
fn required_date_reference_exports_bare() {
    let owner = FieldRef::new("row", "result");
    let addresses = BTreeMap::from([(
        FieldRef::new("row", "d"),
        super::ExportCell::new("Data".into(), "A".into(), 2, Some(FieldType::Date), false),
    )]);
    let expression = Expression::DatePart {
        part: tachiko_semantic_core::DatePartKind::Year,
        operand: Box::new(Expression::SameRowReference("d".into())),
    };
    assert_eq!(
        super::export_expression(&expression, &owner, &addresses, &BTreeMap::new()).unwrap(),
        "YEAR(A2)"
    );
}
