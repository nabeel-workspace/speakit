//! Shared parsing and validation helpers for the shipped catalogs.
//!
//! Both catalogs are resource files parsed the same way: every entry is
//! checked before it is shown, invalid entries are skipped and reported, and
//! duplicate ids or file names are dropped. Nothing here touches the network.

use serde::de::DeserializeOwned;
use serde_json::Value;

/// One installable catalog entry that can be parsed and validated.
pub trait CatalogEntrySpec: Sized + DeserializeOwned {
    fn validate_entry(&self) -> Result<(), String>;
    fn id(&self) -> &str;
    fn file_name(&self) -> Option<String>;
}

/// Parse a catalog document with an array under `array_key`.
///
/// Returns the valid entries plus one message per skipped entry. Broken JSON
/// or a missing array is a hard error.
pub fn parse_catalog<T: CatalogEntrySpec>(
    raw: &str,
    array_key: &str,
    kind: &str,
) -> Result<(Vec<T>, Vec<String>), String> {
    let document: Value =
        serde_json::from_str(raw).map_err(|err| format!("Invalid JSON: {err}"))?;
    let items = document
        .get(array_key)
        .and_then(|value| value.as_array())
        .ok_or_else(|| format!("Missing \"{array_key}\" array"))?;

    let mut entries: Vec<T> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();
    let mut seen_ids: Vec<String> = Vec::new();
    let mut seen_file_names: Vec<String> = Vec::new();

    for (index, value) in items.iter().enumerate() {
        let entry: T = match serde_json::from_value(value.clone()) {
            Ok(entry) => entry,
            Err(err) => {
                warnings.push(format!("entry {index} is not a valid {kind}: {err}"));
                continue;
            }
        };

        if let Err(reason) = entry.validate_entry() {
            warnings.push(format!("{}: {reason}", label(entry.id(), index)));
            continue;
        }

        let id_key = entry.id().to_ascii_lowercase();
        if seen_ids.contains(&id_key) {
            warnings.push(format!("{}: duplicate id", label(entry.id(), index)));
            continue;
        }

        let Some(file_name) = entry.file_name() else {
            warnings.push(format!("{}: no model file name", label(entry.id(), index)));
            continue;
        };
        let file_key = file_name.to_ascii_lowercase();
        if seen_file_names.contains(&file_key) {
            warnings.push(format!(
                "{}: duplicate model file name {file_name}",
                label(entry.id(), index)
            ));
            continue;
        }

        seen_ids.push(id_key);
        seen_file_names.push(file_key);
        entries.push(entry);
    }

    Ok((entries, warnings))
}

/// Entry label used in skip warnings: its id, or its index when the id is empty.
pub fn label(id: &str, index: usize) -> String {
    if id.trim().is_empty() {
        format!("entry {index}")
    } else {
        id.to_string()
    }
}

/// Last path segment of an `https` URL, when it is a safe file name.
///
/// A query string, a fragment, an encoded character, a path separator or a
/// leading dot is rejected, so a URL can never escape the install folder.
pub fn file_name_from_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let path = match rest.find(['?', '#']) {
        Some(cut) => &rest[..cut],
        None => rest,
    };
    let segment = path.rsplit('/').next()?;
    if !is_safe_file_name(segment) {
        return None;
    }
    Some(segment.to_string())
}

/// True when `name` is a single safe file name component.
pub fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

/// Require an `https` URL with a host and no whitespace or control characters.
pub fn check_url(field: &str, url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("{field} must start with https://"))?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || !host.contains('.') {
        return Err(format!("{field} has no host"));
    }
    if url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("{field} must not contain spaces"));
    }
    Ok(())
}

fn identifier_chars_ok(value: &str, allow_dot: bool) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && (!allow_dot || !value.starts_with('.'))
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || (allow_dot && c == '.'))
}

/// True when `value` is a valid catalog id (letters, digits, dashes, underscores).
pub fn is_identifier(value: &str) -> bool {
    identifier_chars_ok(value, false)
}

/// True when `value` is a valid dictation model id (also allows dots, not leading).
pub fn is_model_identifier(value: &str) -> bool {
    identifier_chars_ok(value, true)
}

/// True when `value` is 64 hexadecimal characters.
pub fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}
