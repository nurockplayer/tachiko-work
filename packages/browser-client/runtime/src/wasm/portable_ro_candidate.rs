use super::{REQUEST, REQUEST_TOO_LARGE, current_revision};
use crate::{
    DesignerError, DesignerResponse, DesignerRuntime, DesignerWireReply, MAX_WIRE_REQUEST_BYTES,
    open_portable_ro, open_portable_ro_working_size, request_too_large_reply,
};

pub(super) fn dispatch(
    runtime: &mut Option<DesignerRuntime>,
    project: &[u8],
    working_size: bool,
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
        let opened = if working_size {
            open_portable_ro_working_size(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::OpenedWindow(Box::new(opened)))
        } else {
            open_portable_ro(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::Opened(Box::new(opened)))
        };
        match opened {
            Ok(response) => DesignerWireReply::Ok { response },
            Err(error) => DesignerWireReply::Error {
                error: error.failure_projection(current_revision(runtime.as_ref())),
            },
        }
    })
}
