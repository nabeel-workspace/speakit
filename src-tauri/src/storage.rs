//! Storage usage and unused download cleanup. Reads only local folders and
//! never touches the network.

use crate::catalog::VoiceCatalog;
use crate::config::Config;
use crate::dictation::catalog::DictationCatalog;
use crate::download::PART_SUFFIX;
use crate::platform;
use crate::voices;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Sizes shown in the About view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StorageSummary {
    pub downloaded_bytes: u64,
    pub unused_bytes: u64,
    pub unused_files: usize,
}

/// Result of removing unused downloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RemovedSummary {
    pub files: usize,
    pub bytes: u64,
}

/// Total bytes of regular files directly inside the downloaded folders.
pub fn folder_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter_map(|entry| fs::metadata(entry.path()).ok())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum()
}

/// Files that belong to catalog items other than the ones in use, plus stale
/// partial downloads. Hand-added files outside the catalogs are never listed.
pub fn unused_files(
    config: &Config,
    voice_catalog: &VoiceCatalog,
    dictation_catalog: &DictationCatalog,
    voices_dir: &Path,
    models_dir: &Path,
) -> Vec<PathBuf> {
    let mut unused = Vec::new();
    let mut seen = HashSet::new();

    let selected_voice = PathBuf::from(&config.voice_model_path);
    let mut protected = HashSet::new();
    protected.insert(platform::path_key(&selected_voice));
    protected.insert(platform::path_key(&voices::sidecar_path(&selected_voice)));

    for entry in voice_catalog.entries() {
        let Some(model_path) = entry.model_path_in(voices_dir) else {
            continue;
        };
        for path in [model_path.clone(), voices::sidecar_path(&model_path)] {
            if protected.contains(&platform::path_key(&path)) {
                continue;
            }
            if path.is_file() && seen.insert(platform::path_key(&path)) {
                unused.push(path);
            }
        }
    }

    for entry in dictation_catalog.entries() {
        if entry.id.eq_ignore_ascii_case(config.dictation_model.trim()) {
            continue;
        }
        let path = entry.model_path_in(models_dir);
        if path.is_file() && seen.insert(platform::path_key(&path)) {
            unused.push(path);
        }
    }

    for dir in [voices_dir, models_dir] {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = platform::strip_windows_verbatim(entry.path());
            let is_part = path
                .file_name()
                .map(|name| name.to_string_lossy().ends_with(PART_SUFFIX))
                .unwrap_or(false);
            if is_part && path.is_file() && seen.insert(platform::path_key(&path)) {
                unused.push(path);
            }
        }
    }

    unused
}

/// Compute the sizes shown in the About view.
pub fn summarize(
    config: &Config,
    voice_catalog: &VoiceCatalog,
    dictation_catalog: &DictationCatalog,
    voices_dir: &Path,
    models_dir: &Path,
) -> StorageSummary {
    let unused = unused_files(
        config,
        voice_catalog,
        dictation_catalog,
        voices_dir,
        models_dir,
    );
    let unused_bytes = unused
        .iter()
        .filter_map(|path| fs::metadata(path).ok())
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .sum();
    StorageSummary {
        downloaded_bytes: folder_bytes(voices_dir).saturating_add(folder_bytes(models_dir)),
        unused_bytes,
        unused_files: unused.len(),
    }
}

/// Remove the files reported by [`unused_files`]. Only files are removed;
/// the selected voice and dictation model are always kept.
pub fn remove_unused(
    config: &Config,
    voice_catalog: &VoiceCatalog,
    dictation_catalog: &DictationCatalog,
    voices_dir: &Path,
    models_dir: &Path,
) -> Result<RemovedSummary, String> {
    let files = unused_files(
        config,
        voice_catalog,
        dictation_catalog,
        voices_dir,
        models_dir,
    );
    let mut removed = RemovedSummary::default();
    let mut failures = Vec::new();
    for path in files {
        let size = fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
        match fs::remove_file(&path) {
            Ok(()) => {
                removed.files += 1;
                removed.bytes = removed.bytes.saturating_add(size);
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                tracing::warn!(error = %err, path = %path.display(), "Could not remove unused file");
                failures.push(format!("{}: {err}", path.display()));
            }
        }
    }
    if let Some(first) = failures.first() {
        Err(format!(
            "Could not remove {} unused file(s): {first}",
            failures.len()
        ))
    } else {
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "speakit-storage-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn voice_catalog() -> VoiceCatalog {
        let hash = "a".repeat(64);
        let document = serde_json::json!({
            "voices": [{
                "id": "en_US-amy-medium",
                "name": "Amy",
                "language": "US English",
                "quality": "medium",
                "speaker": 0,
                "size_bytes": 1,
                "model_url": "https://example.com/en_US-amy-medium.onnx",
                "model_sha256": hash,
                "sidecar_url": "https://example.com/en_US-amy-medium.onnx.json",
                "sidecar_sha256": "b".repeat(64),
                "homepage": "https://example.com"
            }]
        })
        .to_string();
        let (catalog, warnings) = VoiceCatalog::parse(&document).expect("parse voice catalog");
        assert!(warnings.is_empty());
        catalog
    }

    fn dictation_catalog() -> DictationCatalog {
        let document = serde_json::json!({
            "models": [{
                "id": "base.en",
                "name": "Base",
                "description": "Base model",
                "file_name": "ggml-base.en.bin",
                "size_bytes": 5,
                "url": "https://example.com/ggml-base.en.bin",
                "sha256": "c".repeat(64),
                "license": "MIT",
                "homepage": "https://example.com"
            }]
        })
        .to_string();
        let (catalog, warnings) =
            DictationCatalog::parse(&document).expect("parse dictation catalog");
        assert!(warnings.is_empty());
        catalog
    }

    #[test]
    fn removes_unused_catalog_files_and_partials_but_keeps_selected_and_custom() {
        let root = TempDir::new("cleanup");
        let voices_dir = root.path().join("voices");
        let models_dir = root.path().join("models");
        fs::create_dir_all(&voices_dir).expect("voices dir");
        fs::create_dir_all(&models_dir).expect("models dir");

        let amy_model = voices_dir.join("en_US-amy-medium.onnx");
        let amy_sidecar = voices_dir.join("en_US-amy-medium.onnx.json");
        fs::write(&amy_model, b"amy").expect("amy model");
        fs::write(&amy_sidecar, b"amy-json").expect("amy sidecar");
        let custom_model = voices_dir.join("custom.onnx");
        let custom_sidecar = voices_dir.join("custom.onnx.json");
        fs::write(&custom_model, b"custom").expect("custom model");
        fs::write(&custom_sidecar, b"custom-json").expect("custom sidecar");
        let stale_voice_part = voices_dir.join("other.onnx.part");
        fs::write(&stale_voice_part, b"part").expect("voice part");

        let base_model = models_dir.join("ggml-base.en.bin");
        fs::write(&base_model, b"base").expect("base model");
        let hand_model = models_dir.join("hand-added.bin");
        fs::write(&hand_model, b"hand").expect("hand model");
        let stale_model_part = models_dir.join("ggml-tiny.en.bin.part");
        fs::write(&stale_model_part, b"part-model").expect("model part");

        let mut config = Config::default_with_voice(&custom_model);
        config.dictation_model = "base.en".to_string();
        let voices = voice_catalog();
        let models = dictation_catalog();

        let summary = summarize(&config, &voices, &models, &voices_dir, &models_dir);
        assert_eq!(summary.unused_files, 4);
        assert_eq!(summary.unused_bytes, 3 + 8 + 4 + 10);
        assert_eq!(summary.downloaded_bytes, 3 + 8 + 6 + 11 + 4 + 4 + 4 + 10);

        let removed = remove_unused(&config, &voices, &models, &voices_dir, &models_dir)
            .expect("remove unused");
        assert_eq!(removed.files, 4);
        assert_eq!(removed.bytes, 3 + 8 + 4 + 10);

        assert!(!amy_model.exists());
        assert!(!amy_sidecar.exists());
        assert!(!stale_voice_part.exists());
        assert!(!stale_model_part.exists());
        assert!(custom_model.is_file());
        assert!(custom_sidecar.is_file());
        assert!(base_model.is_file());
        assert!(hand_model.is_file());

        let again = summarize(&config, &voices, &models, &voices_dir, &models_dir);
        assert_eq!(again.unused_files, 0);
        assert_eq!(again.unused_bytes, 0);
        assert_eq!(again.downloaded_bytes, 6 + 11 + 4 + 4);
    }

    #[test]
    fn protects_the_selected_catalog_voice_and_model() {
        let root = TempDir::new("protect");
        let voices_dir = root.path().join("voices");
        let models_dir = root.path().join("models");
        fs::create_dir_all(&voices_dir).expect("voices dir");
        fs::create_dir_all(&models_dir).expect("models dir");
        let amy_model = voices_dir.join("en_US-amy-medium.onnx");
        let amy_sidecar = voices_dir.join("en_US-amy-medium.onnx.json");
        fs::write(&amy_model, b"amy").expect("amy model");
        fs::write(&amy_sidecar, b"json").expect("amy sidecar");
        let base_model = models_dir.join("ggml-base.en.bin");
        fs::write(&base_model, b"base").expect("base model");

        let mut config = Config::default_with_voice(&amy_model);
        config.dictation_model = "BASE.EN".to_string();
        let voices = voice_catalog();
        let models = dictation_catalog();

        assert!(unused_files(&config, &voices, &models, &voices_dir, &models_dir).is_empty());
        let summary = summarize(&config, &voices, &models, &voices_dir, &models_dir);
        assert_eq!(summary.unused_files, 0);
        assert_eq!(summary.downloaded_bytes, 3 + 4 + 4);
    }

    #[test]
    fn handles_missing_folders() {
        let root = TempDir::new("missing");
        let mut config = Config::default_with_voice(&root.path().join("voice.onnx"));
        config.dictation_model = "base.en".to_string();
        let summary = summarize(
            &config,
            &voice_catalog(),
            &dictation_catalog(),
            &root.path().join("voices"),
            &root.path().join("models"),
        );
        assert_eq!(summary, StorageSummary::default());
    }
}
