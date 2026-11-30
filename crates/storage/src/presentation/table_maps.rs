use std::collections::BTreeMap;

use tachiko_semantic_core::{FieldId, FooterAggregate, StyleId};

use super::member_head;
use crate::{FormatError, roproj::v3::write_json_string};

pub(super) fn write_footer(
    output: &mut String,
    first: &mut bool,
    footer: &BTreeMap<FieldId, FooterAggregate>,
) -> Result<(), FormatError> {
    if !footer.is_empty() {
        member_head(output, first, "footer")?;
        output.push('{');
        for (index, (field, aggregate)) in footer.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            write_json_string(output, field.as_str())?;
            output.push(':');
            write_json_string(output, footer_aggregate_wire(*aggregate))?;
        }
        output.push('}');
    }
    Ok(())
}

pub(super) fn write_column_styles(
    output: &mut String,
    first: &mut bool,
    column_styles: &BTreeMap<FieldId, StyleId>,
) -> Result<(), FormatError> {
    if !column_styles.is_empty() {
        member_head(output, first, "column_styles")?;
        output.push('{');
        for (index, (field, style)) in column_styles.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            write_json_string(output, field.as_str())?;
            output.push(':');
            write_json_string(output, style.as_str())?;
        }
        output.push('}');
    }
    Ok(())
}

const fn footer_aggregate_wire(aggregate: FooterAggregate) -> &'static str {
    match aggregate {
        FooterAggregate::Sum => "sum",
        FooterAggregate::Count => "count",
        FooterAggregate::Average => "average",
        FooterAggregate::Minimum => "min",
        FooterAggregate::Maximum => "max",
    }
}
