use std::{fs, path::Path};

use super::{append_jsonl_records, collect_entity_records, invalid_layout};
use crate::FormatError;

pub(super) fn admit_entity_entry(
    path: &Path,
    records: &mut Vec<(String, Vec<u8>)>,
) -> Result<usize, FormatError> {
    let metadata = fs::symlink_metadata(path).map_err(|source| FormatError::Read {
        path: path.to_owned(),
        source,
    })?;
    if metadata.file_type().is_file() {
        if path.extension().and_then(|extension| extension.to_str()) != Some("jsonl") {
            return invalid_layout(path, "entity input file must have the .jsonl extension");
        }
        append_jsonl_records(path, records)?;
        return Ok(1);
    }
    if metadata.file_type().is_dir() {
        let descendants = collect_entity_records(path, records)?;
        if descendants == 0 {
            return invalid_layout(
                path,
                "nested entity directory has no accepted regular .jsonl descendant",
            );
        }
        return Ok(descendants);
    }
    invalid_layout(
        path,
        "entity input must be an ordinary directory or regular .jsonl file",
    )
}
