use std::collections::BTreeMap;

use crate::{
    DesignerError,
    interop_adapter::{coordinate, xlsx_source_parts::worksheet_table_target},
};

use super::{
    Patches, SheetEdits, Tag, Tags, address, apply_patches, cell_refusal, decoded_attr, index,
};

const OFFICE_REL: &[u8] = b"http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(in crate::spreadsheet_overwrite::source) fn append<'a>(
    parts: &'a BTreeMap<String, Vec<u8>>,
    path: &str,
    name: &str,
    edits: &SheetEdits<'_>,
    working: bool,
) -> Result<(&'a str, Vec<u8>), DesignerError> {
    let refused = || append_refusal(name);
    let worksheet = &parts[path];
    let geometry = worksheet_geometry(worksheet, name)?;
    let id = geometry.table_id.ok_or_else(refused)?;
    let target = worksheet_table_target(parts, path, &id, working)
        .map_err(|_| refused())?
        .ok_or_else(refused)?;
    let (path, bytes) = parts.get_key_value(&target).ok_or_else(refused)?;
    let patches =
        table_patches(bytes, edits, geometry.last_row, &geometry.merges)?.ok_or_else(refused)?;
    Ok((path, apply_patches(bytes, patches)))
}

pub(in crate::spreadsheet_overwrite::source) fn append_refusal(name: &str) -> DesignerError {
    cell_refusal(
        "xlsx_source_table_append",
        name,
        "Appending rows here would leave the original Excel table range unchanged. Use Save a copy to keep the new rows.",
    )
}

type CellRange = [(usize, usize); 2];

struct WorksheetGeometry {
    table_id: Option<String>,
    last_row: Option<usize>,
    merges: Vec<CellRange>,
}

fn worksheet_geometry(bytes: &[u8], name: &str) -> Result<WorksheetGeometry, DesignerError> {
    let mut scan = Tags::new(bytes);
    let mut table_links = Vec::new();
    let mut last_row = None;
    let mut merges = Vec::new();
    while let Some(tag) = scan.next()? {
        match tag.depth {
            2 if tag.is(b"row") => last_row = last_row.max(Some(index(&tag, b"r")?)),
            2 if tag.is(b"tablePart") => table_links.push(table_id(&scan, &tag)?),
            2 if tag.is(b"mergeCell") => {
                let range = decoded_attr(&tag.node, b"ref")?
                    .as_deref()
                    .and_then(parse_range)
                    .ok_or_else(|| append_refusal(name))?;
                merges.push(range);
            }
            _ => {}
        }
    }
    let table_id = match table_links.as_mut_slice() {
        [id] => id.take(),
        _ => None,
    };
    Ok(WorksheetGeometry {
        table_id,
        last_row,
        merges,
    })
}

fn table_id(scan: &Tags<'_>, tag: &Tag<'_>) -> Result<Option<String>, DesignerError> {
    for attribute in tag.node.attributes() {
        let attribute = attribute.map_err(super::package_error)?;
        let (namespace, name) = scan.reader.resolve_attribute(attribute.key);
        if name.as_ref() == b"id"
            && matches!(namespace, quick_xml::name::ResolveResult::Bound(ns) if ns.as_ref() == OFFICE_REL)
        {
            return attribute
                .unescape_value()
                .map(|id| Some(id.into_owned()))
                .map_err(super::package_error);
        }
    }
    Ok(None)
}

fn parse_range(reference: &str) -> Option<CellRange> {
    let (first, last) = reference.split_once(':').unwrap_or((reference, reference));
    Some([coordinate(first).ok()?, coordinate(last).ok()?])
}

fn append_range(
    root: &Tag<'_>,
    edits: &SheetEdits<'_>,
    last_row: Option<usize>,
    merges: &[CellRange],
) -> Result<Option<(CellRange, String)>, DesignerError> {
    let reference = decoded_attr(&root.node, b"ref")?;
    let Some(range @ [first, last]) = reference.as_deref().and_then(parse_range) else {
        return Ok(None);
    };
    let end = last.0 + edits.appended.len();
    let new_last = address((end, last.1));
    let occupied = merges.iter().any(|&[start, finish]| {
        start.0 <= end && finish.0 > last.0 && start.1 <= last.1 && finish.1 >= first.1
    });
    if Some(last.0) != last_row
        || first.0 > last.0
        || first.1 > last.1
        || occupied
        || coordinate(&new_last).is_err()
        || edits
            .appended
            .iter()
            .flatten()
            .any(|(col, _)| !(first.1..=last.1).contains(col))
    {
        return Ok(None);
    }
    Ok(Some((range, format!("{}:{new_last}", address(first)))))
}

fn table_patches(
    bytes: &[u8],
    edits: &SheetEdits<'_>,
    last_row: Option<usize>,
    merges: &[CellRange],
) -> Result<Option<Patches>, DesignerError> {
    let mut scan = Tags::new(bytes);
    let Some(root) = scan.next()? else {
        return Ok(None);
    };
    if !root.is(b"table") || root.empty || !ordinary_table(&root)? {
        return Ok(None);
    }
    let Some((range, replacement)) = append_range(&root, edits, last_row, merges)? else {
        return Ok(None);
    };
    let patches = vec![(root.reference_span()?, replacement.as_bytes().to_vec())];
    table_child_patches(&mut scan, range, &replacement, patches)
}

fn table_child_patches(
    scan: &mut Tags<'_>,
    range: CellRange,
    replacement: &str,
    mut patches: Patches,
) -> Result<Option<Patches>, DesignerError> {
    while let Some(tag) = scan.next_within(1)? {
        if tag.is(b"calculatedColumnFormula") || tag.is(b"sortState") {
            return Ok(None);
        }
        if tag.depth != 1 || !tag.is(b"autoFilter") {
            continue;
        }
        let reference = decoded_attr(&tag.node, b"ref")?;
        if reference.as_deref().and_then(parse_range) != Some(range) || patches.len() > 1 {
            return Ok(None);
        }
        patches.push((tag.reference_span()?, replacement.as_bytes().to_vec()));
    }
    Ok(Some(patches))
}

fn ordinary_table(root: &Tag<'_>) -> Result<bool, DesignerError> {
    let count = decoded_attr(&root.node, b"totalsRowCount")?;
    let shown = decoded_attr(&root.node, b"totalsRowShown")?;
    let kind = decoded_attr(&root.node, b"tableType")?;
    Ok(matches!(count.as_deref(), None | Some("0"))
        && matches!(shown.as_deref(), None | Some("0" | "false"))
        && matches!(kind.as_deref(), None | Some("worksheet")))
}
