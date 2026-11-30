use std::{io::Write, ops::Range, str};

use quick_xml::{
    NsReader, Reader,
    events::{BytesStart, Event},
    name::ResolveResult,
};

use crate::{DesignerError, interop_adapter::coordinate};

use super::{CellEdits, WORKBOOK, column_name, contents, finding, package_error, refusal};

const MAIN: &[u8] = b"http://schemas.openxmlformats.org/spreadsheetml/2006/main";

pub(super) fn has_formulas(bytes: &[u8]) -> bool {
    let mut reader = Reader::from_reader(bytes);
    loop {
        match reader.read_event().expect("admitted worksheet XML") {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == b"f" => {
                return true;
            }
            Event::Eof => return false,
            _ => {}
        }
    }
}

pub(super) fn worksheet(
    bytes: &[u8],
    name: &str,
    mut edits: CellEdits<'_>,
    strings: &[bool],
) -> Result<(Vec<u8>, bool), DesignerError> {
    let mut scan = Tags::new(bytes);
    let mut output = Vec::with_capacity(bytes.len());
    let mut previous = 0;
    let mut sheet_data = false;
    let mut replaced_shared = false;
    while let Some(tag) = scan.next()? {
        if tag.depth == 1 {
            sheet_data = tag.is(b"sheetData");
        }
        if tag.depth != 3 || !sheet_data || !tag.is(b"c") {
            continue;
        }
        let address = decoded_attr(&tag.node, b"r")?.expect("admitted cell address");
        let key = coordinate(&address).map_err(package_error)?;
        let Some(value) = edits.remove(&key) else {
            continue;
        };
        let location = format!("{name}!{address}");
        let (body, end) = scan.payload(&tag)?;
        replaced_shared |= validate_cell(&tag.node, body, strings, &location)?;
        let (kind, content) = contents(value, &location)?;
        output.extend_from_slice(&bytes[previous..tag.span.start]);
        write_cell(&mut output, &tag.node, kind, &content);
        previous = end;
    }
    if let Some((&(row, column), _)) = edits.first_key_value() {
        return Err(cell_refusal(
            "xlsx_source_cell_missing",
            &format!("{name}!{}{}", column_name(column), row + 1),
            "This edit requires adding a source cell to the worksheet.",
        ));
    }
    output.extend_from_slice(&bytes[previous..]);
    Ok((output, replaced_shared))
}

fn validate_cell(
    cell: &BytesStart<'_>,
    payload: &[u8],
    strings: &[bool],
    location: &str,
) -> Result<bool, DesignerError> {
    let kind = decoded_attr(cell, b"t")?;
    let shared = kind.as_deref() == Some("s");
    let metadata = || {
        cell_refusal(
            "xlsx_source_cell_metadata",
            location,
            "This edit would discard XML metadata attached to the source cell.",
        )
    };
    for attribute in cell.attributes() {
        let attribute = attribute.map_err(package_error)?;
        if !matches!(attribute.key.as_ref(), b"r" | b"s" | b"t")
            && attribute.key.as_namespace_binding().is_none()
        {
            return Err(metadata());
        }
    }
    let value = plain_payload(cell, payload, location)?.ok_or_else(metadata)?;
    if shared && strings[value.trim().parse::<usize>().map_err(package_error)?] {
        return Err(rich_text(location));
    }
    Ok(shared)
}

fn plain_payload(
    cell: &BytesStart<'_>,
    payload: &[u8],
    location: &str,
) -> Result<Option<String>, DesignerError> {
    let mut reader = Reader::from_reader(payload);
    let prefix = cell
        .name()
        .prefix()
        .map_or(&b""[..], |prefix| prefix.into_inner());
    let mut shape = Vec::new();
    let mut text = String::new();
    loop {
        match reader.read_event().map_err(package_error)? {
            Event::Start(tag) | Event::Empty(tag) => {
                check_cell_child(&tag, location)?;
                if !plain_value_tag(&tag, prefix, &mut shape)? {
                    return Ok(None);
                }
            }
            Event::Text(chunk) => text.push_str(&chunk.unescape().map_err(package_error)?),
            Event::CData(chunk) => text.push_str(str::from_utf8(&chunk).map_err(package_error)?),
            Event::End(_) => {}
            Event::Eof => return Ok(Some(text)),
            _ => return Ok(None),
        }
    }
}

fn check_cell_child(tag: &BytesStart<'_>, location: &str) -> Result<(), DesignerError> {
    match tag.local_name().as_ref() {
        b"r" => Err(rich_text(location)),
        b"f" => Err(cell_refusal(
            "xlsx_source_formula_changed",
            location,
            "This edit would replace an original formula.",
        )),
        _ => Ok(()),
    }
}

fn plain_value_tag(
    tag: &BytesStart<'_>,
    prefix: &[u8],
    shape: &mut Vec<u8>,
) -> Result<bool, DesignerError> {
    let name = tag.name();
    if name.prefix().map_or(&b""[..], |prefix| prefix.into_inner()) != prefix {
        return Ok(false);
    }
    let part = match (shape.as_slice(), tag.local_name().as_ref()) {
        ([], b"v") => 1,
        ([], b"is") => 2,
        ([2], b"t") => 3,
        _ => return Ok(false),
    };
    for attribute in tag.attributes() {
        if part != 3 || attribute.map_err(package_error)?.key.as_ref() != b"xml:space" {
            return Ok(false);
        }
    }
    shape.push(part);
    Ok(true)
}

fn write_cell(output: &mut Vec<u8>, tag: &BytesStart<'_>, kind: &str, content: &str) {
    let mut opening = tag_with_attrs(tag, &[b"t"]);
    opening.push_attribute(("t", kind));
    let name = tag.name();
    let qualified = str::from_utf8(name.as_ref()).expect("UTF-8 source tag");
    let body = match qualified.split_once(':') {
        Some((prefix, _)) => content
            .replace("</", &format!("</{prefix}:"))
            .replace("<v", &format!("<{prefix}:v"))
            .replace("<is", &format!("<{prefix}:is"))
            .replace("<t", &format!("<{prefix}:t")),
        None => content.to_owned(),
    };
    output.push(b'<');
    output.extend_from_slice(&opening);
    write!(output, ">{body}</{qualified}>").expect("Vec write");
}

pub(super) fn remove_string_counts(bytes: &[u8]) -> Result<Option<Vec<u8>>, DesignerError> {
    let mut scan = Tags::new(bytes);
    let root = scan.next()?.expect("admitted shared-string root");
    if decoded_attr(&root.node, b"count")?.is_none()
        && decoded_attr(&root.node, b"uniqueCount")?.is_none()
    {
        return Ok(None);
    }
    let tag = tag_with_attrs(&root.node, &[b"count", b"uniqueCount"]);
    Ok(Some(root.replace(bytes, &tag)))
}

pub(super) fn recalculate(bytes: &[u8]) -> Result<Option<Vec<u8>>, DesignerError> {
    let mut scan = Tags::new(bytes);
    let root = scan.next()?.expect("admitted workbook root");
    let mut insertion = scan.offset();
    while let Some(tag) = scan.next()? {
        if tag.depth != 1 {
            continue;
        }
        if tag.is(b"calcPr") {
            return update_calculation(bytes, &tag);
        }
        if matches!(
            tag.node.local_name().as_ref(),
            b"fileVersion"
                | b"fileSharing"
                | b"workbookPr"
                | b"workbookProtection"
                | b"bookViews"
                | b"sheets"
                | b"functionGroups"
                | b"externalReferences"
                | b"definedNames"
        ) {
            insertion = scan.payload(&tag)?.1;
        }
    }
    let name = root.node.name();
    let prefix = name.prefix().map_or("", |prefix| {
        str::from_utf8(prefix.into_inner()).expect("UTF-8 prefix")
    });
    let separator = if prefix.is_empty() { "" } else { ":" };
    let tag = format!("<{prefix}{separator}calcPr fullCalcOnLoad=\"1\"/>");
    Ok(Some(splice(bytes, insertion..insertion, &[tag.as_bytes()])))
}

fn update_calculation(bytes: &[u8], tag: &Tag<'_>) -> Result<Option<Vec<u8>>, DesignerError> {
    if decoded_attr(&tag.node, b"calcMode")?.as_deref() == Some("manual") {
        return Err(cell_refusal(
            "xlsx_manual_calculation",
            WORKBOOK,
            "This workbook uses manual calculation. Its cached formula results may become stale after the edit.",
        ));
    }
    if matches!(
        decoded_attr(&tag.node, b"fullCalcOnLoad")?.as_deref(),
        Some("1" | "true")
    ) {
        return Ok(None);
    }
    let mut updated = tag_with_attrs(&tag.node, &[b"fullCalcOnLoad"]);
    updated.push_attribute(("fullCalcOnLoad", "1"));
    Ok(Some(tag.replace(bytes, &updated)))
}

fn tag_with_attrs<'a>(tag: &'a BytesStart<'_>, excluded: &[&[u8]]) -> BytesStart<'a> {
    let mut result = tag.borrow();
    result.clear_attributes();
    for attr in tag.attributes() {
        let attr = attr.expect("admitted XML attribute");
        if !excluded.contains(&attr.key.as_ref()) {
            result.push_attribute(attr);
        }
    }
    result
}

fn decoded_attr(tag: &BytesStart<'_>, name: &[u8]) -> Result<Option<String>, DesignerError> {
    tag.try_get_attribute(name)
        .map_err(package_error)?
        .map(|attribute| attribute.unescape_value().map(|value| value.into_owned()))
        .transpose()
        .map_err(package_error)
}

fn rich_text(location: &str) -> DesignerError {
    cell_refusal(
        "xlsx_rich_text_flattened",
        location,
        "This edit would flatten the original rich-text runs to plain text.",
    )
}

fn cell_refusal(code: &str, location: &str, message: &str) -> DesignerError {
    refusal(vec![finding(code, location, message)])
}

struct Tag<'a> {
    node: BytesStart<'a>,
    span: Range<usize>,
    depth: usize,
    main: bool,
    empty: bool,
}

impl Tag<'_> {
    fn is(&self, local: &[u8]) -> bool {
        self.main && self.node.local_name().as_ref() == local
    }

    fn replace(&self, bytes: &[u8], node: &BytesStart<'_>) -> Vec<u8> {
        let end: &[u8] = if self.empty { b"/>" } else { b">" };
        splice(bytes, self.span.clone(), &[b"<", node, end])
    }
}

struct Tags<'a> {
    bytes: &'a [u8],
    reader: NsReader<&'a [u8]>,
    depth: usize,
}

impl<'a> Tags<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self {
            bytes,
            reader: NsReader::from_reader(bytes),
            depth: 0,
        }
    }

    fn offset(&self) -> usize {
        usize::try_from(self.reader.buffer_position()).expect("offset in slice")
    }

    fn next(&mut self) -> Result<Option<Tag<'a>>, DesignerError> {
        loop {
            let start = self.offset();
            let event = self.reader.read_event().map_err(package_error)?;
            let depth = self.depth;
            let empty = matches!(event, Event::Empty(_));
            let node = match event {
                Event::Start(node) | Event::Empty(node) => node,
                Event::End(_) => {
                    self.depth -= 1;
                    continue;
                }
                Event::Eof => return Ok(None),
                _ => continue,
            };
            self.depth += usize::from(!empty);
            let main = matches!(self.reader.resolve_element(node.name()).0, ResolveResult::Bound(ns) if ns.as_ref() == MAIN);
            return Ok(Some(Tag {
                node,
                span: start..self.offset(),
                depth,
                main,
                empty,
            }));
        }
    }

    fn payload(&mut self, tag: &Tag<'_>) -> Result<(&'a [u8], usize), DesignerError> {
        if tag.empty {
            return Ok((&[], tag.span.end));
        }
        let mut open = 1;
        loop {
            let end = self.offset();
            match self.reader.read_event().map_err(package_error)? {
                Event::Start(_) => open += 1,
                Event::End(_) => open -= 1,
                Event::Eof => return Err(package_error("Unclosed worksheet element")),
                _ => {}
            }
            if open == 0 {
                self.depth -= 1;
                return Ok((&self.bytes[tag.span.end..end], self.offset()));
            }
        }
    }
}

fn splice(bytes: &[u8], range: Range<usize>, replacement: &[&[u8]]) -> Vec<u8> {
    let mut output = Vec::with_capacity(bytes.len());
    output.extend_from_slice(&bytes[..range.start]);
    for part in replacement {
        output.extend_from_slice(part);
    }
    output.extend_from_slice(&bytes[range.end..]);
    output
}
