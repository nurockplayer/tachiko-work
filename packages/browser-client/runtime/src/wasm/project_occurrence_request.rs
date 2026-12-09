use super::{ProjectCandidateRoute, REQUEST, REQUEST_TOO_LARGE, current_revision};
use crate::{
    DesignerError, DesignerRuntime, DesignerWireReply, MAX_WIRE_REQUEST_BYTES,
    request_too_large_reply,
};

pub(super) fn dispatch(
    route: ProjectCandidateRoute,
    runtime: &mut Option<DesignerRuntime>,
    project: &[u8],
) -> DesignerWireReply {
    REQUEST.with(|request| {
        let request = request.borrow();
        if REQUEST_TOO_LARGE.replace(false) || request.len() > MAX_WIRE_REQUEST_BYTES {
            return serde_json::from_slice(&request_too_large_reply(runtime.as_ref()))
                .expect("bounded refusal is JSON");
        }
        let Ok(occurrence_id) = std::str::from_utf8(&request) else {
            return DesignerWireReply::Error {
                error: DesignerError::InvalidOccurrenceIdentity
                    .failure_projection(current_revision(runtime.as_ref())),
            };
        };
        match route.evaluate(runtime, project, occurrence_id) {
            Ok(response) => DesignerWireReply::Ok { response },
            Err(error) => DesignerWireReply::Error {
                error: error.failure_projection(current_revision(runtime.as_ref())),
            },
        }
    })
}
