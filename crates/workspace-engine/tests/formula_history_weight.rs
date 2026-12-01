use tachiko_semantic_core::{Expression, FieldRef, Number};
use tachiko_workspace_engine::patch_lifecycle::SemanticCommand;

fn weight(expression: Expression) -> usize {
    SemanticCommand::formula_restore(FieldRef::new("entity", "field"), expression).approx_bytes()
}

#[test]
fn formula_literal_length_increases_history_weight() {
    let short = weight(Expression::TextLiteral("x".into()));
    let long = weight(Expression::TextLiteral("x".repeat(1024)));
    assert_eq!(long - short, 1023);
}

#[test]
fn formula_format_length_increases_history_weight() {
    let format_weight = |format| {
        weight(Expression::TextFormat {
            value: Box::new(Expression::Number(Number::default())),
            format,
        })
    };
    assert_eq!(format_weight("0.00".into()) - format_weight("0".into()), 3);
}
