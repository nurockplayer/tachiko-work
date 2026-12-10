use serde::Deserialize;

use super::{MAX_HOST_WORKING_WIRE_REQUEST_BYTES, MAX_SPREADSHEET_METADATA_REQUEST_BYTES};
use crate::{DesignerRuntime, MAX_WIRE_REQUEST_BYTES, capacity::SessionProfile};

pub(super) fn metadata_limit(request: &[u8], runtime: Option<&DesignerRuntime>) -> usize {
    let working_native = runtime
        .is_some_and(|runtime| runtime.profile == SessionProfile::WorkingSize)
        && serde_json::from_slice::<MetadataControl>(request).is_ok_and(|control| {
            matches!(
                control.kind,
                MetadataControlKind::ExportNativeTracker | MetadataControlKind::ExportNativeBudget
            )
        });
    if working_native {
        MAX_HOST_WORKING_WIRE_REQUEST_BYTES
    } else {
        MAX_SPREADSHEET_METADATA_REQUEST_BYTES
    }
}

pub(super) fn metadata_eligible(request: &[u8], runtime: Option<&DesignerRuntime>) -> bool {
    request.len() <= MAX_WIRE_REQUEST_BYTES
        || (request
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            == Some(b'{')
            && serde_json::from_slice::<MetadataControl>(request).is_ok_and(|control| {
                matches!(
                    control.kind,
                    MetadataControlKind::Export
                        | MetadataControlKind::InspectProject
                        | MetadataControlKind::OpenProject
                ) || (matches!(
                    control.kind,
                    MetadataControlKind::ExportNativeTracker
                        | MetadataControlKind::ExportNativeBudget
                ) && runtime
                    .is_some_and(|runtime| runtime.profile == SessionProfile::WorkingSize))
            }))
}

#[derive(Deserialize)]
struct MetadataControl {
    #[serde(rename = "type")]
    kind: MetadataControlKind,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum MetadataControlKind {
    Export,
    ExportNativeTracker,
    ExportNativeBudget,
    InspectProject,
    OpenProject,
}
