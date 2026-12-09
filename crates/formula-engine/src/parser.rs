use tachiko_semantic_core::{
    ColumnAddress, ColumnAggregateFunction, ComparisonOperator, DatePartKind, FieldAddress,
    FieldKey, MAX_EXPRESSION_DEPTH, MAX_EXPRESSION_NODES, Number, RangeAggregateFunction,
    is_valid_identifier,
};
use thiserror::Error;

mod comparison;
mod conditional_arguments;
mod extended_call;
mod grammar;
mod reference;
mod special_calls;
pub(crate) use special_calls::format_lookup_column;

use reference::invalid_identifier_position;

const DELETED_REFERENCE: &str = crate::CellFailureCode::Reference.display();

pub(crate) const MAX_INPUT_BYTES: usize = 4_096;

/// The aggregation named by one conditional function spelling.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UnboundConditionalAggregate {
    Sum(ColumnAddress),
    Average(ColumnAddress),
    Count,
}

/// One column/operator/value triple whose addresses are still human keys.
/// `value` is `None` for a blank test (`""` with `Equal` and `"<>"` with
/// `NotEqual`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UnboundColumnCriterion {
    pub column: ColumnAddress,
    pub operator: ComparisonOperator,
    pub value: Option<Box<UnboundExpression>>,
}

/// Parsed formula structure whose references are still human addresses.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UnboundExpression {
    Number(Number),
    TextLiteral(String),
    TextFormat {
        value: Box<Self>,
        format: String,
    },
    DateConstructor(Box<[Self; 3]>),
    DeletedReference,
    Reference(FieldAddress),
    // `[.field]`: the field on the entity that owns the formula.
    SameRowReference(FieldKey),
    AnchoredReference(FieldAddress),
    AnchoredSameRowReference(FieldKey),
    // `[schema.field:total]`: the sum of one Number column over a schema.
    ColumnTotal(ColumnAddress),
    ColumnAggregate {
        function: ColumnAggregateFunction,
        column: ColumnAddress,
    },
    RangeAggregate {
        function: RangeAggregateFunction,
        column: ColumnAddress,
        first_row: u32,
        last_row: u32,
    },
    ColumnConditional {
        aggregate: UnboundConditionalAggregate,
        criteria: Vec<UnboundColumnCriterion>,
    },
    Lookup {
        key: Box<Self>,
        key_column: ColumnAddress,
        result_column: ColumnAddress,
        if_missing: Option<Box<Self>>,
        rows: Option<(u32, u32)>,
    },
    Add {
        left: Box<Self>,
        right: Box<Self>,
    },
    Subtract {
        left: Box<Self>,
        right: Box<Self>,
    },
    Multiply {
        left: Box<Self>,
        right: Box<Self>,
    },
    Divide {
        left: Box<Self>,
        right: Box<Self>,
    },
    Minimum {
        left: Box<Self>,
        right: Box<Self>,
    },
    Maximum {
        left: Box<Self>,
        right: Box<Self>,
    },
    Compare {
        operator: ComparisonOperator,
        left: Box<Self>,
        right: Box<Self>,
    },
    If {
        condition: Box<Self>,
        then_value: Box<Self>,
        else_value: Box<Self>,
    },
    IfError {
        value: Box<Self>,
        fallback: Box<Self>,
    },
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Box<Self>),
    Round {
        value: Box<Self>,
        digits: Box<Self>,
    },
    Abs(Box<Self>),
    RoundUp {
        value: Box<Self>,
        digits: Box<Self>,
    },
    RoundDown {
        value: Box<Self>,
        digits: Box<Self>,
    },
    DatePart {
        part: DatePartKind,
        operand: Box<Self>,
    },
    Weekday {
        operand: Box<Self>,
        return_type: Option<Box<Self>>,
    },
    Days {
        end: Box<Self>,
        start: Box<Self>,
    },
    IsBlank(Box<Self>),
}

/// A deterministic formula-language failure at a UTF-8 byte position.
#[derive(Clone, Debug, Eq, Error, PartialEq)]
#[error("formula parse error at byte {position}: {message}")]
pub struct FormulaParseError {
    /// Zero-based byte position at which parsing became impossible.
    pub position: usize,
    /// Stable, user-actionable description of the expected input.
    pub message: String,
}

/// A post-desugaring expression complexity limit violation.
#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub enum ExpressionComplexityError {
    /// The AST contains more than 256 expression nodes.
    #[error("expression exceeds 256-node limit")]
    NodeLimit,
    /// The AST contains a root-to-leaf path deeper than 64 nodes.
    #[error("expression exceeds 64-depth limit")]
    DepthLimit,
    /// Canonical rendering would exceed the 4,096-byte parser input limit.
    #[error("canonical expression exceeds 4096-byte limit")]
    CanonicalLengthLimit,
}

impl FormulaParseError {
    fn new(position: usize, message: impl Into<String>) -> Self {
        Self {
            position,
            message: message.into(),
        }
    }
}

/// Parse the bounded Tachiko formula language into an unbound address AST.
///
/// # Errors
///
/// Returns [`FormulaParseError`] for invalid syntax, keys, non-finite numeric
/// literals, trailing content, or a breached input, node, AST-depth,
/// canonical-byte, or syntactic-nesting limit.
pub fn parse_expression(input: &str) -> Result<UnboundExpression, FormulaParseError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(FormulaParseError::new(
            MAX_INPUT_BYTES,
            "expression exceeds 4096-byte limit",
        ));
    }
    let expression = Parser::new(input).parse()?;
    validate_unbound_expression_structure(&expression)
        .map_err(|error| FormulaParseError::new(input.len(), error.to_string()))?;
    Ok(expression)
}

/// Validate the node, depth, and canonical-byte bounds of an unbound formula.
///
/// # Errors
///
/// Returns the first breached structural limit.
pub fn validate_unbound_expression_structure(
    expression: &UnboundExpression,
) -> Result<(), ExpressionComplexityError> {
    let mut nodes = 0_usize;
    let mut stack = vec![(expression, 1_usize)];
    while let Some((node, depth)) = stack.pop() {
        if depth > MAX_EXPRESSION_DEPTH {
            return Err(ExpressionComplexityError::DepthLimit);
        }
        nodes += 1;
        if nodes > MAX_EXPRESSION_NODES {
            return Err(ExpressionComplexityError::NodeLimit);
        }
        push_children(&mut stack, node, depth + 1);
    }

    if format_unbound_expression(expression).len() > MAX_INPUT_BYTES {
        return Err(ExpressionComplexityError::CanonicalLengthLimit);
    }
    Ok(())
}

/// Render an unbound expression in deterministic copy/paste-safe syntax.
#[must_use]
pub fn format_unbound_expression(expression: &UnboundExpression) -> String {
    if let Some(rendered) = format_scalar_or_reference(expression) {
        return rendered;
    }
    if let Some(rendered) = format_numeric_operator(expression) {
        return rendered;
    }
    match expression {
        UnboundExpression::If {
            condition,
            then_value,
            else_value,
        } => format_if(condition, then_value, else_value),
        UnboundExpression::IfError { value, fallback } => format_pair("IFERROR", value, fallback),
        UnboundExpression::And(arguments) => format_function("AND", arguments),
        UnboundExpression::Or(arguments) => format_function("OR", arguments),
        UnboundExpression::Not(value) => format_unary("NOT", value),
        _ => extended_call::format_typed(expression),
    }
}

fn format_scalar_or_reference(expression: &UnboundExpression) -> Option<String> {
    let rendered = match expression {
        UnboundExpression::Number(number) => format_number(*number),
        UnboundExpression::Reference(reference) => format_reference(reference, false),
        UnboundExpression::DeletedReference => DELETED_REFERENCE.to_owned(),
        UnboundExpression::AnchoredReference(reference) => format_reference(reference, true),
        UnboundExpression::SameRowReference(field)
        | UnboundExpression::AnchoredSameRowReference(field) => {
            let anchored = matches!(expression, UnboundExpression::AnchoredSameRowReference(_));
            format!("[.{}{field}]", if anchored { "$" } else { "" })
        }
        UnboundExpression::ColumnTotal(column) => format!("[{column}:total]"),
        UnboundExpression::ColumnAggregate { function, column } => {
            format!("[{}.{}:{}]", column.schema, column.field, function.suffix())
        }
        UnboundExpression::ColumnConditional {
            aggregate,
            criteria,
        } => format_conditional(aggregate, criteria),
        UnboundExpression::Lookup { .. } => special_calls::format_lookup(expression),
        _ => return None,
    };
    Some(rendered)
}

fn format_numeric_operator(expression: &UnboundExpression) -> Option<String> {
    let rendered = match expression {
        UnboundExpression::Add { left, right } => format_binary(left, "+", right),
        UnboundExpression::Subtract { left, right } => format_binary(left, "-", right),
        UnboundExpression::Multiply { left, right } => format_binary(left, "*", right),
        UnboundExpression::Divide { left, right } => format_binary(left, "/", right),
        UnboundExpression::Minimum { left, right } => format_pair("min", left, right),
        UnboundExpression::Maximum { left, right } => format_pair("max", left, right),
        UnboundExpression::Compare {
            operator,
            left,
            right,
        } => format_binary(left, operator.as_str(), right),
        UnboundExpression::Round { value, digits } => format_pair("ROUND", value, digits),
        UnboundExpression::Abs(value) => format_unary("ABS", value),
        UnboundExpression::RoundUp { value, digits } => format_pair("ROUNDUP", value, digits),
        UnboundExpression::RoundDown { value, digits } => format_pair("ROUNDDOWN", value, digits),
        _ => return None,
    };
    Some(rendered)
}

fn format_reference(reference: &FieldAddress, anchored: bool) -> String {
    let anchor = if anchored { "$" } else { "" };
    format!("[{}.{anchor}{}]", reference.entity, reference.field)
}

fn format_if(
    condition: &UnboundExpression,
    then_value: &UnboundExpression,
    else_value: &UnboundExpression,
) -> String {
    format!(
        "IF({}, {}, {})",
        format_unbound_expression(condition),
        format_unbound_expression(then_value),
        format_unbound_expression(else_value)
    )
}

/// Build the bound-shape node, defaulting a single-criterion value column to
/// the criterion column itself (SUMIF without a sum range).
fn conditional(
    name: &str,
    values: Option<ColumnAddress>,
    criteria: Vec<UnboundColumnCriterion>,
) -> UnboundExpression {
    if name.starts_with("COUNT") {
        return UnboundExpression::ColumnConditional {
            aggregate: UnboundConditionalAggregate::Count,
            criteria,
        };
    }
    let values = values.or_else(|| criteria.first().map(|criterion| criterion.column.clone()));
    let values = values.expect("a conditional aggregate has at least one column");
    let aggregate = if name.starts_with("AVERAGE") {
        UnboundConditionalAggregate::Average(values)
    } else {
        UnboundConditionalAggregate::Sum(values)
    };
    UnboundExpression::ColumnConditional {
        aggregate,
        criteria,
    }
}

/// Canonical conditional syntax is always the plural `*IFS` spelling.
fn format_conditional(
    aggregate: &UnboundConditionalAggregate,
    criteria: &[UnboundColumnCriterion],
) -> String {
    let mut arguments = Vec::new();
    let name = match aggregate {
        UnboundConditionalAggregate::Sum(values) => {
            arguments.push(format_column(values));
            "SUMIFS"
        }
        UnboundConditionalAggregate::Average(values) => {
            arguments.push(format_column(values));
            "AVERAGEIFS"
        }
        UnboundConditionalAggregate::Count => "COUNTIFS",
    };
    for criterion in criteria {
        arguments.push(format_column(&criterion.column));
        arguments.push(format_criterion(criterion));
    }
    format!("{name}({})", arguments.join(", "))
}

fn format_criterion(criterion: &UnboundColumnCriterion) -> String {
    match criterion.value.as_deref() {
        None => format_string_literal(if criterion.operator == ComparisonOperator::Equal {
            ""
        } else {
            "<>"
        }),
        Some(expression) if criterion.operator == ComparisonOperator::Equal => {
            format_unbound_expression(expression)
        }
        Some(UnboundExpression::Number(number)) => format_string_literal(&format!(
            "{}{}",
            criterion.operator.as_str(),
            format_number(*number)
        )),
        // Parsing only admits a number literal with a relational operator.
        Some(expression) => format_unbound_expression(expression),
    }
}

fn format_column(column: &ColumnAddress) -> String {
    format!("[{}.{}:column]", column.schema, column.field)
}

pub(crate) fn format_string_literal(text: &str) -> String {
    format!("\"{}\"", text.replace('"', "\"\""))
}

fn format_function(name: &str, arguments: &[UnboundExpression]) -> String {
    format!(
        "{name}({})",
        arguments
            .iter()
            .map(format_unbound_expression)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn format_unary(name: &str, value: &UnboundExpression) -> String {
    format!("{name}({})", format_unbound_expression(value))
}

fn format_pair(name: &str, first: &UnboundExpression, second: &UnboundExpression) -> String {
    format!(
        "{name}({}, {})",
        format_unbound_expression(first),
        format_unbound_expression(second)
    )
}

fn format_binary(left: &UnboundExpression, operator: &str, right: &UnboundExpression) -> String {
    format!(
        "({} {operator} {})",
        format_unbound_expression(left),
        format_unbound_expression(right)
    )
}

pub(crate) fn format_number(number: Number) -> String {
    let value = number.get();
    let display = value.to_string();
    let scientific = format!("{value:e}");
    let scientific_round_trips = scientific.parse::<f64>().is_ok_and(|parsed| {
        Number::new(parsed).is_ok_and(|parsed| parsed.to_bits() == number.to_bits())
    });

    if scientific.len() < display.len() && scientific_round_trips {
        scientific
    } else {
        display
    }
}

fn push_children<'expression>(
    stack: &mut Vec<(&'expression UnboundExpression, usize)>,
    expression: &'expression UnboundExpression,
    child_depth: usize,
) {
    match expression {
        UnboundExpression::Lookup {
            key, if_missing, ..
        } => {
            if let Some(value) = if_missing {
                stack.push((value, child_depth));
            }
            stack.push((key, child_depth));
        }
        UnboundExpression::If {
            condition,
            then_value,
            else_value,
        } => {
            stack.push((else_value, child_depth));
            stack.push((then_value, child_depth));
            stack.push((condition, child_depth));
        }
        UnboundExpression::And(_)
        | UnboundExpression::Or(_)
        | UnboundExpression::DateConstructor(_) => {
            extended_call::push_argument_children(expression, stack, child_depth);
        }
        UnboundExpression::Weekday {
            operand,
            return_type,
        } => {
            if let Some(kind) = return_type {
                stack.push((kind, child_depth));
            }
            stack.push((operand, child_depth));
        }
        UnboundExpression::ColumnConditional { criteria, .. } => {
            stack.extend(
                criteria
                    .iter()
                    .rev()
                    .filter_map(|criterion| Some((criterion.value.as_deref()?, child_depth))),
            );
        }
        _ => push_fixed_operands(stack, expression, child_depth),
    }
}

fn push_fixed_operands<'expression>(
    stack: &mut Vec<(&'expression UnboundExpression, usize)>,
    expression: &'expression UnboundExpression,
    child_depth: usize,
) {
    match expression {
        UnboundExpression::Not(value)
        | UnboundExpression::DatePart { operand: value, .. }
        | UnboundExpression::TextFormat { value, .. }
        | UnboundExpression::Abs(value)
        | UnboundExpression::IsBlank(value) => stack.push((value, child_depth)),
        UnboundExpression::Add { left, right }
        | UnboundExpression::Subtract { left, right }
        | UnboundExpression::Multiply { left, right }
        | UnboundExpression::Divide { left, right }
        | UnboundExpression::Minimum { left, right }
        | UnboundExpression::Maximum { left, right }
        | UnboundExpression::Compare { left, right, .. }
        | UnboundExpression::Days {
            end: left,
            start: right,
        }
        | UnboundExpression::IfError {
            value: left,
            fallback: right,
        }
        | UnboundExpression::Round {
            value: left,
            digits: right,
        }
        | UnboundExpression::RoundUp {
            value: left,
            digits: right,
        }
        | UnboundExpression::RoundDown {
            value: left,
            digits: right,
        } => {
            stack.extend([(right.as_ref(), child_depth), (left.as_ref(), child_depth)]);
        }
        UnboundExpression::Number(_)
        | UnboundExpression::TextLiteral(_)
        | UnboundExpression::DeletedReference
        | UnboundExpression::Reference(_)
        | UnboundExpression::SameRowReference(_)
        | UnboundExpression::AnchoredReference(_)
        | UnboundExpression::AnchoredSameRowReference(_)
        | UnboundExpression::ColumnTotal(_)
        | UnboundExpression::ColumnAggregate { .. }
        | UnboundExpression::RangeAggregate { .. }
        // Special forms are traversed by push_children.
        | UnboundExpression::Lookup { .. }
        | UnboundExpression::If { .. }
        | UnboundExpression::And(_)
        | UnboundExpression::Or(_)
        | UnboundExpression::DateConstructor(_)
        | UnboundExpression::Weekday { .. }
        | UnboundExpression::ColumnConditional { .. } => {}
    }
}

struct Parser<'input> {
    input: &'input str,
    bytes: &'input [u8],
    position: usize,
    nodes: usize,
    nesting: usize,
}

impl<'input> Parser<'input> {
    fn new(input: &'input str) -> Self {
        Self {
            input,
            bytes: input.as_bytes(),
            position: 0,
            nodes: 0,
            nesting: 0,
        }
    }

    fn parse_function(&mut self) -> Result<UnboundExpression, FormulaParseError> {
        let start = self.position;
        self.position += 1;
        while self
            .peek()
            .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            self.position += 1;
        }
        let name = &self.input[start..self.position];
        let upper = name.to_ascii_uppercase();
        if matches!(
            upper.as_str(),
            "IF" | "IFERROR"
                | "AND"
                | "OR"
                | "NOT"
                | "ROUND"
                | "ABS"
                | "ROUNDUP"
                | "ROUNDDOWN"
                | "ISBLANK"
                | "YEAR"
                | "MONTH"
                | "DAY"
                | "WEEKDAY"
                | "DAYS"
                | "DATE"
                | "TEXT"
        ) {
            return self.parse_extended_function(start, &upper);
        }
        if matches!(
            upper.as_str(),
            "SUMIF" | "SUMIFS" | "AVERAGEIF" | "AVERAGEIFS" | "COUNTIF" | "COUNTIFS"
        ) {
            return self.parse_conditional_function(start, &upper);
        }
        if upper == "LOOKUP" {
            return self.parse_lookup_call(start);
        }
        self.parse_legacy_min_max_call(start, name)
    }

    fn parse_extended_function(
        &mut self,
        start: usize,
        name: &str,
    ) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        let open = self.position;
        self.expect(b'(', "expected '(' after function name")?;
        self.record_node(start)?;
        let mut arguments = self.with_nesting(open, Self::parse_extended_arguments)?;
        extended_call::check_arity(start, name, arguments.len())?;
        Ok(match name {
            "IF" => {
                let else_value = Box::new(arguments.pop().expect("checked arity"));
                let then_value = Box::new(arguments.pop().expect("checked arity"));
                let condition = Box::new(arguments.pop().expect("checked arity"));
                UnboundExpression::If {
                    condition,
                    then_value,
                    else_value,
                }
            }
            "IFERROR" => {
                let fallback = Box::new(arguments.pop().expect("checked arity"));
                let value = Box::new(arguments.pop().expect("checked arity"));
                UnboundExpression::IfError { value, fallback }
            }
            "YEAR" | "MONTH" | "DAY" | "DATE" | "TEXT" => {
                return extended_call::typed_call(start, name, arguments);
            }
            "WEEKDAY" => {
                let operand = Box::new(arguments.remove(0));
                let return_type = arguments.pop().map(Box::new);
                UnboundExpression::Weekday {
                    operand,
                    return_type,
                }
            }
            "DAYS" => {
                let start = Box::new(arguments.pop().expect("checked arity"));
                let end = Box::new(arguments.pop().expect("checked arity"));
                UnboundExpression::Days { end, start }
            }
            "AND" => UnboundExpression::And(arguments),
            "OR" => UnboundExpression::Or(arguments),
            "NOT" => UnboundExpression::Not(Box::new(arguments.remove(0))),
            "ABS" => UnboundExpression::Abs(Box::new(arguments.remove(0))),
            "ISBLANK" => UnboundExpression::IsBlank(Box::new(arguments.remove(0))),
            "ROUND" | "ROUNDUP" | "ROUNDDOWN" => extended_call::rounding(name, &mut arguments),
            _ => unreachable!("known function"),
        })
    }

    fn parse_conditional_function(
        &mut self,
        start: usize,
        name: &str,
    ) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        let open = self.position;
        self.expect(b'(', "expected '(' after function name")?;
        self.record_node(start)?;
        self.with_nesting(open, |parser| parser.parse_conditional_arguments(name))
    }

    fn parse_conditional_arguments(
        &mut self,
        name: &str,
    ) -> Result<UnboundExpression, FormulaParseError> {
        self.skip_whitespace();
        if self.peek() == Some(b')') {
            return Err(self.error("expected a column argument"));
        }
        let counting = name.starts_with("COUNT");
        if name.ends_with('S') {
            return self.parse_plural_conditional_arguments(name, counting);
        }
        let criterion = self.parse_column_criterion()?;
        let mut values = None;
        self.skip_whitespace();
        if self.peek() == Some(b',') {
            if counting {
                return Err(self.error("COUNTIF takes exactly two arguments"));
            }
            self.position += 1;
            values = Some(self.parse_column_argument()?);
            self.skip_whitespace();
        }
        self.expect(b')', "expected ')' after function arguments")?;
        Ok(conditional(name, values, vec![criterion]))
    }

    fn parse_column_criterion(&mut self) -> Result<UnboundColumnCriterion, FormulaParseError> {
        let column = self.parse_column_argument()?;
        self.skip_whitespace();
        self.expect(b',', "expected ',' after the criterion column")?;
        let (operator, value) = self.parse_criterion()?;
        Ok(UnboundColumnCriterion {
            column,
            operator,
            value,
        })
    }

    fn parse_criterion(
        &mut self,
    ) -> Result<(ComparisonOperator, Option<Box<UnboundExpression>>), FormulaParseError> {
        self.skip_whitespace();
        if self.peek() == Some(b'"') {
            return self.parse_criterion_literal();
        }
        Ok((
            ComparisonOperator::Equal,
            Some(Box::new(self.parse_additive()?)),
        ))
    }
}
