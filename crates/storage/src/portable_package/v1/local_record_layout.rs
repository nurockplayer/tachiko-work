use super::local_header::{LocalDirectoryContext, select_ordinary_data_size};
use super::{
    CentralRecord, PortablePackageError, ZIP_LOCAL_SIGNATURE, checked_offset, invalid_container,
    invalid_container_error, read_u16, read_u32, require_range,
};

pub(super) struct LocalRecordLayout {
    pub(super) flags: u16,
    pub(super) compressed_size: u32,
    pub(super) data_size: u32,
    pub(super) name_start: usize,
    pub(super) name_length: usize,
    pub(super) extra_length: u16,
    pub(super) data_start: usize,
    pub(super) data_end: usize,
}

pub(super) fn read_local_record_layout(
    source: &[u8],
    offset: usize,
    central: Option<&CentralRecord<'_>>,
    directory: LocalDirectoryContext<'_>,
) -> Result<LocalRecordLayout, PortablePackageError> {
    require_range(source, offset, 30, "local header")?;
    if read_u32(source, offset, "local signature")? != ZIP_LOCAL_SIGNATURE {
        return invalid_container("missing local header at the declared offset");
    }
    let name_length = usize::from(read_u16(source, offset + 26, "local name length")?);
    let extra_length = read_u16(source, offset + 28, "local extra length")?;
    let flags = read_u16(source, offset + 6, "local flags")?;
    let compressed_size = read_u32(source, offset + 18, "local compressed size")?;
    let name_start = checked_offset(offset, 30, "local name offset")?;
    let data_start = checked_offset(
        checked_offset(name_start, name_length, "local name end")?,
        usize::from(extra_length),
        "local extra end",
    )?;
    let data_size = if flags & 0x0008 == 0 {
        select_ordinary_data_size(
            data_start,
            compressed_size,
            central.map(|record| record.compressed_size),
            directory,
        )
    } else {
        central.map_or(compressed_size, |record| record.compressed_size)
    };
    if flags & 0x0008 != 0 && central.is_none() {
        return invalid_container("data descriptor has no matching central record");
    }
    let data_end = checked_offset(
        data_start,
        usize::try_from(data_size)
            .map_err(|_| invalid_container_error("local body size does not fit this host"))?,
        "local data end",
    )?;
    Ok(LocalRecordLayout {
        flags,
        compressed_size,
        data_size,
        name_start,
        name_length,
        extra_length,
        data_start,
        data_end,
    })
}
