use crate::voices;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use tauri_plugin_global_shortcut::Shortcut;

pub const DEFAULT_HOTKEY: &str = "Ctrl+Alt+R";
pub const DEFAULT_VOICE_FILENAME: &str = "en_US-amy-medium.onnx";
pub const DEFAULT_SPEED: f64 = 1.0;
pub const MIN_SPEED: f64 = 0.5;
pub const MAX_SPEED: f64 = 2.0;
pub const DEFAULT_VOLUME: f64 = 1.0;
pub const MIN_VOLUME: f64 = 0.0;
pub const MAX_VOLUME: f64 = 1.5;
pub const DEFAULT_MAX_CHARS: usize = 20_000;
pub const DEFAULT_BEEP: bool = true;
pub const DEFAULT_THEME: Theme = Theme::System;
pub const DEFAULT_DICTATION_HOTKEY: &str = "Ctrl+Alt+D";
pub const DEFAULT_DICTATION_MODEL: &str = "base.en";
pub const DEFAULT_AUTOSTART: bool = false;
pub const DEFAULT_HUD_ENABLED: bool = true;
pub const DEFAULT_HUD_POSITION: HudPosition = HudPosition::Top;
pub const DEFAULT_SENTENCE_PAUSE_MS: u64 = 0;
pub const MIN_SENTENCE_PAUSE_MS: u64 = 0;
pub const MAX_SENTENCE_PAUSE_MS: u64 = 500;
pub const DEFAULT_DICTATION_MODE: DictationMode = DictationMode::Hold;
pub const DEFAULT_DICTATION_MICROPHONE: &str = "";
pub const DEFAULT_DICTATION_SOUND_CUE: bool = true;
pub const DEFAULT_DICTATION_TRAILING_SPACE: bool = false;
pub const DEFAULT_DICTATION_OUTPUT: DictationOutput = DictationOutput::Paste;
pub const DEFAULT_USAGE_MODE: UsageMode = UsageMode::Both;

/// Window colour theme chosen in the Appearance view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    /// Follow the Windows app theme.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// The value stored in `config.json` and sent to the window.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    /// Parse a value from the window, rejecting anything else.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }
}

/// Where the floating indicator appears on the active monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HudPosition {
    #[default]
    Top,
    Cursor,
    Bottom,
}

impl HudPosition {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Cursor => "cursor",
            Self::Bottom => "bottom",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "top" => Some(Self::Top),
            "cursor" => Some(Self::Cursor),
            "bottom" => Some(Self::Bottom),
            _ => None,
        }
    }
}

/// How the dictation hotkey starts and stops recording.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationMode {
    #[default]
    Hold,
    Toggle,
}

impl DictationMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hold => "hold",
            Self::Toggle => "toggle",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "hold" => Some(Self::Hold),
            "toggle" => Some(Self::Toggle),
            _ => None,
        }
    }
}

/// What happens to a non-empty dictation transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DictationOutput {
    #[default]
    Paste,
    Clipboard,
}

impl DictationOutput {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Paste => "paste",
            Self::Clipboard => "clipboard",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "paste" => Some(Self::Paste),
            "clipboard" => Some(Self::Clipboard),
            _ => None,
        }
    }
}

/// Which SpeakIt features are turned on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsageMode {
    #[default]
    Both,
    Reading,
    Dictation,
}

impl UsageMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Reading => "reading",
            Self::Dictation => "dictation",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "both" => Some(Self::Both),
            "reading" => Some(Self::Reading),
            "dictation" => Some(Self::Dictation),
            _ => None,
        }
    }

    pub fn reading_enabled(self) -> bool {
        matches!(self, Self::Both | Self::Reading)
    }

    pub fn dictation_enabled(self) -> bool {
        matches!(self, Self::Both | Self::Dictation)
    }
}

/// Application configuration loaded from `%APPDATA%\SpeakIt\config.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Config {
    pub hotkey: String,
    pub voice_model_path: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
    pub beep: bool,
    pub theme: Theme,
    pub dictation_hotkey: String,
    pub dictation_model: String,
    pub autostart: bool,
    pub hud_enabled: bool,
    pub hud_position: HudPosition,
    pub sentence_pause_ms: u64,
    pub dictation_mode: DictationMode,
    pub dictation_microphone: String,
    pub dictation_sound_cue: bool,
    pub dictation_trailing_space: bool,
    pub dictation_output: DictationOutput,
    pub usage_mode: UsageMode,
}

/// Result of loading and validating `config.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigLoadOutcome {
    pub config: Config,
    pub warnings: Vec<String>,
    pub created_default_file: bool,
}

impl Config {
    /// Build a default configuration pointing to `default_voice_path`.
    pub fn default_with_voice(default_voice_path: &Path) -> Self {
        Self {
            hotkey: DEFAULT_HOTKEY.to_string(),
            voice_model_path: default_voice_path.to_string_lossy().into_owned(),
            speed: DEFAULT_SPEED,
            volume: DEFAULT_VOLUME,
            max_chars: DEFAULT_MAX_CHARS,
            beep: DEFAULT_BEEP,
            theme: DEFAULT_THEME,
            dictation_hotkey: DEFAULT_DICTATION_HOTKEY.to_string(),
            dictation_model: DEFAULT_DICTATION_MODEL.to_string(),
            autostart: DEFAULT_AUTOSTART,
            hud_enabled: DEFAULT_HUD_ENABLED,
            hud_position: DEFAULT_HUD_POSITION,
            sentence_pause_ms: DEFAULT_SENTENCE_PAUSE_MS,
            dictation_mode: DEFAULT_DICTATION_MODE,
            dictation_microphone: DEFAULT_DICTATION_MICROPHONE.to_string(),
            dictation_sound_cue: DEFAULT_DICTATION_SOUND_CUE,
            dictation_trailing_space: DEFAULT_DICTATION_TRAILING_SPACE,
            dictation_output: DEFAULT_DICTATION_OUTPUT,
            usage_mode: DEFAULT_USAGE_MODE,
        }
    }

    /// Convert user-facing speed (0.5..=2.0, higher is faster) to Piper's `length_scale`.
    pub fn piper_length_scale(&self) -> f32 {
        (1.0 / self.speed) as f32
    }
}

/// Return true if `hotkey` parses cleanly as a global shortcut.
pub fn is_valid_hotkey(hotkey: &str) -> bool {
    let trimmed = hotkey.trim();
    !trimmed.is_empty() && Shortcut::from_str(trimmed).is_ok()
}

/// A global hotkey without Ctrl/Alt/Shift/Super would fire on every key press.
pub fn has_modifier(hotkey: &str) -> bool {
    hotkey.split('+').any(|token| {
        matches!(
            token.trim().to_ascii_lowercase().as_str(),
            "ctrl"
                | "control"
                | "alt"
                | "option"
                | "shift"
                | "super"
                | "cmd"
                | "command"
                | "cmdorctrl"
                | "cmdorcontrol"
                | "commandorcontrol"
                | "commandorctrl"
        )
    })
}

/// A dictation hotkey needs a modifier and must not match the read hotkey.
fn is_valid_dictation_hotkey(hotkey: &str, read_hotkey: &str) -> bool {
    let trimmed = hotkey.trim();
    if !is_valid_hotkey(trimmed) || !has_modifier(trimmed) {
        return false;
    }
    let Ok(dictation) = Shortcut::from_str(trimmed) else {
        return false;
    };
    match Shortcut::from_str(read_hotkey.trim()) {
        Ok(read) => read != dictation,
        Err(_) => true,
    }
}

/// Resolve the base `%APPDATA%\SpeakIt` directory, falling back to `LOCALAPPDATA` or temp.
pub fn resolve_app_dir(
    appdata: Option<&std::ffi::OsStr>,
    local_appdata: Option<&std::ffi::OsStr>,
) -> PathBuf {
    let base = appdata
        .or(local_appdata)
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("SpeakIt")
}

/// Load `config_path` or create it with defaults if missing, validating every field.
pub fn load_or_create(
    config_path: &Path,
    default_voice_path: &Path,
) -> Result<ConfigLoadOutcome, String> {
    let defaults = Config::default_with_voice(default_voice_path);

    if !config_path.exists() {
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent).map_err(|err| {
                format!(
                    "Failed to create config directory {}: {err}",
                    parent.display()
                )
            })?;
        }
        let json = serde_json::to_string_pretty(&defaults)
            .map_err(|err| format!("Failed to serialize default config: {err}"))?;
        fs::write(config_path, json).map_err(|err| {
            format!(
                "Failed to write default config {}: {err}",
                config_path.display()
            )
        })?;

        let mut warnings = Vec::new();
        if let Err(reason) = voices::validate_voice_path(default_voice_path) {
            let msg = format!("Default voice is not usable: {reason}");
            tracing::warn!("{msg}");
            warnings.push(msg);
        }

        return Ok(ConfigLoadOutcome {
            config: defaults,
            warnings,
            created_default_file: true,
        });
    }

    let raw = fs::read_to_string(config_path)
        .map_err(|err| format!("Failed to read config {}: {err}", config_path.display()))?;

    let parsed: Value = match serde_json::from_str(&raw) {
        Ok(val) => val,
        Err(err) => {
            let msg = format!("Invalid config.json ({err}); using defaults");
            tracing::warn!("{msg}");
            return Ok(ConfigLoadOutcome {
                config: defaults,
                warnings: vec![msg],
                created_default_file: false,
            });
        }
    };

    let Some(map) = parsed.as_object() else {
        let msg = "config.json root must be a JSON object; using defaults".to_string();
        tracing::warn!("{msg}");
        return Ok(ConfigLoadOutcome {
            config: defaults,
            warnings: vec![msg],
            created_default_file: false,
        });
    };

    let mut config = defaults;
    let mut warnings = Vec::new();

    if let Some(val) = map.get("hotkey") {
        match val.as_str() {
            Some(s) if is_valid_hotkey(s) => {
                config.hotkey = s.trim().to_string();
            }
            _ => {
                let msg =
                    format!("Invalid 'hotkey' in config.json; using default '{DEFAULT_HOTKEY}'");
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("voice_model_path") {
        match val.as_str() {
            Some(s)
                if !s.trim().is_empty()
                    && voices::validate_voice_path(Path::new(s.trim())).is_ok() =>
            {
                config.voice_model_path = s.trim().to_string();
            }
            _ => {
                let msg = format!(
                    "Invalid or missing 'voice_model_path' in config.json; using default '{}'",
                    default_voice_path.display()
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    } else if let Err(reason) = voices::validate_voice_path(default_voice_path) {
        let msg = format!("Default voice is not usable: {reason}");
        tracing::warn!("{msg}");
        warnings.push(msg);
    }

    if let Some(val) = map.get("speed") {
        match val.as_f64() {
            Some(v) if v.is_finite() && (MIN_SPEED..=MAX_SPEED).contains(&v) => {
                config.speed = v;
            }
            _ => {
                let msg = format!(
                    "Invalid 'speed' in config.json (allowed {MIN_SPEED}..={MAX_SPEED}); using default {DEFAULT_SPEED}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("volume") {
        match val.as_f64() {
            Some(v) if v.is_finite() && (MIN_VOLUME..=MAX_VOLUME).contains(&v) => {
                config.volume = v;
            }
            _ => {
                let msg = format!(
                    "Invalid 'volume' in config.json (allowed {MIN_VOLUME}..={MAX_VOLUME}); using default {DEFAULT_VOLUME}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("max_chars") {
        let valid_u64 = val
            .as_u64()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|&n| n >= 1);
        if let Some(n) = valid_u64 {
            config.max_chars = n;
        } else {
            let msg = format!(
                "Invalid 'max_chars' in config.json (must be >= 1); using default {DEFAULT_MAX_CHARS}"
            );
            tracing::warn!("{msg}");
            warnings.push(msg);
        }
    }

    if let Some(val) = map.get("beep") {
        match val.as_bool() {
            Some(v) => config.beep = v,
            None => {
                let msg = format!(
                    "Invalid 'beep' in config.json (must be true or false); using default {DEFAULT_BEEP}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("theme") {
        match serde_json::from_value::<Theme>(val.clone()) {
            Ok(theme) => config.theme = theme,
            Err(_) => {
                let msg = "Invalid 'theme' in config.json (must be \"system\", \"light\" or \"dark\"); using default \"system\"".to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    // Missing dictation fields keep their defaults silently so old config
    // files need no migration.
    if let Some(val) = map.get("dictation_hotkey") {
        match val.as_str() {
            Some(s) if is_valid_dictation_hotkey(s, &config.hotkey) => {
                config.dictation_hotkey = s.trim().to_string();
            }
            _ => {
                let msg = format!(
                    "Invalid 'dictation_hotkey' in config.json; using default '{DEFAULT_DICTATION_HOTKEY}'"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_model") {
        match val.as_str() {
            Some(s) if crate::dictation::catalog::is_valid_model_id(s.trim()) => {
                config.dictation_model = s.trim().to_string();
            }
            _ => {
                let msg = format!(
                    "Invalid 'dictation_model' in config.json; using default '{DEFAULT_DICTATION_MODEL}'"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    // Deferred Settings fields (issue #42): missing values use defaults silently.
    if let Some(val) = map.get("autostart") {
        match val.as_bool() {
            Some(v) => config.autostart = v,
            None => {
                let msg = format!(
                    "Invalid 'autostart' in config.json (must be true or false); using default {DEFAULT_AUTOSTART}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("hud_enabled") {
        match val.as_bool() {
            Some(v) => config.hud_enabled = v,
            None => {
                let msg = format!(
                    "Invalid 'hud_enabled' in config.json (must be true or false); using default {DEFAULT_HUD_ENABLED}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("hud_position") {
        match serde_json::from_value::<HudPosition>(val.clone()) {
            Ok(position) => config.hud_position = position,
            Err(_) => {
                let msg = "Invalid 'hud_position' in config.json (must be \"top\", \"cursor\" or \"bottom\"); using default \"top\"".to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("sentence_pause_ms") {
        match val.as_u64() {
            Some(v) if (MIN_SENTENCE_PAUSE_MS..=MAX_SENTENCE_PAUSE_MS).contains(&v) => {
                config.sentence_pause_ms = v;
            }
            _ => {
                let msg = format!(
                    "Invalid 'sentence_pause_ms' in config.json (allowed {MIN_SENTENCE_PAUSE_MS}..={MAX_SENTENCE_PAUSE_MS}); using default {DEFAULT_SENTENCE_PAUSE_MS}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_mode") {
        match serde_json::from_value::<DictationMode>(val.clone()) {
            Ok(mode) => config.dictation_mode = mode,
            Err(_) => {
                let msg = "Invalid 'dictation_mode' in config.json (must be \"hold\" or \"toggle\"); using default \"hold\"".to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_microphone") {
        match val.as_str() {
            Some(s) if s.chars().count() <= 512 && !s.chars().any(char::is_control) => {
                config.dictation_microphone = s.trim().to_string()
            }
            _ => {
                let msg = "Invalid 'dictation_microphone' in config.json; using default device"
                    .to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_sound_cue") {
        match val.as_bool() {
            Some(v) => config.dictation_sound_cue = v,
            None => {
                let msg = format!(
                    "Invalid 'dictation_sound_cue' in config.json (must be true or false); using default {DEFAULT_DICTATION_SOUND_CUE}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_trailing_space") {
        match val.as_bool() {
            Some(v) => config.dictation_trailing_space = v,
            None => {
                let msg = format!(
                    "Invalid 'dictation_trailing_space' in config.json (must be true or false); using default {DEFAULT_DICTATION_TRAILING_SPACE}"
                );
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    if let Some(val) = map.get("dictation_output") {
        match serde_json::from_value::<DictationOutput>(val.clone()) {
            Ok(output) => config.dictation_output = output,
            Err(_) => {
                let msg = "Invalid 'dictation_output' in config.json (must be \"paste\" or \"clipboard\"); using default \"paste\"".to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    // Missing usage_mode keeps both features on silently so old configs need no migration.
    if let Some(val) = map.get("usage_mode") {
        match serde_json::from_value::<UsageMode>(val.clone()) {
            Ok(mode) => config.usage_mode = mode,
            Err(_) => {
                let msg = "Invalid 'usage_mode' in config.json (must be \"both\", \"reading\" or \"dictation\"); using default \"both\"".to_string();
                tracing::warn!("{msg}");
                warnings.push(msg);
            }
        }
    }

    Ok(ConfigLoadOutcome {
        config,
        warnings,
        created_default_file: false,
    })
}

/// Write `config` to `config_path` atomically (temp file + rename).
pub fn save_to_path(config_path: &Path, config: &Config) -> Result<(), String> {
    if let Some(parent) = config_path.parent() {
        fs::create_dir_all(parent).map_err(|err| {
            format!(
                "Failed to create config directory {}: {err}",
                parent.display()
            )
        })?;
    }

    let json = serde_json::to_string_pretty(config)
        .map_err(|err| format!("Failed to serialize config: {err}"))?;
    let temp_path = config_path.with_extension("json.tmp");

    fs::write(&temp_path, json)
        .map_err(|err| format!("Failed to write {}: {err}", temp_path.display()))?;

    fs::rename(&temp_path, config_path).map_err(|err| {
        let _ = fs::remove_file(&temp_path);
        format!("Failed to replace config {}: {err}", config_path.display())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempDirGuard {
        path: PathBuf,
    }

    impl TempDirGuard {
        fn new(name: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let path = std::env::temp_dir().join(format!("speakit_test_{name}_{nanos}"));
            fs::create_dir_all(&path).expect("create temp test dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn create_dummy_voice(&self, file_name: &str) -> PathBuf {
            let voice_path = self.path.join(file_name);
            fs::write(&voice_path, b"onnx-dummy").expect("write dummy voice");
            fs::write(voices::sidecar_path(&voice_path), b"{}").expect("write dummy sidecar");
            voice_path
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    #[test]
    fn missing_file_creates_default_config() {
        let dir = TempDirGuard::new("missing_file");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("SpeakIt").join("config.json");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.created_default_file);
        assert!(outcome.warnings.is_empty());
        assert!(config_path.is_file());
        assert_eq!(outcome.config, Config::default_with_voice(&default_voice));
    }

    #[test]
    fn valid_custom_config_preserves_values() {
        let dir = TempDirGuard::new("valid_custom");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let custom_voice = dir.create_dummy_voice("en_GB-cori-high.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Shift+S",
            "voice_model_path": custom_voice.to_string_lossy(),
            "speed": 1.5,
            "volume": 0.8,
            "max_chars": 5000,
            "beep": false,
            "theme": "dark"
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(!outcome.created_default_file);
        assert!(outcome.warnings.is_empty());
        assert_eq!(outcome.config.hotkey, "Ctrl+Shift+S");
        assert_eq!(
            outcome.config.voice_model_path,
            custom_voice.to_string_lossy()
        );
        assert_eq!(outcome.config.speed, 1.5);
        assert_eq!(outcome.config.volume, 0.8);
        assert_eq!(outcome.config.max_chars, 5000);
        assert!(!outcome.config.beep);
        assert_eq!(outcome.config.theme, Theme::Dark);
        assert_eq!(outcome.config.dictation_hotkey, DEFAULT_DICTATION_HOTKEY);
        assert_eq!(outcome.config.dictation_model, DEFAULT_DICTATION_MODEL);
    }

    #[test]
    fn dictation_fields_load_and_invalid_values_fall_back() {
        let dir = TempDirGuard::new("dictation_fields");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000,
            "dictation_hotkey": "Ctrl+Shift+Space",
            "dictation_model": "tiny.en"
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
        assert_eq!(outcome.config.dictation_hotkey, "Ctrl+Shift+Space");
        assert_eq!(outcome.config.dictation_model, "tiny.en");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "dictation_hotkey": "NotAKey+???",
            "dictation_model": "../escape"
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 2);
        assert_eq!(outcome.config.dictation_hotkey, DEFAULT_DICTATION_HOTKEY);
        assert_eq!(outcome.config.dictation_model, DEFAULT_DICTATION_MODEL);
    }

    #[test]
    fn deferred_settings_load_validate_and_default_silently_when_missing() {
        let dir = TempDirGuard::new("deferred_settings");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
        assert!(!outcome.config.autostart);
        assert!(outcome.config.hud_enabled);
        assert_eq!(outcome.config.hud_position, HudPosition::Top);
        assert_eq!(outcome.config.sentence_pause_ms, 0);
        assert_eq!(outcome.config.dictation_mode, DictationMode::Hold);
        assert_eq!(outcome.config.dictation_microphone, "");
        assert!(outcome.config.dictation_sound_cue);
        assert!(!outcome.config.dictation_trailing_space);
        assert_eq!(outcome.config.dictation_output, DictationOutput::Paste);

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000,
            "autostart": true,
            "hud_enabled": false,
            "hud_position": "cursor",
            "sentence_pause_ms": 350,
            "dictation_mode": "toggle",
            "dictation_microphone": "  USB Mic  ",
            "dictation_sound_cue": false,
            "dictation_trailing_space": true,
            "dictation_output": "clipboard"
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
        assert!(outcome.config.autostart);
        assert!(!outcome.config.hud_enabled);
        assert_eq!(outcome.config.hud_position, HudPosition::Cursor);
        assert_eq!(outcome.config.sentence_pause_ms, 350);
        assert_eq!(outcome.config.dictation_mode, DictationMode::Toggle);
        assert_eq!(outcome.config.dictation_microphone, "USB Mic");
        assert!(!outcome.config.dictation_sound_cue);
        assert!(outcome.config.dictation_trailing_space);
        assert_eq!(outcome.config.dictation_output, DictationOutput::Clipboard);

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000,
            "autostart": "yes",
            "hud_enabled": 1,
            "hud_position": "middle",
            "sentence_pause_ms": 501,
            "dictation_mode": "press",
            "dictation_microphone": 42,
            "dictation_sound_cue": "on",
            "dictation_trailing_space": 0,
            "dictation_output": "both"
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 9);
        assert_eq!(outcome.config, Config::default_with_voice(&default_voice));
    }

    #[test]
    fn deferred_enums_round_trip_and_reject_unknown_values() {
        for (raw, expected) in [
            ("top", HudPosition::Top),
            (" Cursor ", HudPosition::Cursor),
            ("bottom", HudPosition::Bottom),
        ] {
            assert_eq!(HudPosition::parse(raw), Some(expected));
            assert_eq!(expected.as_str(), raw.trim().to_ascii_lowercase());
        }
        assert_eq!(HudPosition::parse("middle"), None);
        assert_eq!(
            serde_json::to_string(&HudPosition::Bottom).expect("serialize"),
            "\"bottom\""
        );

        for (raw, expected) in [
            ("hold", DictationMode::Hold),
            ("Toggle", DictationMode::Toggle),
        ] {
            assert_eq!(DictationMode::parse(raw), Some(expected));
        }
        assert_eq!(DictationMode::parse("press"), None);

        for (raw, expected) in [
            ("paste", DictationOutput::Paste),
            ("Clipboard", DictationOutput::Clipboard),
        ] {
            assert_eq!(DictationOutput::parse(raw), Some(expected));
        }
        assert_eq!(DictationOutput::parse("both"), None);
    }

    #[test]
    fn usage_mode_defaults_to_both_and_validates_present_values() {
        let dir = TempDirGuard::new("usage_mode");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        // Missing field defaults to both without a warning.
        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
        assert_eq!(outcome.config.usage_mode, UsageMode::Both);

        for (raw, expected) in [
            ("both", UsageMode::Both),
            ("reading", UsageMode::Reading),
            ("dictation", UsageMode::Dictation),
        ] {
            let mut json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
            });
            json["usage_mode"] = serde_json::json!(raw);
            fs::write(&config_path, json.to_string()).expect("write config");
            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert!(outcome.warnings.is_empty(), "raw: {raw}");
            assert_eq!(outcome.config.usage_mode, expected, "raw: {raw}");
        }

        for bad in [serde_json::json!("speech"), serde_json::json!(1)] {
            let mut json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
            });
            json["usage_mode"] = bad;
            fs::write(&config_path, json.to_string()).expect("write config");
            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert_eq!(outcome.warnings.len(), 1);
            assert_eq!(outcome.config.usage_mode, UsageMode::Both);
        }

        for (raw, expected) in [
            ("both", Some(UsageMode::Both)),
            (" reading ", Some(UsageMode::Reading)),
            ("Dictation", Some(UsageMode::Dictation)),
            ("off", None),
        ] {
            assert_eq!(UsageMode::parse(raw), expected);
        }
        assert!(UsageMode::Both.reading_enabled());
        assert!(UsageMode::Both.dictation_enabled());
        assert!(UsageMode::Reading.reading_enabled());
        assert!(!UsageMode::Reading.dictation_enabled());
        assert!(!UsageMode::Dictation.reading_enabled());
        assert!(UsageMode::Dictation.dictation_enabled());
    }

    #[test]
    fn dictation_hotkey_requires_a_modifier_and_must_differ_from_hotkey() {
        let dir = TempDirGuard::new("dictation_hotkey_rules");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        for (hotkey, dictation_hotkey) in [
            ("Ctrl+Alt+R", "F8"),
            ("Ctrl+Alt+R", "D"),
            ("Ctrl+Alt+R", "Ctrl+Alt+R"),
            ("Ctrl+Alt+R", "Alt+Ctrl+R"),
        ] {
            let json = serde_json::json!({
                "hotkey": hotkey,
                "voice_model_path": default_voice.to_string_lossy(),
                "dictation_hotkey": dictation_hotkey,
            });
            fs::write(&config_path, json.to_string()).expect("write config");
            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert_eq!(
                outcome.warnings.len(),
                1,
                "'{dictation_hotkey}' should warn once"
            );
            assert_eq!(outcome.config.dictation_hotkey, DEFAULT_DICTATION_HOTKEY);
        }

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "dictation_hotkey": "Ctrl+Shift+Space",
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
        assert_eq!(outcome.config.dictation_hotkey, "Ctrl+Shift+Space");
    }

    #[test]
    fn invalid_hotkey_falls_back_to_default_only() {
        let dir = TempDirGuard::new("invalid_hotkey");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "NotAValidKey+???",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.25,
            "volume": 1.1,
            "max_chars": 12000
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(outcome.config.hotkey, DEFAULT_HOTKEY);
        assert_eq!(outcome.config.speed, 1.25);
        assert_eq!(outcome.config.volume, 1.1);
        assert_eq!(outcome.config.max_chars, 12000);
    }

    #[test]
    fn speed_out_of_range_and_wrong_type_use_default_only() {
        let dir = TempDirGuard::new("speed_range");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        for bad_speed in [
            serde_json::json!(0.49),
            serde_json::json!(2.01),
            serde_json::json!("fast"),
        ] {
            let json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
                "speed": bad_speed,
                "volume": 0.9,
                "max_chars": 1000
            });
            fs::write(&config_path, json.to_string()).expect("write config");

            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert_eq!(outcome.warnings.len(), 1);
            assert_eq!(outcome.config.speed, DEFAULT_SPEED);
            assert_eq!(outcome.config.volume, 0.9);
            assert_eq!(outcome.config.max_chars, 1000);
        }

        for edge_speed in [0.5, 2.0] {
            let json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
                "speed": edge_speed,
                "volume": 1.0,
                "max_chars": 20000
            });
            fs::write(&config_path, json.to_string()).expect("write config");

            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert!(outcome.warnings.is_empty());
            assert_eq!(outcome.config.speed, edge_speed);
        }
    }

    #[test]
    fn volume_out_of_range_uses_default_only() {
        let dir = TempDirGuard::new("volume_range");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        for bad_vol in [-0.01, 1.51] {
            let json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
                "speed": 1.2,
                "volume": bad_vol,
                "max_chars": 20000
            });
            fs::write(&config_path, json.to_string()).expect("write config");

            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert_eq!(outcome.warnings.len(), 1);
            assert_eq!(outcome.config.volume, DEFAULT_VOLUME);
            assert_eq!(outcome.config.speed, 1.2);
        }

        for edge_vol in [0.0, 1.5] {
            let json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
                "speed": 1.0,
                "volume": edge_vol,
                "max_chars": 20000
            });
            fs::write(&config_path, json.to_string()).expect("write config");

            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert!(outcome.warnings.is_empty());
            assert_eq!(outcome.config.volume, edge_vol);
        }
    }

    #[test]
    fn missing_voice_file_falls_back_to_default_with_warning() {
        let dir = TempDirGuard::new("missing_voice");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let missing_voice = dir.path().join("does_not_exist.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": missing_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(
            outcome.config.voice_model_path,
            default_voice.to_string_lossy()
        );
    }

    #[test]
    fn voice_without_sidecar_falls_back_to_default_with_warning() {
        let dir = TempDirGuard::new("missing_sidecar");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let no_sidecar = dir.path().join("en_GB-alba-medium.onnx");
        fs::write(&no_sidecar, b"model-only").expect("write model without sidecar");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": no_sidecar.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(
            outcome.config.voice_model_path,
            default_voice.to_string_lossy()
        );
    }

    #[test]
    fn unknown_extra_fields_are_ignored() {
        let dir = TempDirGuard::new("unknown_fields");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000,
            "unknown_flag": true,
            "extra_number": 42
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert!(outcome.warnings.is_empty());
    }

    #[test]
    fn invalid_max_chars_and_malformed_json_use_defaults() {
        let dir = TempDirGuard::new("max_chars_and_json");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 0
        });
        fs::write(&config_path, json.to_string()).expect("write config");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(outcome.config.max_chars, DEFAULT_MAX_CHARS);

        fs::write(&config_path, "{ not valid json").expect("write broken json");
        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(outcome.config, Config::default_with_voice(&default_voice));
    }

    #[test]
    fn invalid_beep_uses_default_only() {
        let dir = TempDirGuard::new("invalid_beep");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let json = serde_json::json!({
            "hotkey": "Ctrl+Alt+R",
            "voice_model_path": default_voice.to_string_lossy(),
            "speed": 1.0,
            "volume": 1.0,
            "max_chars": 20000,
            "beep": "yes"
        });
        fs::write(&config_path, json.to_string()).expect("write config");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.warnings.len(), 1);
        assert_eq!(outcome.config.beep, DEFAULT_BEEP);
        assert_eq!(outcome.config.max_chars, 20000);
    }

    #[test]
    fn invalid_theme_uses_default_only() {
        let dir = TempDirGuard::new("invalid_theme");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        for bad_theme in [serde_json::json!("sepia"), serde_json::json!(1)] {
            let json = serde_json::json!({
                "hotkey": "Ctrl+Alt+R",
                "voice_model_path": default_voice.to_string_lossy(),
                "speed": 1.2,
                "volume": 1.0,
                "max_chars": 20000,
                "theme": bad_theme
            });
            fs::write(&config_path, json.to_string()).expect("write config");

            let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
            assert_eq!(outcome.warnings.len(), 1);
            assert_eq!(outcome.config.theme, DEFAULT_THEME);
            assert_eq!(outcome.config.speed, 1.2);
        }
    }

    #[test]
    fn theme_round_trips_as_lowercase_text() {
        assert_eq!(Theme::parse("System"), Some(Theme::System));
        assert_eq!(Theme::parse(" dark "), Some(Theme::Dark));
        assert_eq!(Theme::parse("sepia"), None);
        assert_eq!(DEFAULT_THEME.as_str(), "system");
        assert_eq!(
            serde_json::to_string(&Theme::Light).expect("serialize"),
            "\"light\""
        );
    }

    #[test]
    fn piper_length_scale_maps_speed_inversely() {
        let dir = TempDirGuard::new("length_scale");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let mut cfg = Config::default_with_voice(&default_voice);
        assert!((cfg.piper_length_scale() - 1.0).abs() < 1e-6);

        cfg.speed = 2.0;
        assert!((cfg.piper_length_scale() - 0.5).abs() < 1e-6);

        cfg.speed = 0.5;
        assert!((cfg.piper_length_scale() - 2.0).abs() < 1e-6);
    }

    #[test]
    fn save_to_path_creates_missing_parent_and_round_trips() {
        let dir = TempDirGuard::new("save_round_trip");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir
            .path()
            .join("nested")
            .join("SpeakIt")
            .join("config.json");

        let mut cfg = Config::default_with_voice(&default_voice);
        cfg.hotkey = "Ctrl+Shift+S".to_string();
        cfg.speed = 1.25;
        cfg.volume = 0.8;
        cfg.max_chars = 5000;

        save_to_path(&config_path, &cfg).expect("save_to_path");
        assert!(config_path.is_file());
        assert!(!config_path.with_extension("json.tmp").exists());

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.config, cfg);
        assert!(outcome.warnings.is_empty());
        assert!(!outcome.created_default_file);
    }

    #[test]
    fn save_to_path_replaces_existing_file() {
        let dir = TempDirGuard::new("save_replace");
        let default_voice = dir.create_dummy_voice("en_US-amy-medium.onnx");
        let config_path = dir.path().join("config.json");

        let mut cfg = Config::default_with_voice(&default_voice);
        save_to_path(&config_path, &cfg).expect("first save");

        cfg.speed = 1.75;
        cfg.max_chars = 1234;
        save_to_path(&config_path, &cfg).expect("second save");

        let outcome = load_or_create(&config_path, &default_voice).expect("load_or_create");
        assert_eq!(outcome.config, cfg);
    }
}
