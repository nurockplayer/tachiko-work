use tachiko_formula_engine::calculate;
use tachiko_semantic_core::{
    Document, validate_complete_formula_constraints, validate_document_core,
    validate_keyed_grouped_sum_definitions,
};

use super::MergeOutcomeV2;

pub(super) fn refusal(
    base: &Document,
    left: &Document,
    right: &Document,
) -> Option<MergeOutcomeV2> {
    if [base, left, right]
        .iter()
        .any(|document| document.has_number_formats() || document.has_date_formats())
    {
        return Some(MergeOutcomeV2::UnsupportedNumberFormat);
    }
    if base.keyed_grouped_sum_definitions != left.keyed_grouped_sum_definitions
        || base.keyed_grouped_sum_definitions != right.keyed_grouped_sum_definitions
    {
        return Some(MergeOutcomeV2::UnsupportedKeyedGroupedSumDefinitionChange);
    }
    let inputs = [base, left, right];
    if inputs
        .iter()
        .any(|doc| !doc.retained_excel_formulas.is_empty())
        && inputs
            .iter()
            .any(|doc| doc.id != base.id || !valid_input(doc))
    {
        return Some(MergeOutcomeV2::UnsupportedRetainedExcel);
    }
    None
}

fn valid_input(doc: &Document) -> bool {
    doc.retained_excel_sources_have_scalars()
        && doc
            .retained_excel_formulas
            .keys()
            .all(|cell| doc.authored_formula(cell).is_none())
        && validate_document_core(doc).is_empty()
        && validate_keyed_grouped_sum_definitions(doc).is_ok()
        && calculate(doc).is_ok_and(|calculation| {
            validate_complete_formula_constraints(doc, calculation.values()).is_empty()
        })
}
