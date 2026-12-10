//! Storage-owned DTO and canonical codec for direct `.ro` JSON v2.

use std::collections::BTreeMap;

use tachiko_semantic_core::{
    ColumnRef, ComparisonOperator, Document, EntityId, Expression, FieldId, FieldRef,
    MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NODES, Number, SchemaId, Value,
};

mod dto_expression_validation;
mod expression_children;
mod expression_members;
mod expression_operands;
mod wire_types;

use expression_members::{
    write_argument_list, write_binary, write_column_aggregate, write_column_total, write_compare,
    write_field_ref, write_if, write_if_error, write_round, write_same_row_ref, write_unary,
};

pub(crate) use wire_types::{
    BinaryArgsV2, DocumentV2, EntityV2, ExpressionV2, FieldDefinitionV2, FieldRefV2, FieldTypeV2,
    SchemaV2, ValueV2,
};
use wire_types::{
    ColumnAggregateArgsV2, ColumnRefV2, ComparisonArgsV2, IfArgsV2, IfErrorArgsV2, RoundArgsV2,
};

pub(crate) const FORMAT_VERSION: u32 = 2;

#[derive(Debug)]
pub(crate) enum CodecError {
    Json(serde_json::Error),
    InvalidRepresentation(String),
    UnsupportedHeaderless,
    UnsupportedRowRank,
    UnsupportedAutoField,
}

impl ExpressionV2 {
    fn from_semantic(expression: &Expression) -> Self {
        match expression {
            Expression::Number(number) => Self::Number(number.get()),
            Expression::Reference(reference) => {
                Self::Reference(FieldRefV2::from_semantic(reference))
            }
            Expression::SameRowReference(field) => Self::SameRowReference(field.to_string()),
            Expression::AnchoredReference(reference) => {
                Self::AnchoredReference(FieldRefV2::from_semantic(reference))
            }
            Expression::AnchoredSameRowReference(field) => {
                Self::AnchoredSameRowReference(field.to_string())
            }
            Expression::ColumnTotal(column) => {
                Self::ColumnTotal(ColumnRefV2::from_semantic(column))
            }
            Expression::ColumnAggregate { function, column } => {
                Self::ColumnAggregate(ColumnAggregateArgsV2::from_semantic(*function, column))
            }
            Expression::Lookup { .. }
            | Expression::ColumnConditional { .. }
            | Expression::DeletedReference {} => {
                unreachable!("unsupported expressions are refused before encoding")
            }
            _ => Self::arithmetic_from_semantic(expression)
                .or_else(|| Self::logical_from_semantic(expression))
                .unwrap_or_else(|| {
                    unreachable!("typed functions are refused by direct .ro/v2 validation")
                }),
        }
    }

    fn arithmetic_from_semantic(expression: &Expression) -> Option<Self> {
        let converted = match expression {
            Expression::Add { left, right } => Self::binary(Self::Add, left, right),
            Expression::Subtract { left, right } => Self::binary(Self::Subtract, left, right),
            Expression::Multiply { left, right } => Self::binary(Self::Multiply, left, right),
            Expression::Divide { left, right } => Self::binary(Self::Divide, left, right),
            Expression::Minimum { left, right } => Self::binary(Self::Minimum, left, right),
            Expression::Maximum { left, right } => Self::binary(Self::Maximum, left, right),
            Expression::Abs(expression) => Self::Abs(Self::encode_boxed(expression)),
            Expression::Round { value, digits } => {
                Self::Round(RoundArgsV2::from_semantic(value, *digits))
            }
            Expression::RoundUp { value, digits } => {
                Self::RoundUp(RoundArgsV2::from_semantic(value, *digits))
            }
            Expression::RoundDown { value, digits } => {
                Self::RoundDown(RoundArgsV2::from_semantic(value, *digits))
            }
            _ => return None,
        };
        Some(converted)
    }

    fn logical_from_semantic(expression: &Expression) -> Option<Self> {
        let converted = match expression {
            Expression::Compare {
                operator,
                left,
                right,
            } => Self::Compare(ComparisonArgsV2::from_semantic(*operator, left, right)),
            Expression::If {
                condition,
                then_value,
                else_value,
            } => Self::If(IfArgsV2::from_semantic(condition, then_value, else_value)),
            Expression::IfError { value, fallback } => {
                Self::IfError(IfErrorArgsV2::from_semantic(value, fallback))
            }
            Expression::And(expressions) => Self::And(Self::encode_list(expressions)),
            Expression::Or(expressions) => Self::Or(Self::encode_list(expressions)),
            Expression::Not(expression) => Self::Not(Self::encode_boxed(expression)),
            Expression::IsBlank(expression) => Self::IsBlank(Self::encode_boxed(expression)),
            _ => return None,
        };
        Some(converted)
    }

    fn binary(
        construct: impl FnOnce(BinaryArgsV2) -> Self,
        left: &Expression,
        right: &Expression,
    ) -> Self {
        construct(BinaryArgsV2::from_semantic(left, right))
    }

    fn encode_list(expressions: &[Expression]) -> Vec<Self> {
        expressions.iter().map(Self::from_semantic).collect()
    }

    fn encode_boxed(expression: &Expression) -> Box<Self> {
        Box::new(Self::from_semantic(expression))
    }

    fn validate(
        &self,
        schemas: &BTreeMap<String, SchemaV2>,
        entities: &BTreeMap<String, EntityV2>,
    ) -> Result<(), CodecError> {
        let mut nodes = 0_usize;
        let mut stack = vec![(self, 1_usize)];
        while let Some((node, depth)) = stack.pop() {
            if depth > MAX_EXPRESSION_DEPTH {
                return invalid(format!(
                    "formula expression exceeds {MAX_EXPRESSION_DEPTH}-depth limit"
                ));
            }
            nodes += 1;
            if nodes > MAX_EXPRESSION_NODES {
                return invalid(format!(
                    "formula expression exceeds {MAX_EXPRESSION_NODES}-node limit"
                ));
            }
            dto_expression_validation::validate_node(
                node,
                schemas,
                entities,
                depth + 1,
                &mut stack,
            )?;
        }
        Ok(())
    }

    fn into_semantic(self) -> Result<Expression, CodecError> {
        Ok(match self {
            Self::Number(number) => Expression::Number(number_value(number)?),
            Self::Reference(reference) => Expression::Reference(FieldRef {
                entity: EntityId::from(reference.entity),
                field: FieldId::from(reference.field),
            }),
            Self::SameRowReference(field) => Expression::SameRowReference(FieldId::from(field)),
            Self::AnchoredReference(reference) => {
                Expression::AnchoredReference(FieldRef::new(reference.entity, reference.field))
            }
            Self::AnchoredSameRowReference(field) => {
                Expression::AnchoredSameRowReference(FieldId::from(field))
            }
            Self::ColumnTotal(column) => Expression::ColumnTotal(ColumnRef::new(
                SchemaId::from(column.schema),
                FieldId::from(column.field),
            )),
            Self::ColumnAggregate(args) => Expression::ColumnAggregate {
                function: args.function,
                column: ColumnRef::new(
                    SchemaId::from(args.column.schema),
                    FieldId::from(args.column.field),
                ),
            },
            operation => return operation.arithmetic_into_semantic(),
        })
    }

    fn arithmetic_into_semantic(self) -> Result<Expression, CodecError> {
        use Expression::{
            Add, Divide, Maximum, Minimum, Multiply, Round, RoundDown, RoundUp, Subtract,
        };

        match self {
            Self::Add(args) => args.decode(|left, right| Add { left, right }),
            Self::Subtract(args) => args.decode(|left, right| Subtract { left, right }),
            Self::Multiply(args) => args.decode(|left, right| Multiply { left, right }),
            Self::Divide(args) => args.decode(|left, right| Divide { left, right }),
            Self::Minimum(args) => args.decode(|left, right| Minimum { left, right }),
            Self::Maximum(args) => args.decode(|left, right| Maximum { left, right }),
            Self::Abs(expression) => Ok(Expression::Abs(Box::new(expression.into_semantic()?))),
            Self::Round(args) => args.decode(|value, digits| Round { value, digits }),
            Self::RoundUp(args) => args.decode(|value, digits| RoundUp { value, digits }),
            Self::RoundDown(args) => args.decode(|value, digits| RoundDown { value, digits }),
            operation => operation.logical_into_semantic(),
        }
    }

    fn logical_into_semantic(self) -> Result<Expression, CodecError> {
        Ok(match self {
            Self::Compare(args) => Expression::Compare {
                operator: comparison_operator(&args.operator)?,
                left: Box::new(args.left.into_semantic()?),
                right: Box::new(args.right.into_semantic()?),
            },
            Self::If(args) => Expression::If {
                condition: Box::new(args.condition.into_semantic()?),
                then_value: Box::new(args.then_value.into_semantic()?),
                else_value: Box::new(args.else_value.into_semantic()?),
            },
            Self::IfError(args) => Expression::IfError {
                value: Box::new(args.value.into_semantic()?),
                fallback: Box::new(args.fallback.into_semantic()?),
            },
            Self::And(expressions) => Expression::And(Self::decode_list(expressions)?),
            Self::Or(expressions) => Expression::Or(Self::decode_list(expressions)?),
            Self::Not(expression) => Expression::Not(Box::new(expression.into_semantic()?)),
            Self::IsBlank(expression) => Expression::IsBlank(Box::new(expression.into_semantic()?)),
            _ => unreachable!("scalar, reference, and arithmetic expressions are decoded earlier"),
        })
    }

    fn decode_list(expressions: Vec<Self>) -> Result<Vec<Expression>, CodecError> {
        expressions.into_iter().map(Self::into_semantic).collect()
    }
}

fn validate_semantic_expressions(document: &Document) -> Result<(), CodecError> {
    for entity in document.entities.values() {
        for value in entity.fields.values() {
            if let Value::Formula(expression) = value {
                validate_semantic_expression(expression)?;
            }
        }
    }
    Ok(())
}

fn validate_semantic_expression(expression: &Expression) -> Result<(), CodecError> {
    let mut nodes = 0_usize;
    let mut stack = vec![(expression, 1_usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_EXPRESSION_DEPTH {
            return invalid(format!(
                "formula expression exceeds {MAX_EXPRESSION_DEPTH}-depth limit"
            ));
        }
        nodes += 1;
        if nodes > MAX_EXPRESSION_NODES {
            return invalid(format!(
                "formula expression exceeds {MAX_EXPRESSION_NODES}-node limit"
            ));
        }
        expression_children::push_children(node, depth + 1, &mut stack)?;
    }
    Ok(())
}

fn comparison_operator(operator: &str) -> Result<ComparisonOperator, CodecError> {
    match operator {
        "=" => Ok(ComparisonOperator::Equal),
        "<>" => Ok(ComparisonOperator::NotEqual),
        "<" => Ok(ComparisonOperator::Less),
        "<=" => Ok(ComparisonOperator::LessOrEqual),
        ">" => Ok(ComparisonOperator::Greater),
        ">=" => Ok(ComparisonOperator::GreaterOrEqual),
        _ => invalid(format!("unknown formula comparison operator '{operator}'")),
    }
}

impl FieldRefV2 {
    fn validate(
        &self,
        schemas: &BTreeMap<String, SchemaV2>,
        entities: &BTreeMap<String, EntityV2>,
    ) -> Result<(), CodecError> {
        let entity = entities.get(&self.entity).ok_or_else(|| {
            CodecError::InvalidRepresentation(format!(
                "formula target entity '{}' does not exist",
                self.entity
            ))
        })?;
        let schema = schemas.get(&entity.schema).ok_or_else(|| {
            CodecError::InvalidRepresentation(format!(
                "formula target entity '{}' targets missing schema '{}'",
                self.entity, entity.schema
            ))
        })?;
        if schema.fields.contains_key(&self.field) {
            Ok(())
        } else {
            invalid(format!(
                "formula target field '{}' does not exist in entity '{}' schema",
                self.field, self.entity
            ))
        }
    }
}

impl BinaryArgsV2 {
    fn from_semantic(left: &Expression, right: &Expression) -> Self {
        Self {
            left: Box::new(ExpressionV2::from_semantic(left)),
            right: Box::new(ExpressionV2::from_semantic(right)),
        }
    }

    fn decode(
        self,
        construct: impl FnOnce(Box<Expression>, Box<Expression>) -> Expression,
    ) -> Result<Expression, CodecError> {
        let left = Box::new(self.left.into_semantic()?);
        let right = Box::new(self.right.into_semantic()?);
        Ok(construct(left, right))
    }
}

impl RoundArgsV2 {
    fn decode(
        self,
        construct: impl FnOnce(Box<Expression>, u8) -> Expression,
    ) -> Result<Expression, CodecError> {
        let value = Box::new(self.value.into_semantic()?);
        Ok(construct(value, self.digits))
    }
}

pub(crate) fn encode(document: &DocumentV2) -> Result<String, CodecError> {
    document.validate()?;
    let mut output = String::new();
    write_document(&mut output, document, 0)?;
    output.push('\n');
    Ok(output)
}

fn write_document(
    output: &mut String,
    document: &DocumentV2,
    indent: usize,
) -> Result<(), CodecError> {
    output.push_str("{\n");
    member_number(
        output,
        indent + 1,
        "format_version",
        f64::from(FORMAT_VERSION),
        true,
    )?;
    member_string(output, indent + 1, "id", &document.id, true)?;
    member_string(output, indent + 1, "title", &document.title, true)?;
    member_prefix(output, indent + 1, "schemas")?;
    write_map(output, &document.schemas, indent + 1, write_schema)?;
    output.push_str(",\n");
    member_prefix(output, indent + 1, "entities")?;
    write_map(output, &document.entities, indent + 1, write_entity)?;
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_schema(output: &mut String, schema: &SchemaV2, indent: usize) -> Result<(), CodecError> {
    output.push_str("{\n");
    member_string(output, indent + 1, "id", &schema.id, true)?;
    member_string(output, indent + 1, "key", &schema.key, true)?;
    if let Some(order) = &schema.field_order {
        member_prefix(output, indent + 1, "field_order")?;
        output.push('[');
        for (index, id) in order.iter().enumerate() {
            if index > 0 {
                output.push_str(", ");
            }
            write_json_string(output, id)?;
        }
        output.push_str("],\n");
    }
    member_prefix(output, indent + 1, "fields")?;
    write_map(output, &schema.fields, indent + 1, write_field_definition)?;
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_field_definition(
    output: &mut String,
    field: &FieldDefinitionV2,
    indent: usize,
) -> Result<(), CodecError> {
    output.push_str("{\n");
    member_string(output, indent + 1, "id", &field.id, true)?;
    member_string(output, indent + 1, "key", &field.key, true)?;
    member_prefix(output, indent + 1, "field_type")?;
    write_field_type(output, &field.field_type, indent + 1)?;
    output.push_str(",\n");
    member_bool(output, indent + 1, "required", field.required, false)?;
    if let Some(format) = &field.number_format {
        output.push_str(",\n");
        member_prefix(output, indent + 1, "number_format")?;
        crate::number_format::write(output, format, indent + 1).map_err(CodecError::Json)?;
    }
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_field_type(
    output: &mut String,
    field_type: &FieldTypeV2,
    indent: usize,
) -> Result<(), CodecError> {
    output.push_str("{\n");
    match field_type {
        FieldTypeV2::Number => member_string(output, indent + 1, "type", "number", false)?,
        FieldTypeV2::Text => member_string(output, indent + 1, "type", "text", false)?,
        FieldTypeV2::Boolean => member_string(output, indent + 1, "type", "boolean", false)?,
        FieldTypeV2::Date => member_string(output, indent + 1, "type", "date", false)?,
        FieldTypeV2::Reference { schema } => {
            member_string(output, indent + 1, "type", "reference", true)?;
            member_string(output, indent + 1, "schema", schema, false)?;
        }
    }
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_entity(output: &mut String, entity: &EntityV2, indent: usize) -> Result<(), CodecError> {
    output.push_str("{\n");
    member_string(output, indent + 1, "id", &entity.id, true)?;
    member_string(output, indent + 1, "key", &entity.key, true)?;
    member_string(output, indent + 1, "schema", &entity.schema, true)?;
    member_prefix(output, indent + 1, "fields")?;
    write_map(output, &entity.fields, indent + 1, write_value)?;
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_value(output: &mut String, value: &ValueV2, indent: usize) -> Result<(), CodecError> {
    output.push_str("{\n");
    match value {
        ValueV2::Number(number) => {
            member_string(output, indent + 1, "kind", "number", true)?;
            member_number(output, indent + 1, "value", *number, false)?;
        }
        ValueV2::Text(text) => {
            member_string(output, indent + 1, "kind", "text", true)?;
            member_string(output, indent + 1, "value", text, false)?;
        }
        ValueV2::Boolean(boolean) => {
            member_string(output, indent + 1, "kind", "boolean", true)?;
            member_bool(output, indent + 1, "value", *boolean, false)?;
        }
        ValueV2::Date(date) => {
            member_string(output, indent + 1, "kind", "date", true)?;
            member_string(output, indent + 1, "value", &date.to_string(), false)?;
        }
        ValueV2::Reference(entity) => {
            member_string(output, indent + 1, "kind", "reference", true)?;
            member_string(output, indent + 1, "value", entity, false)?;
        }
        ValueV2::Formula(expression) => {
            member_string(output, indent + 1, "kind", "formula", true)?;
            member_prefix(output, indent + 1, "value")?;
            write_expression(output, expression, indent + 1)?;
        }
    }
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_expression(
    output: &mut String,
    expression: &ExpressionV2,
    indent: usize,
) -> Result<(), CodecError> {
    output.push_str("{\n");
    if !write_scalar_or_column_members(output, expression, indent)?
        && !write_binary_or_comparison_members(output, expression, indent)?
    {
        write_call_members(output, expression, indent)?;
    }
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn write_scalar_or_column_members(
    output: &mut String,
    expression: &ExpressionV2,
    indent: usize,
) -> Result<bool, CodecError> {
    match expression {
        ExpressionV2::Number(number) => {
            member_string(output, indent + 1, "op", "number", true)?;
            member_number(output, indent + 1, "args", *number, false)?;
        }
        ExpressionV2::Reference(reference) => {
            write_field_ref(output, indent, "reference", reference)?;
        }
        ExpressionV2::SameRowReference(field) => {
            write_same_row_ref(output, indent, "same_row_reference", field)?;
        }
        ExpressionV2::AnchoredReference(reference) => {
            write_field_ref(output, indent, "anchored_reference", reference)?;
        }
        ExpressionV2::AnchoredSameRowReference(field) => {
            write_same_row_ref(output, indent, "anchored_same_row_reference", field)?;
        }
        ExpressionV2::ColumnTotal(column) => write_column_total(output, indent, column)?,
        ExpressionV2::ColumnAggregate(args) => write_column_aggregate(output, args, indent)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn write_binary_or_comparison_members(
    output: &mut String,
    expression: &ExpressionV2,
    indent: usize,
) -> Result<bool, CodecError> {
    match expression {
        ExpressionV2::Add(args) => write_binary(output, indent, "add", args)?,
        ExpressionV2::Subtract(args) => write_binary(output, indent, "subtract", args)?,
        ExpressionV2::Multiply(args) => write_binary(output, indent, "multiply", args)?,
        ExpressionV2::Divide(args) => write_binary(output, indent, "divide", args)?,
        ExpressionV2::Minimum(args) => write_binary(output, indent, "minimum", args)?,
        ExpressionV2::Maximum(args) => write_binary(output, indent, "maximum", args)?,
        ExpressionV2::Compare(args) => write_compare(output, indent, args)?,
        _ => return Ok(false),
    }
    Ok(true)
}

fn write_call_members(
    output: &mut String,
    expression: &ExpressionV2,
    indent: usize,
) -> Result<(), CodecError> {
    match expression {
        ExpressionV2::If(args) => write_if(output, indent, args),
        ExpressionV2::IfError(args) => write_if_error(output, indent, args),
        ExpressionV2::And(arguments) => write_argument_list(output, indent, "and", arguments),
        ExpressionV2::Or(arguments) => write_argument_list(output, indent, "or", arguments),
        ExpressionV2::Not(value) => write_unary(output, indent, "not", value),
        ExpressionV2::Abs(value) => write_unary(output, indent, "abs", value),
        ExpressionV2::IsBlank(value) => write_unary(output, indent, "is_blank", value),
        ExpressionV2::Round(args) => write_round(output, indent, "round", args),
        ExpressionV2::RoundUp(args) => write_round(output, indent, "round_up", args),
        ExpressionV2::RoundDown(args) => write_round(output, indent, "round_down", args),
        ExpressionV2::Number(_)
        | ExpressionV2::Reference(_)
        | ExpressionV2::SameRowReference(_)
        | ExpressionV2::AnchoredReference(_)
        | ExpressionV2::AnchoredSameRowReference(_)
        | ExpressionV2::ColumnTotal(_)
        | ExpressionV2::ColumnAggregate(_)
        | ExpressionV2::Add(_)
        | ExpressionV2::Subtract(_)
        | ExpressionV2::Multiply(_)
        | ExpressionV2::Divide(_)
        | ExpressionV2::Minimum(_)
        | ExpressionV2::Maximum(_)
        | ExpressionV2::Compare(_) => unreachable!("expression members were handled before calls"),
    }
}

fn write_map<T>(
    output: &mut String,
    values: &BTreeMap<String, T>,
    indent: usize,
    write: fn(&mut String, &T, usize) -> Result<(), CodecError>,
) -> Result<(), CodecError> {
    if values.is_empty() {
        output.push_str("{}");
        return Ok(());
    }
    output.push_str("{\n");
    for (index, (id, value)) in values.iter().enumerate() {
        push_indent(output, indent + 1);
        write_json_string(output, id)?;
        output.push_str(": ");
        write(output, value, indent + 1)?;
        if index + 1 != values.len() {
            output.push(',');
        }
        output.push('\n');
    }
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

fn member_prefix(output: &mut String, indent: usize, name: &str) -> Result<(), CodecError> {
    push_indent(output, indent);
    write_json_string(output, name)?;
    output.push_str(": ");
    Ok(())
}

fn member_string(
    output: &mut String,
    indent: usize,
    name: &str,
    value: &str,
    comma: bool,
) -> Result<(), CodecError> {
    member_prefix(output, indent, name)?;
    write_json_string(output, value)?;
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}

fn member_number(
    output: &mut String,
    indent: usize,
    name: &str,
    value: f64,
    comma: bool,
) -> Result<(), CodecError> {
    member_prefix(output, indent, name)?;
    let number = Number::new(value)
        .map_err(|_| CodecError::InvalidRepresentation("number must be finite".to_owned()))?;
    let mut buffer = ryu_js::Buffer::new();
    output.push_str(buffer.format_finite(number.get()));
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}

fn member_bool(
    output: &mut String,
    indent: usize,
    name: &str,
    value: bool,
    comma: bool,
) -> Result<(), CodecError> {
    member_prefix(output, indent, name)?;
    output.push_str(if value { "true" } else { "false" });
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}

fn write_json_string(output: &mut String, value: &str) -> Result<(), CodecError> {
    output.push_str(&serde_json::to_string(value).map_err(CodecError::Json)?);
    Ok(())
}

fn push_indent(output: &mut String, indent: usize) {
    for _ in 0..indent {
        output.push_str("  ");
    }
}

fn validate_number(number: f64) -> Result<(), CodecError> {
    number_value(number).map(|_| ())
}

fn number_value(number: f64) -> Result<Number, CodecError> {
    Number::new(number)
        .map_err(|_| CodecError::InvalidRepresentation("number must be finite".to_owned()))
}

fn invalid<T>(message: String) -> Result<T, CodecError> {
    Err(CodecError::InvalidRepresentation(message))
}
