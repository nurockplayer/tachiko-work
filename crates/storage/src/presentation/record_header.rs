use serde::Deserialize;
use tachiko_semantic_core::MAX_EXPRESSION_DEPTH;

use super::{KIND_CELL, KIND_RULE, KIND_STYLE, KIND_TABLE, PRESENTATION_PATH};
use crate::{
    FormatError,
    roproj::v3::{deserialize_roproj, invalid_representation, map_frontend_error},
    strict_json::inspect_roproj,
};

// A deepest valid record is: rule -> condition -> 63 conditional aggregates,
// each adding `args`, `criteria`, a criterion and the expression under `value`,
// then a last conditional whose innermost container is a criterion's `column`.
const PRESENTATION_MAX_JSON_NESTING: usize = 1 + 4 * (MAX_EXPRESSION_DEPTH - 1) + 5;

pub(super) fn read_record_header(
    record: &str,
    record_index: usize,
    previous_kind: Option<u8>,
) -> Result<(String, u8), FormatError> {
    if record.is_empty() {
        return invalid_representation(
            "presentation.jsonl contains a blank JSONL record".to_owned(),
        );
    }
    let path = format!("{PRESENTATION_PATH}:{}", record_index + 1);
    inspect_roproj(record, PRESENTATION_MAX_JSON_NESTING)
        .map_err(|error| map_frontend_error(&path, error))?;
    let probe: KindProbe = deserialize_roproj(&path, record)?;
    let kind = record_kind(&probe.kind)?;
    if let Some(previous) = previous_kind {
        if kind < previous {
            return invalid_representation(
                "presentation records are not in style, table, rule, cell order".to_owned(),
            );
        }
    }
    Ok((path, kind))
}

fn record_kind(kind: &str) -> Result<u8, FormatError> {
    match kind {
        "style" => Ok(KIND_STYLE),
        "table" => Ok(KIND_TABLE),
        "rule" => Ok(KIND_RULE),
        "cell" => Ok(KIND_CELL),
        other => invalid_representation(format!("unknown presentation record kind '{other}'")),
    }
}

#[derive(Deserialize)]
struct KindProbe {
    kind: String,
}
