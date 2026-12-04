use std::collections::HashMap;

use super::central_directory::read_central_directory;
use super::local_header::LocalDirectoryContext;
use super::{
    CentralOffsetIndex, CentralRecord, Container, END_RECORD_LENGTH, EndRecord, LocalRecord,
    PortablePackageError, ZIP_DATA_DESCRIPTOR_SIGNATURE, ZIP_END_SIGNATURE, ZIP_LOCAL_SIGNATURE,
    ZIP32_U16_SENTINEL, ZIP32_U32_SENTINEL, checked_offset, invalid_container,
    invalid_container_error, local_record_layout, read_u16, read_u32, require_range,
};

pub(super) fn parse_container(source: &[u8]) -> Result<Container<'_>, PortablePackageError> {
    if source.len() < END_RECORD_LENGTH {
        return invalid_container("package is shorter than the ZIP end record");
    }
    if read_u32(source, 0, "initial local signature")? != ZIP_LOCAL_SIGNATURE {
        return invalid_container("package has a prepended stub or lacks local-file framing");
    }
    let latest_end_offset = source.len() - END_RECORD_LENGTH;
    let earliest_end_offset = latest_end_offset.saturating_sub(usize::from(ZIP32_U16_SENTINEL));
    for end_offset in (earliest_end_offset..=latest_end_offset).rev() {
        if read_u32(source, end_offset, "end signature").ok() != Some(ZIP_END_SIGNATURE) {
            continue;
        }
        let Ok(comment_length) = read_u16(source, end_offset + 20, "archive comment length") else {
            continue;
        };
        if end_offset.checked_add(END_RECORD_LENGTH + usize::from(comment_length))
            != Some(source.len())
        {
            continue;
        }
        if let Ok(container) = parse_container_at_end(source, end_offset, comment_length) {
            return Ok(container);
        }
    }
    invalid_container("end record is absent, malformed, or followed by trailing bytes")
}

fn parse_container_at_end(
    source: &[u8],
    end_offset: usize,
    comment_length: u16,
) -> Result<Container<'_>, PortablePackageError> {
    let end = EndRecord {
        disk_number: read_u16(source, end_offset + 4, "end disk number")?,
        central_disk_number: read_u16(source, end_offset + 6, "central disk number")?,
        entries_on_disk: read_u16(source, end_offset + 8, "entries on disk")?,
        total_entries: read_u16(source, end_offset + 10, "total entries")?,
        central_size: read_u32(source, end_offset + 12, "central size")?,
        central_offset: read_u32(source, end_offset + 16, "central offset")?,
        comment_length,
    };
    if end.disk_number != 0 || end.central_disk_number != 0 {
        return invalid_container("split or spanned disk numbers are not supported");
    }
    if end.entries_on_disk == ZIP32_U16_SENTINEL
        || end.total_entries == ZIP32_U16_SENTINEL
        || end.central_size == ZIP32_U32_SENTINEL
        || end.central_offset == ZIP32_U32_SENTINEL
    {
        return invalid_container("ZIP64 sentinel appears in ordinary ZIP32 framing");
    }
    if end.entries_on_disk != end.total_entries {
        return invalid_container("entry counts do not describe a complete one-disk container");
    }
    let central_offset = usize::try_from(end.central_offset)
        .map_err(|_| invalid_container_error("central offset does not fit this host"))?;
    let central_records = read_central_directory(source, &end, central_offset, end_offset)?;

    let central_by_local_offset = index_central_offsets(&central_records, central_offset);

    let mut local_records = Vec::with_capacity(usize::from(end.total_entries));
    let mut local_offset = 0;
    for _ in 0..end.total_entries {
        let matching = central_by_local_offset.get(&local_offset);
        let central_index = matching.and_then(|matching| matching.record_index);
        let central = central_index.map(|index| &central_records[index]);
        let directory = LocalDirectoryContext {
            local_section_end: central_offset,
            expected_next_offset: matching.and_then(|matching| matching.next_offset),
            central_by_local_offset: &central_by_local_offset,
        };
        let record = parse_local_record(source, local_offset, central, directory)?;
        if record.end > central_offset {
            return invalid_container("local entry overlaps the central directory");
        }
        local_offset = record.end;
        local_records.push(record);
    }
    if local_offset != central_offset {
        return invalid_container("local records do not end at the central-directory offset");
    }
    Ok(Container {
        end,
        local_records,
        central_records,
    })
}

fn index_central_offsets(
    central_records: &[CentralRecord<'_>],
    central_offset: usize,
) -> HashMap<usize, CentralOffsetIndex> {
    let mut index_by_offset = HashMap::with_capacity(central_records.len());
    let mut sorted_offsets = Vec::with_capacity(central_records.len());
    for (index, record) in central_records.iter().enumerate() {
        let Ok(offset) = usize::try_from(record.local_offset) else {
            continue;
        };
        index_by_offset
            .entry(offset)
            .and_modify(|matching: &mut CentralOffsetIndex| matching.record_index = None)
            .or_insert(CentralOffsetIndex {
                record_index: Some(index),
                next_offset: None,
            });
        if offset < central_offset {
            sorted_offsets.push(record.local_offset);
        }
    }
    radix_sort_and_dedup(&mut sorted_offsets);
    for (position, &offset) in sorted_offsets.iter().enumerate() {
        let offset = usize::try_from(offset).expect("filtered ZIP32 offset fits this host");
        let next_offset = sorted_offsets
            .get(position + 1)
            .map_or(central_offset, |next| {
                usize::try_from(*next).expect("filtered ZIP32 offset fits this host")
            });
        index_by_offset
            .get_mut(&offset)
            .expect("sorted offsets came from the central index")
            .next_offset = Some(next_offset);
    }
    index_by_offset
}

fn parse_local_record<'a>(
    source: &'a [u8],
    offset: usize,
    central: Option<&CentralRecord<'_>>,
    directory: LocalDirectoryContext<'_>,
) -> Result<LocalRecord<'a>, PortablePackageError> {
    let local_record_layout::LocalRecordLayout {
        flags,
        compressed_size,
        data_size,
        name_start,
        name_length,
        extra_length,
        data_start,
        data_end,
    } = local_record_layout::read_local_record_layout(source, offset, central, directory)?;
    require_range(source, name_start, name_length, "local name")?;
    require_range(
        source,
        checked_offset(name_start, name_length, "local extra offset")?,
        usize::from(extra_length),
        "local extra",
    )?;
    require_range(
        source,
        data_start,
        usize::try_from(data_size)
            .map_err(|_| invalid_container_error("local body size does not fit this host"))?,
        "local data",
    )?;
    let end = if flags & 0x0008 == 0 {
        data_end
    } else {
        parse_data_descriptor_end(
            source,
            data_end,
            central.expect("descriptor central record checked above"),
        )?
    };
    Ok(LocalRecord {
        offset,
        version_needed: read_u16(source, offset + 4, "local version")?,
        flags,
        method: read_u16(source, offset + 8, "local method")?,
        dos_time: read_u16(source, offset + 10, "local time")?,
        dos_date: read_u16(source, offset + 12, "local date")?,
        crc32: read_u32(source, offset + 14, "local CRC")?,
        compressed_size,
        uncompressed_size: read_u32(source, offset + 22, "local size")?,
        name: &source[name_start..name_start + name_length],
        extra_length,
        data: &source[data_start..data_end],
        end,
    })
}

fn radix_sort_and_dedup(offsets: &mut Vec<u32>) {
    let mut scratch = vec![0_u32; offsets.len()];
    for byte_index in 0..4 {
        let mut positions = [0_usize; 256];
        for &offset in offsets.iter() {
            positions[usize::from(offset.to_le_bytes()[byte_index])] += 1;
        }
        let mut next_position = 0;
        for position in &mut positions {
            let count = *position;
            *position = next_position;
            next_position += count;
        }
        for &offset in offsets.iter() {
            let bucket = usize::from(offset.to_le_bytes()[byte_index]);
            scratch[positions[bucket]] = offset;
            positions[bucket] += 1;
        }
        offsets.copy_from_slice(&scratch);
    }
    offsets.dedup();
}

fn parse_data_descriptor_end(
    source: &[u8],
    offset: usize,
    central: &CentralRecord<'_>,
) -> Result<usize, PortablePackageError> {
    if read_u32(source, offset, "data descriptor signature").ok()
        == Some(ZIP_DATA_DESCRIPTOR_SIGNATURE)
    {
        let values_offset = checked_offset(offset, 4, "data descriptor values")?;
        if data_descriptor_matches(source, values_offset, central) {
            return checked_offset(values_offset, 12, "data descriptor end");
        }
    }
    if data_descriptor_matches(source, offset, central) {
        return checked_offset(offset, 12, "data descriptor end");
    }
    invalid_container("data descriptor is truncated or disagrees with the central record")
}

fn data_descriptor_matches(source: &[u8], offset: usize, central: &CentralRecord<'_>) -> bool {
    read_u32(source, offset, "data descriptor CRC").ok() == Some(central.crc32)
        && read_u32(
            source,
            offset.saturating_add(4),
            "data descriptor compressed size",
        )
        .ok()
            == Some(central.compressed_size)
        && read_u32(
            source,
            offset.saturating_add(8),
            "data descriptor uncompressed size",
        )
        .ok()
            == Some(central.uncompressed_size)
}
