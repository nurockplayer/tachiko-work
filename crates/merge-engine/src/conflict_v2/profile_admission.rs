use tachiko_semantic_core::Document;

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
    None
}
