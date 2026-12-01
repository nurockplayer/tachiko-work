use super::{OpenCandidate, current_revision};
use crate::{DesignerError, DesignerRuntime, DesignerWireReply};

pub(super) fn dispatch(
    runtime: &mut Option<DesignerRuntime>,
    project: &[u8],
    occurrence_id: &[u8],
    open: OpenCandidate,
) -> DesignerWireReply {
    let Ok(occurrence_id) = std::str::from_utf8(occurrence_id) else {
        return DesignerWireReply::Error {
            error: DesignerError::InvalidOccurrenceIdentity
                .failure_projection(current_revision(runtime.as_ref())),
        };
    };

    match open(runtime, project, occurrence_id) {
        Ok(response) => DesignerWireReply::Ok { response },
        Err(error) => DesignerWireReply::Error {
            error: error.failure_projection(current_revision(runtime.as_ref())),
        },
    }
}
