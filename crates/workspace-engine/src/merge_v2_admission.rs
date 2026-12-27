use super::{
    Document, ValidationRole, WorkspaceError, require_merge_keyed_definitions,
    require_validated_calculation_for,
};

pub(super) fn validate_inputs(
    base: &Document,
    left: &Document,
    right: &Document,
) -> Result<(), WorkspaceError> {
    for (document, role) in [
        (base, ValidationRole::MergeBase),
        (left, ValidationRole::MergeOurs),
        (right, ValidationRole::MergeTheirs),
    ] {
        require_merge_keyed_definitions(document, role)?;
        require_validated_calculation_for(document, role)?;
    }
    // Preserve format refusal precedence while marked publication remains unsupported.
    let inputs = [base, left, right];
    if inputs
        .iter()
        .any(|doc| doc.has_number_formats() || doc.has_date_formats())
    {
        return Err(WorkspaceError::UnsupportedNumberFormatMerge);
    }
    if inputs
        .iter()
        .any(|doc| !doc.retained_excel_formulas.is_empty())
    {
        return Err(WorkspaceError::UnsupportedRetainedExcel);
    }
    Ok(())
}
