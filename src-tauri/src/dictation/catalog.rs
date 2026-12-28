//! Shipped dictation model catalog: parsing and validation only.
//!
//! The catalog is a resource file (`dictation-models.json`). Every model is
//! checked before it is shown: an `https` URL, a safe `.bin` file name that
//! matches the URL, a positive size and a 64-hex SHA-256. Invalid entries are
//! skipped and reported, so one bad edit never hides the rest of the list.
//! Nothing here touches the network.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// File name of the shipped catalog inside the app resources.
pub const CATALOG_FILE_NAME: &str = "dictation-models.json";

/// One installable dictation model, exactly as written in
/// `dictation-models.json`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct DictationModelEntry {
    pub id: String,
    pub name: String,
    pub description: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub url: String,
    pub sha256: String,
    pub license: String,
    pub homepage: String,
}

/// One catalog entry as the settings window sees it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DictationModelView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub size_bytes: u64,
    pub license: String,
    pub homepage: String,
    /// True when the model file exists with the pinned size and SHA-256.
    pub installed: bool,
    /// Model path when installed.
    pub installed_path: Option<String>,
}

impl DictationModelEntry {
    /// Where the model is stored inside `models_dir`.
    pub fn model_path_in(&self, models_dir: &Path) -> PathBuf {
        models_dir.join(&self.file_name)
    }

    /// True when the model file matches the catalog size and SHA-256.
    pub fn is_installed_in(&self, models_dir: &Path) -> bool {
        crate::download::file_matches(
            &self.model_path_in(models_dir),
            self.size_bytes,
            &self.sha256,
        )
    }

    /// Fast existence check for the hotkey path: the file must have the pinned
    /// size. Full SHA-256 verification runs in Settings and on download.
    fn has_installed_size(&self, models_dir: &Path) -> bool {
        fs::metadata(self.model_path_in(models_dir))
            .map(|meta| meta.is_file() && meta.len() == self.size_bytes)
            .unwrap_or(false)
    }

    /// Build the view shown in the settings window.
    pub fn view(&self, models_dir: &Path) -> DictationModelView {
        let path = self.model_path_in(models_dir);
        let installed = self.is_installed_in(models_dir);
        DictationModelView {
            id: self.id.clone(),
            name: self.name.clone(),
            description: self.description.clone(),
            size_bytes: self.size_bytes,
            license: self.license.clone(),
            homepage: self.homepage.clone(),
            installed,
            installed_path: installed.then(|| path.display().to_string()),
        }
    }
}

/// A validated dictation model catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DictationCatalog {
    entries: Vec<DictationModelEntry>,
}

impl DictationCatalog {
    /// Entries that passed validation, in file order.
    pub fn entries(&self) -> &[DictationModelEntry] {
        &self.entries
    }

    /// Find one entry by id, ignoring case.
    pub fn find(&self, id: &str) -> Option<&DictationModelEntry> {
        self.entries
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id.trim()))
    }

    /// Path of an installed model, or `None` when the id is unknown or its
    /// file is missing or has the wrong size.
    ///
    /// Only the pinned size is checked here so pressing the dictation hotkey
    /// never hashes a large model; `views` also verifies SHA-256.
    pub fn installed_model_path(&self, id: &str, models_dir: &Path) -> Option<PathBuf> {
        let entry = self.find(id)?;
        entry
            .has_installed_size(models_dir)
            .then(|| entry.model_path_in(models_dir))
    }

    /// Resolve an id from `config.json` against this catalog.
    ///
    /// Returns the canonical entry id, or `fallback` plus a warning when the
    /// configured id is not in the catalog.
    pub fn resolve_configured(&self, requested: &str, fallback: &str) -> (String, Option<String>) {
        if let Some(entry) = self.find(requested) {
            return (entry.id.clone(), None);
        }
        (
            fallback.to_string(),
            Some(format!(
                "Unknown 'dictation_model' in config.json; using default '{fallback}'"
            )),
        )
    }

    /// Build the list shown in the settings window.
    pub fn views(&self, models_dir: &Path) -> Vec<DictationModelView> {
        self.entries
            .iter()
            .map(|entry| entry.view(models_dir))
            .collect()
    }

    /// Parse and validate catalog JSON.
    ///
    /// Returns the valid entries plus one message per skipped entry. A broken
    /// JSON document or a missing `models` array is a hard error.
    pub fn parse(raw: &str) -> Result<(Self, Vec<String>), String> {
        let document: serde_json::Value =
            serde_json::from_str(raw).map_err(|err| format!("Invalid JSON: {err}"))?;
        let models = document
            .get("models")
            .and_then(|value| value.as_array())
            .ok_or_else(|| "Missing \"models\" array".to_string())?;

        let mut entries: Vec<DictationModelEntry> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut seen_ids: Vec<String> = Vec::new();
        let mut seen_file_names: Vec<String> = Vec::new();

        for (index, value) in models.iter().enumerate() {
            let entry: DictationModelEntry = match serde_json::from_value(value.clone()) {
                Ok(entry) => entry,
                Err(err) => {
                    warnings.push(format!(
                        "entry {index} is not a valid dictation model: {err}"
                    ));
                    continue;
                }
            };

            if let Err(reason) = validate_entry(&entry) {
                warnings.push(format!("{}: {reason}", label(&entry, index)));
                continue;
            }

            let id_key = entry.id.to_ascii_lowercase();
            if seen_ids.contains(&id_key) {
                warnings.push(format!("{}: duplicate id", label(&entry, index)));
                continue;
            }

            let file_key = entry.file_name.to_ascii_lowercase();
            if seen_file_names.contains(&file_key) {
                warnings.push(format!(
                    "{}: duplicate model file name {}",
                    label(&entry, index),
                    entry.file_name
                ));
                continue;
            }

            seen_ids.push(id_key);
            seen_file_names.push(file_key);
            entries.push(entry);
        }

        Ok((Self { entries }, warnings))
    }

    /// Read and validate the catalog at `path`.
    pub fn load(path: &Path) -> Result<(Self, Vec<String>), String> {
        let raw = fs::read_to_string(path)
            .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
        Self::parse(&raw)
    }
}

fn label(entry: &DictationModelEntry, index: usize) -> String {
    if entry.id.trim().is_empty() {
        format!("entry {index}")
    } else {
        entry.id.clone()
    }
}

/// Check one entry against ADR 0005.
pub fn validate_entry(entry: &DictationModelEntry) -> Result<(), String> {
    if !is_identifier(&entry.id) {
        return Err("id must use letters, digits, dashes and underscores".to_string());
    }
    if entry.name.trim().is_empty() || entry.name.chars().count() > 60 {
        return Err("name must be 1 to 60 characters".to_string());
    }
    if entry.description.trim().is_empty() || entry.description.chars().count() > 200 {
        return Err("description must be 1 to 200 characters".to_string());
    }
    if !is_safe_file_name(&entry.file_name) || !entry.file_name.ends_with(".bin") {
        return Err("file_name must be a safe .bin file name".to_string());
    }
    if entry.size_bytes == 0 {
        return Err("size_bytes must be greater than zero".to_string());
    }

    check_url("url", &entry.url)?;
    check_url("homepage", &entry.homepage)?;
    let url_name =
        file_name_from_url(&entry.url).ok_or_else(|| "url has no usable file name".to_string())?;
    if url_name != entry.file_name {
        return Err(format!(
            "url file name {url_name} does not match {}",
            entry.file_name
        ));
    }

    if !is_sha256(&entry.sha256) {
        return Err("sha256 must be 64 hex characters".to_string());
    }
    if entry.license.trim().is_empty() || entry.license.chars().count() > 60 {
        return Err("license must be 1 to 60 characters".to_string());
    }

    Ok(())
}

fn file_name_from_url(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let path = match rest.find(['?', '#']) {
        Some(cut) => &rest[..cut],
        None => rest,
    };
    let segment = path.rsplit('/').next()?;
    is_safe_file_name(segment).then(|| segment.to_string())
}

fn is_safe_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.starts_with('.')
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn check_url(field: &str, url: &str) -> Result<(), String> {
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

/// True when `value` is a syntactically valid dictation model id
/// (letters, digits, dashes, underscores and dots, not starting with a dot).
pub fn is_valid_model_id(value: &str) -> bool {
    is_identifier(value)
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && !value.starts_with('.')
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const MODEL_URL: &str =
        "https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-tiny.en.bin";
    const MODEL_SHA: &str = "921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f";

    fn entry() -> DictationModelEntry {
        DictationModelEntry {
            id: "tiny.en".to_string(),
            name: "Tiny (English)".to_string(),
            description: "Fastest model.".to_string(),
            file_name: "ggml-tiny.en.bin".to_string(),
            size_bytes: 77_704_715,
            url: MODEL_URL.to_string(),
            sha256: MODEL_SHA.to_string(),
            license: "MIT".to_string(),
            homepage: "https://huggingface.co/ggerganov/whisper.cpp".to_string(),
        }
    }

    fn document(entries: &[DictationModelEntry]) -> String {
        serde_json::json!({ "models": entries }).to_string()
    }

    fn shipped_catalog_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(CATALOG_FILE_NAME)
    }

    #[test]
    fn accepts_a_valid_entry() {
        assert_eq!(validate_entry(&entry()), Ok(()));
    }

    #[test]
    fn rejects_plain_http_and_a_url_without_host() {
        let mut value = entry();
        value.url = MODEL_URL.replace("https://", "http://");
        assert!(validate_entry(&value).is_err());

        let mut value = entry();
        value.homepage = "https:///models".to_string();
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_a_bad_hash() {
        let mut value = entry();
        value.sha256 = MODEL_SHA[..63].to_string();
        assert!(validate_entry(&value).is_err());

        value.sha256 = "z".repeat(64);
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_unsafe_or_mismatched_file_names() {
        for bad in [
            "../model.bin",
            "sub/model.bin",
            ".hidden.bin",
            "model.gguf",
            "",
        ] {
            let mut value = entry();
            value.file_name = bad.to_string();
            assert!(
                validate_entry(&value).is_err(),
                "'{bad}' should be rejected"
            );
        }

        let mut value = entry();
        value.file_name = "other.bin".to_string();
        let err = validate_entry(&value).expect_err("mismatch must fail");
        assert!(err.contains("does not match"));
    }

    #[test]
    fn rejects_zero_size_and_bad_id() {
        let mut value = entry();
        value.size_bytes = 0;
        assert!(validate_entry(&value).is_err());

        value = entry();
        value.id = "base en".to_string();
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn skips_invalid_entries_and_keeps_the_rest() {
        let mut broken = entry();
        broken.id = "broken".to_string();
        broken.url = "http://example.com/ggml-tiny.en.bin".to_string();
        let raw = document(&[broken, entry()]);

        let (catalog, warnings) = DictationCatalog::parse(&raw).expect("parse");
        assert_eq!(catalog.entries().len(), 1);
        assert_eq!(catalog.entries()[0].id, "tiny.en");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("broken:"));
    }

    #[test]
    fn skips_duplicate_ids_and_file_names() {
        let mut copy = entry();
        copy.name = "Copy".to_string();
        let (catalog, warnings) =
            DictationCatalog::parse(&document(&[entry(), copy])).expect("parse");
        assert_eq!(catalog.entries().len(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("duplicate id"));
    }

    #[test]
    fn rejects_broken_json_and_a_missing_models_array() {
        assert!(DictationCatalog::parse("{not json").is_err());
        assert!(DictationCatalog::parse(r#"{"list":[]}"#).is_err());
    }

    #[test]
    fn views_require_a_verified_model_file() {
        let dir = std::env::temp_dir().join(format!(
            "speakit-dictation-catalog-views-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create dir");

        let mut entry = entry();
        entry.size_bytes = 5;
        entry.sha256 =
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824".to_string();
        assert!(!entry.view(&dir).installed);
        assert_eq!(entry.view(&dir).installed_path, None);
        assert!(DictationCatalog {
            entries: vec![entry.clone()]
        }
        .installed_model_path("tiny.en", &dir)
        .is_none());

        fs::write(dir.join("ggml-tiny.en.bin"), b"hello").expect("write model");
        let view = entry.view(&dir);
        assert!(view.installed);
        assert!(view
            .installed_path
            .as_deref()
            .is_some_and(|path| path.ends_with("ggml-tiny.en.bin")));
        assert_eq!(view.size_bytes, 5);
        assert_eq!(view.license, "MIT");

        let catalog = DictationCatalog {
            entries: vec![entry.clone()],
        };
        assert!(catalog.installed_model_path("TINY.EN", &dir).is_some());
        assert!(catalog.installed_model_path("base.en", &dir).is_none());

        fs::write(dir.join("ggml-tiny.en.bin"), b"world").expect("write same-size corrupt");
        assert!(!entry.view(&dir).installed);
        assert_eq!(entry.view(&dir).installed_path, None);

        fs::write(dir.join("ggml-tiny.en.bin"), b"hi").expect("write truncated");
        assert!(!entry.view(&dir).installed);
        assert!(catalog.installed_model_path("tiny.en", &dir).is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn configured_model_id_resolves_against_the_catalog() {
        let mut base = entry();
        base.id = "base.en".to_string();
        base.file_name = "ggml-base.en.bin".to_string();
        base.url = MODEL_URL.replace("ggml-tiny.en.bin", "ggml-base.en.bin");
        let tiny = entry();
        let catalog = DictationCatalog {
            entries: vec![base, tiny],
        };

        assert_eq!(
            catalog.resolve_configured("TINY.EN", "base.en"),
            ("tiny.en".to_string(), None)
        );
        let (fallback, warning) = catalog.resolve_configured("huge.en", "base.en");
        assert_eq!(fallback, "base.en");
        let warning = warning.expect("unknown model should warn");
        assert!(warning.contains("dictation_model"));
        assert!(warning.contains("base.en"));
    }

    #[test]
    fn shipped_catalog_entries_all_validate() {
        let (catalog, warnings) =
            DictationCatalog::load(&shipped_catalog_path()).expect("shipped catalog loads");
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

        let ids: Vec<&str> = catalog
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(ids, vec!["base.en", "tiny.en"]);

        for entry in catalog.entries() {
            assert_eq!(validate_entry(entry), Ok(()), "entry {}", entry.id);
        }

        let base = catalog.find("base.en").expect("base.en");
        assert_eq!(base.file_name, "ggml-base.en.bin");
        assert_eq!(base.size_bytes, 147_964_211);
        assert_eq!(
            base.sha256,
            "a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002"
        );

        let tiny = catalog.find("tiny.en").expect("tiny.en");
        assert_eq!(tiny.file_name, "ggml-tiny.en.bin");
        assert_eq!(tiny.size_bytes, 77_704_715);
        assert_eq!(tiny.sha256, MODEL_SHA);

        let (fallback, warning) =
            catalog.resolve_configured("huge.en", crate::config::DEFAULT_DICTATION_MODEL);
        assert_eq!(fallback, "base.en");
        let warning = warning.expect("unknown id warns");
        assert!(warning.contains("dictation_model"));
        assert!(warning.contains("base.en"));
        assert_eq!(
            catalog.resolve_configured("TINY.EN", crate::config::DEFAULT_DICTATION_MODEL),
            ("tiny.en".to_string(), None)
        );
    }
}
