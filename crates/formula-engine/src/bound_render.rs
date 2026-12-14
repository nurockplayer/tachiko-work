//! Canonical authoring text for a bound expression.

use std::collections::BTreeMap;

use super::{
    ColumnAddress, ColumnRef, Expression, FieldAddress, FieldRef, parser, render_bound_function,
    render_bound_reference, render_conditional, typed_nodes,
};

pub(super) fn render_bound(
    expression: &Expression,
    owner: &FieldRef,
    addresses: &BTreeMap<FieldRef, FieldAddress>,
    columns: &BTreeMap<ColumnRef, ColumnAddress>,
) -> String {
    BoundRenderer {
        owner,
        addresses,
        columns,
    }
    .render(expression)
}

/// Renders a bound expression as canonical authoring text, one node family
/// per method.
struct BoundRenderer<'a> {
    owner: &'a FieldRef,
    addresses: &'a BTreeMap<FieldRef, FieldAddress>,
    columns: &'a BTreeMap<ColumnRef, ColumnAddress>,
}

impl BoundRenderer<'_> {
    fn render(&self, expression: &Expression) -> String {
        self.operand(expression)
            .or_else(|| self.arithmetic(expression))
            .unwrap_or_else(|| self.function(expression))
    }

    /// References, column reads, lookups and the typed nodes.
    fn operand(&self, expression: &Expression) -> Option<String> {
        let (owner, addresses, columns) = (self.owner, self.addresses, self.columns);
        Some(match expression {
            Expression::Number(number) => parser::format_number(*number),
            Expression::DeletedReference {} => "#REF!".to_owned(),
            Expression::Reference(reference) | Expression::AnchoredReference(reference) => {
                render_bound_reference(
                    &addresses[reference],
                    matches!(expression, Expression::AnchoredReference(_)),
                    false,
                )
            }
            Expression::SameRowReference(field) | Expression::AnchoredSameRowReference(field) => {
                render_bound_reference(
                    &addresses[&FieldRef::new(owner.entity.clone(), field.clone())],
                    matches!(expression, Expression::AnchoredSameRowReference(_)),
                    true,
                )
            }
            Expression::ColumnTotal(column) => {
                let address = &columns[column];
                format!("[{}.{}:total]", address.schema, address.field)
            }
            Expression::ColumnAggregate { function, column } => {
                let address = &columns[column];
                format!(
                    "[{}.{}:{}]",
                    address.schema,
                    address.field,
                    function.suffix()
                )
            }
            Expression::ColumnConditional {
                aggregate,
                criteria,
            } => render_conditional(aggregate, criteria, owner, addresses, columns),
            Expression::Lookup {
                key,
                key_column,
                result_column,
                if_missing,
                rows,
            } => self.lookup(
                key,
                (key_column, result_column),
                if_missing.as_deref(),
                *rows,
            ),
            Expression::DatePart { .. }
            | Expression::Weekday { .. }
            | Expression::Days { .. }
            | Expression::TextLiteral(_)
            | Expression::TextFormat { .. }
            | Expression::DateConstructor(_)
            | Expression::RangeAggregate { .. }
            | Expression::IsBlank(_) => typed_nodes::render(expression, owner, addresses, columns),
            _ => return None,
        })
    }

    /// Infix operators, `min` / `max` and the rounding functions.
    fn arithmetic(&self, expression: &Expression) -> Option<String> {
        Some(match expression {
            Expression::Add { left, right } => self.binary(left, "+", right),
            Expression::Subtract { left, right } => self.binary(left, "-", right),
            Expression::Multiply { left, right } => self.binary(left, "*", right),
            Expression::Divide { left, right } => self.binary(left, "/", right),
            Expression::Minimum { left, right } => {
                format!("min({}, {})", self.render(left), self.render(right))
            }
            Expression::Maximum { left, right } => {
                format!("max({}, {})", self.render(left), self.render(right))
            }
            Expression::Compare {
                operator,
                left,
                right,
            } => self.binary(left, operator.as_str(), right),
            Expression::Round { value, digits } => {
                format!("ROUND({}, {digits})", self.render(value))
            }
            Expression::Abs(value) => format!("ABS({})", self.render(value)),
            Expression::RoundUp { value, digits } => {
                format!("ROUNDUP({}, {digits})", self.render(value))
            }
            Expression::RoundDown { value, digits } => {
                format!("ROUNDDOWN({}, {digits})", self.render(value))
            }
            _ => return None,
        })
    }

    /// Logical functions; every other node is handled by [`Self::operand`] or
    /// [`Self::arithmetic`].
    fn function(&self, expression: &Expression) -> String {
        let (owner, addresses, columns) = (self.owner, self.addresses, self.columns);
        match expression {
            Expression::If {
                condition,
                then_value,
                else_value,
            } => format!(
                "IF({}, {}, {})",
                self.render(condition),
                self.render(then_value),
                self.render(else_value)
            ),
            Expression::IfError { value, fallback } => {
                format!("IFERROR({}, {})", self.render(value), self.render(fallback))
            }
            Expression::And(arguments) => {
                render_bound_function("AND", arguments, owner, addresses, columns)
            }
            Expression::Or(arguments) => {
                render_bound_function("OR", arguments, owner, addresses, columns)
            }
            Expression::Not(value) => format!("NOT({})", self.render(value)),
            Expression::Number(_)
            | Expression::DeletedReference {}
            | Expression::Reference(_)
            | Expression::AnchoredReference(_)
            | Expression::SameRowReference(_)
            | Expression::AnchoredSameRowReference(_)
            | Expression::ColumnTotal(_)
            | Expression::ColumnAggregate { .. }
            | Expression::ColumnConditional { .. }
            | Expression::Lookup { .. }
            | Expression::DatePart { .. }
            | Expression::Weekday { .. }
            | Expression::Days { .. }
            | Expression::TextLiteral(_)
            | Expression::TextFormat { .. }
            | Expression::DateConstructor(_)
            | Expression::RangeAggregate { .. }
            | Expression::IsBlank(_)
            | Expression::Add { .. }
            | Expression::Subtract { .. }
            | Expression::Multiply { .. }
            | Expression::Divide { .. }
            | Expression::Minimum { .. }
            | Expression::Maximum { .. }
            | Expression::Compare { .. }
            | Expression::Round { .. }
            | Expression::Abs(_)
            | Expression::RoundUp { .. }
            | Expression::RoundDown { .. } => {
                unreachable!("operand and arithmetic nodes render before logical functions")
            }
        }
    }

    fn lookup(
        &self,
        key: &Expression,
        (key_column, result_column): (&ColumnRef, &ColumnRef),
        if_missing: Option<&Expression>,
        rows: Option<(u32, u32)>,
    ) -> String {
        let keys = parser::format_lookup_column(&self.columns[key_column], rows);
        let results = parser::format_lookup_column(&self.columns[result_column], rows);
        let fallback = if_missing
            .map(|value| format!(", {}", self.render(value)))
            .unwrap_or_default();
        format!("LOOKUP({}, {keys}, {results}{fallback})", self.render(key))
    }

    fn binary(&self, left: &Expression, operator: &str, right: &Expression) -> String {
        format!("({} {operator} {})", self.render(left), self.render(right))
    }
}
