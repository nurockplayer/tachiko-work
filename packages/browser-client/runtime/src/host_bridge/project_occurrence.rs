use super::{
    DesignerHost, MAX_SPREADSHEET_METADATA_REQUEST_BYTES, OpenCandidate, candidate_identity,
    current_revision, no_project_open,
};
use crate::{
    DesignerError, DesignerResponse, DesignerRuntime, DesignerWireReply,
    MAX_PROJECT_TRANSFER_BYTES, MAX_WIRE_REQUEST_BYTES, encode_reply, inspect_project,
    inspect_project_working_size, open_local_document, open_local_document_working_size,
    open_portable_ro, open_portable_ro_working_size, open_project, open_project_working_size,
    request_too_large_reply, verify_portable_ro,
};

impl DesignerHost {
    /// Inspect a fully admitted candidate without replacing resident state.
    #[must_use]
    pub fn inspect_project(&self, project: &[u8]) -> Vec<u8> {
        let reply = if project.len() > MAX_PROJECT_TRANSFER_BYTES {
            too_large_project(self.runtime.as_ref())
        } else {
            match inspect_project(project) {
                Ok(opened) => DesignerWireReply::Ok {
                    response: DesignerResponse::Opened(Box::new(opened)),
                },
                Err(error) => DesignerWireReply::Error {
                    error: error.failure_projection(current_revision(self.runtime.as_ref())),
                },
            }
        };
        encode_reply(&reply)
    }

    /// Inspect a fully admitted candidate as a working-size occurrence without
    /// replacing resident state.
    #[must_use]
    pub fn inspect_project_working_size(&self, project: &[u8]) -> Vec<u8> {
        let reply = if project.len() > MAX_PROJECT_TRANSFER_BYTES {
            too_large_project(self.runtime.as_ref())
        } else {
            match inspect_project_working_size(project) {
                Ok(opened) => DesignerWireReply::Ok {
                    response: DesignerResponse::OpenedWindow(Box::new(opened)),
                },
                Err(error) => DesignerWireReply::Error {
                    error: error.failure_projection(current_revision(self.runtime.as_ref())),
                },
            }
        };
        encode_reply(&reply)
    }

    /// Fully admit and install one project candidate.
    #[must_use]
    pub fn open_project(&mut self, project: &[u8], occurrence_id: &[u8]) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_project(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::Opened(Box::new(opened)))
        })
    }

    /// Fully admit and install one project candidate as a working-size
    /// occurrence.
    #[must_use]
    pub fn open_project_working_size(&mut self, project: &[u8], occurrence_id: &[u8]) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_project_working_size(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::OpenedWindow(Box::new(opened)))
        })
    }

    /// Fully admit and install one raw local `.ro` document.
    #[must_use]
    pub fn open_local_document(&mut self, project: &[u8], occurrence_id: &[u8]) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_local_document(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::Opened(Box::new(opened)))
        })
    }

    /// Fully admit and install one raw local `.ro` document as a working-size
    /// occurrence.
    #[must_use]
    pub fn open_local_document_working_size(
        &mut self,
        project: &[u8],
        occurrence_id: &[u8],
    ) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_local_document_working_size(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::OpenedWindow(Box::new(opened)))
        })
    }

    /// Fully verify and admit a genuine portable-package/v1 `.ro` candidate.
    #[must_use]
    pub fn open_portable_ro(&mut self, project: &[u8], occurrence_id: &[u8]) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_portable_ro(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::Opened(Box::new(opened)))
        })
    }

    /// Fully verify and admit a genuine portable-package/v1 `.ro` candidate as
    /// a working-size occurrence.
    #[must_use]
    pub fn open_portable_ro_working_size(
        &mut self,
        project: &[u8],
        occurrence_id: &[u8],
    ) -> Vec<u8> {
        self.open_candidate(project, occurrence_id, |runtime, project, occurrence_id| {
            open_portable_ro_working_size(runtime, project, occurrence_id)
                .map(|opened| DesignerResponse::OpenedWindow(Box::new(opened)))
        })
    }

    /// Verify a genuine portable-package/v1 `.ro` artifact without replacing
    /// the resident occurrence.
    #[must_use]
    pub fn verify_portable_ro(&self, project: &[u8]) -> Vec<u8> {
        let reply = if project.len() > MAX_PROJECT_TRANSFER_BYTES {
            too_large_project(self.runtime.as_ref())
        } else {
            match verify_portable_ro(project) {
                Ok(()) => DesignerWireReply::Ok {
                    response: DesignerResponse::PortableRoVerified(crate::PortableRoVerification {
                        accepted: true,
                    }),
                },
                Err(error) => DesignerWireReply::Error {
                    error: error.failure_projection(current_revision(self.runtime.as_ref())),
                },
            }
        };
        encode_reply(&reply)
    }

    /// Read the trusted scope of the active resident occurrence.
    #[must_use]
    pub fn observe_occurrence(&self) -> Vec<u8> {
        let reply = match self.runtime.as_ref() {
            Some(runtime) => DesignerWireReply::Ok {
                response: DesignerResponse::OccurrenceObserved(runtime.observe_occurrence()),
            },
            None => no_project_open(),
        };
        encode_reply(&reply)
    }

    /// Destroy the current occurrence.
    pub fn close_project(&mut self) {
        self.retained_source = None;
        self.runtime = None;
    }

    fn open_candidate(
        &mut self,
        project: &[u8],
        occurrence_id: &[u8],
        open: OpenCandidate,
    ) -> Vec<u8> {
        let runtime = &mut self.runtime;
        let reply = if project.len() > MAX_PROJECT_TRANSFER_BYTES {
            too_large_project(runtime.as_ref())
        } else if occurrence_id.len() > MAX_SPREADSHEET_METADATA_REQUEST_BYTES {
            // The browser request arena refuses to reserve this identity.
            DesignerWireReply::Error {
                error: DesignerError::InvalidOccurrenceIdentity
                    .failure_projection(current_revision(runtime.as_ref())),
            }
        } else if occurrence_id.len() > MAX_WIRE_REQUEST_BYTES {
            return request_too_large_reply(runtime.as_ref());
        } else {
            candidate_identity::dispatch(runtime, project, occurrence_id, open)
        };
        encode_reply(&reply)
    }
}

fn too_large_project(runtime: Option<&DesignerRuntime>) -> DesignerWireReply {
    DesignerWireReply::Error {
        error: DesignerError::ProjectTransferTooLarge {
            actual: MAX_PROJECT_TRANSFER_BYTES.saturating_add(1),
            maximum: MAX_PROJECT_TRANSFER_BYTES,
        }
        .failure_projection(current_revision(runtime)),
    }
}
