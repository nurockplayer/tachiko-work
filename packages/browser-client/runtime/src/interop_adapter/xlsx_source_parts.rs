use std::collections::BTreeMap;

use super::{
    FidelityCategory, FidelityFinding, InteropError, MAIN, REL, Result, Xml, fail, finding,
    parse_xml, parse_xml_profile, part, rel_target, same_plain_tree, xml_part,
};

const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";
const DYNAMIC_ARRAY: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";
pub(super) const SCALAR_LOOKUP_METADATA: &str = "xl/metadata.xml";

/// Recognize the standard XLDAPR entry used by cm="1" scalar lookup cells.
pub(super) fn scalar_lookup_metadata(
    parts: &BTreeMap<String, Vec<u8>>,
    relationships: &Xml,
    working: bool,
) -> Result<bool> {
    let Some(bytes) = parts.get(SCALAR_LOOKUP_METADATA) else {
        return Ok(false);
    };
    if !relationships.kids("Relationship").any(|relationship| {
        relationship_type(relationship) == Some("sheetMetadata")
            && relationship.attr("Target") == Some("metadata.xml")
            && relationship.attr("TargetMode").is_none()
    }) {
        return Ok(false);
    }
    let xml = parse_xml_profile(bytes, working, Some(SCALAR_LOOKUP_METADATA))?;
    let expected = parse_xml(
        br#"
        <metadata xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"
                  xmlns:xda="http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray">
          <metadataTypes count="1">
            <metadataType name="XLDAPR" minSupportedVersion="120000" copy="1" pasteAll="1"
              pasteValues="1" merge="1" splitFirst="1" rowColShift="1" clearFormats="1"
              clearComments="1" assign="1" coerce="1" cellMeta="1"/>
          </metadataTypes>
          <futureMetadata name="XLDAPR" count="1">
            <bk><extLst><ext uri="{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}">
              <xda:dynamicArrayProperties fDynamic="1" fCollapsed="0"/>
            </ext></extLst></bk>
          </futureMetadata>
          <cellMetadata count="1"><bk><rc t="1" v="0"/></bk></cellMetadata>
        </metadata>"#,
    )?;
    Ok(same_plain_tree(&xml, &expected, &[MAIN, DYNAMIC_ARRAY]))
}

pub(super) fn inventory<'a>(
    parts: &BTreeMap<String, Vec<u8>>,
    worksheets: impl Iterator<Item = &'a String>,
    working: bool,
) -> Result<BTreeMap<String, FidelityFinding>> {
    let mut findings = BTreeMap::new();
    for sheet in worksheets {
        let path = relationship_path(sheet);
        let Some(bytes) = parts.get(&path) else {
            continue;
        };
        let relationships = relationship_xml(&path, bytes, working)?;
        inventory_worksheet_targets(parts, sheet, &relationships, &mut findings, working)?;
        findings.insert(
            path.clone(),
            finding(
                FidelityCategory::LossyOnExport,
                "worksheet_relationships_not_exported",
                &path,
                "Worksheet relationships remain source-only and are not emitted",
                false,
            ),
        );
    }
    Ok(findings)
}

pub(crate) fn worksheet_table_target(
    parts: &BTreeMap<String, Vec<u8>>,
    sheet: &str,
    id: &str,
    working: bool,
) -> Result<Option<String>> {
    let path = relationship_path(sheet);
    let Some(bytes) = parts.get(&path) else {
        return Ok(None);
    };
    let root = relationship_xml(&path, bytes, working)?;
    let mut links = root
        .children
        .iter()
        .filter(|link| link.attr("Id") == Some(id));
    let Some(link) = links.next() else {
        return Ok(None);
    };
    if links.next().is_some()
        || relationship_type(link) != Some("table")
        || link.attr("TargetMode") == Some("External")
    {
        return Ok(None);
    }
    let target = target_path(sheet, link)?;
    xml_part(parts, &target, "table", MAIN, working)?;
    Ok(Some(target))
}

fn inventory_worksheet_targets(
    parts: &BTreeMap<String, Vec<u8>>,
    sheet: &str,
    relationships: &Xml,
    findings: &mut BTreeMap<String, FidelityFinding>,
    working: bool,
) -> Result<()> {
    for relationship in &relationships.children {
        if relationship.attr("TargetMode") == Some("External") {
            continue;
        }
        let target = target_path(sheet, relationship)?;
        let (root, namespace, code) = match relationship_type(relationship) {
            Some("comments") => ("comments", MAIN, "cell_notes"),
            Some("vmlDrawing") => ("xml", "", "note_shapes"),
            Some("drawing") => ("wsDr", DRAWING, "drawing_part"),
            _ => {
                part(parts, &target)?;
                continue;
            }
        };
        xml_part(parts, &target, root, namespace, working)?;
        if code == "drawing_part" {
            inventory_drawing_relationships(parts, &target, findings, working)?;
        }
        record_source_part(findings, target, code);
    }
    Ok(())
}

fn inventory_drawing_relationships(
    parts: &BTreeMap<String, Vec<u8>>,
    drawing: &str,
    findings: &mut BTreeMap<String, FidelityFinding>,
    working: bool,
) -> Result<()> {
    let path = relationship_path(drawing);
    let Some(bytes) = parts.get(&path) else {
        return Ok(());
    };
    let relationships = relationship_xml(&path, bytes, working)?;
    for relationship in &relationships.children {
        if relationship_type(relationship) != Some("chart")
            || relationship.attr("TargetMode") == Some("External")
        {
            return fail(format!("Unsupported drawing relationship in {path}"));
        }
        let chart = target_path(drawing, relationship)?;
        xml_part(parts, &chart, "chartSpace", CHART, working)?;
    }
    record_source_part(findings, path, "drawing_relationships");
    Ok(())
}

fn record_source_part(findings: &mut BTreeMap<String, FidelityFinding>, path: String, code: &str) {
    let source_only = finding(
        FidelityCategory::UnsupportedSafeDisabled,
        code,
        &path,
        "Kept in the original XLSX. This content is unavailable for editing and omitted from Prepare XLSX.",
        false,
    );
    findings.insert(path, source_only);
}

fn relationship_type<'a>(relationship: &'a Xml) -> Option<&'a str> {
    relationship.attr("Type")?.strip_prefix(OFFICE_REL)
}

fn target_path(source: &str, relationship: &Xml) -> Result<String> {
    let parent = source.rsplit_once('/').map_or("", |(parent, _)| parent);
    let target = relationship.attr("Target").ok_or_else(|| {
        InteropError::Invalid(format!("Missing target for relationship on {source}"))
    })?;
    rel_target(parent, target)
}

fn relationship_path(source: &str) -> String {
    source.rsplit_once('/').map_or_else(
        || format!("_rels/{source}.rels"),
        |(parent, name)| format!("{parent}/_rels/{name}.rels"),
    )
}

fn relationship_xml<'a>(path: &str, bytes: &'a [u8], working: bool) -> Result<Xml<'a>> {
    let xml = parse_xml_profile(bytes, working, Some(path))?;
    if xml.name.as_str() != "Relationships"
        || xml.ns.as_str() != REL
        || xml.children.iter().any(|node| {
            node.name.as_str() != "Relationship"
                || node.ns.as_str() != REL
                || !node.children.is_empty()
        })
    {
        return fail(format!("Invalid relationships part {path}"));
    }
    Ok(xml)
}
