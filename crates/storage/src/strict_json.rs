use std::{collections::HashSet, fmt};

use serde::{
    Deserialize,
    de::{self, DeserializeSeed, IgnoredAny, MapAccess, SeqAccess, Visitor},
};

mod root_member;

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Inspection {
    pub(crate) version: Option<VersionToken>,
    pub(crate) format: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum VersionToken {
    Unsigned(String),
    Other,
}

#[derive(Debug)]
pub(crate) enum FrontendError {
    InvalidJson(serde_json::Error),
    DuplicateMember(String),
    NestingLimit { limit: usize, actual: usize },
}

fn empty_inspection() -> Inspection {
    Inspection {
        version: None,
        format: None,
    }
}

/// Parse a single JSON value, rejecting duplicate object members.
///
/// A validation pass is deliberately completed before duplicate detection so a
/// JSON syntax error takes precedence over any duplicate found earlier in the
/// input. Both passes stream through the source and discard values as they go.
pub(crate) fn inspect(source: &str) -> Result<Inspection, FrontendError> {
    inspect_with_recursion(source, false, true)
}

/// Parse one JSON value while rejecting duplicate root-object members only.
///
/// This supports representation dispatch before a selected version owns the
/// structure of nested future metadata.
pub(crate) fn inspect_top_level(
    source: &str,
    maximum_nesting: usize,
) -> Result<Inspection, FrontendError> {
    let actual = json_nesting_depth(source.as_bytes());
    if actual > maximum_nesting {
        return Err(FrontendError::NestingLimit {
            limit: maximum_nesting,
            actual,
        });
    }
    inspect_with_recursion(source, true, false)
}

/// Inspect `.roproj` JSON with a representation-derived nesting bound.
///
/// The byte preflight ignores structural characters inside JSON strings, so
/// serde's recursion limit can be disabled without admitting unbounded parser
/// recursion. The normal direct-`.ro` frontend continues to use [`inspect`]
/// and `serde_json`'s default recursion limit.
pub(crate) fn inspect_roproj(
    source: &str,
    maximum_nesting: usize,
) -> Result<Inspection, FrontendError> {
    let actual = json_nesting_depth(source.as_bytes());
    if actual > maximum_nesting {
        return Err(FrontendError::NestingLimit {
            limit: maximum_nesting,
            actual,
        });
    }
    inspect_with_recursion(source, true, true)
}

fn inspect_with_recursion(
    source: &str,
    disable_recursion_limit: bool,
    check_nested_duplicates: bool,
) -> Result<Inspection, FrontendError> {
    let mut syntax_deserializer = serde_json::Deserializer::from_str(source);
    if disable_recursion_limit {
        syntax_deserializer.disable_recursion_limit();
    }
    IgnoredAny::deserialize(&mut syntax_deserializer).map_err(FrontendError::InvalidJson)?;
    syntax_deserializer
        .end()
        .map_err(FrontendError::InvalidJson)?;

    let mut duplicate = None;
    let mut deserializer = serde_json::Deserializer::from_str(source);
    if disable_recursion_limit {
        deserializer.disable_recursion_limit();
    }
    let inspection = RootSeed {
        duplicate: &mut duplicate,
        check_nested_duplicates,
    }
    .deserialize(&mut deserializer)
    .map_err(|error| match duplicate {
        Some(member) => FrontendError::DuplicateMember(member),
        None => FrontendError::InvalidJson(error),
    })?;
    deserializer.end().map_err(FrontendError::InvalidJson)?;

    Ok(inspection)
}

fn json_nesting_depth(source: &[u8]) -> usize {
    let mut nesting = 0_usize;
    let mut maximum = 0_usize;
    let mut in_string = false;
    let mut escaped = false;
    for &byte in source {
        if in_string {
            advance_string_state(byte, &mut in_string, &mut escaped);
            continue;
        }
        match byte {
            b'"' => in_string = true,
            b'{' | b'[' => {
                nesting += 1;
                maximum = maximum.max(nesting);
            }
            b'}' | b']' => nesting = nesting.saturating_sub(1),
            _ => {}
        }
    }
    maximum
}

fn advance_string_state(byte: u8, in_string: &mut bool, escaped: &mut bool) {
    if *escaped {
        *escaped = false;
    } else if byte == b'\\' {
        *escaped = true;
    } else if byte == b'"' {
        *in_string = false;
    }
}

struct RootSeed<'a> {
    duplicate: &'a mut Option<String>,
    check_nested_duplicates: bool,
}

impl<'de> DeserializeSeed<'de> for RootSeed<'_> {
    type Value = Inspection;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(ValueVisitor {
            duplicate: self.duplicate,
            root: true,
            check_nested_duplicates: self.check_nested_duplicates,
        })
    }
}

struct ValueSeed<'a> {
    duplicate: &'a mut Option<String>,
    check_nested_duplicates: bool,
}

impl<'de> DeserializeSeed<'de> for ValueSeed<'_> {
    type Value = Inspection;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(ValueVisitor {
            duplicate: self.duplicate,
            root: false,
            check_nested_duplicates: self.check_nested_duplicates,
        })
    }
}

struct VersionSeed<'a> {
    duplicate: &'a mut Option<String>,
    check_nested_duplicates: bool,
}

impl<'de> DeserializeSeed<'de> for VersionSeed<'_> {
    type Value = VersionToken;

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        deserializer.deserialize_any(VersionVisitor {
            duplicate: self.duplicate,
            check_nested_duplicates: self.check_nested_duplicates,
        })
    }
}

struct ValueVisitor<'a> {
    duplicate: &'a mut Option<String>,
    root: bool,
    check_nested_duplicates: bool,
}

impl<'de> Visitor<'de> for ValueVisitor<'_> {
    type Value = Inspection;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(empty_inspection())
    }

    fn visit_seq<A>(self, sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        inspect_array(sequence, self.duplicate, self.check_nested_duplicates)?;
        Ok(empty_inspection())
    }

    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        if self.root || self.check_nested_duplicates {
            inspect_object(map, self.duplicate, self.root, self.check_nested_duplicates)
        } else {
            ignore_object(map)?;
            Ok(empty_inspection())
        }
    }
}

struct VersionVisitor<'a> {
    duplicate: &'a mut Option<String>,
    check_nested_duplicates: bool,
}

impl<'de> Visitor<'de> for VersionVisitor<'_> {
    type Value = VersionToken;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Other)
    }

    fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Unsigned(value.to_string()))
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Other)
    }

    fn visit_str<E>(self, _: &str) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Other)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E>
    where
        E: de::Error,
    {
        Ok(VersionToken::Other)
    }

    fn visit_seq<A>(self, sequence: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        inspect_array(sequence, self.duplicate, self.check_nested_duplicates)?;
        Ok(VersionToken::Other)
    }

    fn visit_map<A>(self, map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        if self.check_nested_duplicates {
            inspect_object(map, self.duplicate, false, true)?;
        } else {
            ignore_object(map)?;
        }
        Ok(VersionToken::Other)
    }
}

fn inspect_array<'de, A>(
    mut sequence: A,
    duplicate: &mut Option<String>,
    check_nested_duplicates: bool,
) -> Result<(), A::Error>
where
    A: SeqAccess<'de>,
{
    if check_nested_duplicates {
        while sequence
            .next_element_seed(ValueSeed {
                duplicate,
                check_nested_duplicates,
            })?
            .is_some()
        {}
    } else {
        while sequence.next_element::<IgnoredAny>()?.is_some() {}
    }
    Ok(())
}

fn inspect_object<'de, A>(
    mut map: A,
    duplicate: &mut Option<String>,
    root: bool,
    check_nested_duplicates: bool,
) -> Result<Inspection, A::Error>
where
    A: MapAccess<'de>,
{
    let mut members = HashSet::new();
    let mut inspection = empty_inspection();

    while let Some(member) = map.next_key::<String>()? {
        if !members.insert(member.clone()) {
            *duplicate = Some(member);
            return Err(de::Error::custom("duplicate JSON object member"));
        }

        root_member::inspect_value(
            &mut map,
            duplicate,
            root.then_some(member.as_str()),
            check_nested_duplicates,
            &mut inspection,
        )?;
    }

    Ok(inspection)
}

fn ignore_object<'de, A>(mut map: A) -> Result<(), A::Error>
where
    A: MapAccess<'de>,
{
    while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
    Ok(())
}

#[cfg(test)]
mod tests;
