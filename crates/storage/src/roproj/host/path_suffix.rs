use std::path::{Component, Path, PathBuf};

use crate::FormatError;

pub(super) fn append_unresolved_suffix(
    mut resolved: PathBuf,
    suffix: &[Component<'_>],
    original_path: &Path,
) -> Result<PathBuf, FormatError> {
    for component in suffix {
        match component {
            Component::Normal(segment) => resolved.push(segment),
            Component::CurDir => {}
            Component::ParentDir => {
                return Err(FormatError::PathResolution {
                    path: original_path.to_owned(),
                    message: "unresolved suffix contains a parent component",
                });
            }
            Component::Prefix(_) | Component::RootDir => {
                return Err(FormatError::PathResolution {
                    path: original_path.to_owned(),
                    message: "unresolved suffix contains an absolute-path component",
                });
            }
        }
    }
    Ok(resolved)
}
