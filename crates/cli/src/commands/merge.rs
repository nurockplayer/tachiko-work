use std::path::Path;

use tachiko_storage::{FormatError, load, to_canonical_string};
use tachiko_workspace_engine::{
    WorkspaceMergeOutcome, merge_documents as merge_semantic_documents,
};

use super::{CommandError, render_merge_conflicts, write_new};

pub fn merge_documents(
    base_path: &Path,
    ours_path: &Path,
    theirs_path: &Path,
    output: &Path,
) -> Result<String, CommandError> {
    let base = load(base_path)?;
    let ours = load(ours_path)?;
    let theirs = load(theirs_path)?;
    // This command writes frozen direct .ro. Refuse before reconciliation can
    // discard input data that this output representation cannot encode.
    if [&base, &ours, &theirs]
        .iter()
        .any(|document| !document.authored_formulas.is_empty())
    {
        return Err(FormatError::UnsupportedAuthoredFormula.into());
    }
    let preview = match merge_semantic_documents(&base, &ours, &theirs)? {
        WorkspaceMergeOutcome::Merged(preview) => preview,
        WorkspaceMergeOutcome::Conflicted(conflicts) => {
            return Err(CommandError::MergeConflicts {
                conflicts: render_merge_conflicts(&conflicts),
            });
        }
    };
    let impact = preview.diff.render_text();
    let encoded = to_canonical_string(&preview.document)?;
    write_new(output, encoded.as_bytes())?;

    Ok(format!("{impact}wrote {}\n", output.display()))
}
