use std::{borrow::Cow, collections::BTreeMap, io::Write, ops::Range, str};

use quick_xml::{
    NsReader, Reader,
    events::{BytesStart, Event},
    name::ResolveResult,
};

use crate::{
    DesignerError,
    interop_adapter::{column_aggregate, coordinate},
};

use super::{SheetEdits, WORKBOOK, column_name, contents, finding, package_error, refusal};

mod added;
mod styles;
pub(super) mod table;
pub(super) use added::register_sheets;
pub(super) use styles::{STYLES, append_general_style, uses_cell_style};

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

pub(super) fn has_table_parts(bytes: &[u8]) -> Result<bool, DesignerError> {
    let mut scan = Tags::new(bytes);
    while let Some(tag) = scan.next()? {
        if tag.depth == 1 && tag.is(b"tableParts") && !tag.empty {
            return Ok(scan
                .next_within(2)?
                .is_some_and(|part| part.is(b"tablePart")));
        }
    }
    Ok(false)
}

pub(super) fn trailing_summary(
    bytes: &[u8],
    header: usize,
) -> Result<Option<usize>, DesignerError> {
    let mut scan = Tags::new(bytes);
    while let Some(tag) = scan.next()? {
        if tag.depth == 1 && tag.is(b"sheetData") && !tag.empty {
            return last_summary_row(&mut scan, header);
        }
    }
    Ok(None)
}

fn last_summary_row(scan: &mut Tags<'_>, header: usize) -> Result<Option<usize>, DesignerError> {
    let mut last = (0, &[][..]);
    while let Some(tag) = scan.next_within(2)? {
        let number = index(&tag, b"r")? + 1;
        let (body, _) = scan.payload(&tag)?;
        if number > last.0 && has_cell_content(body)? {
            last = (number, body);
        }
    }
    let (row, body) = last;
    Ok(trailing_aggregate(body, header, row)?.then_some(row))
}

fn has_cell_content(bytes: &[u8]) -> Result<bool, DesignerError> {
    let mut reader = Reader::from_reader(bytes);
    loop {
        match reader.read_event().map_err(package_error)? {
            Event::Start(tag) | Event::Empty(tag) if tag.local_name().as_ref() == b"f" => {
                return Ok(true);
            }
            Event::Start(tag) if tag.local_name().as_ref() == b"is" => return Ok(true),
            Event::Start(tag)
                if tag.local_name().as_ref() == b"v"
                    && !reader
                        .read_text(tag.name())
                        .map_err(package_error)?
                        .is_empty() =>
            {
                return Ok(true);
            }
            Event::Eof => return Ok(false),
            _ => {}
        }
    }
}

pub(super) fn worksheet(
    bytes: &[u8],
    name: &str,
    edits: SheetEdits<'_>,
    strings: &[bool],
) -> Result<(Vec<u8>, bool), DesignerError> {
    let mut scan = Tags::new(bytes);
    let mut worksheet = Worksheet {
        name,
        strings,
        edits,
        columns: Vec::new(),
        patches: Vec::new(),
        added: Vec::new(),
        replaced_shared: false,
    };
    let mut dimension = None;
    while let Some(tag) = scan.next()? {
        match tag.depth {
            1 if tag.is(b"dimension") => dimension = Some(tag),
            1 if tag.is(b"cols") && !tag.empty => worksheet.column_styles(&mut scan)?,
            1 if tag.is(b"sheetData") => {
                worksheet.sheet_data(&mut scan, &tag)?;
                break;
            }
            _ => {}
        }
    }
    if let Some(dimension) = dimension {
        worksheet.expand_dimension(&dimension)?;
    }
    Ok((
        apply_patches(bytes, worksheet.patches),
        worksheet.replaced_shared,
    ))
}

type Styles = Vec<(Range<usize>, String)>;
type Patches = Vec<(Range<usize>, Vec<u8>)>;

struct Worksheet<'a> {
    name: &'a str,
    strings: &'a [bool],
    edits: SheetEdits<'a>,
    columns: Styles,
    patches: Patches,
    added: Vec<(usize, usize)>,
    replaced_shared: bool,
}

impl Worksheet<'_> {
    fn column_styles(&mut self, scan: &mut Tags<'_>) -> Result<(), DesignerError> {
        while let Some(tag) = scan.next_within(2)? {
            if tag.is(b"col") {
                if let Some(style) = decoded_attr(&tag.node, b"style")? {
                    let first = decoded_attr(&tag.node, b"min")?.unwrap_or_else(|| "1".into());
                    let last = decoded_attr(&tag.node, b"max")?.unwrap_or_else(|| "1".into());
                    let first = first.parse::<usize>().map_err(package_error)?;
                    let last = last.parse::<usize>().map_err(package_error)?;
                    self.columns.push((first - 1..last, style));
                }
            }
            scan.payload(&tag)?;
        }
        Ok(())
    }

    fn sheet_data(&mut self, scan: &mut Tags<'_>, data: &Tag<'_>) -> Result<(), DesignerError> {
        let mut positions = BTreeMap::new();
        if !data.empty {
            while let Some(tag) = scan.next_within(2)? {
                let row = index(&tag, b"r")?;
                positions.insert(row, tag.span.start);
                if self
                    .edits
                    .cells
                    .range((row, 0)..=(row, usize::MAX))
                    .next()
                    .is_some()
                {
                    self.row(scan, &tag, row)?;
                } else {
                    scan.payload(&tag)?;
                }
            }
        }
        let first_appended = positions.last_key_value().map_or(0, |(&row, _)| row + 1);
        for (index, cells) in std::mem::take(&mut self.edits.appended)
            .into_iter()
            .enumerate()
        {
            let row = first_appended + index;
            for (column, value) in cells {
                self.edits.cells.insert((row, column), Some(value));
            }
        }
        self.insert_rows(data, &positions, scan.close)
    }

    fn insert_rows(
        &mut self,
        data: &Tag<'_>,
        positions: &BTreeMap<usize, usize>,
        close: usize,
    ) -> Result<(), DesignerError> {
        let row_name = child_name(data, "row");
        let cell_name = child_name(data, "c");
        let mut rows = Vec::new();
        while let Some((&(row, _), _)) = self.edits.cells.first_key_value() {
            let mut row_xml = Vec::new();
            self.insert_cells(&mut row_xml, &cell_name, None, (row, 0..usize::MAX))?;
            let target = positions
                .range(row..)
                .next()
                .map_or(close, |(_, &start)| start);
            write!(rows, "<{row_name} r=\"{}\">", row + 1).expect("Vec write");
            rows.extend(row_xml);
            write!(rows, "</{row_name}>").expect("Vec write");
            if !data.empty {
                self.patches
                    .push((target..target, std::mem::take(&mut rows)));
            }
        }
        if data.empty && !rows.is_empty() {
            self.expand_empty(data, &rows);
        }
        Ok(())
    }

    fn row(&mut self, scan: &mut Tags<'_>, tag: &Tag<'_>, row: usize) -> Result<(), DesignerError> {
        let style = row_style(tag)?;
        let cell_name = child_name(tag, "c");
        let mut positions = BTreeMap::new();
        if !tag.empty {
            while let Some(cell) = scan.next_within(3)? {
                let address = decoded_attr(&cell.node, b"r")?.expect("admitted cell address");
                let (_, column) = coordinate(&address).map_err(package_error)?;
                positions.insert(column, cell.span.start);
                self.replace_cell(scan, &cell, (row, column), &address)?;
            }
        }
        let mut added = Vec::new();
        let mut first = 0;
        for (column, target) in positions.into_iter().chain([(usize::MAX, scan.close)]) {
            self.insert_cells(
                &mut added,
                &cell_name,
                style.as_deref(),
                (row, first..column),
            )?;
            if !tag.empty && !added.is_empty() {
                self.patches
                    .push((target..target, std::mem::take(&mut added)));
            }
            first = column.saturating_add(1);
        }
        if tag.empty && !added.is_empty() {
            self.expand_empty(tag, &added);
        }
        Ok(())
    }

    fn replace_cell(
        &mut self,
        scan: &mut Tags<'_>,
        cell: &Tag<'_>,
        key: (usize, usize),
        address: &str,
    ) -> Result<(), DesignerError> {
        let (body, end) = scan.payload(cell)?;
        if let Some(value) = self.edits.cells.remove(&key) {
            let location = format!("{}!{address}", self.name);
            self.replaced_shared |= validate_cell(&cell.node, body, self.strings, &location)?;
            let (kind, content) = contents(value, &location)?;
            let mut updated = Vec::new();
            write_cell(&mut updated, &cell.node, kind, &content);
            self.patches.push((cell.span.start..end, updated));
        }
        Ok(())
    }

    fn insert_cells(
        &mut self,
        output: &mut Vec<u8>,
        cell_name: &str,
        row_style: Option<&str>,
        (row, columns): (usize, Range<usize>),
    ) -> Result<(), DesignerError> {
        let range = (row, columns.start)..(row, columns.end);
        while let Some((&key, _)) = self.edits.cells.range(range.clone()).next() {
            let value = self.edits.cells.remove(&key).expect("selected edit");
            let Some(value) = value else { continue };
            let address = address(key);
            coordinate(&address).map_err(package_error)?;
            let mut cell = BytesStart::new(cell_name);
            cell.push_attribute(("r", address.as_str()));
            let style = row_style.or_else(|| {
                self.columns
                    .iter()
                    .find(|(columns, _)| columns.contains(&key.1))
                    .map(|(_, style)| style.as_str())
            });
            if let Some(style) = style {
                cell.push_attribute(("s", style));
            }
            let (kind, content) = contents(Some(value), &format!("{}!{address}", self.name))?;
            write_cell(output, &cell, kind, &content);
            self.added.push(key);
        }
        Ok(())
    }

    fn expand_empty(&mut self, tag: &Tag<'_>, children: &[u8]) {
        let mut replacement = vec![b'>'];
        replacement.extend_from_slice(children);
        replacement.extend_from_slice(b"</");
        replacement.extend_from_slice(tag.node.name().as_ref());
        replacement.push(b'>');
        self.patches
            .push((tag.span.end - 2..tag.span.end, replacement));
    }

    fn expand_dimension(&mut self, dimension: &Tag<'_>) -> Result<(), DesignerError> {
        let attribute = dimension
            .node
            .try_get_attribute("ref")
            .map_err(package_error)?
            .expect("admitted dimension reference");
        let reference = attribute.unescape_value().map_err(package_error)?;
        let (first, last) = reference
            .split_once(':')
            .unwrap_or((&reference, &reference));
        let mut first = coordinate(first).map_err(package_error)?;
        let mut last = coordinate(last).map_err(package_error)?;
        let original = (first, last);
        for &(row, column) in &self.added {
            first = (first.0.min(row), first.1.min(column));
            last = (last.0.max(row), last.1.max(column));
        }
        if (first, last) != original {
            let range = dimension.reference_span()?;
            self.patches.push((
                range,
                format!("{}:{}", address(first), address(last)).into_bytes(),
            ));
        }
        Ok(())
    }
}

fn trailing_aggregate(bytes: &[u8], header: usize, row: usize) -> Result<bool, DesignerError> {
    // A retained source summary can appear as a cached scalar in the import.
    // Read the original formula before deciding whether the row can be followed.
    let mut reader = Reader::from_reader(bytes);
    let mut column = 0;
    loop {
        let text = match reader.read_event().map_err(package_error)? {
            Event::Start(tag) if tag.local_name().as_ref() == b"c" => {
                let address = decoded_attr(&tag, b"r")?.expect("admitted cell address");
                (_, column) = coordinate(&address).map_err(package_error)?;
                continue;
            }
            Event::Start(tag) if tag.local_name().as_ref() == b"f" => {
                reader.read_text(tag.name()).map_err(package_error)?
            }
            Event::Eof => return Ok(false),
            _ => continue,
        };
        let formula = quick_xml::escape::unescape(&text).map_err(package_error)?;
        if column_aggregate(&formula, column, header, row - 1, row).is_some() {
            return Ok(true);
        }
    }
}

fn index(tag: &Tag<'_>, name: &[u8]) -> Result<usize, DesignerError> {
    decoded_attr(&tag.node, name)?
        .expect("admitted worksheet index")
        .parse::<usize>()
        .map_err(package_error)?
        .checked_sub(1)
        .ok_or_else(|| package_error("Worksheet indices must be positive"))
}

fn row_style(tag: &Tag<'_>) -> Result<Option<String>, DesignerError> {
    if matches!(
        decoded_attr(&tag.node, b"customFormat")?.as_deref(),
        Some("1" | "true")
    ) {
        return decoded_attr(&tag.node, b"s");
    }
    Ok(None)
}

fn address((row, column): (usize, usize)) -> String {
    format!("{}{}", column_name(column), row + 1)
}

fn child_name(parent: &Tag<'_>, local: &str) -> String {
    let name = parent.node.name();
    name.prefix().map_or_else(
        || local.to_owned(),
        |prefix| {
            let prefix = str::from_utf8(prefix.as_ref()).expect("UTF-8 tag prefix");
            format!("{prefix}:{local}")
        },
    )
}

fn apply_patches(bytes: &[u8], mut patches: Patches) -> Vec<u8> {
    patches.sort_by_key(|(range, _)| (range.start, range.end));
    let mut output = Vec::with_capacity(bytes.len());
    let mut previous = 0;
    for (range, change) in patches {
        output.extend_from_slice(&bytes[previous..range.start]);
        output.extend(change);
        previous = range.end;
    }
    output.extend_from_slice(&bytes[previous..]);
    output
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
    if content.is_empty() {
        if tag
            .try_get_attribute("s")
            .expect("admitted cell attributes")
            .is_some()
        {
            output.push(b'<');
            output.extend_from_slice(&opening);
            output.extend_from_slice(b"/>");
        }
        return;
    }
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

pub(super) fn recalculate_from_sheet(bytes: &[u8]) -> Result<Vec<u8>, DesignerError> {
    let mut scan = Tags::new(bytes);
    let mut after_data = None;
    while let Some(tag) = scan.next_within(1)? {
        if tag.depth != 1 {
            continue;
        }
        if tag.is(b"sheetCalcPr") {
            let mut updated = tag_with_attrs(&tag.node, &[b"fullCalcOnLoad"]);
            updated.push_attribute(("fullCalcOnLoad", "1"));
            return Ok(tag.replace(bytes, &updated));
        }
        if tag.is(b"sheetData") {
            let name = child_name(&tag, "sheetCalcPr");
            after_data = Some((scan.payload(&tag)?.1, name));
        }
    }
    let (position, name) = after_data.expect("edited sheet contains sheetData");
    let element = format!("<{name} fullCalcOnLoad=\"1\"/>");
    Ok(splice(bytes, position..position, &[element.as_bytes()]))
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
        .map(|attribute| attribute.unescape_value().map(Cow::into_owned))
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

    fn reference_span(&self) -> Result<Range<usize>, DesignerError> {
        let attribute = self
            .node
            .try_get_attribute("ref")
            .map_err(package_error)?
            .expect("validated reference attribute");
        // quick-xml borrows the raw attribute value from the opening tag.
        let offset = attribute.value.as_ptr().addr() - self.node.as_ptr().addr();
        let start = self.span.start + 1 + offset;
        Ok(start..start + attribute.value.len())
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
    close: usize,
    namespace: &'static [u8],
}

impl<'a> Tags<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self::in_namespace(bytes, MAIN)
    }

    fn in_namespace(bytes: &'a [u8], namespace: &'static [u8]) -> Self {
        Self {
            bytes,
            reader: NsReader::from_reader(bytes),
            depth: 0,
            close: 0,
            namespace,
        }
    }

    fn offset(&self) -> usize {
        usize::try_from(self.reader.buffer_position()).expect("offset in slice")
    }

    fn next(&mut self) -> Result<Option<Tag<'a>>, DesignerError> {
        self.next_within(0)
    }

    fn next_within(&mut self, child_depth: usize) -> Result<Option<Tag<'a>>, DesignerError> {
        loop {
            let start = self.offset();
            let event = self.reader.read_event().map_err(package_error)?;
            let depth = self.depth;
            let empty = matches!(event, Event::Empty(_));
            let node = match event {
                Event::Start(node) | Event::Empty(node) => node,
                Event::End(_) => {
                    self.depth -= 1;
                    if depth == child_depth {
                        self.close = start;
                        return Ok(None);
                    }
                    continue;
                }
                Event::Eof => return Ok(None),
                _ => continue,
            };
            self.depth += usize::from(!empty);
            let main = matches!(self.reader.resolve_element(node.name()).0, ResolveResult::Bound(ns) if ns.as_ref() == self.namespace);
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
