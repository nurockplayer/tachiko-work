use tachiko_workspace_engine::{
    Document, FieldConstraint, FieldDefinition, FieldType, NumberFormat, NumberFormatKind, Schema,
};

use super::{
    flag, indent_bytes, length, pretty_literal, pretty_number, pretty_prefix, pretty_string,
    string_bytes, total,
};

pub(super) fn schemas_bytes(document: &Document) -> u64 {
    let count = document.schemas.len();
    if count == 0 {
        return 3; // "[]\n"
    }
    let entries = document
        .schemas
        .values()
        .enumerate()
        .fold(0_u64, |sum, (index, schema)| {
            sum.saturating_add(total([schema_bytes(schema), 1, flag(index + 1 != count)]))
        });
    total([
        2, // "[\n"
        entries, 2, // "]\n"
    ])
}

fn schema_bytes(schema: &Schema) -> u64 {
    let indent = 1;
    let field_count = schema.fields.len();
    total([
        indent_bytes(indent),
        2, // "{\n"
        pretty_string(indent + 1, "id", schema.id.as_str(), true),
        pretty_string(indent + 1, "key", schema.key.as_str(), true),
        schema.display_name.as_ref().map_or(0, |name| {
            pretty_string(indent + 1, "display_name", name, true)
        }),
        if schema.headerless {
            pretty_prefix(indent + 1, "headerless") + 6
        } else {
            0
        },
        schema.field_order.as_ref().map_or(0, |order| {
            total([
                pretty_prefix(indent + 1, "field_order"),
                1, // "["
                order.iter().fold(0_u64, |sum, id| {
                    sum.saturating_add(string_bytes(id.as_str()))
                }),
                length(order.len()).saturating_sub(1).saturating_mul(2),
                3, // "],\n"
            ])
        }),
        pretty_prefix(indent + 1, "fields"),
        if schema.fields.is_empty() {
            3 // "[]\n"
        } else {
            let entries = schema
                .fields
                .values()
                .enumerate()
                .fold(0_u64, |sum, (index, field)| {
                    sum.saturating_add(total([
                        field_bytes(field, indent + 2),
                        1,
                        flag(index + 1 != field_count),
                    ]))
                });
            total([
                2, // "[\n"
                entries,
                indent_bytes(indent + 1),
                2, // "]\n"
            ])
        },
        indent_bytes(indent),
        1, // "}"
    ])
}

fn field_bytes(field: &FieldDefinition, indent: u64) -> u64 {
    total([
        indent_bytes(indent),
        2, // "{\n"
        pretty_string(indent + 1, "id", field.id.as_str(), true),
        pretty_string(indent + 1, "key", field.key.as_str(), true),
        field.display_name.as_ref().map_or(0, |name| {
            pretty_string(indent + 1, "display_name", name, true)
        }),
        pretty_prefix(indent + 1, "field_type"),
        field_type_bytes(&field.field_type, indent + 1),
        2, // ",\n"
        pretty_literal(
            indent + 1,
            "required",
            if field.required { 4 } else { 5 },
            true,
        ),
        pretty_prefix(indent + 1, "constraint"),
        constraint_bytes(&field.constraint, indent + 1),
        field.number_format.as_ref().map_or(0, |format| {
            total([
                2, // ",\n"
                pretty_prefix(indent + 1, "number_format"),
                number_format_bytes(format, indent + 1),
            ])
        }),
        field.date_format.map_or(0, |_| {
            total([
                2, // ",\n"
                pretty_prefix(indent + 1, "date_format"),
                // The longest stored name; one wider name costs a few bytes.
                string_bytes("month_day_year"),
            ])
        }),
        1, // final '\n'
        indent_bytes(indent),
        1, // "}"
    ])
}

fn field_type_bytes(field_type: &FieldType, indent: u64) -> u64 {
    total([
        2, // "{\n"
        match field_type {
            FieldType::Auto => pretty_string(indent + 1, "type", "auto", false),
            FieldType::Number => pretty_string(indent + 1, "type", "number", false),
            FieldType::Text => pretty_string(indent + 1, "type", "text", false),
            FieldType::Boolean => pretty_string(indent + 1, "type", "boolean", false),
            FieldType::Date => pretty_string(indent + 1, "type", "date", false),
            FieldType::Reference { schema } => total([
                pretty_string(indent + 1, "type", "reference", true),
                pretty_string(indent + 1, "schema", schema.as_str(), false),
            ]),
        },
        indent_bytes(indent),
        1, // "}"
    ])
}

fn constraint_bytes(constraint: &FieldConstraint, indent: u64) -> u64 {
    total([
        2, // "{\n"
        match constraint {
            FieldConstraint::None => pretty_string(indent + 1, "type", "none", false),
            FieldConstraint::TextLiteralSet { values } => total([
                pretty_string(indent + 1, "type", "text_literal_set", true),
                pretty_prefix(indent + 1, "values"),
                if values.is_empty() {
                    3 // "[]\n"
                } else {
                    let count = values.len();
                    let entries = values
                        .iter()
                        .enumerate()
                        .fold(0_u64, |sum, (index, value)| {
                            sum.saturating_add(total([
                                indent_bytes(indent + 2),
                                string_bytes(value),
                                flag(index + 1 != count),
                                1,
                            ]))
                        });
                    total([
                        2, // "[\n"
                        entries,
                        indent_bytes(indent + 1),
                        2, // "]\n"
                    ])
                },
            ]),
            FieldConstraint::NumberInclusiveRange { min, max } => total([
                pretty_string(indent + 1, "type", "number_inclusive_range", true),
                pretty_number(indent + 1, "min", *min, true),
                pretty_number(indent + 1, "max", *max, false),
            ]),
        },
        indent_bytes(indent),
        1, // "}"
    ])
}

/// Bytes of the pretty JSON `crates/storage/src/number_format.rs` writes. The
/// caller's line prefix already emitted `indent` for the first line and is
/// re-emitted after every newline.
fn number_format_bytes(format: &NumberFormat, indent: u64) -> u64 {
    let line = total([1, indent_bytes(indent)]);
    let (kind, detail) = match &format.kind {
        NumberFormatKind::Plain => ("plain", None),
        NumberFormatKind::Percent => ("percent", None),
        NumberFormatKind::Currency { code } => ("currency", Some(("code", code.as_str()))),
        NumberFormatKind::Time { pattern } => ("time", Some(("pattern", pattern.as_str()))),
    };
    total([
        1, // "{"
        line,
        2,
        string_bytes("decimals"),
        2,
        decimal_digits(format.decimals),
        1,
        line,
        2,
        string_bytes("kind"),
        2,
        1, // "{"
        total([line, 4, string_bytes("type"), 2, string_bytes(kind)]),
        detail.map_or(0, |(key, value)| {
            total([1, line, 4, string_bytes(key), 2, string_bytes(value)])
        }),
        line,
        4, // "  },"
        line,
        2,
        string_bytes("thousands_separator"),
        2,
        if format.thousands_separator { 4 } else { 5 },
        line,
        1, // "}"
    ])
}

fn decimal_digits(value: u8) -> u64 {
    if value >= 100 {
        3
    } else if value >= 10 {
        2
    } else {
        1
    }
}
