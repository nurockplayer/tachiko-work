use std::collections::{BTreeMap, BTreeSet};

use super::{
    FormulaReferences, InteropColumnMetadata, InteropMetadata, InteropRowMetadata,
    InteropSheetMetadata, PendingImportFormula, column_source, import_formula_order,
    translated_criterion_kind,
};
use crate::interop_adapter::CriterionKind;
use tachiko_workspace_engine::{
    ColumnRef, Document, Entity, FieldConstraint, FieldDefinition, FieldRef, FieldType, Schema,
};

fn document() -> Document {
    let mut document = Document::empty("dependencies", "Dependencies");
    let fields = ["value", "total"]
        .into_iter()
        .map(|id| {
            (
                id.into(),
                FieldDefinition {
                    id: id.into(),
                    key: id.into(),
                    display_name: None,
                    number_format: None,
                    date_format: None,
                    field_type: FieldType::Number,
                    required: true,
                    constraint: FieldConstraint::None,
                },
            )
        })
        .collect();
    document.schemas.insert(
        "sheet".into(),
        Schema {
            headerless: false,
            id: "sheet".into(),
            key: "sheet".into(),
            display_name: None,
            field_order: None,
            fields,
        },
    );
    for id in ["a", "b", "c", "d"] {
        document.entities.insert(
            id.into(),
            Entity {
                rank: None,
                id: id.into(),
                key: id.into(),
                schema: "sheet".into(),
                fields: BTreeMap::new(),
            },
        );
    }
    document
}

fn formula(cells: &[(&str, &str)], columns: &[(&str, &str)]) -> PendingImportFormula {
    (
        String::new(),
        FormulaReferences {
            cells: cells
                .iter()
                .map(|(row, field)| FieldRef::new(*row, *field))
                .collect(),
            columns: columns
                .iter()
                .map(|(sheet, field)| ColumnRef::new(*sheet, *field))
                .collect(),
            deleted_reference: false,
        },
        (0, 0, 0),
    )
}
#[test]
#[allow(
    clippy::too_many_lines,
    reason = "One fixture compares sparse maps and both canonical binding paths."
)]
fn import_binding_matches_canonical_rebinding_and_reuses_number_slot_maps() {
    use super::{AddressIndex, Number, Value, bind_import_formula, export_a1_maps};
    use tachiko_formula_engine::{
        bind_expression_with_index, parse_expression, project_expression_with_index,
    };
    let mut document = document();
    document
        .schemas
        .get_mut("sheet")
        .unwrap()
        .fields
        .get_mut("value")
        .unwrap()
        .required = false;
    for entity in document.entities.values_mut() {
        for field in ["value", "total"] {
            entity
                .fields
                .insert(field.into(), Value::Number(Number::new(2.0).unwrap()));
        }
    }
    let metadata = InteropMetadata {
        version: 1,
        sheets: vec![InteropSheetMetadata {
            schema_id: "sheet".into(),
            name: "Sheet's".into(),
            has_header: true,
            columns: ["value", "total"]
                .into_iter()
                .map(|id| InteropColumnMetadata {
                    field_id: id.into(),
                    name: id.into(),
                    width: None,
                })
                .collect(),
            rows: ["d", "b", "a", "c"]
                .into_iter()
                .map(|id| InteropRowMetadata {
                    entity_id: id.into(),
                    styles: Vec::new(),
                })
                .collect(),
        }],
    };
    let referenced = BTreeMap::from([
        ("a".into(), BTreeSet::from(["value".into(), "total".into()])),
        ("b".into(), BTreeSet::from(["value".into()])),
    ]);
    let maps = export_a1_maps(&document, &metadata, Some(&referenced), None);
    assert_eq!(maps.0.len(), 3);
    assert_eq!(maps.1.len(), 2);
    assert_eq!(
        maps.0[&FieldRef::new("a", "value")].absolute(),
        "'Sheet''s'!$A$4"
    );
    let index = AddressIndex::build(&document).unwrap();
    let target = FieldRef::new("a", "total");
    let cell = crate::interop_adapter::SourceCell {
        value: crate::interop_adapter::SourceValue::Number { value: 2.0 },
        formula: None,
        style: crate::interop_adapter::CellStyle::default(),
    };
    for source in [
        "[a.value]+1",
        "MIN([a.value],[b.value])",
        "[sheet.value:total]",
    ] {
        bind_import_formula(
            &mut document,
            &index,
            &target,
            source,
            &cell,
            "Sheet!B4",
            &maps,
            &mut Vec::new(),
        )
        .unwrap();
        let Value::Formula(bound) = &document.entities["a"].fields["total"] else {
            panic!("expected bound formula");
        };
        let canonical = project_expression_with_index(&document, &index, &target, bound).unwrap();
        assert_eq!(
            *bound,
            bind_expression_with_index(
                &document,
                &index,
                &target,
                &parse_expression(&canonical).unwrap()
            )
            .unwrap()
        );
        let rebuilt = export_a1_maps(&document, &metadata, None, None);
        for (reference, before) in &maps.0 {
            let after = &rebuilt.0[reference];
            assert_eq!(before.absolute(), after.absolute());
            assert_eq!(before.criterion_type, after.criterion_type);
            assert_eq!(before.optional, after.optional);
        }
        for (reference, before) in &maps.1 {
            let after = &rebuilt.1[reference];
            assert_eq!(before.range, after.range);
            assert_eq!(before.field_type, after.field_type);
        }
    }
    assert!(
        bind_import_formula(
            &mut document,
            &index,
            &target,
            "[missing.value]",
            &cell,
            "Sheet!B4",
            &maps,
            &mut Vec::new()
        )
        .is_err()
    );
}

#[test]
fn column_node_orders_every_formula_before_total_with_lowest_cell_ties() {
    let pending = BTreeMap::from([
        (
            FieldRef::new("a", "total"),
            formula(&[], &[("sheet", "value")]),
        ),
        (FieldRef::new("b", "value"), formula(&[("c", "value")], &[])),
        (FieldRef::new("c", "value"), formula(&[], &[])),
        (FieldRef::new("d", "total"), formula(&[], &[])),
    ]);
    assert_eq!(
        import_formula_order(&pending, &document()).unwrap(),
        vec![
            FieldRef::new("c", "value"),
            FieldRef::new("b", "value"),
            FieldRef::new("a", "total"),
            FieldRef::new("d", "total"),
        ]
    );
}

#[test]
fn total_inside_its_aggregated_column_is_a_cycle() {
    let pending = BTreeMap::from([
        (
            FieldRef::new("a", "value"),
            formula(&[], &[("sheet", "value")]),
        ),
        (FieldRef::new("b", "value"), formula(&[], &[])),
    ]);
    assert_eq!(
        import_formula_order(&pending, &document())
            .unwrap_err()
            .to_string(),
        super::tracker_error("source formulas contain a dependency cycle").to_string()
    );
}

#[test]
fn cell_only_order_matches_repeated_lowest_ready_scan() {
    let pending = BTreeMap::from([
        (FieldRef::new("a", "value"), formula(&[("c", "value")], &[])),
        (
            FieldRef::new("b", "value"),
            formula(&[("external", "value")], &[]),
        ),
        (FieldRef::new("c", "value"), formula(&[("d", "value")], &[])),
        (FieldRef::new("d", "value"), formula(&[], &[])),
    ]);
    assert_eq!(
        import_formula_order(&pending, &document()).unwrap(),
        vec![
            FieldRef::new("b", "value"),
            FieldRef::new("d", "value"),
            FieldRef::new("c", "value"),
            FieldRef::new("a", "value"),
        ]
    );
}

#[test]
fn column_source_records_one_column_independent_of_row_count() {
    for count in [0, 1, 10_000] {
        let metadata = InteropMetadata {
            version: 1,
            sheets: vec![InteropSheetMetadata {
                schema_id: "sheet".into(),
                name: "Sheet".into(),
                has_header: true,
                columns: vec![InteropColumnMetadata {
                    field_id: "value".into(),
                    name: "Value".into(),
                    width: None,
                }],
                rows: (0..count)
                    .map(|row| InteropRowMetadata {
                        entity_id: format!("row-{row}"),
                        styles: Vec::new(),
                    })
                    .collect(),
            }],
        };
        let mut references = FormulaReferences::default();
        for suffix in ["total", "column"] {
            assert_eq!(
                column_source(suffix, 0, 0, &metadata, &document(), &mut references).unwrap(),
                format!("[sheet.value:{suffix}]")
            );
        }
        assert!(references.cells.is_empty());
        assert_eq!(
            references.columns,
            BTreeSet::from([ColumnRef::new("sheet", "value")])
        );
    }
}

#[test]
fn criterion_requires_one_cell_and_no_columns_and_nested_references_merge() {
    let mut references = FormulaReferences::default();
    references.extend(formula(&[("a", "value")], &[]).1);
    assert_eq!(
        translated_criterion_kind("[a.value]", &references, &document()),
        Some(CriterionKind::Number)
    );
    references.extend(formula(&[], &[("sheet", "value")]).1);
    assert_eq!(references.cells.len(), 1);
    assert_eq!(references.columns.len(), 1);
    assert_eq!(
        translated_criterion_kind("[a.value]", &references, &document()),
        None
    );
}
