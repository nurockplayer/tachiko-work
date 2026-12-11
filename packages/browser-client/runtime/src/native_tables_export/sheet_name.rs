use std::collections::BTreeSet;

use crate::interop_adapter::{
    FidelityCategory, FidelityFinding, NativeTablesCheck, native_tables_caseless_key,
    native_tables_compatibility, native_tables_trim_worksheet_name, st_xstring,
};
use crate::{CollectionSpec, DesignerError};

use super::finding;

pub(super) fn project_sheet_name(
    spec: &CollectionSpec,
    csv: bool,
    names: &mut BTreeSet<String>,
    ledger: &mut Vec<FidelityFinding>,
) -> Result<String, DesignerError> {
    let name = if csv {
        mapped_name(&spec.summary.display_name, true, names)
    } else {
        native_tables_compatibility(
            NativeTablesCheck::Name {
                value: &spec.summary.display_name,
                worksheet: true,
                used: names,
                allocate: true,
            },
            &format!("collection {}/sheet-name", spec.summary.id),
        )
        .map_err(|finding| DesignerError::NativeTablesExport { finding })?
        .name
    };
    // CSV has no worksheet name, but keeping this deterministic internal name
    // lets the same rectangular validator check both projections.
    if !csv {
        ledger.push(finding(
            FidelityCategory::Converted,
            "native_tables_worksheet_name",
            &spec.summary.id,
            format!(
                "Worksheet name {:?} mapped to {name:?}.",
                spec.summary.display_name
            ),
        ));
    }
    Ok(name)
}

fn safe_character(c: char) -> bool {
    c >= ' ' && !matches!(c, '\u{fffe}' | '\u{ffff}')
}

fn mapped_base_name(source: &str, worksheet: bool) -> String {
    let cleaned: String = source
        .chars()
        .map(|c| {
            if !safe_character(c) || (worksheet && "[]:*?/\\".contains(c)) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = if worksheet {
        native_tables_trim_worksheet_name(&cleaned).to_owned()
    } else {
        cleaned
    };
    if cleaned.trim().is_empty() || (worksheet && st_xstring(&cleaned)) {
        if worksheet { "Table" } else { "Column" }.to_owned()
    } else {
        cleaned
    }
}

/// Reserve suffix space before truncating, and always test the complete name.
/// `BTreeSet` membership is only a lookup; allocation follows canonical order.
pub(super) fn mapped_name(source: &str, worksheet: bool, used: &mut BTreeSet<String>) -> String {
    let base = mapped_base_name(source, worksheet);
    for serial in 1.. {
        let suffix = if serial == 1 {
            String::new()
        } else {
            format!(" ({serial})")
        };
        let prefix: String = if worksheet {
            base.chars()
                .take(31 - suffix.chars().count())
                .collect::<String>()
                .trim_end_matches('\'')
                .to_owned()
        } else {
            base.clone()
        };
        let candidate = format!("{prefix}{suffix}");
        if used.insert(native_tables_caseless_key(&candidate)) {
            return candidate;
        }
    }
    unreachable!("the finite export profile cannot exhaust name suffixes")
}
