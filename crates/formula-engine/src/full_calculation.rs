use super::{
    CellFailures, FailureMap, FormulaNodes, FullCalculationParts, PartitionedMap, ValueStore,
    assign_cycle_failures, collect_calculation_nodes, evaluate_ready_formula,
    evaluate_remaining_formulas, evaluation, initial_values, pregraph_failures,
};
use tachiko_semantic_core::Document;

pub(super) fn full_calculation_parts(document: &Document) -> FullCalculationParts {
    #[cfg(feature = "test-instrumentation")]
    super::test_instrumentation::FULL_CALCULATION_RUNS.with(|runs| runs.set(runs.get() + 1));
    let (nodes, formulas, graph) = collect_calculation_nodes(document);
    let mut failures = pregraph_failures(document, &nodes, &formulas);
    let independent = graph.column_slots.is_empty()
        && !graph
            .cell_readers
            .keys()
            .any(|field| formulas.contains_key(field));
    if !independent {
        assign_cycle_failures(&formulas, &graph, &mut failures);
    }
    let mut values = initial_values(&nodes, &failures);
    let mut cell_failures = CellFailures::new();
    if independent {
        // With no formula-to-formula edges every eligible formula is ready.
        // Evaluate in the same stable order as the dependency scheduler.
        evaluate_independent(
            document,
            &formulas,
            &mut failures,
            &mut cell_failures,
            &mut values,
        );
    } else {
        evaluate_remaining_formulas(
            document,
            &formulas,
            &graph,
            &mut failures,
            &mut cell_failures,
            &mut values,
        );
    }
    FullCalculationParts {
        nodes: nodes.into_keys().collect(),
        values: PartitionedMap::from_sorted_iter(values),
        failures,
        cell_failures,
        graph,
    }
}

fn evaluate_independent<V: ValueStore>(
    document: &Document,
    formulas: &FormulaNodes<'_>,
    failures: &mut FailureMap,
    cell_failures: &mut CellFailures,
    values: &mut V,
) {
    let mut columns = evaluation::ColumnCache::default();
    for (formula, expression) in formulas {
        if !failures.contains_key(formula) {
            let mut evaluation = evaluation::Evaluation {
                document,
                owner: formula,
                values,
                columns: &mut columns,
            };
            if let Some(value) =
                evaluate_ready_formula(&mut evaluation, expression, failures, cell_failures)
            {
                values.put(formula.clone(), value);
            }
        }
    }
}
