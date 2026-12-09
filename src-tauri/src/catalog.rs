//! Shipped voice catalog: parsing and validation only.
//!
//! The catalog is a resource file (`voices-catalog.json`). Every entry is
//! checked before it is shown: `https` URLs only, 64 hex characters for both
//! SHA-256 values, safe file names derived from the URLs, and a sidecar that
//! belongs to its model. Invalid entries are skipped and reported, so one bad
//! edit never hides the rest of the list. Nothing here touches the network.

use crate::voices;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// File name of the shipped catalog inside the app resources.
pub const CATALOG_FILE_NAME: &str = "voices-catalog.json";

/// One installable voice, exactly as written in `voices-catalog.json`.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub language: String,
    pub quality: String,
    pub speaker: u32,
    pub size_bytes: u64,
    pub model_url: String,
    pub model_sha256: String,
    pub sidecar_url: String,
    pub sidecar_sha256: String,
    /// Absent when the source has no sample audio.
    #[serde(default)]
    pub sample_url: Option<String>,
    /// Absent when the source states no licence.
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub license_url: Option<String>,
    pub homepage: String,
}

/// One catalog entry as the settings window sees it.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CatalogVoice {
    pub id: String,
    pub name: String,
    pub language: String,
    pub quality: String,
    pub size_bytes: u64,
    pub sample_url: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub homepage: String,
    /// True when the model and its sidecar are both in the voices folder.
    pub installed: bool,
    /// Model path when installed.
    pub installed_path: Option<String>,
}

impl CatalogEntry {
    /// Where the model is installed inside `dir`.
    pub fn model_path_in(&self, dir: &Path) -> Option<PathBuf> {
        self.model_file_name().map(|name| dir.join(name))
    }

    /// Build the view shown in the settings window.
    pub fn view(&self, voices_dir: &Path) -> CatalogVoice {
        let installed_path = self
            .model_path_in(voices_dir)
            .filter(|model| model.is_file() && voices::sidecar_path(model).is_file());
        CatalogVoice {
            id: self.id.clone(),
            name: self.name.clone(),
            language: self.language.clone(),
            quality: self.quality.clone(),
            size_bytes: self.size_bytes,
            sample_url: self.sample_url.clone(),
            license: self.license.clone(),
            license_url: self.license_url.clone(),
            homepage: self.homepage.clone(),
            installed: installed_path.is_some(),
            installed_path: installed_path.map(|path| path.display().to_string()),
        }
    }

    /// File name of the model, taken from the end of `model_url`.
    pub fn model_file_name(&self) -> Option<String> {
        file_name_from_url(&self.model_url)
    }

    /// File name of the sidecar, taken from the end of `sidecar_url`.
    pub fn sidecar_file_name(&self) -> Option<String> {
        file_name_from_url(&self.sidecar_url)
    }
}

/// A validated voice catalog.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VoiceCatalog {
    entries: Vec<CatalogEntry>,
}

impl VoiceCatalog {
    /// Entries that passed validation, in file order.
    pub fn entries(&self) -> &[CatalogEntry] {
        &self.entries
    }

    /// Find one entry by id, ignoring case.
    pub fn find(&self, id: &str) -> Option<&CatalogEntry> {
        self.entries
            .iter()
            .find(|entry| entry.id.eq_ignore_ascii_case(id))
    }

    /// Build the list shown in the settings window.
    pub fn views(&self, voices_dir: &Path) -> Vec<CatalogVoice> {
        self.entries
            .iter()
            .map(|entry| entry.view(voices_dir))
            .collect()
    }

    /// Parse and validate catalog JSON.
    ///
    /// Returns the valid entries plus one message per skipped entry. A broken
    /// JSON document or a missing `voices` array is a hard error.
    pub fn parse(raw: &str) -> Result<(Self, Vec<String>), String> {
        let document: serde_json::Value =
            serde_json::from_str(raw).map_err(|err| format!("Invalid JSON: {err}"))?;
        let voices = document
            .get("voices")
            .and_then(|value| value.as_array())
            .ok_or_else(|| "Missing \"voices\" array".to_string())?;

        let mut entries: Vec<CatalogEntry> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut seen_ids: Vec<String> = Vec::new();
        let mut seen_file_names: Vec<String> = Vec::new();

        for (index, value) in voices.iter().enumerate() {
            let entry: CatalogEntry = match serde_json::from_value(value.clone()) {
                Ok(entry) => entry,
                Err(err) => {
                    warnings.push(format!("entry {index} is not a valid voice: {err}"));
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

            let Some(file_name) = entry.model_file_name() else {
                warnings.push(format!("{}: no model file name", label(&entry, index)));
                continue;
            };
            let file_key = file_name.to_ascii_lowercase();
            if seen_file_names.contains(&file_key) {
                warnings.push(format!(
                    "{}: duplicate model file name {file_name}",
                    label(&entry, index)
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

fn label(entry: &CatalogEntry, index: usize) -> String {
    if entry.id.trim().is_empty() {
        format!("entry {index}")
    } else {
        entry.id.clone()
    }
}

/// Check one entry. The rules mirror ADR 0004.
pub fn validate_entry(entry: &CatalogEntry) -> Result<(), String> {
    if !is_identifier(&entry.id) {
        return Err("id must use letters, digits, dashes and underscores".to_string());
    }
    if entry.name.trim().is_empty() || entry.name.chars().count() > 60 {
        return Err("name must be 1 to 60 characters".to_string());
    }
    if entry.language.trim().is_empty() {
        return Err("language must not be empty".to_string());
    }
    if !is_quality(&entry.quality) {
        return Err(format!("unknown quality {}", entry.quality));
    }
    if entry.speaker > 64 {
        return Err(format!("speaker {} is out of range", entry.speaker));
    }
    if entry.size_bytes == 0 {
        return Err("size_bytes must be greater than zero".to_string());
    }

    check_url("model_url", &entry.model_url)?;
    check_url("sidecar_url", &entry.sidecar_url)?;
    check_url("homepage", &entry.homepage)?;
    if let Some(url) = entry.sample_url.as_deref() {
        check_url("sample_url", url)?;
        if !url.ends_with(".mp3") {
            return Err("sample_url must point to an .mp3 file".to_string());
        }
    }
    if let Some(url) = entry.license_url.as_deref() {
        check_url("license_url", url)?;
    }
    if let Some(license) = entry.license.as_deref() {
        if license.trim().is_empty() || license.chars().count() > 120 {
            return Err("license must be 1 to 120 characters".to_string());
        }
    }

    if !is_sha256(&entry.model_sha256) {
        return Err("model_sha256 must be 64 hex characters".to_string());
    }
    if !is_sha256(&entry.sidecar_sha256) {
        return Err("sidecar_sha256 must be 64 hex characters".to_string());
    }

    let model_name = entry
        .model_file_name()
        .ok_or_else(|| "model_url has no usable file name".to_string())?;
    let sidecar_name = entry
        .sidecar_file_name()
        .ok_or_else(|| "sidecar_url has no usable file name".to_string())?;

    if !model_name.ends_with(".onnx") {
        return Err(format!("model_url must end with .onnx, found {model_name}"));
    }
    if sidecar_name != format!("{model_name}.json") {
        return Err(format!(
            "sidecar file name {sidecar_name} does not match model {model_name}"
        ));
    }

    Ok(())
}

/// Last path segment of an `https` URL, when it is a safe file name.
///
/// A query string, a fragment, an encoded character, a path separator or a
/// leading dot is rejected, so a URL can never escape the voices folder.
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

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn is_quality(value: &str) -> bool {
    ["x_low", "low", "medium", "high"].contains(&value)
}

fn is_sha256(value: &str) -> bool {
    value.len() == 64 && value.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const MODEL_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/amy/medium/en_US-amy-medium.onnx";
    const MODEL_SHA: &str = "cf9ccdec59f05adee47173f6fb4d89e8b0c5f30c178748d2572fe4efd1d2724c";
    const SIDECAR_SHA: &str = "27490c2197e3e7b566b051fc0b1dae21200e72b44c209731419effdbbe0789e5";
    const SAMPLE_URL: &str = "https://huggingface.co/rhasspy/piper-voices/resolve/main/en/en_US/amy/medium/samples/speaker_0.mp3";

    fn entry() -> CatalogEntry {
        CatalogEntry {
            id: "en_US-amy-medium".to_string(),
            name: "Amy".to_string(),
            language: "US English".to_string(),
            quality: "medium".to_string(),
            speaker: 0,
            size_bytes: 63_221_984,
            model_url: MODEL_URL.to_string(),
            model_sha256: MODEL_SHA.to_string(),
            sidecar_url: format!("{MODEL_URL}.json"),
            sidecar_sha256: SIDECAR_SHA.to_string(),
            sample_url: Some(SAMPLE_URL.to_string()),
            license: Some("CC BY 4.0".to_string()),
            license_url: Some("https://creativecommons.org/licenses/by/4.0/".to_string()),
            homepage: "https://huggingface.co/rhasspy/piper-voices".to_string(),
        }
    }

    fn document(entries: &[CatalogEntry]) -> String {
        serde_json::json!({ "voices": entries }).to_string()
    }

    fn shipped_catalog_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(CATALOG_FILE_NAME)
    }

    #[test]
    fn derives_file_names_from_urls() {
        let entry = entry();
        assert_eq!(
            entry.model_file_name().as_deref(),
            Some("en_US-amy-medium.onnx")
        );
        assert_eq!(
            entry.sidecar_file_name().as_deref(),
            Some("en_US-amy-medium.onnx.json")
        );
    }

    #[test]
    fn rejects_unsafe_file_names() {
        assert_eq!(file_name_from_url("https://huggingface.co/a/b/"), None);
        assert_eq!(
            file_name_from_url("https://huggingface.co/a/..%2fevil.onnx"),
            None
        );
        assert_eq!(file_name_from_url("https://huggingface.co/a/.hidden"), None);
        assert_eq!(
            file_name_from_url("https://huggingface.co/a/voice.onnx?download=1").as_deref(),
            Some("voice.onnx")
        );
    }

    #[test]
    fn accepts_a_valid_entry() {
        assert_eq!(validate_entry(&entry()), Ok(()));
    }

    #[test]
    fn accepts_a_voice_without_sample_or_licence() {
        let mut value = entry();
        value.sample_url = None;
        value.license = None;
        value.license_url = None;
        assert_eq!(validate_entry(&value), Ok(()));
    }

    #[test]
    fn rejects_plain_http() {
        let mut value = entry();
        value.model_url = MODEL_URL.replace("https://", "http://");
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_a_url_without_host() {
        let mut value = entry();
        value.homepage = "https:///voices".to_string();
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_a_bad_hash() {
        let mut value = entry();
        value.model_sha256 = MODEL_SHA[..63].to_string();
        assert!(validate_entry(&value).is_err());

        value.model_sha256 = "z".repeat(64);
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_a_model_url_that_is_not_onnx() {
        let mut value = entry();
        value.model_url = format!("{MODEL_URL}.json");
        value.sidecar_url = format!("{MODEL_URL}.json.json");
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_a_sidecar_that_belongs_to_another_model() {
        let mut value = entry();
        value.sidecar_url = "https://huggingface.co/a/en_GB-alba-medium.onnx.json".to_string();
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_an_unknown_quality_and_a_bad_id() {
        let mut value = entry();
        value.quality = "ultra".to_string();
        assert!(validate_entry(&value).is_err());

        value = entry();
        value.id = "amy voice".to_string();
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn rejects_an_empty_size() {
        let mut value = entry();
        value.size_bytes = 0;
        assert!(validate_entry(&value).is_err());
    }

    #[test]
    fn skips_invalid_entries_and_keeps_the_rest() {
        let mut broken = entry();
        broken.id = "broken".to_string();
        broken.model_url = "http://example.com/broken.onnx".to_string();
        let raw = document(&[broken, entry()]);

        let (catalog, warnings) = VoiceCatalog::parse(&raw).expect("parse");
        assert_eq!(catalog.entries().len(), 1);
        assert_eq!(catalog.entries()[0].id, "en_US-amy-medium");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("broken:"));
    }

    #[test]
    fn skips_entries_that_are_not_objects() {
        let raw = r#"{"voices":[42, "text"]}"#;
        let (catalog, warnings) = VoiceCatalog::parse(raw).expect("parse");
        assert!(catalog.entries().is_empty());
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn skips_duplicate_ids_and_duplicate_file_names() {
        let mut copy = entry();
        copy.name = "Copy".to_string();
        let (catalog, warnings) = VoiceCatalog::parse(&document(&[entry(), copy])).expect("parse");
        assert_eq!(catalog.entries().len(), 1);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("duplicate id"));
    }

    #[test]
    fn rejects_broken_json_and_a_missing_voices_array() {
        assert!(VoiceCatalog::parse("{not json").is_err());
        assert!(VoiceCatalog::parse(r#"{"list":[]}"#).is_err());
    }

    #[test]
    fn views_report_installed_voices() {
        let dir =
            std::env::temp_dir().join(format!("speakit-catalog-views-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create dir");
        std::fs::write(dir.join("en_US-amy-medium.onnx"), b"model").expect("write model");

        let entry = entry();
        assert!(
            !entry.view(&dir).installed,
            "a model without sidecar is not installed"
        );

        std::fs::write(dir.join("en_US-amy-medium.onnx.json"), b"{}").expect("write sidecar");
        let view = entry.view(&dir);
        assert!(view.installed);
        assert!(view
            .installed_path
            .as_deref()
            .is_some_and(|path| path.ends_with("en_US-amy-medium.onnx")));
        assert_eq!(view.size_bytes, 63_221_984);
        assert_eq!(view.sample_url.as_deref(), Some(SAMPLE_URL));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shipped_catalog_entries_all_validate() {
        let (catalog, warnings) =
            VoiceCatalog::load(&shipped_catalog_path()).expect("shipped catalog loads");
        assert!(warnings.is_empty(), "unexpected warnings: {warnings:?}");

        let ids: Vec<&str> = catalog
            .entries()
            .iter()
            .map(|entry| entry.id.as_str())
            .collect();
        assert_eq!(ids, vec!["en_US-amy-medium", "fortune-en-multi"]);

        for entry in catalog.entries() {
            assert_eq!(validate_entry(entry), Ok(()), "entry {}", entry.id);
        }

        let amy = &catalog.entries()[0];
        assert_eq!(amy.size_bytes, 63_221_984);
        assert!(amy.sample_url.is_some());
        assert_eq!(amy.license.as_deref(), Some("CC BY 4.0"));

        let fortune = &catalog.entries()[1];
        assert_eq!(fortune.speaker, 0);
        assert!(fortune.sample_url.is_none());
        assert!(fortune.license.is_none());
        assert_eq!(
            fortune.model_sha256,
            "951476855732b4e3102025779a6359eff0a57e0dcf9de07c50ded5d456e7a079"
        );
        assert_eq!(
            fortune.sidecar_sha256,
            "0c1b34a34065c2eaf1893ac009de25300d126b19db6a7c5ae72bb16513713523"
        );
    }
}
