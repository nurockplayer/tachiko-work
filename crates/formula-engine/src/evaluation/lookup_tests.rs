use std::collections::{BTreeMap, BTreeSet};

use tachiko_semantic_core::{
    ColumnRef, Document, Entity, Expression, FieldConstraint, FieldDefinition, FieldRef, FieldType,
    Number, RowRank, Schema, Value,
};

use crate::{CalculationOutcome, RetainedCalculationState, calculate_complete};

use super::LOOKUP_INDEX_BUILDS;

fn field(id: &str) -> FieldDefinition {
    FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        field_type: FieldType::Number,
        required: false,
        constraint: FieldConstraint::None,
        number_format: None,
        date_format: None,
    }
}

pub(super) fn lookup_fixture(count: u32, rows: Option<(u32, u32)>) -> Document {
    let mut doc = Document::empty("indexed-lookup", "Indexed lookup");
    for (id, fields) in [("table", vec!["key", "value"]), ("summary", vec!["result"])] {
        doc.schemas.insert(
            id.into(),
            Schema {
                headerless: false,
                id: id.into(),
                key: id.into(),
                display_name: None,
                field_order: None,
                fields: fields
                    .into_iter()
                    .map(|id| (id.into(), field(id)))
                    .collect(),
            },
        );
    }
    for index in 0..count {
        let number = Number::new(f64::from(index)).unwrap();
        let row = format!("row-{index:04}");
        doc.entities.insert(
            row.clone().into(),
            Entity {
                rank: None,
                id: row.clone().into(),
                key: row.into(),
                schema: "table".into(),
                fields: BTreeMap::from([
                    ("key".into(), Value::Number(number)),
                    ("value".into(), Value::Number(number)),
                ]),
            },
        );
        let owner = format!("lookup-{index:04}");
        doc.entities.insert(
            owner.clone().into(),
            Entity {
                rank: None,
                id: owner.clone().into(),
                key: owner.into(),
                schema: "summary".into(),
                fields: BTreeMap::from([(
                    "result".into(),
                    Value::Formula(Expression::Lookup {
                        rows,
                        key: Box::new(Expression::Number(number)),
                        key_column: ColumnRef::new("table", "key"),
                        result_column: ColumnRef::new("table", "value"),
                        if_missing: None,
                    }),
                )]),
            },
        );
    }
    doc
}

#[test]
fn a_thousand_lookup_formulas_share_one_index_each_pass() {
    let doc = lookup_fixture(1_000, None);
    LOOKUP_INDEX_BUILDS.with(|builds| builds.set(0));
    for _ in 0..2 {
        let CalculationOutcome::Complete(calculation) = calculate_complete(&doc) else {
            panic!("all keys match")
        };
        for index in 0..1_000 {
            assert_eq!(
                calculation.value(&FieldRef::new(format!("lookup-{index:04}"), "result")),
                Some(Number::new(f64::from(index)).unwrap())
            );
        }
        assert_eq!(LOOKUP_INDEX_BUILDS.with(|builds| builds.replace(0)), 1);
    }
}

#[test]
fn a_thousand_finite_lookup_formulas_share_one_index_each_pass() {
    let doc = lookup_fixture(1_000, Some((1, 1_000)));
    LOOKUP_INDEX_BUILDS.with(|builds| builds.set(0));
    for _ in 0..2 {
        let CalculationOutcome::Complete(calculation) = calculate_complete(&doc) else {
            panic!("all keys match inside the span")
        };
        assert_eq!(LOOKUP_INDEX_BUILDS.with(|builds| builds.replace(0)), 1);
        for index in 0..1_000 {
            assert_eq!(
                calculation.value(&FieldRef::new(format!("lookup-{index:04}"), "result")),
                Some(Number::new(f64::from(index)).unwrap())
            );
        }
    }
}

#[test]
fn finite_lookup_scopes_are_isolated_and_rebuilt_after_row_edits() {
    let mut doc = lookup_fixture(3, None);
    for (index, span) in [Some((1, 1)), Some((2, 2)), None].into_iter().enumerate() {
        let row = doc
            .entities
            .get_mut(format!("row-{index:04}").as_str())
            .unwrap();
        row.fields
            .insert("key".into(), Value::Number(Number::default()));
        let formula = doc
            .entities
            .get_mut(format!("lookup-{index:04}").as_str())
            .unwrap();
        let Some(Value::Formula(Expression::Lookup { key, rows, .. })) =
            formula.fields.get_mut("result")
        else {
            panic!("fixture must contain a lookup")
        };
        **key = Expression::Number(Number::default());
        *rows = span;
    }
    LOOKUP_INDEX_BUILDS.with(|builds| builds.set(0));
    let (mut state, _) = RetainedCalculationState::rebuild(&doc);
    let assert_results = |state: &RetainedCalculationState, expected: [f64; 3]| {
        assert_eq!(LOOKUP_INDEX_BUILDS.with(|builds| builds.replace(0)), 3);
        for (index, expected) in expected.into_iter().enumerate() {
            assert_eq!(
                state.value(&FieldRef::new(format!("lookup-{index:04}"), "result")),
                Some(Number::new(expected).unwrap())
            );
        }
    };
    assert_results(&state, [0.0, 1.0, 0.0]);

    doc.entities
        .get_mut("row-0001")
        .unwrap()
        .fields
        .insert("value".into(), Value::Number(Number::new(9.0).unwrap()));
    let _ = state.update(&doc, &BTreeSet::from([FieldRef::new("row-0001", "value")]));
    assert_results(&state, [0.0, 9.0, 0.0]);

    doc.entities.get_mut("row-0002").unwrap().rank = Some(RowRank::new("A").unwrap());
    let _ = state.update(&doc, &BTreeSet::from([FieldRef::new("row-0002", "key")]));
    assert_results(&state, [2.0, 0.0, 0.0]);

    doc.entities.insert(
        "row-new".into(),
        Entity {
            rank: Some(RowRank::new("B").unwrap()),
            id: "row-new".into(),
            key: "row-new".into(),
            schema: "table".into(),
            fields: BTreeMap::from([
                ("key".into(), Value::Number(Number::default())),
                ("value".into(), Value::Number(Number::new(8.0).unwrap())),
            ]),
        },
    );
    let _ = state.update(
        &doc,
        &BTreeSet::from([
            FieldRef::new("row-new", "key"),
            FieldRef::new("row-new", "value"),
        ]),
    );
    assert_results(&state, [2.0, 8.0, 0.0]);

    doc.entities.remove("row-0002");
    let _ = state.update(
        &doc,
        &BTreeSet::from([
            FieldRef::new("row-0002", "key"),
            FieldRef::new("row-0002", "value"),
        ]),
    );
    assert_results(&state, [8.0, 0.0, 0.0]);
}
