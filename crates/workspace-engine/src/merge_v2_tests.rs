use std::collections::BTreeMap;

use tachiko_semantic_core::{
    FieldConstraint, FieldDefinition, FieldType, KeyedGroupedSumDefinition,
    KeyedGroupedSumOrdersBinding, KeyedGroupedSumProductsBinding,
};

use super::*;

fn field(id: &str, field_type: FieldType) -> FieldDefinition {
    FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type,
        required: false,
        constraint: FieldConstraint::None,
    }
}

fn document_with_keyed_sum() -> Document {
    let mut document = Document::empty("doc", "title");
    document.schemas.insert(
        "orders".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "orders".into(),
            key: "orders".into(),
            display_name: None,
            fields: BTreeMap::from([
                ("sku".into(), field("sku", FieldType::Text)),
                ("quantity".into(), field("quantity", FieldType::Number)),
            ]),
        },
    );
    document.schemas.insert(
        "products".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "products".into(),
            key: "products".into(),
            display_name: None,
            fields: BTreeMap::from([
                ("sku".into(), field("sku", FieldType::Text)),
                ("category".into(), field("category", FieldType::Text)),
                ("price".into(), field("price", FieldType::Number)),
            ]),
        },
    );
    document.keyed_grouped_sum_definitions.insert(
        "summary".into(),
        KeyedGroupedSumDefinition {
            id: "summary".into(),
            orders: KeyedGroupedSumOrdersBinding {
                schema: "orders".into(),
                lookup_key_field: "sku".into(),
                quantity_field: "quantity".into(),
            },
            products: KeyedGroupedSumProductsBinding {
                schema: "products".into(),
                key_field: "sku".into(),
                category_field: "category".into(),
                price_field: "price".into(),
            },
        },
    );
    document
}

#[test]
fn equal_intrinsically_invalid_definition_maps_fail_with_typed_base_cause() {
    let mut invalid = document_with_keyed_sum();
    invalid
        .keyed_grouped_sum_definitions
        .get_mut(&"summary".into())
        .unwrap()
        .orders
        .schema = "missing".into();

    assert!(matches!(
        merge_documents_v2(SEMANTIC_CONFLICT_V2, &invalid, &invalid, &invalid),
        Err(WorkspaceError::InvalidMergeKeyedGroupedSumDefinitions {
            role: ValidationRole::MergeBase,
            source: KeyedGroupedSumDefinitionError::MissingSchema {
                role: "orders",
                schema,
            },
        }) if schema == "missing".into()
    ));
}

#[test]
fn unchanged_definition_map_is_revalidated_after_each_side_schema_edit() {
    let valid = document_with_keyed_sum();
    let mut invalid = valid.clone();
    invalid
        .schemas
        .get_mut("orders")
        .unwrap()
        .fields
        .get_mut("sku")
        .unwrap()
        .field_type = FieldType::Number;

    for (base, ours, theirs, expected_role) in [
        (&invalid, &valid, &valid, ValidationRole::MergeBase),
        (&valid, &invalid, &valid, ValidationRole::MergeOurs),
        (&valid, &valid, &invalid, ValidationRole::MergeTheirs),
    ] {
        assert!(matches!(
            merge_documents_v2(SEMANTIC_CONFLICT_V2, base, ours, theirs),
            Err(WorkspaceError::InvalidMergeKeyedGroupedSumDefinitions {
                role,
                source: KeyedGroupedSumDefinitionError::WrongFieldType {
                    role: tachiko_semantic_core::KeyedGroupedSumBindingRole::OrdersLookupKey,
                    schema,
                    field,
                    expected: FieldType::Text,
                    actual: FieldType::Number,
                },
            }) if role == expected_role && schema == "orders".into() && field == "sku".into()
        ));
    }
}

#[test]
fn retained_excel_structural_merge_stays_out_of_workspace_publication() {
    let mut doc = document_with_keyed_sum();
    let row = Entity {
        id: "row".into(),
        key: "row".into(),
        schema: "orders".into(),
        rank: None,
        fields: BTreeMap::from([("quantity".into(), Value::Number(Number::new(42.0).unwrap()))]),
    };
    doc.entities.insert(row.id.clone(), row);
    let mut marked = doc.clone();
    marked
        .retained_excel_formulas
        .insert(FieldRef::new("row", "quantity"), "PRIVATE_BODY()".into());
    assert!(matches!(
        merge_v2(&doc, &marked, &doc),
        MergeOutcomeV2::Merged(_)
    ));
    for (base, left, right) in [
        (&marked, &doc, &doc),
        (&doc, &marked, &doc),
        (&doc, &doc, &marked),
    ] {
        assert!(matches!(
            merge_documents_v2(SEMANTIC_CONFLICT_V2, base, left, right),
            Err(WorkspaceError::UnsupportedRetainedExcel)
        ));
    }
}
