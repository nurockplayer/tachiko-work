use serde::Deserialize;

use crate::{
    MAX_SPREADSHEET_METADATA_REQUEST_BYTES, MAX_WIRE_REQUEST_BYTES, MAX_WORKING_WIRE_REQUEST_BYTES,
};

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

pub(super) fn request_too_large(
    request: &[u8],
    allocation_refused: bool,
    working_size: bool,
) -> bool {
    let metadata_admitted = metadata_admitted(request, working_size);
    let maximum = if is_working_native_export(request, working_size) {
        MAX_WORKING_WIRE_REQUEST_BYTES
    } else {
        MAX_SPREADSHEET_METADATA_REQUEST_BYTES
    };
    allocation_refused || request.len() > maximum || !metadata_admitted
}

fn metadata_admitted(request: &[u8], working_size: bool) -> bool {
    if request.len() <= MAX_WIRE_REQUEST_BYTES {
        return true;
    }
    request
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
        == Some(b'{')
        && serde_json::from_slice::<MetadataControl>(request).is_ok_and(|control| {
            match control.kind {
                MetadataControlKind::Export
                | MetadataControlKind::InspectProject
                | MetadataControlKind::OpenProject => true,
                MetadataControlKind::ExportNativeTracker
                | MetadataControlKind::ExportNativeBudget => working_size,
            }
        })
}

fn is_working_native_export(request: &[u8], working_size: bool) -> bool {
    working_size
        && serde_json::from_slice::<MetadataControl>(request).is_ok_and(|control| {
            matches!(
                control.kind,
                MetadataControlKind::ExportNativeTracker | MetadataControlKind::ExportNativeBudget
            )
        })
}
