use crate::platform;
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
/// The current voice's folder is scanned first so a voice selected from another
/// folder still appears in the list. Duplicate paths and same-named files are
/// shown once, with the configured copy winning.
pub fn collect_voices(dirs: &[PathBuf], configured: &Path) -> Vec<VoiceInfo> {
    // Scan the configured voice's own folder first: when the same file name
    // exists in several folders, the copy the user actually selected wins.
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(parent) = configured.parent() {
        candidates.push(parent.to_path_buf());
    }
    candidates.extend(dirs.iter().cloned());

    let mut seen_dirs = HashSet::new();
    candidates.retain(|dir| {
        let key = platform::path_key(dir);
        seen_dirs.insert(key)
    });

    let mut seen_paths = HashSet::new();
    let mut seen_file_names = HashSet::new();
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

            let key = platform::path_key(&path);
            if !seen_paths.insert(key) {
                continue;
            }

            // The same voice file can live in more than one scanned folder
            // (for example after it is copied between AppData locations).
            // Show it once, keyed by its file name.
            let file_name_key = path
                .file_name()
                .map(|name| name.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            if !file_name_key.is_empty() && !seen_file_names.insert(file_name_key) {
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
    let filename_language = parts
        .first()
        .copied()
        .filter(|part| is_filename_language(part));

    if let Some(filename_language) = filename_language {
        let name_token = parts.get(1).copied().unwrap_or(stem.as_str());
        let quality = sidecar_quality
            .clone()
            .or_else(|| parts.get(2).map(|part| (*part).to_string()))
            .unwrap_or_default();
        return voice_info(path, file_name, name_token, filename_language, quality);
    }

    if let Some(sidecar_language) = sidecar_language_code
        .as_deref()
        .filter(|code| is_sidecar_language(code))
    {
        let (name_token, inferred_quality) = sidecar_name_parts(&stem, sidecar_language);
        let quality = sidecar_quality.or(inferred_quality).unwrap_or_default();
        return voice_info(path, file_name, &name_token, sidecar_language, quality);
    }

    VoiceInfo {
        path: path.display().to_string(),
        file_name,
        name: stem.replace('-', " "),
        language: String::new(),
        quality: sidecar_quality.unwrap_or_default(),
    }
}

fn voice_info(
    path: &Path,
    file_name: String,
    name_token: &str,
    language_code: &str,
    quality: String,
) -> VoiceInfo {
    let language = language_label(language_code);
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
}

/// Build a display name for a file whose language code comes from the sidecar.
///
/// The language token and voice-metadata tokens are removed: `fortune-en-multi`
/// becomes `Fortune` and `my-voice-en-high` becomes `My voice` with quality
/// `high`. Meaningful tokens after the language are kept, so
/// `my-voice-en-podcast` becomes `My voice podcast`. A custom name with no
/// language token keeps its whole stem, and an empty result falls back to it.
fn sidecar_name_parts(stem: &str, language_code: &str) -> (String, Option<String>) {
    let parts: Vec<&str> = stem.split('-').collect();
    let primary = language_code.split('_').next().unwrap_or(language_code);
    let language_index = parts.iter().position(|part| {
        part.eq_ignore_ascii_case(language_code) || part.eq_ignore_ascii_case(primary)
    });

    let mut inferred_quality = None;
    let mut kept: Vec<&str> = match language_index {
        Some(index) => {
            let mut kept = parts[..index].to_vec();
            for part in &parts[index + 1..] {
                if is_quality_token(part) {
                    inferred_quality.get_or_insert_with(|| (*part).to_string());
                } else if !is_variant_token(part) {
                    kept.push(part);
                }
            }
            kept
        }
        None => parts,
    };

    if kept.last().is_some_and(|part| is_quality_token(part)) {
        kept.pop();
    }

    let name = kept.join(" ");
    let name = if name.trim().is_empty() {
        stem.replace('-', " ")
    } else {
        name
    };
    (name, inferred_quality)
}

fn is_quality_token(token: &str) -> bool {
    ["x_low", "x-low", "low", "medium", "high"]
        .iter()
        .any(|quality| token.eq_ignore_ascii_case(quality))
}

fn is_variant_token(token: &str) -> bool {
    token.eq_ignore_ascii_case("multi")
}

/// Split a language code into its language and optional region.
fn language_parts(code: &str) -> Option<(&str, Option<&str>)> {
    let mut parts = code.split('_');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(language), None, None) if is_language(language) => Some((language, None)),
        (Some(language), Some(region), None) if is_language(language) && is_region(region) => {
            Some((language, Some(region)))
        }
        _ => None,
    }
}

/// Filenames only treat the full `xx_YY` form as a language prefix.
fn is_filename_language(code: &str) -> bool {
    matches!(language_parts(code), Some((_, Some(_))))
}

/// Sidecars may use either `xx_YY` or a bare `xx` code.
fn is_sidecar_language(code: &str) -> bool {
    language_parts(code).is_some()
}

fn is_language(part: &str) -> bool {
    part.len() == 2 && part.chars().all(|c| c.is_ascii_lowercase())
}

fn is_region(part: &str) -> bool {
    part.len() == 2 && part.chars().all(|c| c.is_ascii_uppercase())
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

    #[test]
    fn names_sidecar_language_voices_without_truncating_custom_stem() {
        let dir = TempDir::new("sidecar-name");
        let fortune = dir.voice(
            "fortune-en-multi.onnx",
            Some(r#"{"audio":{"quality":"medium"},"language":{"code":"en_US"}}"#),
        );
        dir.voice(
            "my-cool-voice.onnx",
            Some(r#"{"language":{"code":"en_US"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &fortune);
        assert_eq!(voices.len(), 2);

        let fortune_voice = voices
            .iter()
            .find(|voice| voice.file_name == "fortune-en-multi.onnx")
            .expect("fortune voice");
        assert_eq!(fortune_voice.name, "Fortune (US English, medium)");
        assert_eq!(fortune_voice.language, "US English");
        assert_eq!(fortune_voice.quality, "medium");

        let custom_voice = voices
            .iter()
            .find(|voice| voice.file_name == "my-cool-voice.onnx")
            .expect("custom voice");
        assert_eq!(custom_voice.name, "My cool voice (US English)");
        assert_eq!(custom_voice.quality, "");
    }

    #[test]
    fn keeps_meaningful_tokens_after_the_sidecar_language() {
        let dir = TempDir::new("suffix-name");
        let model = dir.voice(
            "my-voice-en-podcast.onnx",
            Some(r#"{"language":{"code":"en_US"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "My voice podcast (US English)");
    }

    #[test]
    fn drops_the_multi_variant_token_after_the_sidecar_language() {
        let dir = TempDir::new("multi-name");
        let model = dir.voice(
            "fortune-en-multi.onnx",
            Some(r#"{"audio":{"quality":"medium"},"language":{"code":"en_US"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "Fortune (US English, medium)");
        assert_eq!(voices[0].quality, "medium");
    }

    #[test]
    fn uses_quality_after_the_sidecar_language() {
        let dir = TempDir::new("quality-after-language");
        let model = dir.voice(
            "my-voice-en-high.onnx",
            Some(r#"{"language":{"code":"en_US"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "My voice (US English, high)");
        assert_eq!(voices[0].quality, "high");
    }

    #[test]
    fn does_not_strip_custom_names_with_a_two_letter_prefix() {
        let dir = TempDir::new("ai-name");
        let model = dir.voice("ai-voice.onnx", Some(r#"{"language":{"code":"en_US"}}"#));

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "Ai voice (US English)");
    }

    #[test]
    fn accepts_a_bare_language_code_from_the_sidecar() {
        let dir = TempDir::new("bare-code");
        let model = dir.voice("fortune.onnx", Some(r#"{"language":{"code":"en"}}"#));

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "Fortune (English)");
        assert_eq!(voices[0].language, "English");
    }

    #[test]
    fn drops_a_trailing_quality_token_from_a_sidecar_named_voice() {
        let dir = TempDir::new("trailing-quality");
        let model = dir.voice(
            "my-voice-high.onnx",
            Some(r#"{"language":{"code":"en_US"}}"#),
        );

        let voices = collect_voices(&[dir.path().to_path_buf()], &model);
        assert_eq!(voices[0].name, "My voice (US English)");
    }

    #[test]
    fn prefers_configured_voice_folder_for_duplicate_file_name() {
        let bundled = TempDir::new("duplicate-bundled");
        let configured = TempDir::new("duplicate-configured");
        bundled.voice(
            "en_US-amy-medium.onnx",
            Some(r#"{"audio":{"quality":"low"}}"#),
        );
        let configured_voice = configured.voice(
            "en_US-amy-medium.onnx",
            Some(r#"{"audio":{"quality":"high"}}"#),
        );

        let voices = collect_voices(
            &[
                bundled.path().to_path_buf(),
                configured.path().to_path_buf(),
            ],
            &configured_voice,
        );
        assert_eq!(voices.len(), 1);
        assert_eq!(voices[0].path, configured_voice.display().to_string());
        assert_eq!(voices[0].quality, "high");
    }
}
