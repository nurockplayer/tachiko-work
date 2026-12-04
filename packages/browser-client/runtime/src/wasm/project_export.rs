use super::{IntoProjectExport, PROJECT, REQUEST, REQUEST_TOO_LARGE};
use crate::{
    DesignerError, DesignerResponse, DesignerRuntime, DesignerWireReply, MAX_WIRE_REQUEST_BYTES,
    ProjectExportProjection, request_too_large_reply,
};

pub(super) fn dispatch<E: IntoProjectExport>(
    runtime: &DesignerRuntime,
    export: fn(&DesignerRuntime, &str) -> Result<E, DesignerError>,
    response: fn(ProjectExportProjection) -> DesignerResponse,
    request_limit: usize,
) -> DesignerWireReply {
    REQUEST.with(|request| {
        let request = request.borrow();
        let request_limit = if request
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            == Some(b'{')
        {
            request_limit
        } else {
            MAX_WIRE_REQUEST_BYTES
        };
        if REQUEST_TOO_LARGE.replace(false) || request.len() > request_limit {
            return serde_json::from_slice(&request_too_large_reply(Some(runtime)))
                .expect("bounded refusal is JSON");
        }
        let Ok(expected_revision) = std::str::from_utf8(&request) else {
            return DesignerWireReply::Error {
                error: DesignerError::InvalidProjectTransfer {
                    message: "expected revision is not UTF-8".to_owned(),
                }
                .failure_projection(runtime.current_revision()),
            };
        };
        match export(runtime, expected_revision) {
            Ok(export) => {
                let export = export.into_project_export();
                let byte_length = export.bytes.len();
                PROJECT.with(|project| *project.borrow_mut() = export.bytes);
                DesignerWireReply::Ok {
                    response: response(ProjectExportProjection {
                        revision: export.revision,
                        byte_length,
                        import_metadata: export.import_metadata,
                    }),
                }
            }
            Err(error) => DesignerWireReply::Error {
                error: error.failure_projection(runtime.current_revision()),
            },
        }
    })
}
