#![warn(missing_docs)]
//! Schema migration pipeline for `.opm` document strings.
//!
//! Each breaking format change registers a single [`Migration`] step in [`MIGRATIONS`]
//! upgrading from version `N` to `N + 1`. When loading an older file (e.g. `v1` on a `v5`
//! build), [`migrate`] chains every step sequentially until [`CURRENT_OPM_FILE_VERSION`] is
//! reached.
//!
//! # Adding a new migration
//!
//! 1. Bump [`CURRENT_OPM_FILE_VERSION`] in [`crate::opm_document`].
//! 2. Add a module `v{N}_to_v{N+1}.rs` implementing `pub fn migrate(file_string: &str) -> OpmResult<String>`.
//!    Use [`migrate_top_level_field`] to deserialize only the changed top-level field into
//!    typed legacy `serde` structs (with `#[serde(deny_unknown_fields)]`), convert on the data
//!    level, and re-serialize while leaving all untouched fields byte-for-byte intact.
//! 3. Append a [`Migration`] entry to [`MIGRATIONS`].
//! 4. Keep/add a golden `.opm` fixture for version `N` and verify it loads.
//!
//! The unit test `registered_migrations_form_contiguous_chain` enforces that [`MIGRATIONS`]
//! has no gaps, duplicates, or out-of-order steps and ends at [`CURRENT_OPM_FILE_VERSION`].

mod v1_to_v2;

use super::CURRENT_OPM_FILE_VERSION;
use crate::error::{OpmResult, OpossumError};
use log::info;
use ron::{extensions::Extensions, ser::PrettyConfig};
use serde::{Serialize, de::DeserializeOwned};

/// Oldest `.opm` file format version that this build can migrate from.
pub const MIN_SUPPORTED_OPM_FILE_VERSION: u32 = 1;

/// Standard RON extensions used by `.opm` files.
pub(crate) fn opm_ron_extensions() -> Extensions {
    Extensions::UNWRAP_VARIANT_NEWTYPES | Extensions::IMPLICIT_SOME
}

/// Serde helper for optional opaque RON fields (`Option<Box<ron::value::RawValue>>`) inside
/// partial migration structs.
///
/// Unlike plain `Option<Box<RawValue>>`, this deserializes a present field directly as raw RON
/// (so it works whether or not `#![enable(implicit_some)]` is set) and serializes it verbatim
/// without wrapping it in `Some(...)`.
pub(crate) mod raw_field {
    use ron::value::RawValue;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Box<RawValue>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Box::<RawValue>::deserialize(deserializer).map(Some)
    }

    #[allow(clippy::ref_option)] // `serde(with = ...)` passes `&Option<T>` by reference.
    pub fn serialize<S>(val: &Option<Box<RawValue>>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match val {
            Some(raw) => raw.serialize(serializer),
            None => serializer.serialize_none(),
        }
    }
}

/// Migrates a single top-level field of a serialized `.opm` RON document using typed `serde`
/// structs while leaving all other top-level fields (such as `scenery`) completely untouched.
///
/// If `field_name` is not present in the document, returns `file_string` unchanged.
///
/// # Errors
/// Returns [`OpossumError::OpmDocument`] if the document structure is malformed, deserializing
/// `Old` fails, `migrate_fn` returns an error, or serializing `New` fails.
pub(crate) fn migrate_top_level_field<Old, New>(
    file_string: &str,
    field_name: &str,
    migrate_fn: impl FnOnce(Old) -> OpmResult<New>,
) -> OpmResult<String>
where
    Old: DeserializeOwned,
    New: Serialize,
{
    let Some(range) = find_top_level_field_value_range(file_string, field_name)? else {
        return Ok(file_string.to_string());
    };

    let options = ron::Options::default().with_default_extension(opm_ron_extensions());
    let old_val: Old = options.from_str(&file_string[range.clone()]).map_err(|e| {
        OpossumError::OpmDocument(format!("failed to parse legacy `{field_name}` field: {e}"))
    })?;

    let new_val = migrate_fn(old_val)?;

    // Serialize without `#![enable(...)]` attributes (they live at document top, not inside a field).
    let config = PrettyConfig::new().new_line("\n");
    let options_ser = ron::Options::default().with_default_extension(opm_ron_extensions());
    let serialized = options_ser
        .to_string_pretty(&new_val, config)
        .map_err(|e| {
            OpossumError::OpmDocument(format!(
                "failed to serialize migrated `{field_name}` field: {e}"
            ))
        })?;

    let mut out = String::with_capacity(file_string.len() + serialized.len());
    out.push_str(&file_string[..range.start]);
    out.push_str(&serialized);
    out.push_str(&file_string[range.end..]);

    // Ensure the document header enables the extensions used to serialize `new_val`.
    Ok(ensure_ron_extensions_header(out))
}

/// Migrates the `props: { ... }` map of every node struct in the document whose direct
/// `node_type` field equals `target_node_type` (including nodes nested inside `NodeGroup`s).
///
/// Only matching nodes' `props` maps are deserialized and re-serialized; every other node and
/// field in the document stays byte-for-byte untouched.
///
/// # Errors
/// Returns [`OpossumError::OpmDocument`] if the document structure is malformed, deserializing
/// `OldProps` fails, `migrate_fn` returns an error, or serializing `NewProps` fails.
pub(crate) fn migrate_node_props<OldProps, NewProps>(
    file_string: &str,
    target_node_type: &str,
    migrate_fn: impl Fn(OldProps) -> OpmResult<NewProps>,
) -> OpmResult<String>
where
    OldProps: DeserializeOwned,
    NewProps: Serialize,
{
    let ranges = find_node_props_value_ranges(file_string, target_node_type)?;
    if ranges.is_empty() {
        return Ok(file_string.to_string());
    }

    let options = ron::Options::default().with_default_extension(opm_ron_extensions());
    let config = PrettyConfig::new().new_line("\n");

    let mut out = String::with_capacity(file_string.len());
    let mut cursor = 0;
    for range in ranges {
        let old_props: OldProps = options.from_str(&file_string[range.clone()]).map_err(|e| {
            OpossumError::OpmDocument(format!(
                "failed to parse legacy `{target_node_type}` props: {e}"
            ))
        })?;
        let new_props = migrate_fn(old_props)?;
        let serialized = options
            .to_string_pretty(&new_props, config.clone())
            .map_err(|e| {
                OpossumError::OpmDocument(format!(
                    "failed to serialize migrated `{target_node_type}` props: {e}"
                ))
            })?;
        out.push_str(&file_string[cursor..range.start]);
        out.push_str(&serialized);
        cursor = range.end;
    }
    out.push_str(&file_string[cursor..]);
    Ok(ensure_ron_extensions_header(out))
}

/// Finds the byte ranges of the `props` value for every RON struct `(...)` in `input` that has
/// a direct field `node_type: "<target_node_type>"`, in source order.
fn find_node_props_value_ranges(
    input: &str,
    target_node_type: &str,
) -> OpmResult<Vec<std::ops::Range<usize>>> {
    let mut ranges = Vec::new();
    let bytes = input.as_bytes();
    let mut i = skip_ws_comments_and_attrs(input, 0)?;

    while i < bytes.len() {
        i = skip_ws_and_comments(input, i)?;
        if i >= bytes.len() {
            break;
        }
        match bytes[i] {
            b'"' => i = skip_quoted_string(input, i)?,
            b'\'' => i = skip_char_literal(input, i)?,
            b'r' if is_raw_string_start(bytes, i) => i = skip_raw_string(input, i)?,
            b'(' => {
                if let Some(props_range) = check_struct_for_node_props(input, i, target_node_type)?
                {
                    ranges.push(props_range.clone());
                    // Advance past `props` value (no nested nodes live inside a leaf node's props).
                    i = props_range.end;
                } else {
                    // Continue scanning inside this struct (e.g. root document or NodeGroup).
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }

    Ok(ranges)
}

/// Inspects direct fields of the RON struct starting at `open_paren` (`'('`).
/// Returns `Some(props_value_range)` if it contains both `node_type: "<target_node_type>"`
/// and a `props` field; otherwise returns `None`.
fn check_struct_for_node_props(
    input: &str,
    open_paren: usize,
    target_node_type: &str,
) -> OpmResult<Option<std::ops::Range<usize>>> {
    let bytes = input.as_bytes();
    let mut i = open_paren + 1;
    let mut matches_type = false;
    let mut props_range = None;

    loop {
        i = skip_ws_and_comments(input, i)?;
        match bytes.get(i) {
            None | Some(b')') => break,
            Some(b',') => {
                i += 1;
                continue;
            }
            _ => {}
        }

        // Only structs with named `ident: value` fields can be node structs.
        let ident_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        if i == ident_start {
            return Ok(None);
        }
        let ident = &input[ident_start..i];
        i = skip_ws_and_comments(input, i)?;
        if bytes.get(i) != Some(&b':') {
            return Ok(None);
        }
        i += 1;
        i = skip_ws_and_comments(input, i)?;

        let value_start = i;
        let value_end = scan_ron_value_end(input, value_start)?;
        let trimmed_end = input[value_start..value_end].trim_end().len() + value_start;

        if ident == "node_type" {
            let expected = format!("\"{target_node_type}\"");
            if input[value_start..trimmed_end] == expected {
                matches_type = true;
            } else {
                return Ok(None);
            }
        } else if ident == "props" {
            props_range = Some(value_start..trimmed_end);
        }

        i = value_end;
    }

    if matches_type {
        Ok(props_range)
    } else {
        Ok(None)
    }
}

/// Ensures `#![enable(implicit_some)]` and `#![enable(unwrap_variant_newtypes)]` are present at
/// the top of a migrated RON document.
fn ensure_ron_extensions_header(mut doc: String) -> String {
    let prefix_end = doc.find('(').unwrap_or(doc.len());
    let header = &doc[..prefix_end];
    let need_unwrap = !header.contains("unwrap_variant_newtypes");
    let need_implicit = !header.contains("implicit_some");
    if !need_unwrap && !need_implicit {
        return doc;
    }
    let mut prefix = String::new();
    if need_implicit {
        prefix.push_str("#![enable(implicit_some)]\n");
    }
    if need_unwrap {
        prefix.push_str("#![enable(unwrap_variant_newtypes)]\n");
    }
    doc.insert_str(0, &prefix);
    doc
}

/// Finds the byte range of the value for `target_field` inside the root `(...)` RON struct.
///
/// Properly skips `#![...]` attributes, `//` and nested `/* ... */` comments, normal and raw
/// string literals, char literals, and nested `(...)` / `[...]` / `{...}` groups.
fn find_top_level_field_value_range(
    input: &str,
    target_field: &str,
) -> OpmResult<Option<std::ops::Range<usize>>> {
    let bytes = input.as_bytes();
    let mut i = skip_ws_comments_and_attrs(input, 0)?;

    if bytes.get(i) != Some(&b'(') {
        return Err(OpossumError::OpmDocument(
            "Expected root `(` in OPM document".into(),
        ));
    }
    i += 1;

    loop {
        i = skip_ws_and_comments(input, i)?;
        match bytes.get(i) {
            None => {
                return Err(OpossumError::OpmDocument(
                    "Unexpected end of OPM document while scanning top-level fields".into(),
                ));
            }
            Some(b')') => return Ok(None),
            Some(b',') => {
                i += 1;
                continue;
            }
            _ => {}
        }

        // Parse field identifier.
        let ident_start = i;
        while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
            i += 1;
        }
        let ident = &input[ident_start..i];
        if ident.is_empty() {
            return Err(OpossumError::OpmDocument(format!(
                "Expected field identifier at byte offset {ident_start}"
            )));
        }

        i = skip_ws_and_comments(input, i)?;
        if bytes.get(i) != Some(&b':') {
            return Err(OpossumError::OpmDocument(format!(
                "Expected `:` after top-level field `{ident}`"
            )));
        }
        i += 1;
        i = skip_ws_and_comments(input, i)?;

        let value_start = i;
        let value_end = scan_ron_value_end(input, value_start)?;

        if ident == target_field {
            let trimmed_end = input[value_start..value_end].trim_end().len() + value_start;
            return Ok(Some(value_start..trimmed_end));
        }

        i = value_end;
    }
}

/// Scans past a single RON value expression until a top-level `,` or `)` at nesting depth 0.
fn scan_ron_value_end(input: &str, start: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    let mut i = start;
    let mut depth = 0usize;

    while i < bytes.len() {
        let next = skip_ws_and_comments(input, i)?;
        if next != i {
            i = next;
            continue;
        }
        match bytes[i] {
            b'"' => i = skip_quoted_string(input, i)?,
            b'\'' => i = skip_char_literal(input, i)?,
            b'r' if is_raw_string_start(bytes, i) => i = skip_raw_string(input, i)?,
            b'(' | b'[' | b'{' => {
                depth += 1;
                i += 1;
            }
            b')' | b']' | b'}' => {
                if depth == 0 {
                    return Ok(i);
                }
                depth -= 1;
                i += 1;
            }
            b',' if depth == 0 => return Ok(i),
            _ => i += 1,
        }
    }

    Err(OpossumError::OpmDocument(
        "Unterminated top-level value in OPM document".into(),
    ))
}

fn skip_ws_comments_and_attrs(input: &str, mut i: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    loop {
        i = skip_ws_and_comments(input, i)?;
        if bytes.get(i) == Some(&b'#') && bytes.get(i + 1) == Some(&b'!') {
            i += 2;
            i = skip_ws_and_comments(input, i)?;
            if bytes.get(i) != Some(&b'[') {
                return Err(OpossumError::OpmDocument(
                    "Malformed `#!` attribute in OPM header".into(),
                ));
            }
            let mut depth = 0usize;
            while i < bytes.len() {
                match bytes[i] {
                    b'[' => {
                        depth += 1;
                        i += 1;
                    }
                    b']' => {
                        depth -= 1;
                        i += 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    b'"' => i = skip_quoted_string(input, i)?,
                    _ => i += 1,
                }
            }
            continue;
        }
        return Ok(i);
    }
}

fn skip_ws_and_comments(input: &str, mut i: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    loop {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'/') {
            i += 2;
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if bytes.get(i) == Some(&b'/') && bytes.get(i + 1) == Some(&b'*') {
            i += 2;
            let mut depth = 1usize;
            while i < bytes.len() && depth > 0 {
                if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
                    depth += 1;
                    i += 2;
                } else if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                return Err(OpossumError::OpmDocument(
                    "Unterminated block comment in OPM document".into(),
                ));
            }
            continue;
        }
        return Ok(i);
    }
}

fn skip_quoted_string(input: &str, start: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'"' {
            return Ok(i + 1);
        }
        i += 1;
    }
    Err(OpossumError::OpmDocument(
        "Unterminated string literal in OPM document".into(),
    ))
}

fn skip_char_literal(input: &str, start: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    let mut i = start + 1;
    while i < bytes.len() {
        if bytes[i] == b'\\' {
            i += 2;
            continue;
        }
        if bytes[i] == b'\'' {
            return Ok(i + 1);
        }
        i += 1;
    }
    Err(OpossumError::OpmDocument(
        "Unterminated char literal in OPM document".into(),
    ))
}

fn is_raw_string_start(bytes: &[u8], i: usize) -> bool {
    if bytes.get(i) != Some(&b'r') {
        return false;
    }
    // Must not be part of an identifier (e.g. `foo_r"` wouldn't happen, check prev char).
    if i > 0 && (bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_') {
        return false;
    }
    let mut j = i + 1;
    while bytes.get(j) == Some(&b'#') {
        j += 1;
    }
    bytes.get(j) == Some(&b'"')
}

fn skip_raw_string(input: &str, start: usize) -> OpmResult<usize> {
    let bytes = input.as_bytes();
    let mut hashes = 0usize;
    let mut i = start + 1;
    while bytes.get(i) == Some(&b'#') {
        hashes += 1;
        i += 1;
    }
    i += 1; // opening '"'
    while i < bytes.len() {
        if bytes[i] == b'"' {
            let mut matched = 0;
            while matched < hashes && bytes.get(i + 1 + matched) == Some(&b'#') {
                matched += 1;
            }
            if matched == hashes {
                return Ok(i + 1 + hashes);
            }
        }
        i += 1;
    }
    Err(OpossumError::OpmDocument(
        "Unterminated raw string literal in OPM document".into(),
    ))
}

/// A single forward schema migration step for raw `.opm` RON document strings.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    /// Source schema version this step accepts.
    pub from_version: u32,
    /// Target schema version this step produces (must be strictly greater than `from_version`).
    pub to_version: u32,
    /// Short human-readable description of the format change, used in logs and error messages.
    pub description: &'static str,
    /// Transforms a serialized `.opm` document string from `from_version` to `to_version`.
    ///
    /// Note: [`OpmDocument::from_string`](super::OpmDocument::from_string) sets
    /// `opm_file_version` to [`CURRENT_OPM_FILE_VERSION`] after deserialization, so steps do
    /// not need to rewrite the header version manually.
    pub apply: fn(&str) -> OpmResult<String>,
}

/// Ordered registry of all supported `.opm` schema migrations.
///
/// Steps must form a contiguous chain from [`MIN_SUPPORTED_OPM_FILE_VERSION`] to
/// [`CURRENT_OPM_FILE_VERSION`].
pub const MIGRATIONS: &[Migration] = &[Migration {
    from_version: 1,
    to_version: 2,
    description: "add optional placing_pass_inverted node field, unify EnergyDataBuilder, and unify IdealFilter onto Separator coating",
    apply: v1_to_v2::migrate,
}];

/// Migrates a raw `.opm` document string from `found_version` to [`CURRENT_OPM_FILE_VERSION`].
///
/// # Errors
///
/// Returns [`OpossumError::OpmDocument`] if:
/// - `found_version` is newer than [`CURRENT_OPM_FILE_VERSION`],
/// - `found_version` is older than [`MIN_SUPPORTED_OPM_FILE_VERSION`],
/// - a required migration step is missing or invalid, or
/// - any migration step returns an error.
pub fn migrate(file_string: &str, found_version: u32) -> OpmResult<String> {
    migrate_with(
        file_string,
        found_version,
        MIN_SUPPORTED_OPM_FILE_VERSION,
        CURRENT_OPM_FILE_VERSION,
        MIGRATIONS,
    )
}

/// Runs a multi-step migration pipeline against an explicit version range and registry.
///
/// Separated from [`migrate`] so multi-hop chains (e.g. `v1 -> v5`) and error paths can be
/// unit-tested independently of the live [`CURRENT_OPM_FILE_VERSION`].
fn migrate_with(
    file_string: &str,
    found_version: u32,
    min_version: u32,
    target_version: u32,
    migrations: &[Migration],
) -> OpmResult<String> {
    if found_version > target_version {
        return Err(OpossumError::OpmDocument(format!(
            "Unsupported OPM file version {found_version}: this version of OPOSSUM supports up to version {target_version}. Please upgrade OPOSSUM."
        )));
    }
    if found_version < min_version {
        return Err(OpossumError::OpmDocument(format!(
            "Legacy OPM file version {found_version} is no longer supported (minimum supported version is {min_version})."
        )));
    }
    if found_version == target_version {
        return Ok(file_string.to_string());
    }

    let mut current_version = found_version;
    let mut current_content = file_string.to_string();

    while current_version < target_version {
        let step = migrations
            .iter()
            .find(|m| m.from_version == current_version)
            .ok_or_else(|| {
                OpossumError::OpmDocument(format!(
                    "No migration step registered from OPM file version {current_version} (target version is {target_version})."
                ))
            })?;

        if step.to_version <= step.from_version || step.to_version > target_version {
            return Err(OpossumError::OpmDocument(format!(
                "Invalid migration step v{} -> v{} ({}): target must advance strictly toward {target_version}.",
                step.from_version, step.to_version, step.description
            )));
        }

        current_content = (step.apply)(&current_content).map_err(|e| {
            OpossumError::OpmDocument(format!(
                "OPM migration v{} -> v{} ({}) failed: {e}",
                step.from_version, step.to_version, step.description
            ))
        })?;

        info!(
            "Migrated OPM document from version {} to {} ({}).",
            step.from_version, step.to_version, step.description
        );
        current_version = step.to_version;
    }

    Ok(current_content)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::opm_document::OpmDocument;
    use std::path::Path;

    #[test]
    fn registered_migrations_form_contiguous_chain() {
        let mut expected = MIN_SUPPORTED_OPM_FILE_VERSION;
        for step in MIGRATIONS {
            assert_eq!(
                step.from_version, expected,
                "migration chain must be contiguous without gaps or duplicates"
            );
            assert_eq!(
                step.to_version,
                expected + 1,
                "migration steps must increment version by 1"
            );
            assert!(
                !step.description.trim().is_empty(),
                "migration v{} -> v{} must have a description",
                step.from_version,
                step.to_version
            );
            expected = step.to_version;
        }
        assert_eq!(
            expected, CURRENT_OPM_FILE_VERSION,
            "migration chain must reach CURRENT_OPM_FILE_VERSION ({CURRENT_OPM_FILE_VERSION})"
        );
    }

    #[test]
    fn same_version_is_noop() -> OpmResult<()> {
        let input = "(opm_file_version: 2)";
        let output = migrate_with(input, 2, 1, 2, MIGRATIONS)?;
        assert_eq!(output, input);
        Ok(())
    }

    #[test]
    fn future_version_is_rejected() {
        let err = migrate_with(
            "",
            CURRENT_OPM_FILE_VERSION + 1,
            1,
            CURRENT_OPM_FILE_VERSION,
            MIGRATIONS,
        )
        .unwrap_err()
        .to_string();
        assert!(
            err.contains("Please upgrade OPOSSUM"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn version_below_minimum_is_rejected() {
        let err = migrate_with("", 0, 1, CURRENT_OPM_FILE_VERSION, MIGRATIONS)
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("no longer supported"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn multi_step_migration_v1_to_v5_applies_in_order() -> OpmResult<()> {
        fn step_1_2(s: &str) -> OpmResult<String> {
            Ok(format!("{s}->v2"))
        }
        fn step_2_3(s: &str) -> OpmResult<String> {
            Ok(format!("{s}->v3"))
        }
        fn step_3_4(s: &str) -> OpmResult<String> {
            Ok(format!("{s}->v4"))
        }
        fn step_4_5(s: &str) -> OpmResult<String> {
            Ok(format!("{s}->v5"))
        }

        let chain = &[
            Migration {
                from_version: 1,
                to_version: 2,
                description: "v1 to v2",
                apply: step_1_2,
            },
            Migration {
                from_version: 2,
                to_version: 3,
                description: "v2 to v3",
                apply: step_2_3,
            },
            Migration {
                from_version: 3,
                to_version: 4,
                description: "v3 to v4",
                apply: step_3_4,
            },
            Migration {
                from_version: 4,
                to_version: 5,
                description: "v4 to v5",
                apply: step_4_5,
            },
        ];

        assert_eq!(migrate_with("v1", 1, 1, 5, chain)?, "v1->v2->v3->v4->v5");
        assert_eq!(migrate_with("v3", 3, 1, 5, chain)?, "v3->v4->v5");
        assert_eq!(migrate_with("v5", 5, 1, 5, chain)?, "v5");
        Ok(())
    }

    #[test]
    fn missing_step_in_chain_fails_with_context() {
        fn step_1_2(s: &str) -> OpmResult<String> {
            Ok(s.to_string())
        }
        let chain = &[Migration {
            from_version: 1,
            to_version: 2,
            description: "v1 to v2",
            apply: step_1_2,
        }];
        let err = migrate_with("v1", 1, 1, 3, chain).unwrap_err().to_string();
        assert!(
            err.contains("No migration step registered from OPM file version 2"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn failing_step_propagates_version_and_description() {
        fn broken_step(_: &str) -> OpmResult<String> {
            Err(OpossumError::OpmDocument("boom".into()))
        }
        let chain = &[Migration {
            from_version: 1,
            to_version: 2,
            description: "rename foo to bar",
            apply: broken_step,
        }];
        let err = migrate_with("v1", 1, 1, 2, chain).unwrap_err().to_string();
        assert!(err.contains("v1 -> v2"), "unexpected error: {err}");
        assert!(err.contains("rename foo to bar"), "unexpected error: {err}");
        assert!(err.contains("boom"), "unexpected error: {err}");
    }

    #[test]
    fn golden_reference_v1_migrates_to_current_version() -> OpmResult<()> {
        let doc =
            OpmDocument::from_file(Path::new("./files_for_testing/opm/v1_golden_reference.opm"))?;
        assert_eq!(doc.opm_file_version(), CURRENT_OPM_FILE_VERSION);
        Ok(())
    }

    #[test]
    fn all_nodes_roundtrip_v2_loads() -> OpmResult<()> {
        let doc =
            OpmDocument::from_file(Path::new("./files_for_testing/opm/all_nodes_roundtrip.opm"))?;
        assert_eq!(doc.opm_file_version(), CURRENT_OPM_FILE_VERSION);
        Ok(())
    }
}
