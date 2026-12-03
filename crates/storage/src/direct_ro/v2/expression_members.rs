use super::{
    BinaryArgsV2, CodecError, ColumnAggregateArgsV2, ColumnRefV2, ComparisonArgsV2, ExpressionV2,
    FieldRefV2, IfArgsV2, IfErrorArgsV2, RoundArgsV2, member_number, member_prefix, member_string,
    push_indent, write_expression,
};

pub(super) fn write_field_ref(
    output: &mut String,
    indent: usize,
    op: &str,
    reference: &FieldRefV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", op, true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    member_string(output, indent + 2, "entity", &reference.entity, true)?;
    member_string(output, indent + 2, "field", &reference.field, false)?;
    output.push('\n');
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_same_row_ref(
    output: &mut String,
    indent: usize,
    op: &str,
    field: &str,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", op, true)?;
    member_string(output, indent + 1, "args", field, false)
}

pub(super) fn write_column_total(
    output: &mut String,
    indent: usize,
    column: &ColumnRefV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", "column_total", true)?;
    member_prefix(output, indent + 1, "args")?;
    write_column_ref(output, column, indent + 1)
}

pub(super) fn write_column_aggregate(
    output: &mut String,
    args: &ColumnAggregateArgsV2,
    indent: usize,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", "column_aggregate", true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    member_string(
        output,
        indent + 2,
        "function",
        args.function.wire_name(),
        true,
    )?;
    member_prefix(output, indent + 2, "column")?;
    write_column_ref(output, &args.column, indent + 2)?;
    output.push('\n');
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

fn write_column_ref(
    output: &mut String,
    column: &ColumnRefV2,
    indent: usize,
) -> Result<(), CodecError> {
    output.push_str("{\n");
    member_string(output, indent + 1, "schema", &column.schema, true)?;
    member_string(output, indent + 1, "field", &column.field, false)?;
    output.push('\n');
    push_indent(output, indent);
    output.push('}');
    Ok(())
}

pub(super) fn write_binary(
    output: &mut String,
    indent: usize,
    operator: &str,
    args: &BinaryArgsV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", operator, true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    member_prefix(output, indent + 2, "left")?;
    write_expression(output, &args.left, indent + 2)?;
    output.push_str(",\n");
    member_prefix(output, indent + 2, "right")?;
    write_expression(output, &args.right, indent + 2)?;
    output.push('\n');
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_compare(
    output: &mut String,
    indent: usize,
    args: &ComparisonArgsV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", "compare", true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    member_string(output, indent + 2, "operator", &args.operator, true)?;
    write_expression_member(output, indent + 2, "left", &args.left, true)?;
    write_expression_member(output, indent + 2, "right", &args.right, false)?;
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_if(
    output: &mut String,
    indent: usize,
    args: &IfArgsV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", "if", true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    write_expression_member(output, indent + 2, "condition", &args.condition, true)?;
    write_expression_member(output, indent + 2, "then_value", &args.then_value, true)?;
    write_expression_member(output, indent + 2, "else_value", &args.else_value, false)?;
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_if_error(
    output: &mut String,
    indent: usize,
    args: &IfErrorArgsV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", "if_error", true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    write_expression_member(output, indent + 2, "value", &args.value, true)?;
    write_expression_member(output, indent + 2, "fallback", &args.fallback, false)?;
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_round(
    output: &mut String,
    indent: usize,
    op: &str,
    args: &RoundArgsV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", op, true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("{\n");
    write_expression_member(output, indent + 2, "value", &args.value, true)?;
    member_number(output, indent + 2, "digits", f64::from(args.digits), false)?;
    output.push('\n');
    push_indent(output, indent + 1);
    output.push('}');
    Ok(())
}

pub(super) fn write_argument_list(
    output: &mut String,
    indent: usize,
    op: &str,
    arguments: &[ExpressionV2],
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", op, true)?;
    member_prefix(output, indent + 1, "args")?;
    output.push_str("[\n");
    for (index, argument) in arguments.iter().enumerate() {
        push_indent(output, indent + 2);
        write_expression(output, argument, indent + 2)?;
        if index + 1 < arguments.len() {
            output.push(',');
        }
        output.push('\n');
    }
    push_indent(output, indent + 1);
    output.push(']');
    Ok(())
}

pub(super) fn write_unary(
    output: &mut String,
    indent: usize,
    op: &str,
    value: &ExpressionV2,
) -> Result<(), CodecError> {
    member_string(output, indent + 1, "op", op, true)?;
    member_prefix(output, indent + 1, "args")?;
    write_expression(output, value, indent + 1)
}

fn write_expression_member(
    output: &mut String,
    indent: usize,
    name: &str,
    expression: &ExpressionV2,
    comma: bool,
) -> Result<(), CodecError> {
    member_prefix(output, indent, name)?;
    write_expression(output, expression, indent)?;
    if comma {
        output.push(',');
    }
    output.push('\n');
    Ok(())
}
