use std::path::Path;

use super::{ROPROJ_V3_PRESENTATION_PATH, invalid_layout, read_directory};
use crate::FormatError;

#[derive(Default)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "Each flag records the independent presence of an exact root entry name"
)]
pub(super) struct RootEntryPresence {
    pub(super) manifest: bool,
    pub(super) schemas: bool,
    pub(super) entities: bool,
    pub(super) definitions: bool,
    pub(super) presentation: bool,
}

pub(super) fn inventory_root_entries(
    root: &Path,
    definitions: bool,
    presentation: bool,
) -> Result<RootEntryPresence, FormatError> {
    let mut found = RootEntryPresence::default();
    for entry in read_directory(root)? {
        match entry.file_name().to_str() {
            Some("manifest.json") => found.manifest = true,
            Some("schemas.json") => found.schemas = true,
            Some("entities") => found.entities = true,
            Some("definitions.json") if definitions => found.definitions = true,
            Some(ROPROJ_V3_PRESENTATION_PATH) if presentation => found.presentation = true,
            _ => {
                return invalid_layout(
                    &entry.path(),
                    "unknown top-level child in canonical .roproj/v1",
                );
            }
        }
    }
    Ok(found)
}
