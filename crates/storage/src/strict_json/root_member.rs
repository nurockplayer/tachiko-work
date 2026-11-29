use serde::de::MapAccess;
use serde_json::value::RawValue;

use super::{Inspection, ValueSeed, VersionSeed, VersionToken};

pub(super) fn inspect_value<'de, A>(
    map: &mut A,
    duplicate: &mut Option<String>,
    root_member: Option<&str>,
    check_nested_duplicates: bool,
    inspection: &mut Inspection,
) -> Result<(), A::Error>
where
    A: MapAccess<'de>,
{
    match root_member {
        Some("format") if !check_nested_duplicates => {
            let raw = map.next_value::<Box<RawValue>>()?;
            inspection.format = serde_json::from_str::<String>(raw.get()).ok();
        }
        Some("format_version") if !check_nested_duplicates => {
            let raw = map.next_value::<Box<RawValue>>()?;
            inspection.version = Some(version_from_raw(raw.get()));
        }
        Some("format_version") => {
            inspection.version = Some(map.next_value_seed(VersionSeed {
                duplicate,
                check_nested_duplicates,
            })?);
        }
        _ => {
            map.next_value_seed(ValueSeed {
                duplicate,
                check_nested_duplicates,
            })?;
        }
    }
    Ok(())
}

fn version_from_raw(raw: &str) -> VersionToken {
    if !raw.is_empty() && raw.bytes().all(|byte| byte.is_ascii_digit()) {
        VersionToken::Unsigned(raw.to_owned())
    } else {
        VersionToken::Other
    }
}
