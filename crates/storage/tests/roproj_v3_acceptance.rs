use std::collections::BTreeMap;
use std::path::Path;

use tachiko_semantic_core::{
    ColumnCriterion, ColumnRef, ComparisonOperator, ConditionalAggregate, Date, Document, Entity,
    Expression, FieldConstraint, FieldDefinition, FieldType, KeyedGroupedSumDefinition,
    KeyedGroupedSumOrdersBinding, KeyedGroupedSumProductsBinding, MAX_EXPRESSION_DEPTH, Number,
    PresentationStore, Schema, Value, validate_document,
};
use tachiko_storage::{
    CanonicalRoProjectV3, FormatError, decode_roproj_current, decode_roproj_v2, decode_roproj_v3,
    decode_roproj_v3_with_presentation, encode_roproj_current, encode_roproj_v1, encode_roproj_v2,
    encode_roproj_v3, encode_roproj_v3_with_presentation, migrate_roproj_v1_to_v2,
    migrate_roproj_v1_to_v3, migrate_roproj_v2_to_v3, read_canonical_roproj_v3,
};

const FREEZE_TREE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/format-freeze/landed.roproj"
);

#[test]
fn freeze_corpus_reopens_older_and_landed_v3_bytes_exactly() {
    let older = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/research/fixtures/issue-519-portable-package-v1-v3/input.roproj");
    for source in [older.as_path(), Path::new(FREEZE_TREE)] {
        let tree = read_canonical_roproj_v3(source).unwrap();
        let (document, presentation) = decode_roproj_v3_with_presentation(&tree).unwrap();
        assert_eq!(
            encode_roproj_v3_with_presentation(&document, &presentation).unwrap(),
            tree,
            "{}",
            source.display()
        );
    }
}

#[test]
fn freeze_corpus_refuses_unknown_and_pending_v3_constructs() {
    let tree = read_canonical_roproj_v3(Path::new(FREEZE_TREE)).unwrap();
    for (path, old, new) in [
        ("manifest.json", "collection_order", "future_order"),
        ("schemas.json", "headerless", "future_schema_member"),
        (
            "schemas.json",
            r#""type": "auto""#,
            r#""type": "future_type""#,
        ),
        ("entities/3.jsonl", "deleted_reference", "future_op"),
        (
            "entities/3.jsonl",
            r#""op":"deleted_reference","args":{}"#,
            r#""op":"position_read","args":{"schema":"schema","field":"n","row":2}"#,
        ),
        ("presentation.jsonl", "hidden_rows", "future_table_member"),
        (
            "presentation.jsonl",
            r#""kind":"rule""#,
            r#""kind":"future_rule""#,
        ),
    ] {
        let error =
            CanonicalRoProjectV3::try_from_files(replace(&tree, path, old, new)).unwrap_err();
        assert!(
            matches!(error, FormatError::InvalidRoProjectRepresentation { .. }),
            "{path} ({new}): {error:?}"
        );
    }
}

const NONEMPTY_DEFINITION_GOLDEN: &[u8] = br#"[
  {
    "id": "definition-orders-by-category",
    "orders": {
      "schema": "orders-schema",
      "lookup_key_field": "orders-key",
      "quantity_field": "orders-quantity"
    },
    "products": {
      "schema": "products-schema",
      "key_field": "products-key",
      "category_field": "products-category",
      "price_field": "products-price"
    }
  }
]
"#;

fn number(value: f64) -> Number {
    Number::new(value).unwrap()
}

fn fixture() -> Document {
    let mut document = Document::empty("doc-v3", "V3 acceptance");
    let fields = [
        ("date", FieldType::Date, FieldConstraint::None),
        (
            "formula",
            FieldType::Number,
            FieldConstraint::NumberInclusiveRange {
                min: number(0.0),
                max: number(10.0),
            },
        ),
        (
            "number",
            FieldType::Number,
            FieldConstraint::NumberInclusiveRange {
                min: number(0.0),
                max: number(10.0),
            },
        ),
        (
            "text",
            FieldType::Text,
            FieldConstraint::TextLiteralSet {
                values: vec![String::new(), "e\u{301}".into(), "é".into(), "封筒".into()],
            },
        ),
    ]
    .into_iter()
    .map(|(id, field_type, constraint)| {
        (
            id.into(),
            FieldDefinition {
                id: id.into(),
                key: id.into(),
                display_name: None,
                number_format: None,
                date_format: None,
                field_type,
                required: false,
                constraint,
            },
        )
    })
    .collect();
    document.schemas.insert(
        "schema".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "schema".into(),
            key: "items".into(),
            display_name: None,
            fields,
        },
    );
    document.entities.insert(
        "entity-a".into(),
        Entity {
            rank: None,
            id: "entity-a".into(),
            key: "item".into(),
            schema: "schema".into(),
            fields: BTreeMap::from([
                ("date".into(), Value::Date(Date::new(2024, 2, 29).unwrap())),
                (
                    "formula".into(),
                    Value::Formula(Expression::Number(number(5.0))),
                ),
                ("number".into(), Value::Number(number(10.0))),
                ("text".into(), Value::Text("封筒".into())),
            ]),
        },
    );
    document
}

fn files(tree: &CanonicalRoProjectV3) -> Vec<(String, Vec<u8>)> {
    tree.files()
        .iter()
        .map(|file| (file.path().to_owned(), file.bytes().to_vec()))
        .collect()
}

fn replace(
    tree: &CanonicalRoProjectV3,
    path: &str,
    old: &str,
    new: &str,
) -> Vec<(String, Vec<u8>)> {
    let mut candidate = files(tree);
    let bytes = &mut candidate
        .iter_mut()
        .find(|(name, _)| name == path)
        .unwrap()
        .1;
    let source = String::from_utf8(bytes.clone()).unwrap();
    assert!(source.contains(old), "missing mutation anchor: {old}");
    *bytes = source.replacen(old, new, 1).into_bytes();
    candidate
}

#[test]
fn canonical_v3_has_exact_nineteen_files_and_normative_empty_bytes() {
    let tree = encode_roproj_v3(&Document::empty("doc-empty", "Empty")).unwrap();
    let expected: Vec<String> = ["manifest.json", "schemas.json", "definitions.json"]
        .into_iter()
        .map(str::to_owned)
        .chain(
            "0123456789abcdef"
                .chars()
                .map(|digit| format!("entities/{digit}.jsonl")),
        )
        .collect();
    assert_eq!(
        tree.files()
            .iter()
            .map(tachiko_storage::CanonicalRoProjectFileV3::path)
            .collect::<Vec<_>>(),
        expected
    );
    assert_eq!(
        tree.file("manifest.json").unwrap(),
        br#"{
  "format": "tachiko.roproj",
  "format_version": 3,
  "document": {
    "id": "doc-empty",
    "title": "Empty"
  }
}
"#
    );
    assert_eq!(tree.file("schemas.json").unwrap(), b"[]\n");
    assert_eq!(tree.file("definitions.json").unwrap(), b"[]\n");
    for path in expected.iter().skip(3) {
        assert_eq!(tree.file(path).unwrap(), b"");
    }
}

#[test]
#[allow(
    clippy::unicode_not_nfc,
    reason = "The fixed wire oracle deliberately distinguishes decomposed and composed Unicode."
)]
fn field_member_order_and_constraint_bytes_are_fixed() {
    let mut document = fixture();
    document.entities.clear();
    document
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .retain(|id, _| id.as_str() == "text");
    let tree = encode_roproj_v3(&document).unwrap();
    assert_eq!(
        tree.file("schemas.json").unwrap(),
        r#"[
  {
    "id": "schema",
    "key": "items",
    "fields": [
      {
        "id": "text",
        "key": "text",
        "field_type": {
          "type": "text"
        },
        "required": false,
        "constraint": {
          "type": "text_literal_set",
          "values": [
            "",
            "é",
            "é",
            "封筒"
          ]
        }
      }
    ]
  }
]
"#
        .as_bytes()
    );
}

#[test]
fn none_and_number_range_tags_have_fixed_version_owned_bytes() {
    for (field, expected) in [
        (
            "date",
            r#"[
  {
    "id": "schema",
    "key": "items",
    "fields": [
      {
        "id": "date",
        "key": "date",
        "field_type": {
          "type": "date"
        },
        "required": false,
        "constraint": {
          "type": "none"
        }
      }
    ]
  }
]
"#,
        ),
        (
            "number",
            r#"[
  {
    "id": "schema",
    "key": "items",
    "fields": [
      {
        "id": "number",
        "key": "number",
        "field_type": {
          "type": "number"
        },
        "required": false,
        "constraint": {
          "type": "number_inclusive_range",
          "min": 0,
          "max": 10
        }
      }
    ]
  }
]
"#,
        ),
    ] {
        let mut document = fixture();
        document.entities.clear();
        document
            .schemas
            .get_mut("schema")
            .unwrap()
            .fields
            .retain(|id, _| id.as_str() == field);
        let tree = encode_roproj_v3(&document).unwrap();
        assert_eq!(tree.file("schemas.json").unwrap(), expected.as_bytes());
    }
}

#[test]
fn all_constraint_tags_date_formulas_and_stable_ids_roundtrip_without_reinterpretation() {
    let original = fixture();
    assert_eq!(
        tachiko_semantic_core::validate_document(&original).as_slice(),
        []
    );
    let tree = encode_roproj_v3(&original).unwrap();
    let decoded = decode_roproj_v3(&tree).unwrap();
    assert_eq!(decoded, original);
    assert_eq!(encode_roproj_v3(&decoded).unwrap(), tree);
    assert_eq!(
        CanonicalRoProjectV3::try_from_files(files(&tree)).unwrap(),
        tree
    );
    let entity = tree.file("entities/6.jsonl").unwrap();
    assert_eq!(entity, "{\"id\":\"entity-a\",\"key\":\"item\",\"schema\":\"schema\",\"fields\":{\"date\":{\"kind\":\"date\",\"value\":\"2024-02-29\"},\"formula\":{\"kind\":\"formula\",\"value\":{\"op\":\"number\",\"args\":5}},\"number\":{\"kind\":\"number\",\"value\":10},\"text\":{\"kind\":\"text\",\"value\":\"封筒\"}}}\n".as_bytes());
}

fn deepest_conditional_expression() -> Expression {
    // A Count conditional whose only criterion value is the next conditional is
    // the v3 DTO shape that nests deepest per semantic depth level: it adds the
    // expression's `args`, a `criteria` array and a criterion object.
    let mut expression = Expression::ColumnConditional {
        aggregate: Box::new(ConditionalAggregate::Count),
        criteria: vec![ColumnCriterion {
            column: ColumnRef::new("schema", "number"),
            operator: ComparisonOperator::Equal,
            value: None,
        }],
    };
    for _ in 1..MAX_EXPRESSION_DEPTH {
        expression = Expression::ColumnConditional {
            aggregate: Box::new(ConditionalAggregate::Count),
            criteria: vec![ColumnCriterion {
                column: ColumnRef::new("schema", "number"),
                operator: ComparisonOperator::Equal,
                value: Some(Box::new(expression)),
            }],
        };
    }
    expression
}

/// JSON container nesting, ignoring structural bytes inside strings.
fn json_nesting_depth(source: &str) -> usize {
    let mut nesting = 0_usize;
    let mut maximum = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    for byte in source.bytes() {
        if in_string {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
            }
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                nesting += 1;
                maximum = maximum.max(nesting);
            }
            b'}' | b']' => nesting = nesting.saturating_sub(1),
            _ => {}
        }
    }
    maximum
}

#[test]
fn deepest_valid_conditional_formula_reopens_from_its_canonical_bytes() {
    let mut document = fixture();
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert(
            "formula".into(),
            Value::Formula(deepest_conditional_expression()),
        );
    assert_eq!(validate_document(&document).as_slice(), []);
    let tree = encode_roproj_v3(&document).unwrap();
    assert_eq!(decode_roproj_v3(&tree).unwrap(), document);

    // One JSON container past the deepest valid record is still refused.
    let record = std::str::from_utf8(tree.file("entities/6.jsonl").unwrap()).unwrap();
    let tampered_files = replace(
        &tree,
        "entities/6.jsonl",
        "\"column\":{\"schema\":\"schema\",\"field\":\"number\"},\"operator\":\"=\"}]",
        "\"column\":{\"schema\":\"schema\",\"field\":{}},\"operator\":\"=\"}]",
    );
    let tampered = tampered_files
        .iter()
        .find(|(path, _)| path == "entities/6.jsonl")
        .map(|(_, bytes)| std::str::from_utf8(bytes).unwrap())
        .unwrap();
    assert_eq!(json_nesting_depth(tampered), json_nesting_depth(record) + 1);
    match CanonicalRoProjectV3::try_from_files(tampered_files) {
        Err(FormatError::InvalidRoProjectRepresentation { message }) => {
            assert!(message.contains("JSON nesting limit"), "{message}");
        }
        other => panic!("expected a nesting-limit refusal, got {other:?}"),
    }
}

#[test]
fn closed_constraints_dates_and_canonical_bytes_are_rejected_without_repair() {
    let tree = encode_roproj_v3(&fixture()).unwrap();
    for (path, old, new) in [
        (
            "schemas.json",
            "        \"required\": false,\n        \"constraint\": {\n          \"type\": \"none\"\n        }",
            "        \"required\": false",
        ),
        (
            "schemas.json",
            "        \"constraint\": {\n          \"type\": \"none\"\n        }",
            "        \"constraint\": null",
        ),
        (
            "schemas.json",
            "\"constraint\": {",
            "\"unknown_constraint\": {",
        ),
        (
            "schemas.json",
            "\"type\": \"none\"",
            "\"type\": \"none\", \"extra\": true",
        ),
        (
            "schemas.json",
            "\"type\": \"none\"",
            "\"type\": \"unknown\"",
        ),
        (
            "schemas.json",
            "\"type\": \"none\"",
            "\"type\": \"none\", \"type\": \"none\"",
        ),
        ("schemas.json", "\"min\": 0", "\"min\": null"),
        ("schemas.json", "\"min\": 0", "\"min\": 11"),
        (
            "schemas.json",
            "\"e\u{301}\",\n            \"é\"",
            "\"é\",\n            \"e\u{301}\"",
        ),
        (
            "schemas.json",
            "\"e\u{301}\",\n            \"é\"",
            "\"é\",\n            \"é\"",
        ),
        ("entities/6.jsonl", "2024-02-29", "2023-02-29"),
        ("entities/6.jsonl", "2024-02-29", "0000-01-01"),
        ("entities/6.jsonl", "2024-02-29", "2024-2-29"),
        ("entities/6.jsonl", "\"value\":10", "\"value\":11"),
        ("entities/6.jsonl", "封筒", "other"),
        (
            "manifest.json",
            "\"format_version\": 3",
            "\"format_version\": 3.0",
        ),
    ] {
        assert!(
            CanonicalRoProjectV3::try_from_files(replace(&tree, path, old, new)).is_err(),
            "admitted {path}: {new}"
        );
    }
    let mut missing = files(&tree);
    missing.retain(|(path, _)| path != "entities/f.jsonl");
    assert!(CanonicalRoProjectV3::try_from_files(missing).is_err());
    let mut extra = files(&tree);
    extra.push(("views.json".into(), b"{}\n".to_vec()));
    assert!(CanonicalRoProjectV3::try_from_files(extra).is_err());
    let mut reordered = files(&tree);
    reordered.swap(0, 1);
    assert!(CanonicalRoProjectV3::try_from_files(reordered).is_err());
    let mut reversed = files(&tree);
    reversed.reverse();
    assert!(CanonicalRoProjectV3::try_from_files(reversed).is_err());
    assert!(
        CanonicalRoProjectV3::try_from_files(replace(
            &tree,
            "manifest.json",
            "  \"format\"",
            " \"format\""
        ))
        .is_err()
    );
}

#[test]
fn wrong_version_dispatch_precedes_schema_interpretation() {
    let tree = encode_roproj_v3(&fixture()).unwrap();
    for version in [1, 2, 4] {
        let mut candidate = replace(
            &tree,
            "manifest.json",
            "\"format_version\": 3",
            &format!("\"format_version\": {version}"),
        );
        candidate
            .iter_mut()
            .find(|(name, _)| name == "schemas.json")
            .unwrap()
            .1 = b"not JSON".to_vec();
        assert!(matches!(CanonicalRoProjectV3::try_from_files(candidate),
            Err(FormatError::UnsupportedRoProjectVersion { found, supported: 3 }) if found == version));
    }
}

#[test]
fn v4_formula_dtos_are_canonical_and_keep_v3_strict() {
    let mut document = fixture();
    let presentation = PresentationStore::default();
    let v3 = encode_roproj_v3(&document).unwrap();
    assert_eq!(encode_roproj_current(&document, &presentation).unwrap(), v3);
    assert_eq!(decode_roproj_current(&v3).unwrap(), document);
    let numbers = [2026.0, 11.0, 1.0].map(|value| Expression::Number(number(value)));
    let fields = &mut document.entities.get_mut("entity-a").unwrap().fields;
    fields.insert(
        "date".into(),
        Value::Formula(Expression::DateConstructor(Box::new(numbers))),
    );
    fields.insert(
        "text".into(),
        Value::Formula(Expression::If {
            condition: Box::new(Expression::IsBlank(Box::new(Expression::SameRowReference(
                "date".into(),
            )))),
            then_value: Box::new(Expression::TextLiteral("say \"hi\"".into())),
            else_value: Box::new(Expression::TextFormat {
                value: Box::new(Expression::SameRowReference("date".into())),
                format: "mmm yyyy".into(),
            }),
        }),
    );
    let v4 = encode_roproj_current(&document, &presentation).unwrap();
    let (read, reopened) =
        CanonicalRoProjectV3::try_from_current_files_with_profile(files(&v4), |_| Ok::<(), ()>(()))
            .unwrap();
    assert_eq!(read, v4);
    assert_eq!(reopened, document);
    assert!(matches!(
        CanonicalRoProjectV3::try_from_files(files(&v4)),
        Err(FormatError::UnsupportedRoProjectVersion {
            found: 4,
            supported: 3
        })
    ));
    let forged = replace(
        &v4,
        "manifest.json",
        "\"format_version\": 4",
        "\"format_version\": 3",
    );
    assert!(matches!(
        CanonicalRoProjectV3::try_from_files(forged),
        Err(FormatError::InvalidRoProjectRepresentation { .. })
    ));
    let entity = v4
        .files()
        .iter()
        .find(|file| file.path().starts_with("entities/") && !file.bytes().is_empty())
        .unwrap();
    let entity = std::str::from_utf8(entity.bytes()).unwrap();
    for wire in [
        r#"{"op":"date_constructor","args":[{"op":"number","args":2026},{"op":"number","args":11},{"op":"number","args":1}]}"#,
        r#"{"op":"text_literal","args":"say \"hi\""}"#,
        r#"{"op":"text_format","args":{"value":{"op":"same_row_reference","args":"date"},"format":"mmm yyyy"}}"#,
    ] {
        assert!(entity.contains(wire), "{entity}");
    }
}

fn legacy_fixture() -> Document {
    let mut document = fixture();
    document
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .remove("date");
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .remove("date");
    for field in document
        .schemas
        .get_mut("schema")
        .unwrap()
        .fields
        .values_mut()
    {
        field.constraint = FieldConstraint::None;
    }
    document
}

fn definition_migration_fixture() -> Document {
    let text_field = |id: &str| FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Text,
        required: true,
        constraint: FieldConstraint::None,
    };
    let number_field = |id: &str| FieldDefinition {
        id: id.into(),
        key: id.into(),
        display_name: None,
        number_format: None,
        date_format: None,
        field_type: FieldType::Number,
        required: true,
        constraint: FieldConstraint::None,
    };

    let mut document = Document::empty("definition-document", "Definition migration");
    document.schemas.insert(
        "orders-schema".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "orders-schema".into(),
            key: "orders".into(),
            display_name: None,
            fields: BTreeMap::from([
                ("orders-key".into(), text_field("orders-key")),
                ("orders-quantity".into(), number_field("orders-quantity")),
            ]),
        },
    );
    document.schemas.insert(
        "products-schema".into(),
        Schema {
            headerless: false,
            field_order: None,
            id: "products-schema".into(),
            key: "products".into(),
            display_name: None,
            fields: BTreeMap::from([
                ("products-key".into(), text_field("products-key")),
                ("products-category".into(), text_field("products-category")),
                ("products-price".into(), number_field("products-price")),
            ]),
        },
    );
    document.keyed_grouped_sum_definitions.insert(
        "definition-orders-by-category".into(),
        KeyedGroupedSumDefinition {
            id: "definition-orders-by-category".into(),
            orders: KeyedGroupedSumOrdersBinding {
                schema: "orders-schema".into(),
                lookup_key_field: "orders-key".into(),
                quantity_field: "orders-quantity".into(),
            },
            products: KeyedGroupedSumProductsBinding {
                schema: "products-schema".into(),
                key_field: "products-key".into(),
                category_field: "products-category".into(),
                price_field: "products-price".into(),
            },
        },
    );
    document
}

fn assert_definition_roles(document: &Document) {
    let definition = document
        .keyed_grouped_sum_definitions
        .values()
        .find(|definition| definition.id == "definition-orders-by-category".into())
        .unwrap();
    assert_eq!(definition.id, "definition-orders-by-category".into());
    assert_eq!(definition.orders.schema, "orders-schema".into());
    assert_eq!(definition.orders.lookup_key_field, "orders-key".into());
    assert_eq!(definition.orders.quantity_field, "orders-quantity".into());
    assert_eq!(definition.products.schema, "products-schema".into());
    assert_eq!(definition.products.key_field, "products-key".into());
    assert_eq!(
        definition.products.category_field,
        "products-category".into()
    );
    assert_eq!(definition.products.price_field, "products-price".into());
}

#[test]
fn explicit_migrations_preserve_meaning_and_the_existing_v1_edge() {
    let document = legacy_fixture();
    let v1 = encode_roproj_v1(&document).unwrap();
    let v2 = migrate_roproj_v1_to_v2(&v1).unwrap();
    let v1_before = v1.clone();
    let v2_before = v2.clone();
    let migrated = migrate_roproj_v2_to_v3(&v2).unwrap();
    assert_eq!(migrate_roproj_v1_to_v3(&v1).unwrap(), migrated);
    assert_eq!(decode_roproj_v3(&migrated).unwrap(), document);
    assert_eq!(migrate_roproj_v2_to_v3(&v2).unwrap(), migrated);
    assert_eq!(v1, v1_before);
    assert_eq!(v2, v2_before);
    assert!(
        decode_roproj_v3(&migrated)
            .unwrap()
            .schemas
            .values()
            .flat_map(|schema| schema.fields.values())
            .all(|field| field.constraint == FieldConstraint::None)
    );
}

#[test]
fn v2_saved_definition_bindings_survive_explicit_conversion() {
    let document = definition_migration_fixture();
    assert_eq!(NONEMPTY_DEFINITION_GOLDEN.len(), 370);
    let v2 = encode_roproj_v2(&document).unwrap();
    let decoded_v2 = decode_roproj_v2(&v2).unwrap();
    assert_definition_roles(&decoded_v2);
    assert_eq!(decoded_v2, document);
    assert_eq!(
        v2.file("definitions.json").unwrap(),
        NONEMPTY_DEFINITION_GOLDEN
    );

    let v3 = migrate_roproj_v2_to_v3(&v2).unwrap();
    let decoded_v3 = decode_roproj_v3(&v3).unwrap();
    assert_definition_roles(&decoded_v3);
    assert_eq!(decoded_v3, document);
    assert_eq!(
        v3.file("definitions.json").unwrap(),
        NONEMPTY_DEFINITION_GOLDEN
    );
}

#[test]
fn writer_checks_shared_semantics_and_preserves_date_extremes() {
    let mut candidate = fixture();
    candidate
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert("number".into(), Value::Number(number(11.0)));
    assert!(matches!(
        encode_roproj_v3(&candidate),
        Err(FormatError::InvalidDocument { .. })
    ));
    candidate
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .remove("number");
    for date in [
        Date::new(1, 1, 1).unwrap(),
        Date::new(9999, 12, 31).unwrap(),
    ] {
        candidate
            .entities
            .get_mut("entity-a")
            .unwrap()
            .fields
            .insert("date".into(), Value::Date(date));
        assert_eq!(
            decode_roproj_v3(&encode_roproj_v3(&candidate).unwrap()).unwrap(),
            candidate
        );
    }
}

#[test]
fn abs_and_directed_rounding_have_fixed_bytes_and_strict_reader_refusals() {
    let mut document = fixture();
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert(
            "formula".into(),
            Value::Formula(Expression::Abs(Box::new(Expression::RoundUp {
                value: Box::new(Expression::RoundDown {
                    value: Box::new(Expression::Number(number(1.29))),
                    digits: 2,
                }),
                digits: 2,
            }))),
        );
    let tree = encode_roproj_v3(&document).unwrap();
    let entity = std::str::from_utf8(tree.file("entities/6.jsonl").unwrap()).unwrap();
    let abs = r#"{"op":"abs","args":{"op":"round_up","args":{"value":{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}},"digits":2}}}"#;
    let round_up = r#"{"op":"round_up","args":{"value":{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}},"digits":2}}"#;
    let round_down =
        r#"{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}}"#;
    assert!(entity.contains(abs), "{entity}");
    assert!(entity.contains(round_up), "{entity}");
    assert!(entity.contains(round_down), "{entity}");
    assert_eq!(decode_roproj_v3(&tree).unwrap(), document);

    let invalid = [
        (
            round_up,
            r#"{"op":"round_up","args":{"value":{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}},"digits":11}}"#,
        ),
        (
            r#"{"op":"abs","args":{"op":"round_up","args":{"value":{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}},"digits":2}}}"#,
            r#"{"op":"abs","args":[{"op":"number","args":1.29},{"op":"number","args":1.29}]}"#,
        ),
        (
            round_up,
            r#"{"op":"round_up","args":{"value":{"op":"round_down","args":{"value":{"op":"number","args":1.29},"digits":2}},"digits":2,"extra":0}}"#,
        ),
    ];
    for (old, new) in invalid {
        let error =
            CanonicalRoProjectV3::try_from_files(replace(&tree, "entities/6.jsonl", old, new))
                .unwrap_err();
        assert!(
            matches!(error, FormatError::InvalidRoProjectRepresentation { .. }),
            "{error:?}"
        );
    }
}

#[test]
fn lookup_has_pinned_bytes_with_and_without_fallback() {
    let without = r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"},"result_column":{"schema":"schema","field":"number"}}}"#;
    let with = r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"},"result_column":{"schema":"schema","field":"number"},"if_missing":{"op":"number","args":0}}}"#;
    for (fallback, expected) in [
        (None, without),
        (Some(Box::new(Expression::Number(number(0.0)))), with),
    ] {
        let mut document = fixture();
        document
            .entities
            .get_mut("entity-a")
            .unwrap()
            .fields
            .insert(
                "formula".into(),
                Value::Formula(Expression::Lookup {
                    rows: None,
                    key: Box::new(Expression::Number(number(10.0))),
                    key_column: ColumnRef::new("schema", "number"),
                    result_column: ColumnRef::new("schema", "number"),
                    if_missing: fallback,
                }),
            );
        let tree = encode_roproj_v3(&document).unwrap();
        let expected_entity = format!(
            "{{\"id\":\"entity-a\",\"key\":\"item\",\"schema\":\"schema\",\"fields\":{{\"date\":{{\"kind\":\"date\",\"value\":\"2024-02-29\"}},\"formula\":{{\"kind\":\"formula\",\"value\":{expected}}},\"number\":{{\"kind\":\"number\",\"value\":10}},\"text\":{{\"kind\":\"text\",\"value\":\"封筒\"}}}}}}\n"
        );
        assert_eq!(
            tree.file("entities/6.jsonl").unwrap(),
            expected_entity.as_bytes()
        );
        assert_eq!(decode_roproj_v3(&tree).unwrap(), document);
        assert_eq!(
            encode_roproj_v3(&decode_roproj_v3(&tree).unwrap()).unwrap(),
            tree
        );
    }
}

#[test]
fn lookup_strict_reader_refuses_missing_extra_and_null_members() {
    let mut document = fixture();
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert(
            "formula".into(),
            Value::Formula(Expression::Lookup {
                rows: None,
                key: Box::new(Expression::Number(number(10.0))),
                key_column: ColumnRef::new("schema", "number"),
                result_column: ColumnRef::new("schema", "number"),
                if_missing: None,
            }),
        );
    let tree = encode_roproj_v3(&document).unwrap();
    let valid = r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"},"result_column":{"schema":"schema","field":"number"}}}"#;
    for invalid in [
        r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"}}}"#,
        r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"},"result_column":{"schema":"schema","field":"number"},"extra":0}}"#,
        r#"{"op":"lookup","args":{"key":{"op":"number","args":10},"key_column":{"schema":"schema","field":"number"},"result_column":{"schema":"schema","field":"number"},"if_missing":null}}"#,
    ] {
        assert!(
            CanonicalRoProjectV3::try_from_files(replace(
                &tree,
                "entities/6.jsonl",
                valid,
                invalid
            ))
            .is_err(),
            "{invalid}"
        );
    }
}

#[test]
fn frozen_and_direct_formats_refuse_lookup() {
    let mut document = fixture();
    let schema = document.schemas.get_mut("schema").unwrap();
    schema
        .fields
        .retain(|id, _| id.as_str() == "number" || id.as_str() == "formula");
    for field in schema.fields.values_mut() {
        field.constraint = FieldConstraint::None;
    }
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .retain(|id, _| id.as_str() == "number" || id.as_str() == "formula");
    // Prove the same document without LOOKUP is representable in each format.
    let v1 = encode_roproj_v1(&document).unwrap();
    let v2 = encode_roproj_v2(&document).unwrap();
    let direct = tachiko_storage::to_canonical_string(&document).unwrap();
    let lookup = serde_json::json!({"op": "lookup", "args": {
        "key": {"op": "number", "args": 10},
        "key_column": {"schema": "schema", "field": "number"},
        "result_column": {"schema": "schema", "field": "number"},
    }});
    let mutate = |mut files: Vec<(String, Vec<u8>)>| {
        let (_, bytes) = files
            .iter_mut()
            .find(|(path, _)| path == "entities/6.jsonl")
            .unwrap();
        let mut entity: serde_json::Value = serde_json::from_slice(bytes).unwrap();
        entity["fields"]["formula"]["value"] = lookup.clone();
        *bytes = serde_json::to_vec(&entity).unwrap();
        bytes.push(b'\n');
        files
    };
    assert!(
        tachiko_storage::CanonicalRoProjectV1::try_from_files(mutate(
            v1.files()
                .iter()
                .map(|file| (file.path().to_owned(), file.bytes().to_vec()))
                .collect()
        ))
        .is_err()
    );
    assert!(
        tachiko_storage::CanonicalRoProjectV2::try_from_files(mutate(
            v2.files()
                .iter()
                .map(|file| (file.path().to_owned(), file.bytes().to_vec()))
                .collect()
        ))
        .is_err()
    );
    let mut direct: serde_json::Value = serde_json::from_str(&direct).unwrap();
    direct["entities"]["entity-a"]["fields"]["formula"]["value"] = lookup;
    assert!(tachiko_storage::from_str(&serde_json::to_string(&direct).unwrap()).is_err());
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert(
            "formula".into(),
            Value::Formula(Expression::Lookup {
                rows: None,
                key: Box::new(Expression::Number(number(10.0))),
                key_column: ColumnRef::new("schema", "number"),
                result_column: ColumnRef::new("schema", "number"),
                if_missing: None,
            }),
        );
    for error in [
        encode_roproj_v1(&document).unwrap_err(),
        encode_roproj_v2(&document).unwrap_err(),
    ] {
        assert!(error.to_string().contains("lookups"), "{error}");
    }
    let error = tachiko_storage::to_canonical_string(&document).unwrap_err();
    assert!(error.to_string().contains("lookups"), "{error}");
}

#[test]
fn iferror_has_fixed_bytes_and_strict_reader_refusals() {
    let mut document = fixture();
    document
        .entities
        .get_mut("entity-a")
        .unwrap()
        .fields
        .insert(
            "formula".into(),
            Value::Formula(Expression::IfError {
                value: Box::new(Expression::Divide {
                    left: Box::new(Expression::Number(number(1.29))),
                    right: Box::new(Expression::Number(number(3.0))),
                }),
                fallback: Box::new(Expression::Number(number(0.0))),
            }),
        );
    let tree = encode_roproj_v3(&document).unwrap();
    let entity = std::str::from_utf8(tree.file("entities/6.jsonl").unwrap()).unwrap();
    let if_error = r#"{"op":"if_error","args":{"value":{"op":"divide","args":{"left":{"op":"number","args":1.29},"right":{"op":"number","args":3}}},"fallback":{"op":"number","args":0}}}"#;
    assert!(entity.contains(if_error), "{entity}");
    assert_eq!(decode_roproj_v3(&tree).unwrap(), document);

    let invalid = [
        (
            if_error,
            r#"{"op":"if_error","args":{"value":{"op":"divide","args":{"left":{"op":"number","args":1.29},"right":{"op":"number","args":3}}}}}"#,
        ),
        (
            if_error,
            r#"{"op":"if_error","args":{"value":{"op":"divide","args":{"left":{"op":"number","args":1.29},"right":{"op":"number","args":3}}},"fallback":{"op":"number","args":0},"extra":0}}"#,
        ),
        (
            if_error,
            r#"{"op":"if_error","args":[{"op":"number","args":1},{"op":"number","args":0}]}"#,
        ),
    ];
    for (old, new) in invalid {
        let error =
            CanonicalRoProjectV3::try_from_files(replace(&tree, "entities/6.jsonl", old, new))
                .unwrap_err();
        assert!(
            matches!(error, FormatError::InvalidRoProjectRepresentation { .. }),
            "{error:?}"
        );
    }
}

#[test]
fn date_functions_have_fixed_bytes_and_strict_reader_refusals() {
    use tachiko_semantic_core::{DatePartKind, FieldRef};
    let reference = || Box::new(Expression::Reference(FieldRef::new("entity-a", "date")));
    let expressions = [
        (
            Expression::DatePart {
                part: DatePartKind::Year,
                operand: reference(),
            },
            r#"{"op":"date_part","args":{"part":"year","operand":{"op":"reference","args":{"entity":"entity-a","field":"date"}}}}"#,
        ),
        (
            Expression::Weekday {
                operand: reference(),
                return_type: 2,
            },
            r#"{"op":"weekday","args":{"operand":{"op":"reference","args":{"entity":"entity-a","field":"date"}},"return_type":2}}"#,
        ),
        (
            Expression::Days {
                end: reference(),
                start: reference(),
            },
            r#"{"op":"days","args":{"end":{"op":"reference","args":{"entity":"entity-a","field":"date"}},"start":{"op":"reference","args":{"entity":"entity-a","field":"date"}}}}"#,
        ),
    ];
    for (expression, bytes) in expressions {
        let mut document = fixture();
        document
            .entities
            .get_mut("entity-a")
            .unwrap()
            .fields
            .insert("formula".into(), Value::Formula(expression));
        let tree = encode_roproj_v3(&document).unwrap();
        let entity = std::str::from_utf8(tree.file("entities/6.jsonl").unwrap()).unwrap();
        assert!(entity.contains(bytes), "{entity}");
        assert_eq!(decode_roproj_v3(&tree).unwrap(), document);
        assert!(encode_roproj_v1(&document).is_err());
        assert!(encode_roproj_v2(&document).is_err());
        assert!(tachiko_storage::to_canonical_string(&document).is_err());
        let invalid = match bytes {
            text if text.contains("date_part") => vec![
                bytes.replace("\"year\"", "\"quarter\""),
                bytes.replace("\"part\":\"year\",", "\"part\":\"year\",\"extra\":0,"),
                bytes.replace(
                    r#"{"op":"reference","args":{"entity":"entity-a","field":"date"}}"#,
                    r#"{"op":"number","args":1}"#,
                ),
            ],
            text if text.contains("weekday") => vec![
                bytes.replace("\"return_type\":2", "\"return_type\":4"),
                bytes.replace("\"return_type\":2", "\"return_type\":2,\"extra\":0"),
                bytes.replace(
                    r#"{"op":"reference","args":{"entity":"entity-a","field":"date"}}"#,
                    r#"{"op":"number","args":1}"#,
                ),
            ],
            _ => vec![
                bytes.replace("\"start\":", "\"extra\":0,\"start\":"),
                bytes.replacen(
                    r#"{"op":"reference","args":{"entity":"entity-a","field":"date"}}"#,
                    r#"{"op":"number","args":1}"#,
                    1,
                ),
            ],
        };
        for bad in invalid {
            assert!(
                CanonicalRoProjectV3::try_from_files(replace(
                    &tree,
                    "entities/6.jsonl",
                    bytes,
                    &bad
                ))
                .is_err(),
                "{bad}"
            );
        }
    }
}

#[test]
fn date_part_month_and_day_have_fixed_bytes() {
    use tachiko_semantic_core::{DatePartKind, FieldRef};
    for (part, bytes) in [
        (
            DatePartKind::Month,
            r#"{"op":"date_part","args":{"part":"month","operand":{"op":"same_row_reference","args":"date"}}}"#,
        ),
        (
            DatePartKind::Day,
            r#"{"op":"date_part","args":{"part":"day","operand":{"op":"same_row_reference","args":"date"}}}"#,
        ),
    ] {
        let mut document = fixture();
        document
            .entities
            .get_mut("entity-a")
            .unwrap()
            .fields
            .insert(
                "formula".into(),
                Value::Formula(Expression::DatePart {
                    part,
                    operand: Box::new(Expression::SameRowReference(
                        FieldRef::new("entity-a", "date").field,
                    )),
                }),
            );
        let tree = encode_roproj_v3(&document).unwrap();
        let entity = std::str::from_utf8(tree.file("entities/6.jsonl").unwrap()).unwrap();
        assert!(entity.contains(bytes), "{entity}");
        assert_eq!(decode_roproj_v3(&tree).unwrap(), document);
    }
}

#[test]
fn v4_range_fixture_is_canonical_and_v3_keeps_its_bytes() {
    let document = fixture();
    let presentation = PresentationStore::default();
    let v3 = encode_roproj_v3(&document).unwrap();
    assert_eq!(encode_roproj_current(&document, &presentation).unwrap(), v3);

    let path = v3
        .files()
        .iter()
        .find(|file| file.path().starts_with("entities/") && !file.bytes().is_empty())
        .unwrap()
        .path();
    let range = include_str!("fixtures/range-aggregate/expression.json").trim_end();
    let mut fixture = replace(&v3, path, r#"{"op":"number","args":5}"#, range);
    assert!(CanonicalRoProjectV3::try_from_files(fixture.clone()).is_err());
    fixture[0].1 = String::from_utf8(fixture[0].1.clone())
        .unwrap()
        .replace("\"format_version\": 3", "\"format_version\": 4")
        .into_bytes();

    let (tree, opened) =
        CanonicalRoProjectV3::try_from_current_files_with_profile(fixture.clone(), |_| {
            Ok::<(), ()>(())
        })
        .unwrap();
    assert_ne!(opened, document);
    assert_eq!(files(&tree), fixture);
    assert_eq!(encode_roproj_current(&opened, &presentation).unwrap(), tree);
    assert!(encode_roproj_v3(&opened).is_err());

    for (old, new) in [
        (r#""function":"sum""#, r#""function":"median""#),
        (r#""schema":"schema""#, r#""schema":"foreign""#),
        (r#""field":"number""#, r#""field":"date""#),
        (r#""first_row":1"#, r#""first_row":0"#),
        (r#""first_row":1"#, r#""first_row":3"#),
        (r#""first_row":1"#, r#""first_row":1,"first_row":1"#),
        (r#""last_row":2"#, r#""last_row":1048577"#),
        (r#","last_row":2"#, r#","end":2"#),
    ] {
        assert!(
            CanonicalRoProjectV3::try_from_current_files_with_profile(
                replace(&tree, path, old, new),
                |_| Ok::<(), ()>(()),
            )
            .is_err(),
            "{new}"
        );
    }
}
