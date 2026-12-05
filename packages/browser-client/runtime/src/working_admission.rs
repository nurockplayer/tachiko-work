use super::{
    CapacityUsage, DesignerError, DesignerRuntime, Document, PresentationStore, SessionProfile,
    WorkingAdmission, capacity, ensure_working_size_strings, save_size,
};

pub(super) fn admit(
    document: &Document,
    saved_bytes: Option<u64>,
) -> Result<(CapacityUsage, WorkingAdmission), DesignerError> {
    let usage = capacity::check_document_for(document, SessionProfile::WorkingSize)?;
    let strings = ensure_working_size_strings(document)?;
    let saved_bytes = saved_bytes.unwrap_or_else(|| save_size::saved_bytes_upper_bound(document));
    capacity::check_working_saved_bytes_bound(saved_bytes, 0)?;
    Ok((
        usage,
        WorkingAdmission {
            saved_bytes,
            strings,
        },
    ))
}

impl DesignerRuntime {
    pub(super) fn capacity_limits(&self) -> capacity::CapacityLimits {
        capacity::document_limits(self.profile, self.session.document(), &self.capacity_usage)
    }

    pub(super) fn from_saved_working_size(
        document: Document,
        occurrence_id: &str,
        presentation: PresentationStore,
    ) -> Result<Self, DesignerError> {
        let presentation_bytes = save_size::presentation_saved_bytes(&presentation)?;
        let saved_bytes = save_size::saved_bytes_upper_bound(&document);
        capacity::check_working_saved_bytes_bound(saved_bytes, presentation_bytes)?;
        let mut runtime = Self::from_document_profile_baseline(
            document,
            occurrence_id,
            SessionProfile::WorkingSize,
            Some(saved_bytes),
        )?;
        runtime.presentation = presentation;
        runtime.presentation_saved_bytes = presentation_bytes;
        runtime.order_collections();
        Ok(runtime)
    }
}
