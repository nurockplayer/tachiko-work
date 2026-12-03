use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use tachiko_semantic_core::{FieldId, XlsxSourceLayout};

use crate::{FormatError, roproj::v3::invalid_representation};

const MAX_XLSX_ROW: u32 = 1_048_576;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct XlsxLayoutRecord {
    header_row: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    title_row: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    total_row: Option<u32>,
    headers: BTreeMap<String, String>,
}

impl XlsxLayoutRecord {
    pub(super) fn into_layout(
        self,
        has_title: bool,
        has_footer: bool,
    ) -> Result<XlsxSourceLayout, FormatError> {
        if !(1..=MAX_XLSX_ROW).contains(&self.header_row)
            || (self.header_row == 1 && self.total_row.is_none())
            || self
                .title_row
                .is_some_and(|row| !(1..self.header_row).contains(&row))
            || self
                .total_row
                .is_some_and(|row| !(self.header_row + 2..=MAX_XLSX_ROW).contains(&row))
            || self.title_row.is_some() != has_title
            || self.total_row.is_some() != has_footer
        {
            return invalid_representation("invalid XLSX source layout rows".to_owned());
        }
        let names = self.headers.values().collect::<BTreeSet<_>>();
        if names.is_empty()
            || names.len() != self.headers.len()
            || names.iter().any(|name| name.is_empty())
        {
            return invalid_representation(
                "XLSX source header labels must be nonempty and unique".to_owned(),
            );
        }
        Ok(XlsxSourceLayout {
            header_row: self.header_row,
            title_row: self.title_row,
            total_row: self.total_row,
            headers: self
                .headers
                .into_iter()
                .map(|(id, label)| (FieldId::from(id), label))
                .collect(),
        })
    }
}

impl From<&XlsxSourceLayout> for XlsxLayoutRecord {
    fn from(layout: &XlsxSourceLayout) -> Self {
        Self {
            header_row: layout.header_row,
            title_row: layout.title_row,
            total_row: layout.total_row,
            headers: layout
                .headers
                .iter()
                .map(|(id, label)| (id.to_string(), label.clone()))
                .collect(),
        }
    }
}
