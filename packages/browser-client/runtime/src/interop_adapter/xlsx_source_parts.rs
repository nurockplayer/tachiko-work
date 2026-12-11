use std::collections::BTreeMap;

use super::{
    FidelityCategory, FidelityFinding, InteropError, MAIN, REL, Result, Xml, fail, finding,
    parse_xml_profile, part, rel_target, xml_part,
};

const OFFICE_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";
const DRAWING: &str = "http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing";
const CHART: &str = "http://schemas.openxmlformats.org/drawingml/2006/chart";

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
