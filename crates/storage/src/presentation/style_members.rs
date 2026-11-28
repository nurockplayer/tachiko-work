use tachiko_semantic_core::CellStyle;

use super::{border_rank, border_wire, date_format_wire, member_head};
use crate::{
    FormatError,
    number_format::{NumberFormatDto, write_compact},
    roproj::v3::{invalid_representation, write_json_string},
};

pub(super) fn write_borders(
    output: &mut String,
    first: &mut bool,
    style: &CellStyle,
) -> Result<(), FormatError> {
    if let Some(borders) = &style.borders {
        let mut borders = borders.clone();
        borders.sort_by_key(|side| border_rank(*side));
        if borders.windows(2).any(|pair| pair[0] == pair[1]) {
            return invalid_representation("borders must not list the same side twice".to_owned());
        }
        member_head(output, first, "borders")?;
        output.push('[');
        for (index, side) in borders.iter().enumerate() {
            if index > 0 {
                output.push(',');
            }
            write_json_string(output, border_wire(*side))?;
        }
        output.push(']');
    }
    Ok(())
}

pub(super) fn write_number_format(
    output: &mut String,
    first: &mut bool,
    style: &CellStyle,
) -> Result<(), FormatError> {
    if let Some(number_format) = &style.number_format {
        member_head(output, first, "number_format")?;
        write_compact(output, &NumberFormatDto::from(number_format))?;
    }
    Ok(())
}

pub(super) fn write_date_format(
    output: &mut String,
    first: &mut bool,
    style: &CellStyle,
) -> Result<(), FormatError> {
    if let Some(date_format) = style.date_format {
        member_head(output, first, "date_format")?;
        write_json_string(output, date_format_wire(date_format))?;
    }
    Ok(())
}
