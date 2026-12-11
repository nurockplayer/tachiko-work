use crate::{DesignerError, interop_adapter::MAIN};

use super::{Tags, decoded_attr, package_error, splice, tag_with_attrs};

pub(in crate::spreadsheet_overwrite::source) const STYLES: &str = "xl/styles.xml";

pub(in crate::spreadsheet_overwrite::source) fn append_general_style(
    bytes: &[u8],
    index: usize,
) -> Result<Vec<u8>, DesignerError> {
    let mut scan = Tags::new(bytes);
    while let Some(tag) = scan.next()? {
        if tag.depth != 1 || !tag.is(b"cellXfs") {
            continue;
        }
        let (xfs, end) = scan.payload(&tag)?;
        let close = tag.span.end + xfs.len();
        let mut start = tag_with_attrs(&tag.node, &[b"count"]);
        let count = (index + 1).to_string();
        start.push_attribute(("count", count.as_str()));
        let xf = format!(
            "<xf xmlns=\"{MAIN}\" numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\" applyNumberFormat=\"1\"/>"
        );
        return Ok(splice(
            bytes,
            tag.span.start..end,
            &[b"<", &start, b">", xfs, xf.as_bytes(), &bytes[close..end]],
        ));
    }
    Err(package_error("Missing XLSX cell format table"))
}

pub(in crate::spreadsheet_overwrite::source) fn uses_cell_style(
    bytes: &[u8],
    index: usize,
) -> Result<bool, DesignerError> {
    let mut scan = Tags::new(bytes);
    while let Some(tag) = scan.next()? {
        let attribute = if tag.is(b"c") || tag.is(b"row") {
            &b"s"[..]
        } else if tag.is(b"col") {
            b"style"
        } else {
            continue;
        };
        if decoded_attr(&tag.node, attribute)?.is_some_and(|value| value.parse() == Ok(index)) {
            return Ok(true);
        }
    }
    Ok(false)
}
