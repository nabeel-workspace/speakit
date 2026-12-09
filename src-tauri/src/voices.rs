use crate::speech::piper::strip_windows_verbatim;
use serde::Serialize;
use serde_json::Value;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

/// A Piper voice that has both a model and its `.onnx.json` sidecar.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceInfo {
    pub path: String,
    pub file_name: String,
    pub name: String,
    pub language: String,
    pub quality: String,
}

/// Scan the configured voice folders for usable Piper voices.
///
/// The current voice's folder is included so a voice selected from another
/// folder still appears in the list. Duplicate paths are shown once.
pub fn collect_voices(dirs: &[PathBuf], current: &Path) -> Vec<VoiceInfo> {
    let mut candidates: Vec<PathBuf> = dirs.to_vec();
    if let Some(parent) = current.parent() {
        candidates.push(parent.to_path_buf());
    }

    let mut seen = HashSet::new();
    let mut seen_names = HashSet::new();
    let mut voices = Vec::new();

    for dir in candidates {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let path = strip_windows_verbatim(entry.path());
            if !is_onnx(&path) || !sidecar_path(&path).is_file() {
                continue;
            }

            let key = path.to_string_lossy().to_ascii_lowercase();
            if !seen.insert(key) {
                continue;
            }

            // The same voice file can live in more than one scanned folder
            // (for example after it is copied between AppData locations).
            // Show it once, keyed by its file name.
            let file_name_key = path
                .file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !file_name_key.is_empty() && !seen_names.insert(file_name_key) {
                continue;
            }

            voices.push(describe_voice(&path));
        }
    }

    voices.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.path.cmp(&b.path))
    });
    voices
}

/// Validate a voice selected in the settings window.
pub fn validate_voice_path(path: &Path) -> Result<(), String> {
    if !is_onnx(path) {
        return Err("Voice file must use the .onnx extension.".to_string());
    }
    if !path.is_file() {
        return Err(format!("Voice file not found: {}", path.display()));
    }
    if !sidecar_path(path).is_file() {
        return Err(format!(
            "Voice sidecar not found: {}",
            sidecar_path(path).display()
        ));
    }
    Ok(())
}

/// Path to the JSON metadata Piper expects next to `<voice>.onnx`.
pub fn sidecar_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".json");
    PathBuf::from(name)
}

fn is_onnx(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
}

fn describe_voice(path: &Path) -> VoiceInfo {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = path
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();

    let sidecar = fs::read_to_string(sidecar_path(path))
        .ok()
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok());

    let sidecar_quality = sidecar.as_ref().and_then(|value| {
        value
            .get("audio")
            .and_then(|audio| audio.get("quality"))
            .and_then(|quality| quality.as_str())
            .map(str::to_string)
    });

    let sidecar_language_code = sidecar.as_ref().and_then(|value| {
        value
            .get("language")
            .and_then(|language| language.get("code"))
            .and_then(|code| code.as_str())
            .map(str::to_string)
    });

    let parts: Vec<&str> = stem.split('-').collect();
    let filename_language_code = parts.first().copied().filter(|part| is_language_code(part));
    let language_code = filename_language_code.map(str::to_string).or_else(|| {
        sidecar_language_code
            .as_deref()
            .filter(|code| is_language_code(code))
            .map(str::to_string)
    });

    if let Some(language_code) = language_code {
        let name_token = if filename_language_code.is_some() {
            parts.get(1).copied().unwrap_or(stem.as_str())
        } else {
            parts.first().copied().unwrap_or(stem.as_str())
        };
        let language = language_label(&language_code);
        let quality = sidecar_quality.clone().unwrap_or_else(|| {
            if filename_language_code.is_some() {
                parts.get(2).copied().unwrap_or("").to_string()
            } else {
                String::new()
            }
        });
        let name = if quality.is_empty() {
            format!("{} ({language})", title_case(name_token))
        } else {
            format!("{} ({language}, {quality})", title_case(name_token))
        };
        VoiceInfo {
            path: path.display().to_string(),
            file_name,
            name,
            language,
            quality,
        }
    } else {
        VoiceInfo {
            path: path.display().to_string(),
            file_name,
            name: stem.replace('-', " "),
            language: String::new(),
            quality: sidecar_quality.unwrap_or_default(),
        }
    }
}

fn is_language_code(code: &str) -> bool {
    let mut parts = code.split('_');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(language), Some(region), None) => {
            language.len() == 2
                && language.chars().all(|c| c.is_ascii_lowercase())
                && region.len() == 2
                && region.chars().all(|c| c.is_ascii_uppercase())
        }
        _ => false,
    }
}

fn language_label(code: &str) -> String {
    match code {
        "en_US" => "US English".to_string(),
        "en_GB" => "British English".to_string(),
        "en_AU" => "Australian English".to_string(),
        "en_CA" => "Canadian English".to_string(),
        "en" => "English".to_string(),
        _ => code.replace('_', " "),
    }
}

fn title_case(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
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
                .expect("clock")
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "speakit-voices-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn voice(&self, name: &str, sidecar: Option<&str>) -> PathBuf {
            let model = self.0.join(name);
            fs::write(&model, b"model").expect("write model");
            if let Some(content) = sidecar {
                fs::write(sidecar_path(&model), content).expect("write sidecar");
            }
            model
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn names_piper_voice_from_filename_and_sidecar() {
        let dir = TempDir::new("name");
        let model = dir.voice(
            "en_US-amy-medium.onnx",
            Some(r#"{"audio":{"quality":"high"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].name, "Amy (US English, high)");
        assert_eq!(voices[0].language, "US English");
        assert_eq!(voices[0].quality, "high");
        assert_eq!(voices[0].file_name, "en_US-amy-medium.onnx");
    }

    #[test]
    fn skips_models_without_sidecar_and_non_onnx_files() {
        let dir = TempDir::new("skip");
        dir.voice("en_US-amy-medium.onnx", None);
        dir.voice("en_GB-alba-medium.json", Some("{}"));
        let valid = dir.voice("en_GB-alba-medium.onnx", Some("{}"));

        let voices = collect_voices(&[dir.path().to_path_buf()], &valid);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].name, "Alba (British English, medium)");
    }

    #[test]
    fn dedupes_a_folder_listed_twice() {
        let dir = TempDir::new("dedupe");
        let voice = dir.voice("en_US-amy-medium.onnx", Some("{}"));

        let voices = collect_voices(
            &[dir.path().to_path_buf(), dir.path().to_path_buf()],
            &voice,
        );
        assert_eq!(voices.len(), 1);
    }

    #[test]
    fn validates_model_and_sidecar() {
        let dir = TempDir::new("validate");
        let valid = dir.voice("en_US-amy-medium.onnx", Some("{}"));
        let missing_sidecar = dir.voice("en_GB-alba-medium.onnx", None);

        validate_voice_path(&valid).expect("valid voice");
        assert!(validate_voice_path(&missing_sidecar).is_err());
        assert!(validate_voice_path(&dir.path().join("notes.txt")).is_err());
    }

    #[test]
    fn unknown_filename_falls_back_to_stem() {
        let dir = TempDir::new("fallback");
        let model = dir.voice("my-custom-voice.onnx", Some("{}"));

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].name, "my custom voice");
        assert!(voices[0].language.is_empty());
    }
}
