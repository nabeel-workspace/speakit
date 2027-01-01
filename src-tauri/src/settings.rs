use crate::app::{register_dictation_hotkey, register_global_hotkey, SpeechRuntime};
use crate::catalog::{CatalogVoice, VoiceCatalog};
use crate::config::{self, Config, DictationMode, DictationOutput, HudPosition, Theme, UsageMode};
use crate::dictation::capture::available_microphone_names;
use crate::dictation::catalog::{DictationCatalog, DictationModelView};
use crate::download;
use crate::platform;
use crate::speech::LiveSettings;
use crate::storage::{self, StorageSummary};
use crate::voices::{self, VoiceInfo};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

const SETTINGS_WINDOW_LABEL: &str = "settings";
const VOICE_REQUEST_TIMEOUT: Duration = Duration::from_secs(90);

/// Project links the About view may open.
///
/// Keep these exact strings in sync with `dist/index.html`; `open_link`
/// refuses anything that is not here or in the shipped catalog.
const PROJECT_LINKS: [&str; 5] = [
    "https://github.com/nabeel-workspace/speakit",
    "https://github.com/nabeel-workspace/speakit/issues/new/choose",
    "https://github.com/nabeel-workspace/speakit/blob/main/LICENSE",
    "https://github.com/nabeel-workspace/speakit/blob/main/THIRD_PARTY_NOTICES.md",
    "https://github.com/nabeel-workspace/speakit/blob/main/SECURITY.md",
];

/// Shared, mutable application settings used by the window and the speech worker.
pub struct AppSettings {
    pub config: Mutex<Config>,
    pub config_path: PathBuf,
    pub live: Arc<Mutex<LiveSettings>>,
    pub voice_dirs: Vec<PathBuf>,
    pub voices_dir: PathBuf,
    pub catalog: VoiceCatalog,
    pub models_dir: PathBuf,
    pub dictation_catalog: DictationCatalog,
    pub python_exe: PathBuf,
    pub python_path: Option<PathBuf>,
    pub default_voice_path: PathBuf,
}

/// Values shown in the settings window.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub version: String,
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
    pub beep: bool,
    pub theme: String,
    pub voice_model_path: String,
    pub voices: Vec<VoiceInfo>,
    pub catalog: Vec<CatalogVoice>,
    pub voices_dir: String,
    pub config_path: String,
    pub dictation_hotkey: String,
    pub dictation_model: String,
    pub dictation_models: Vec<DictationModelView>,
    pub dictation_models_dir: String,
    pub autostart: bool,
    pub hud_enabled: bool,
    pub hud_position: String,
    pub sentence_pause_ms: u64,
    pub dictation_mode: String,
    pub dictation_microphone: String,
    pub dictation_sound_cue: bool,
    pub dictation_trailing_space: bool,
    pub dictation_output: String,
    pub usage_mode: String,
    pub microphones: Vec<String>,
    pub downloaded_bytes: u64,
    pub unused_bytes: u64,
    pub unused_files: usize,
}

impl SettingsView {
    #[allow(clippy::too_many_arguments)]
    fn from_config(
        config: &Config,
        config_path: &Path,
        voices: Vec<VoiceInfo>,
        catalog: Vec<CatalogVoice>,
        voices_dir: &Path,
        dictation_models: Vec<DictationModelView>,
        dictation_models_dir: &Path,
        microphones: Vec<String>,
        storage: StorageSummary,
    ) -> Self {
        Self {
            version: env!("CARGO_PKG_VERSION").to_string(),
            hotkey: config.hotkey.clone(),
            speed: config.speed,
            volume: config.volume,
            max_chars: config.max_chars,
            beep: config.beep,
            theme: config.theme.as_str().to_string(),
            voice_model_path: config.voice_model_path.clone(),
            voices,
            catalog,
            voices_dir: voices_dir.display().to_string(),
            config_path: config_path.display().to_string(),
            dictation_hotkey: config.dictation_hotkey.clone(),
            dictation_model: config.dictation_model.clone(),
            dictation_models,
            dictation_models_dir: dictation_models_dir.display().to_string(),
            autostart: config.autostart,
            hud_enabled: config.hud_enabled,
            hud_position: config.hud_position.as_str().to_string(),
            sentence_pause_ms: config.sentence_pause_ms,
            dictation_mode: config.dictation_mode.as_str().to_string(),
            dictation_microphone: config.dictation_microphone.clone(),
            dictation_sound_cue: config.dictation_sound_cue,
            dictation_trailing_space: config.dictation_trailing_space,
            dictation_output: config.dictation_output.as_str().to_string(),
            usage_mode: config.usage_mode.as_str().to_string(),
            microphones,
            downloaded_bytes: storage.downloaded_bytes,
            unused_bytes: storage.unused_bytes,
            unused_files: storage.unused_files,
        }
    }
}

/// Voice list returned by the Refresh button.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceList {
    pub voices: Vec<VoiceInfo>,
    pub voices_dir: String,
}

/// Values posted by the settings window.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
    pub beep: bool,
    pub theme: String,
    pub voice_model_path: String,
    pub dictation_hotkey: String,
    pub dictation_model: String,
    pub autostart: bool,
    pub hud_enabled: bool,
    pub hud_position: String,
    pub sentence_pause_ms: u64,
    pub dictation_mode: String,
    pub dictation_microphone: String,
    pub dictation_sound_cue: bool,
    pub dictation_trailing_space: bool,
    pub dictation_output: String,
    pub usage_mode: String,
}

/// Settings that passed validation, with trimmed hotkeys.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedSettings {
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
    pub beep: bool,
    pub theme: Theme,
    pub voice_model_path: String,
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

/// Validate every active field before anything is persisted or re-registered.
///
/// Fields belonging to a disabled usage mode are kept out of validation and
/// are not written on Save, so a Dictation only config needs no voice and a
/// Reading only config needs no dictation model.
pub fn validate_input(input: &SettingsInput) -> Result<ValidatedSettings, String> {
    let usage_mode = UsageMode::parse(&input.usage_mode)
        .ok_or_else(|| "Usage mode must be both, reading or dictation.".to_string())?;
    let reading_enabled = usage_mode.reading_enabled();
    let dictation_enabled = usage_mode.dictation_enabled();

    let hotkey = input.hotkey.trim().to_string();
    if reading_enabled {
        if hotkey.is_empty() {
            return Err("Hotkey cannot be empty.".to_string());
        }
        if !config::is_valid_hotkey(&hotkey) {
            return Err("Hotkey is not valid. Use a combination like Ctrl+Alt+R.".to_string());
        }
        if !config::has_modifier(&hotkey) {
            return Err(
                "Hotkey needs at least one modifier: Ctrl, Alt, Shift or Super.".to_string(),
            );
        }
    }

    let dictation_hotkey = input.dictation_hotkey.trim().to_string();
    if dictation_enabled {
        if dictation_hotkey.is_empty() {
            return Err("Dictation hotkey cannot be empty.".to_string());
        }
        if !config::is_valid_hotkey(&dictation_hotkey) {
            return Err(
                "Dictation hotkey is not valid. Use a combination like Ctrl+Alt+D.".to_string(),
            );
        }
        if !config::has_modifier(&dictation_hotkey) {
            return Err(
                "Dictation hotkey needs at least one modifier: Ctrl, Alt, Shift or Super."
                    .to_string(),
            );
        }
    }
    if reading_enabled && dictation_enabled {
        let read_shortcut =
            Shortcut::from_str(&hotkey).map_err(|err| format!("Hotkey is not valid: {err}"))?;
        let dictation_shortcut = Shortcut::from_str(&dictation_hotkey)
            .map_err(|err| format!("Dictation hotkey is not valid: {err}"))?;
        if read_shortcut == dictation_shortcut {
            return Err("Read and dictation hotkeys must be different.".to_string());
        }
    }

    let dictation_model = input.dictation_model.trim().to_string();
    if dictation_enabled && !crate::dictation::catalog::is_valid_model_id(&dictation_model) {
        return Err("Choose a dictation model from the list.".to_string());
    }

    let (speed, volume, max_chars, sentence_pause_ms, voice_model_path) = if reading_enabled {
        if !input.speed.is_finite()
            || !(config::MIN_SPEED..=config::MAX_SPEED).contains(&input.speed)
        {
            return Err(format!(
                "Speed must be between {} and {}.",
                config::MIN_SPEED,
                config::MAX_SPEED
            ));
        }
        if !input.volume.is_finite()
            || !(config::MIN_VOLUME..=config::MAX_VOLUME).contains(&input.volume)
        {
            return Err(format!(
                "Volume must be between {} and {}.",
                config::MIN_VOLUME,
                config::MAX_VOLUME
            ));
        }
        if input.max_chars < 1 {
            return Err("Max characters must be at least 1.".to_string());
        }
        if input.sentence_pause_ms > config::MAX_SENTENCE_PAUSE_MS {
            return Err(format!(
                "Pause between sentences must be between {} and {} ms.",
                config::MIN_SENTENCE_PAUSE_MS,
                config::MAX_SENTENCE_PAUSE_MS
            ));
        }
        let voice_path = input.voice_model_path.trim();
        if voice_path.is_empty() {
            return Err("Choose a voice.".to_string());
        }
        let voice_path = PathBuf::from(voice_path);
        voices::validate_voice_path(&voice_path)?;
        (
            input.speed,
            input.volume,
            input.max_chars,
            input.sentence_pause_ms,
            voice_path.to_string_lossy().into_owned(),
        )
    } else {
        (
            config::DEFAULT_SPEED,
            config::DEFAULT_VOLUME,
            config::DEFAULT_MAX_CHARS,
            config::DEFAULT_SENTENCE_PAUSE_MS,
            String::new(),
        )
    };

    let theme = Theme::parse(&input.theme)
        .ok_or_else(|| "Theme must be system, light or dark.".to_string())?;

    let hud_position = HudPosition::parse(&input.hud_position)
        .ok_or_else(|| "Floating indicator position must be top, cursor or bottom.".to_string())?;

    let (dictation_mode, dictation_output, dictation_microphone) = if dictation_enabled {
        let dictation_mode = DictationMode::parse(&input.dictation_mode)
            .ok_or_else(|| "Dictation mode must be hold or toggle.".to_string())?;
        let dictation_output = DictationOutput::parse(&input.dictation_output)
            .ok_or_else(|| "Dictation output must be paste or clipboard.".to_string())?;
        let dictation_microphone = input.dictation_microphone.trim().to_string();
        if dictation_microphone.chars().count() > 512
            || dictation_microphone.chars().any(char::is_control)
        {
            return Err("Microphone name is not valid.".to_string());
        }
        (dictation_mode, dictation_output, dictation_microphone)
    } else {
        (
            config::DEFAULT_DICTATION_MODE,
            config::DEFAULT_DICTATION_OUTPUT,
            String::new(),
        )
    };

    Ok(ValidatedSettings {
        hotkey,
        speed,
        volume,
        max_chars,
        beep: input.beep,
        theme,
        voice_model_path,
        dictation_hotkey,
        dictation_model,
        autostart: input.autostart,
        hud_enabled: input.hud_enabled,
        hud_position,
        sentence_pause_ms,
        dictation_mode,
        dictation_microphone,
        dictation_sound_cue: input.dictation_sound_cue,
        dictation_trailing_space: input.dictation_trailing_space,
        dictation_output,
        usage_mode,
    })
}

/// Show the settings window, creating the webview only on first use.
pub fn open_window(app: &AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        window
            .show()
            .map_err(|err| format!("Failed to show settings: {err}"))?;
        window
            .set_focus()
            .map_err(|err| format!("Failed to focus settings: {err}"))?;
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(
        app,
        SETTINGS_WINDOW_LABEL,
        WebviewUrl::App("index.html".into()),
    )
    .title("SpeakIt Settings")
    .inner_size(960.0, 540.0)
    .min_inner_size(760.0, 480.0)
    .resizable(true)
    .center()
    .build()
    .map_err(|err| format!("Failed to open settings: {err}"))?;

    let hide_target = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            if let Err(err) = hide_target.emit("settings-hidden", ()) {
                tracing::warn!(error = %err, "Failed to notify settings window");
            }
            if let Err(err) = hide_target.hide() {
                tracing::warn!(error = %err, "Failed to hide settings window");
            }
        }
    });

    window
        .set_focus()
        .map_err(|err| format!("Failed to focus settings: {err}"))?;
    Ok(())
}

fn collect_view(state: &AppSettings, config: &Config) -> SettingsView {
    let voices = voices::collect_voices(&state.voice_dirs, Path::new(&config.voice_model_path));
    let catalog = state.catalog.views(&state.voices_dir);
    let dictation_models = state.dictation_catalog.views(&state.models_dir);
    let storage = storage::summarize(
        config,
        &state.catalog,
        &state.dictation_catalog,
        &state.voices_dir,
        &state.models_dir,
    );
    SettingsView::from_config(
        config,
        &state.config_path,
        voices,
        catalog,
        &state.voices_dir,
        dictation_models,
        &state.models_dir,
        available_microphone_names(),
        storage,
    )
}

/// Return the current settings to the window.
#[tauri::command]
pub fn get_settings(state: State<'_, AppSettings>) -> Result<SettingsView, String> {
    let config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    Ok(collect_view(&state, &config))
}

/// Rescan the voice folders without changing any settings.
#[tauri::command]
pub fn list_voices(state: State<'_, AppSettings>) -> Result<VoiceList, String> {
    let config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    Ok(VoiceList {
        voices: voices::collect_voices(&state.voice_dirs, Path::new(&config.voice_model_path)),
        voices_dir: state.voices_dir.display().to_string(),
    })
}

/// Speak a short sample with `path` without changing the saved voice.
///
/// Uses the running speech runtime when there is one. Otherwise it starts a
/// temporary engine so a preview still works after a fresh install.
#[tauri::command]
pub async fn preview_voice(
    state: State<'_, AppSettings>,
    runtime: State<'_, Mutex<Option<SpeechRuntime>>>,
    path: String,
) -> Result<(), String> {
    let path = PathBuf::from(path);
    voices::validate_voice_path(&path)?;
    match request_voice_preview(runtime.inner(), path.clone())? {
        Some(rx) => {
            tauri::async_runtime::spawn_blocking(move || wait_for_voice_result(rx, "Preview"))
                .await
                .map_err(|err| format!("Preview task failed: {err}"))?
        }
        None => {
            let python_exe = state.python_exe.clone();
            let python_path = state.python_path.clone();
            let live = Arc::clone(&state.live);
            tauri::async_runtime::spawn_blocking(move || {
                crate::app::preview_without_runtime(
                    &python_exe,
                    python_path.as_deref(),
                    &live,
                    &path,
                )
            })
            .await
            .map_err(|err| format!("Preview task failed: {err}"))?
        }
    }
}

/// Open a project or catalog link in the default browser.
///
/// Only the fixed About links and URLs that appear in the shipped catalog
/// are allowed, so the window cannot ask the app to open an arbitrary
/// address.
#[tauri::command]
pub fn open_link(state: State<'_, AppSettings>, url: String) -> Result<(), String> {
    if !is_allowed_link(&state.catalog, &state.dictation_catalog, &url) {
        return Err("That link is not part of SpeakIt.".to_string());
    }
    platform::open_url(&url)
}

fn is_allowed_link(catalog: &VoiceCatalog, dictation: &DictationCatalog, url: &str) -> bool {
    PROJECT_LINKS.contains(&url)
        || catalog
            .entries()
            .iter()
            .any(|entry| entry.homepage == url || entry.license_url.as_deref() == Some(url))
        || dictation
            .entries()
            .iter()
            .any(|entry| entry.homepage == url)
}

/// Make an installed voice the saved voice, without a restart.
///
/// Used after a catalog download and by the picker. The engine is started
/// first (or switched), and `config.json` is written only afterwards; if the
/// write fails the previous voice is put back.
#[tauri::command]
pub fn select_voice(
    app: AppHandle,
    state: State<'_, AppSettings>,
    runtime: State<'_, Mutex<Option<SpeechRuntime>>>,
    path: String,
) -> Result<SettingsView, String> {
    let voice_path = PathBuf::from(path.trim());
    voices::validate_voice_path(&voice_path)?;

    let mut config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    let old_voice = config.voice_model_path.clone();
    let unchanged = platform::same_path(Path::new(&old_voice), &voice_path);
    // Reading can be turned off in the usage mode; in that case the engine
    // stays off even if a voice file changes.
    let reading_enabled = config.usage_mode.reading_enabled();
    let mut engine_started = false;

    if !unchanged && reading_enabled {
        let engine_running = runtime
            .lock()
            .map(|guard| guard.is_some())
            .map_err(|_| "The voice engine is unavailable.".to_string())?;

        if engine_running {
            match request_voice_change(runtime.inner(), voice_path.clone())? {
                Some(rx) => wait_for_voice_result(rx, "Voice switch")?,
                None => tracing::warn!("Voice engine stopped before the switch"),
            }
        } else {
            crate::app::start_speech_runtime(&app, state.inner(), voice_path.clone())?;
            engine_started = true;
        }
    }

    let mut updated = config.clone();
    updated.voice_model_path = voice_path.to_string_lossy().into_owned();

    if let Err(err) = config::save_to_path(&state.config_path, &updated) {
        if !unchanged && reading_enabled {
            if engine_started {
                // The previous state was "no engine". Stopping the one we just
                // started restores it.
                if let Ok(mut guard) = runtime.lock() {
                    drop(guard.take());
                }
            } else if let Ok(Some(rx)) =
                request_voice_change(runtime.inner(), PathBuf::from(&old_voice))
            {
                if let Err(revert) = wait_for_voice_result(rx, "Restore previous voice") {
                    tracing::error!(error = %revert, "Failed to restore the previous voice");
                }
            }
        }
        return Err(format!("Could not save the voice choice: {err}"));
    }

    *config = updated.clone();
    tracing::info!(voice = %updated.voice_model_path, "Voice selected");
    Ok(collect_view(&state, &updated))
}

/// Validate, persist, and apply settings without restarting the app.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppSettings>,
    runtime: State<'_, Mutex<Option<SpeechRuntime>>>,
    input: SettingsInput,
) -> Result<SettingsView, String> {
    apply_settings(&app, state.inner(), runtime.inner(), input)
}

/// Restore every documented default while keeping installed voices and models.
///
/// The bundled default voice is selected when it is usable; otherwise the
/// current voice stays selected. The startup entry is removed by the same
/// save path.
#[tauri::command]
pub fn reset_settings(
    app: AppHandle,
    state: State<'_, AppSettings>,
    runtime: State<'_, Mutex<Option<SpeechRuntime>>>,
) -> Result<SettingsView, String> {
    let current_voice = {
        let config = state
            .config
            .lock()
            .map_err(|_| "Settings are unavailable.".to_string())?;
        config.voice_model_path.clone()
    };
    let voice_model_path = if voices::validate_voice_path(&state.default_voice_path).is_ok() {
        state.default_voice_path.clone()
    } else {
        PathBuf::from(current_voice)
    };
    let input = SettingsInput {
        hotkey: config::DEFAULT_HOTKEY.to_string(),
        speed: config::DEFAULT_SPEED,
        volume: config::DEFAULT_VOLUME,
        max_chars: config::DEFAULT_MAX_CHARS,
        beep: config::DEFAULT_BEEP,
        theme: config::DEFAULT_THEME.as_str().to_string(),
        voice_model_path: voice_model_path.to_string_lossy().into_owned(),
        dictation_hotkey: config::DEFAULT_DICTATION_HOTKEY.to_string(),
        dictation_model: config::DEFAULT_DICTATION_MODEL.to_string(),
        autostart: config::DEFAULT_AUTOSTART,
        hud_enabled: config::DEFAULT_HUD_ENABLED,
        hud_position: config::DEFAULT_HUD_POSITION.as_str().to_string(),
        sentence_pause_ms: config::DEFAULT_SENTENCE_PAUSE_MS,
        dictation_mode: config::DEFAULT_DICTATION_MODE.as_str().to_string(),
        dictation_microphone: config::DEFAULT_DICTATION_MICROPHONE.to_string(),
        dictation_sound_cue: config::DEFAULT_DICTATION_SOUND_CUE,
        dictation_trailing_space: config::DEFAULT_DICTATION_TRAILING_SPACE,
        dictation_output: config::DEFAULT_DICTATION_OUTPUT.as_str().to_string(),
        usage_mode: config::DEFAULT_USAGE_MODE.as_str().to_string(),
    };
    let view = apply_settings(&app, state.inner(), runtime.inner(), input)?;
    tracing::info!("Settings reset to defaults");
    Ok(view)
}

fn apply_settings(
    app: &AppHandle,
    state: &AppSettings,
    runtime: &Mutex<Option<SpeechRuntime>>,
    input: SettingsInput,
) -> Result<SettingsView, String> {
    let validated = validate_input(&input)?;
    let usage_mode = validated.usage_mode;
    let reading_enabled = usage_mode.reading_enabled();
    let dictation_enabled = usage_mode.dictation_enabled();
    let dictation_model = if dictation_enabled {
        match state.dictation_catalog.find(&validated.dictation_model) {
            Some(entry) => Some(entry.id.clone()),
            None => return Err("That dictation model is not available.".to_string()),
        }
    } else {
        None
    };

    let mut config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;

    let reading_was = config.usage_mode.reading_enabled();
    let dictation_was = config.usage_mode.dictation_enabled();

    let old_shortcut = Shortcut::from_str(&config.hotkey)
        .map_err(|err| format!("Current hotkey is invalid: {err}"))?;
    let old_dictation_shortcut = Shortcut::from_str(&config.dictation_hotkey)
        .map_err(|err| format!("Current dictation hotkey is invalid: {err}"))?;
    let old_hotkey = config.hotkey.clone();
    let old_dictation_hotkey = config.dictation_hotkey.clone();

    // Only active features validate and change their hotkeys. An inactive
    // feature keeps its saved shortcut and settings until re-enabled.
    let new_shortcut = if reading_enabled {
        Shortcut::from_str(&validated.hotkey)
            .map_err(|err| format!("Hotkey is not valid: {err}"))?
    } else {
        old_shortcut
    };
    let new_dictation_shortcut = if dictation_enabled {
        Shortcut::from_str(&validated.dictation_hotkey)
            .map_err(|err| format!("Dictation hotkey is not valid: {err}"))?
    } else {
        old_dictation_shortcut
    };
    let hotkey_changed = reading_enabled && old_shortcut != new_shortcut;
    let dictation_hotkey_changed =
        dictation_enabled && old_dictation_shortcut != new_dictation_shortcut;
    let read_register = reading_enabled && (!reading_was || hotkey_changed);
    let read_unregister_old = reading_was && (hotkey_changed || !reading_enabled);
    let dictation_register = dictation_enabled && (!dictation_was || dictation_hotkey_changed);
    let dictation_unregister_old =
        dictation_was && (dictation_hotkey_changed || !dictation_enabled);

    // A mode switch or a hotkey swap can reuse the shortcut that the other
    // feature is about to release. Release that old shortcut first; rollback
    // registers it again if anything later fails.
    let old_dictation_released =
        read_register && dictation_unregister_old && old_dictation_shortcut == new_shortcut;
    let old_read_released =
        dictation_register && read_unregister_old && old_shortcut == new_dictation_shortcut;

    let old_voice = config.voice_model_path.clone();
    let voice_changed = reading_enabled
        && !platform::same_path(
            Path::new(&old_voice),
            Path::new(&validated.voice_model_path),
        );

    let autostart_changed = validated.autostart != config.autostart;
    let autostart_exe = if autostart_changed {
        Some(
            std::env::current_exe()
                .map_err(|err| format!("Could not locate SpeakIt for autostart: {err}"))?,
        )
    } else {
        None
    };

    let mut pending = PendingChanges {
        read_registered: false,
        new_read_shortcut: new_shortcut,
        dictation_registered: false,
        new_dictation_shortcut,
        old_hotkey: &old_hotkey,
        old_dictation_hotkey: &old_dictation_hotkey,
        old_read_released: false,
        old_dictation_released: false,
        voice_switched: false,
        old_voice: &old_voice,
        engine_started: false,
        dictation_started: false,
    };

    if old_dictation_released {
        if let Err(err) = app.global_shortcut().unregister(old_dictation_shortcut) {
            pending.rollback(app, runtime);
            return Err(format!(
                "Could not switch hotkeys ({err}). The previous hotkeys are still active."
            ));
        }
        pending.old_dictation_released = true;
    }
    if old_read_released {
        if let Err(err) = app.global_shortcut().unregister(old_shortcut) {
            pending.rollback(app, runtime);
            return Err(format!(
                "Could not switch hotkeys ({err}). The previous hotkeys are still active."
            ));
        }
        pending.old_read_released = true;
    }

    // Register each needed hotkey while its old one still works, so a conflict
    // leaves the app unchanged. Roll back any new registration on failure.
    if read_register {
        if let Err(err) = register_global_hotkey(app, &validated.hotkey) {
            pending.rollback(app, runtime);
            return Err(format!(
                "Could not register {} ({err}). The previous hotkey is still active.",
                validated.hotkey
            ));
        }
        pending.read_registered = true;
    }
    if dictation_register {
        if let Err(err) = register_dictation_hotkey(app, &validated.dictation_hotkey) {
            pending.rollback(app, runtime);
            return Err(format!(
                "Could not register {} ({err}). The previous dictation hotkey is still active.",
                validated.dictation_hotkey
            ));
        }
        pending.dictation_registered = true;
    }

    if reading_enabled {
        if voice_changed {
            let voice_change_result =
                match request_voice_change(runtime, PathBuf::from(&validated.voice_model_path)) {
                    Ok(Some(rx)) => match wait_for_voice_result(rx, "Voice switch") {
                        Ok(()) => {
                            pending.voice_switched = true;
                            Ok(())
                        }
                        Err(err) => Err(err),
                    },
                    Ok(None) => {
                        // No engine is running yet (common after a first-run download
                        // or while Reading was turned off). Start it now so the chosen
                        // voice applies without a restart.
                        match crate::app::start_speech_runtime(
                            app,
                            state,
                            PathBuf::from(&validated.voice_model_path),
                        ) {
                            Ok(()) => {
                                pending.engine_started = true;
                                Ok(())
                            }
                            Err(err) => Err(err),
                        }
                    }
                    Err(err) => Err(err),
                };

            if let Err(err) = voice_change_result {
                pending.rollback(app, runtime);
                return Err(err);
            }
        } else if !reading_was {
            // Reading was disabled; start the engine for the saved voice.
            if let Err(err) = crate::app::start_speech_runtime(
                app,
                state,
                PathBuf::from(&validated.voice_model_path),
            ) {
                pending.rollback(app, runtime);
                return Err(err);
            }
            pending.engine_started = true;
        }
    }

    if dictation_enabled && !dictation_was {
        if let Err(err) = crate::app::start_dictation_runtime(app) {
            pending.rollback(app, runtime);
            return Err(err);
        }
        pending.dictation_started = true;
    }

    if let Some(exe) = autostart_exe.as_deref() {
        if let Err(err) = platform::set_autostart(validated.autostart, exe) {
            pending.rollback(app, runtime);
            return Err(err);
        }
    }

    let mut updated = config.clone();
    updated.usage_mode = usage_mode;
    updated.theme = validated.theme;
    updated.autostart = validated.autostart;
    updated.hud_enabled = validated.hud_enabled;
    updated.hud_position = validated.hud_position;
    if reading_enabled {
        updated.hotkey = validated.hotkey;
        updated.speed = validated.speed;
        updated.volume = validated.volume;
        updated.max_chars = validated.max_chars;
        updated.beep = validated.beep;
        updated.voice_model_path = validated.voice_model_path;
        updated.sentence_pause_ms = validated.sentence_pause_ms;
    }
    if dictation_enabled {
        updated.dictation_hotkey = validated.dictation_hotkey;
        if let Some(model) = dictation_model {
            updated.dictation_model = model;
        }
        updated.dictation_mode = validated.dictation_mode;
        updated.dictation_microphone = validated.dictation_microphone;
        updated.dictation_sound_cue = validated.dictation_sound_cue;
        updated.dictation_trailing_space = validated.dictation_trailing_space;
        updated.dictation_output = validated.dictation_output;
    }

    if let Err(err) = config::save_to_path(&state.config_path, &updated) {
        if let Some(exe) = autostart_exe.as_deref() {
            if let Err(revert) = platform::set_autostart(config.autostart, exe) {
                tracing::warn!(
                    error = %revert,
                    "Could not restore the previous Windows startup entry"
                );
            }
        }
        pending.rollback(app, runtime);
        return Err(format!("Could not save settings: {err}"));
    }

    if read_unregister_old && !old_read_released {
        if let Err(err) = app.global_shortcut().unregister(old_shortcut) {
            tracing::warn!(error = %err, "Failed to unregister the previous hotkey");
        }
    }
    if dictation_unregister_old && !old_dictation_released {
        if let Err(err) = app.global_shortcut().unregister(old_dictation_shortcut) {
            tracing::warn!(
                error = %err,
                "Failed to unregister the previous dictation hotkey"
            );
        }
    }
    *config = updated.clone();
    // Release the config lock before joining runtime workers, which read
    // settings while finishing a transcription or read.
    drop(config);
    if !reading_enabled {
        crate::app::stop_speech_runtime(app);
    }
    if !dictation_enabled {
        crate::app::stop_dictation_runtime(app);
    }
    if !updated.hud_enabled {
        if let Some(hud) = app.try_state::<Arc<crate::hud::Hud>>() {
            hud.hide_now();
        }
    }
    if let Ok(mut live) = state.live.lock() {
        *live = LiveSettings::new(
            updated.piper_length_scale(),
            updated.volume as f32,
            updated.max_chars,
            updated.beep,
            updated.sentence_pause_ms,
        );
    } else {
        tracing::warn!("Live settings lock failed; changes apply after restart");
    }

    tracing::info!(
        usage_mode = updated.usage_mode.as_str(),
        hotkey = %updated.hotkey,
        speed = updated.speed,
        volume = updated.volume,
        max_chars = updated.max_chars,
        beep = updated.beep,
        theme = updated.theme.as_str(),
        voice = %updated.voice_model_path,
        dictation_hotkey = %updated.dictation_hotkey,
        dictation_model = %updated.dictation_model,
        autostart = updated.autostart,
        hud_enabled = updated.hud_enabled,
        hud_position = updated.hud_position.as_str(),
        sentence_pause_ms = updated.sentence_pause_ms,
        dictation_mode = updated.dictation_mode.as_str(),
        dictation_output = updated.dictation_output.as_str(),
        "Settings saved"
    );

    Ok(collect_view(state, &updated))
}

/// New registrations, runtime starts and voice switches made before a save.
/// Rolling back leaves the previous mode, hotkeys and runtimes in place.
struct PendingChanges<'a> {
    read_registered: bool,
    new_read_shortcut: Shortcut,
    dictation_registered: bool,
    new_dictation_shortcut: Shortcut,
    old_hotkey: &'a str,
    old_dictation_hotkey: &'a str,
    old_read_released: bool,
    old_dictation_released: bool,
    voice_switched: bool,
    old_voice: &'a str,
    engine_started: bool,
    dictation_started: bool,
}

impl PendingChanges<'_> {
    fn rollback(self, app: &AppHandle, runtime: &Mutex<Option<SpeechRuntime>>) {
        if self.read_registered {
            let _ = app.global_shortcut().unregister(self.new_read_shortcut);
        }
        if self.dictation_registered {
            let _ = app
                .global_shortcut()
                .unregister(self.new_dictation_shortcut);
        }
        // The old shortcuts normally stay registered; only ones released for
        // reuse need to be put back into service.
        if self.old_read_released {
            if let Err(err) = register_global_hotkey(app, self.old_hotkey) {
                tracing::error!(error = %err, "Failed to restore the previous hotkey");
            }
        }
        if self.old_dictation_released {
            if let Err(err) = register_dictation_hotkey(app, self.old_dictation_hotkey) {
                tracing::error!(
                    error = %err,
                    "Failed to restore the previous dictation hotkey"
                );
            }
        }
        if self.voice_switched {
            if let Ok(Some(rx)) = request_voice_change(runtime, PathBuf::from(self.old_voice)) {
                if let Err(revert_err) = wait_for_voice_result(rx, "Restore previous voice") {
                    tracing::error!(error = %revert_err, "Failed to restore the previous voice");
                }
            }
        }
        if self.engine_started {
            crate::app::stop_speech_runtime(app);
        }
        if self.dictation_started {
            crate::app::stop_dictation_runtime(app);
        }
    }
}

/// Remove unused catalog voices/models and stale partial downloads.
///
/// Refuses while a download is running. The selected voice and dictation
/// model and hand-added files are never removed.
#[tauri::command]
pub fn remove_unused_files(
    app: AppHandle,
    state: State<'_, AppSettings>,
    keep_voice_path: Option<String>,
    keep_dictation_model: Option<String>,
) -> Result<SettingsView, String> {
    let downloads = app
        .try_state::<Arc<download::DownloadManager>>()
        .ok_or_else(|| "Download state is unavailable.".to_string())?;
    if downloads.is_active() {
        return Err("Cancel the running download before removing unused files.".to_string());
    }
    let config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    // Protect what the open window currently has selected, even when that
    // selection has not been saved yet, so cleanup never deletes a file the
    // user just picked.
    let mut protected = config.clone();
    if let Some(path) = keep_voice_path
        .as_deref()
        .map(str::trim)
        .filter(|path| !path.is_empty())
    {
        if voices::validate_voice_path(Path::new(path)).is_ok() {
            protected.voice_model_path = path.to_string();
        }
    }
    if let Some(model) = keep_dictation_model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
    {
        if state.dictation_catalog.find(model).is_some() {
            protected.dictation_model = model.to_string();
        }
    }
    let removed = storage::remove_unused(
        &protected,
        &state.catalog,
        &state.dictation_catalog,
        &state.voices_dir,
        &state.models_dir,
    )?;
    tracing::info!(
        files = removed.files,
        bytes = removed.bytes,
        "Removed unused downloaded files"
    );
    Ok(collect_view(&state, &protected))
}

fn request_voice_preview(
    runtime: &Mutex<Option<SpeechRuntime>>,
    path: PathBuf,
) -> Result<Option<Receiver<Result<(), String>>>, String> {
    let guard = runtime
        .lock()
        .map_err(|_| "Voice engine is unavailable.".to_string())?;
    match guard.as_ref() {
        Some(rt) => rt.begin_voice_preview(path).map(Some),
        None => Ok(None),
    }
}

fn request_voice_change(
    runtime: &Mutex<Option<SpeechRuntime>>,
    path: PathBuf,
) -> Result<Option<Receiver<Result<(), String>>>, String> {
    let guard = runtime
        .lock()
        .map_err(|_| "Voice engine is unavailable.".to_string())?;
    match guard.as_ref() {
        Some(rt) => rt.begin_voice_change(path).map(Some),
        None => Ok(None),
    }
}

fn wait_for_voice_result(rx: Receiver<Result<(), String>>, action: &str) -> Result<(), String> {
    rx.recv_timeout(VOICE_REQUEST_TIMEOUT)
        .map_err(|_| format!("{action} timed out. Check the voice file and try again."))?
        .map_err(|err| format!("{action} failed: {err}"))
}

/// Hide the settings window; the tray app keeps running.
#[tauri::command]
pub fn close_settings(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(SETTINGS_WINDOW_LABEL) {
        if let Err(err) = app.emit("settings-hidden", ()) {
            tracing::warn!(error = %err, "Failed to notify settings window");
        }
        window
            .hide()
            .map_err(|err| format!("Failed to hide settings: {err}"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn test_voice() -> &'static Path {
        static VOICE: OnceLock<PathBuf> = OnceLock::new();
        VOICE.get_or_init(|| {
            let dir =
                std::env::temp_dir().join(format!("speakit-settings-voice-{}", std::process::id()));
            std::fs::create_dir_all(&dir).expect("create voice dir");
            let model = dir.join("en_US-amy-medium.onnx");
            std::fs::write(&model, b"model").expect("write voice");
            std::fs::write(voices::sidecar_path(&model), b"{}").expect("write sidecar");
            model
        })
    }

    fn input(hotkey: &str, speed: f64, volume: f64, max_chars: usize) -> SettingsInput {
        SettingsInput {
            hotkey: hotkey.to_string(),
            speed,
            volume,
            max_chars,
            beep: true,
            theme: "system".to_string(),
            voice_model_path: test_voice().to_string_lossy().into_owned(),
            dictation_hotkey: "Ctrl+Alt+D".to_string(),
            dictation_model: "base.en".to_string(),
            autostart: false,
            hud_enabled: true,
            hud_position: "top".to_string(),
            sentence_pause_ms: 0,
            dictation_mode: "hold".to_string(),
            dictation_microphone: String::new(),
            dictation_sound_cue: true,
            dictation_trailing_space: false,
            dictation_output: "paste".to_string(),
            usage_mode: "both".to_string(),
        }
    }

    fn dictation_catalog() -> DictationCatalog {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(crate::dictation::catalog::CATALOG_FILE_NAME);
        DictationCatalog::load(&path)
            .expect("shipped dictation catalog loads")
            .0
    }

    #[test]
    fn accepts_defaults_and_trims_hotkey() {
        let validated =
            validate_input(&input("  Ctrl+Alt+R  ", 1.0, 1.0, 20_000)).expect("valid settings");
        assert_eq!(validated.hotkey, "Ctrl+Alt+R");
        assert_eq!(validated.dictation_hotkey, "Ctrl+Alt+D");
        assert_eq!(validated.dictation_model, "base.en");
        assert_eq!(validated.speed, 1.0);
        assert_eq!(validated.volume, 1.0);
        assert_eq!(validated.max_chars, 20_000);
        assert!(validated.beep);
        assert_eq!(validated.theme, Theme::System);
        assert_eq!(
            validated.voice_model_path,
            test_voice().display().to_string()
        );
        assert!(!validated.autostart);
        assert!(validated.hud_enabled);
        assert_eq!(validated.hud_position, HudPosition::Top);
        assert_eq!(validated.sentence_pause_ms, 0);
        assert_eq!(validated.dictation_mode, DictationMode::Hold);
        assert_eq!(validated.dictation_microphone, "");
        assert!(validated.dictation_sound_cue);
        assert!(!validated.dictation_trailing_space);
        assert_eq!(validated.dictation_output, DictationOutput::Paste);
        assert_eq!(validated.usage_mode, UsageMode::Both);
    }

    #[test]
    fn validates_active_fields_for_each_usage_mode() {
        let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);

        settings.usage_mode = " dictation ".to_string();
        settings.voice_model_path = String::new();
        settings.hotkey = "not a hotkey".to_string();
        settings.dictation_hotkey = "Ctrl+Alt+R".to_string();
        let validated = validate_input(&settings).expect("dictation only needs no voice");
        assert_eq!(validated.usage_mode, UsageMode::Dictation);

        settings.usage_mode = "reading".to_string();
        settings.voice_model_path = test_voice().display().to_string();
        settings.hotkey = "Ctrl+Alt+R".to_string();
        settings.dictation_hotkey = "not a hotkey".to_string();
        settings.dictation_model = "../escape".to_string();
        let validated = validate_input(&settings).expect("reading only ignores dictation fields");
        assert_eq!(validated.usage_mode, UsageMode::Reading);

        settings.usage_mode = "both".to_string();
        assert!(validate_input(&settings).is_err());
        settings.dictation_hotkey = "Ctrl+Alt+R".to_string();
        settings.dictation_model = "base.en".to_string();
        assert_eq!(
            validate_input(&settings),
            Err("Read and dictation hotkeys must be different.".to_string())
        );

        settings.usage_mode = "off".to_string();
        assert_eq!(
            validate_input(&settings),
            Err("Usage mode must be both, reading or dictation.".to_string())
        );

        settings.usage_mode = "reading".to_string();
        settings.voice_model_path = String::new();
        assert!(validate_input(&settings).is_err());
    }

    #[test]
    fn validates_deferred_settings_and_trims_microphone() {
        let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);
        settings.hud_position = " Cursor ".to_string();
        settings.sentence_pause_ms = 500;
        settings.dictation_mode = " Toggle ".to_string();
        settings.dictation_microphone = "  Microphone (USB)  ".to_string();
        settings.dictation_output = "Clipboard".to_string();
        settings.autostart = true;
        settings.hud_enabled = false;
        let validated = validate_input(&settings).expect("valid deferred settings");
        assert_eq!(validated.hud_position, HudPosition::Cursor);
        assert_eq!(validated.sentence_pause_ms, 500);
        assert_eq!(validated.dictation_mode, DictationMode::Toggle);
        assert_eq!(validated.dictation_microphone, "Microphone (USB)");
        assert_eq!(validated.dictation_output, DictationOutput::Clipboard);
        assert!(validated.autostart);
        assert!(!validated.hud_enabled);

        for raw in ["", "centre", "near-cursor"] {
            settings.hud_position = raw.to_string();
            assert!(validate_input(&settings).is_err(), "hud '{raw}'");
        }
        for raw in ["", "press", "once"] {
            settings.hud_position = "top".to_string();
            settings.dictation_mode = raw.to_string();
            assert!(validate_input(&settings).is_err(), "mode '{raw}'");
        }
        for raw in ["", "both", "paste-only"] {
            settings.dictation_mode = "hold".to_string();
            settings.dictation_output = raw.to_string();
            assert!(validate_input(&settings).is_err(), "output '{raw}'");
        }
        settings.dictation_output = "paste".to_string();
        settings.sentence_pause_ms = config::MAX_SENTENCE_PAUSE_MS + 1;
        assert_eq!(
            validate_input(&settings),
            Err("Pause between sentences must be between 0 and 500 ms.".to_string())
        );
        settings.sentence_pause_ms = 0;
        settings.dictation_microphone = "bad\nname".to_string();
        assert!(validate_input(&settings).is_err());
        settings.dictation_microphone = "x".repeat(513);
        assert!(validate_input(&settings).is_err());
    }

    #[test]
    fn validates_dictation_hotkey_and_model_choice() {
        let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);
        settings.dictation_hotkey = "  Ctrl+Shift+Space  ".to_string();
        settings.dictation_model = " tiny.en ".to_string();
        let validated = validate_input(&settings).expect("valid dictation settings");
        assert_eq!(validated.dictation_hotkey, "Ctrl+Shift+Space");
        assert_eq!(validated.dictation_model, "tiny.en");

        for hotkey in ["", "   ", "Ctrl+NotAKey", "D", "Alt"] {
            settings.dictation_hotkey = hotkey.to_string();
            assert!(
                validate_input(&settings).is_err(),
                "'{hotkey}' should be rejected as a dictation hotkey"
            );
        }

        settings.dictation_hotkey = "Ctrl+Alt+R".to_string();
        assert_eq!(
            validate_input(&settings),
            Err("Read and dictation hotkeys must be different.".to_string())
        );

        settings.dictation_hotkey = "Ctrl+Alt+D".to_string();
        for model in ["", "../base.en", "base en", ".hidden"] {
            settings.dictation_model = model.to_string();
            assert!(
                validate_input(&settings).is_err(),
                "'{model}' should be rejected as a dictation model"
            );
        }
    }

    #[test]
    fn accepts_each_theme_and_rejects_unknown_ones() {
        for (raw, expected) in [
            ("system", Theme::System),
            ("Light", Theme::Light),
            (" dark ", Theme::Dark),
        ] {
            let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);
            settings.theme = raw.to_string();
            assert_eq!(
                validate_input(&settings).expect("valid theme").theme,
                expected
            );
        }

        for raw in ["", "sepia", "auto"] {
            let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);
            settings.theme = raw.to_string();
            assert!(
                validate_input(&settings).is_err(),
                "'{raw}' should be rejected"
            );
        }
    }

    #[test]
    fn accepts_full_ranges() {
        for (speed, volume) in [(0.5, 0.0), (2.0, 1.5)] {
            let validated = validate_input(&input("Ctrl+Shift+S", speed, volume, 1))
                .expect("edge values are valid");
            assert_eq!(validated.speed, speed);
            assert_eq!(validated.volume, volume);
            assert_eq!(validated.max_chars, 1);
        }
    }

    #[test]
    fn rejects_invalid_and_bare_hotkeys() {
        for hotkey in ["", "   ", "Ctrl+NotAKey", "Ctrl+", "R", "Alt"] {
            assert!(
                validate_input(&input(hotkey, 1.0, 1.0, 100)).is_err(),
                "'{hotkey}' should be rejected"
            );
        }
    }

    #[test]
    fn accepts_cmdorctrl_alias() {
        validate_input(&input("CmdOrCtrl+Shift+A", 1.0, 1.0, 100)).expect("alias is valid");
    }

    #[test]
    fn rejects_out_of_range_speed_and_volume() {
        for speed in [0.49, 2.01, f64::NAN, f64::INFINITY] {
            assert!(
                validate_input(&input("Ctrl+Alt+R", speed, 1.0, 100)).is_err(),
                "speed {speed} should be rejected"
            );
        }

        for volume in [-0.01, 1.51, f64::NAN] {
            assert!(
                validate_input(&input("Ctrl+Alt+R", 1.0, volume, 100)).is_err(),
                "volume {volume} should be rejected"
            );
        }
    }

    #[test]
    fn rejects_zero_max_chars() {
        assert!(validate_input(&input("Ctrl+Alt+R", 1.0, 1.0, 0)).is_err());
    }

    #[test]
    fn rejects_empty_missing_or_incomplete_voice() {
        let mut settings = input("Ctrl+Alt+R", 1.0, 1.0, 100);

        settings.voice_model_path = String::new();
        assert!(validate_input(&settings).is_err());

        settings.voice_model_path = test_voice()
            .with_file_name("missing.onnx")
            .display()
            .to_string();
        assert!(validate_input(&settings).is_err());

        let no_sidecar = test_voice().with_file_name("no-sidecar.onnx");
        std::fs::write(&no_sidecar, b"model").expect("write model");
        settings.voice_model_path = no_sidecar.display().to_string();
        assert!(validate_input(&settings).is_err());
    }

    #[test]
    fn allows_only_project_and_catalog_links() {
        let catalog = VoiceCatalog::default();
        let dictation = dictation_catalog();

        for url in PROJECT_LINKS {
            assert!(
                is_allowed_link(&catalog, &dictation, url),
                "{url} should be allowed"
            );
        }
        for entry in dictation.entries() {
            assert!(
                is_allowed_link(&catalog, &dictation, &entry.homepage),
                "{} should be allowed",
                entry.homepage
            );
        }

        for url in [
            "https://example.com",
            "https://github.com/nabeel-workspace/speakit/issues",
            "https://github.com/nabeel-workspace/speakit/releases",
            "",
        ] {
            assert!(
                !is_allowed_link(&catalog, &dictation, url),
                "{url} should be rejected"
            );
        }
    }
}
