use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

use crate::{
    DesignerError,
    interop_adapter::{MAIN, REL, capacity_attribute},
};

use super::super::Replacements;
use super::{Tags, WORKBOOK, decoded_attr, package_error, splice};

const RELATIONSHIPS: &str = "xl/_rels/workbook.xml.rels";
const CONTENT_TYPES: &str = "[Content_Types].xml";
const TYPES_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";
const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

pub(in crate::spreadsheet_overwrite::source) fn register_sheets(
    parts: &BTreeMap<String, Vec<u8>>,
    replacements: &mut Replacements<'_>,
    sheets: Vec<(String, Vec<u8>)>,
) -> Result<Vec<(String, Vec<u8>)>, DesignerError> {
    let workbook = replacements.get(WORKBOOK).unwrap_or(&parts[WORKBOOK]);
    let entries = Insertion::read(workbook, MAIN, (1, b"sheets"), (b"sheet", b"sheetId"))?;
    let rels = Insertion::read(
        &parts[RELATIONSHIPS],
        REL,
        (0, b"Relationships"),
        (b"Relationship", b"Id"),
    )?;
    let types = Insertion::read(
        &parts[CONTENT_TYPES],
        TYPES_NS,
        (0, b"Types"),
        (b"Override", b"PartName"),
    )?;
    let ids = entries
        .values
        .iter()
        .map(|id| id.parse::<u32>())
        .collect::<Result<BTreeSet<_>, _>>()
        .map_err(package_error)?;
    let paths: BTreeSet<_> = parts
        .keys()
        .map(String::as_str)
        .chain(types.values.iter().map(|path| path.trim_start_matches('/')))
        .map(str::to_ascii_lowercase)
        .collect();
    let sheet_ids = (1..).filter(|id| !ids.contains(id));
    let rel_ids = (1..)
        .map(|id| format!("rId{id}"))
        .filter(|id| !rels.values.contains(id));
    let part_paths = (1..)
        .map(|id| format!("xl/worksheets/sheet{id}.xml"))
        .filter(|path| !paths.contains(path));
    let (mut sheet_xml, mut rel_xml, mut type_xml) = (String::new(), String::new(), String::new());
    let mut additions = Vec::with_capacity(sheets.len());
    for (((name, bytes), id), (rid, path)) in sheets
        .into_iter()
        .zip(sheet_ids)
        .zip(rel_ids.zip(part_paths))
    {
        let name = capacity_attribute(&name);
        let target = path
            .strip_prefix("xl/")
            .expect("worksheet path is under xl");
        write!(sheet_xml, "<sheet xmlns=\"{MAIN}\" xmlns:r=\"{OFFICE_REL}\" name=\"{name}\" sheetId=\"{id}\" r:id=\"{rid}\"/>").unwrap();
        write!(rel_xml, "<Relationship xmlns=\"{REL}\" Id=\"{rid}\" Type=\"{OFFICE_REL}/worksheet\" Target=\"{target}\"/>").unwrap();
        write!(type_xml, "<Override xmlns=\"{TYPES_NS}\" PartName=\"/{path}\" ContentType=\"application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml\"/>").unwrap();
        additions.push((path, bytes));
    }
    replacements.extend([
        (WORKBOOK, entries.append(&sheet_xml)),
        (RELATIONSHIPS, rels.append(&rel_xml)),
        (CONTENT_TYPES, types.append(&type_xml)),
    ]);
    Ok(additions)
}

struct Insertion<'a> {
    bytes: &'a [u8],
    close: usize,
    values: BTreeSet<String>,
}

impl<'a> Insertion<'a> {
    fn read(
        bytes: &'a [u8],
        namespace: &'static str,
        (depth, parent): (usize, &[u8]),
        (child, attribute): (&[u8], &[u8]),
    ) -> Result<Self, DesignerError> {
        let mut scan = Tags::in_namespace(bytes, namespace.as_bytes());
        while let Some(tag) = scan.next()? {
            if tag.depth != depth || !tag.is(parent) || tag.empty {
                continue;
            }
            let mut values = BTreeSet::new();
            while let Some(entry) = scan.next_within(depth + 1)? {
                if entry.depth == depth + 1 && entry.is(child) {
                    let value = decoded_attr(&entry.node, attribute)?.ok_or_else(|| {
                        package_error("Missing XLSX worksheet registration attribute")
                    })?;
                    values.insert(value);
                }
            }
            return Ok(Self {
                bytes,
                close: scan.close,
                values,
            });
        }
        Err(package_error("Missing XLSX worksheet registration element"))
    }

    fn append(&self, xml: &str) -> Vec<u8> {
        splice(self.bytes, self.close..self.close, &[xml.as_bytes()])
    }
}
