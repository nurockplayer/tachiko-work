use super::{
    CentralRecord, LocalRecord, PortablePackageError, ZIP_DOS_DATE, ZIP_DOS_TIME, ZIP_STORE_METHOD,
    ZIP_UTF8_FLAG, ZIP_VERSION_MADE_BY, ZIP_VERSION_NEEDED, noncanonical_container,
};

pub(super) fn validate_central_metadata(
    central: &CentralRecord<'_>,
    expected_name: &str,
) -> Result<(), PortablePackageError> {
    if central.version_made_by != ZIP_VERSION_MADE_BY
        || central.version_needed != ZIP_VERSION_NEEDED
        || central.flags != ZIP_UTF8_FLAG
        || central.method != ZIP_STORE_METHOD
        || central.dos_time != ZIP_DOS_TIME
        || central.dos_date != ZIP_DOS_DATE
        || central.extra_length != 0
        || central.comment_length != 0
        || central.disk_number_start != 0
        || central.internal_attributes != 0
        || central.external_attributes != 0
    {
        return noncanonical_container(&format!(
            "'{expected_name}' central header has noncanonical metadata"
        ));
    }
    Ok(())
}

pub(super) fn validate_record_agreement(
    local: &LocalRecord<'_>,
    central: &CentralRecord<'_>,
    expected_name: &str,
) -> Result<(), PortablePackageError> {
    if local.name != central.name
        || local.crc32 != central.crc32
        || local.compressed_size != central.compressed_size
        || local.uncompressed_size != central.uncompressed_size
        || usize::try_from(central.local_offset).ok() != Some(local.offset)
    {
        return noncanonical_container(&format!(
            "'{expected_name}' local and central records disagree"
        ));
    }
    Ok(())
}
