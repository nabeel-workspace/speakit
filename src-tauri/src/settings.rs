use crate::app::{register_dictation_hotkey, register_global_hotkey, SpeechRuntime};
use crate::catalog::{CatalogVoice, VoiceCatalog};
use crate::config::{self, Config, Theme};
use crate::dictation::catalog::{DictationCatalog, DictationModelView};
use crate::platform;
use crate::speech::LiveSettings;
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
}

impl SettingsView {
    fn from_config(
        config: &Config,
        config_path: &Path,
        voices: Vec<VoiceInfo>,
        catalog: Vec<CatalogVoice>,
        voices_dir: &Path,
        dictation_models: Vec<DictationModelView>,
        dictation_models_dir: &Path,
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
}

/// Validate every field before anything is persisted or re-registered.
pub fn validate_input(input: &SettingsInput) -> Result<ValidatedSettings, String> {
    let hotkey = input.hotkey.trim().to_string();
    if hotkey.is_empty() {
        return Err("Hotkey cannot be empty.".to_string());
    }
    if !config::is_valid_hotkey(&hotkey) {
        return Err("Hotkey is not valid. Use a combination like Ctrl+Alt+R.".to_string());
    }
    if !config::has_modifier(&hotkey) {
        return Err("Hotkey needs at least one modifier: Ctrl, Alt, Shift or Super.".to_string());
    }

    let dictation_hotkey = input.dictation_hotkey.trim().to_string();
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
            "Dictation hotkey needs at least one modifier: Ctrl, Alt, Shift or Super.".to_string(),
        );
    }
    let read_shortcut =
        Shortcut::from_str(&hotkey).map_err(|err| format!("Hotkey is not valid: {err}"))?;
    let dictation_shortcut = Shortcut::from_str(&dictation_hotkey)
        .map_err(|err| format!("Dictation hotkey is not valid: {err}"))?;
    if read_shortcut == dictation_shortcut {
        return Err("Read and dictation hotkeys must be different.".to_string());
    }

    let dictation_model = input.dictation_model.trim().to_string();
    if !crate::dictation::catalog::is_valid_model_id(&dictation_model) {
        return Err("Choose a dictation model from the list.".to_string());
    }

    if !input.speed.is_finite() || !(config::MIN_SPEED..=config::MAX_SPEED).contains(&input.speed) {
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

    let theme = Theme::parse(&input.theme)
        .ok_or_else(|| "Theme must be system, light or dark.".to_string())?;

    let voice_path = input.voice_model_path.trim();
    if voice_path.is_empty() {
        return Err("Choose a voice.".to_string());
    }
    let voice_path = PathBuf::from(voice_path);
    voices::validate_voice_path(&voice_path)?;

    Ok(ValidatedSettings {
        hotkey,
        speed: input.speed,
        volume: input.volume,
        max_chars: input.max_chars,
        beep: input.beep,
        theme,
        voice_model_path: voice_path.to_string_lossy().into_owned(),
        dictation_hotkey,
        dictation_model,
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
    SettingsView::from_config(
        config,
        &state.config_path,
        voices,
        catalog,
        &state.voices_dir,
        dictation_models,
        &state.models_dir,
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
    let mut engine_started = false;

    if !unchanged {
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
        if !unchanged {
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
    let validated = validate_input(&input)?;
    let Some(model_entry) = state.dictation_catalog.find(&validated.dictation_model) else {
        return Err("That dictation model is not available.".to_string());
    };
    let dictation_model = model_entry.id.clone();

    let mut config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;

    let old_shortcut = Shortcut::from_str(&config.hotkey)
        .map_err(|err| format!("Current hotkey is invalid: {err}"))?;
    let new_shortcut = Shortcut::from_str(&validated.hotkey)
        .map_err(|err| format!("Hotkey is not valid: {err}"))?;
    let hotkey_changed = old_shortcut != new_shortcut;

    let old_dictation_shortcut = Shortcut::from_str(&config.dictation_hotkey)
        .map_err(|err| format!("Current dictation hotkey is invalid: {err}"))?;
    let new_dictation_shortcut = Shortcut::from_str(&validated.dictation_hotkey)
        .map_err(|err| format!("Dictation hotkey is not valid: {err}"))?;
    let dictation_hotkey_changed = old_dictation_shortcut != new_dictation_shortcut;

    let old_voice = config.voice_model_path.clone();
    let voice_changed = !platform::same_path(
        Path::new(&old_voice),
        Path::new(&validated.voice_model_path),
    );

    // Register each new hotkey while its old one still works, so a conflict
    // leaves the app unchanged. Roll back any new registration on failure.
    if hotkey_changed {
        register_global_hotkey(&app, &validated.hotkey).map_err(|err| {
            format!(
                "Could not register {} ({err}). The previous hotkey is still active.",
                validated.hotkey
            )
        })?;
    }
    if dictation_hotkey_changed {
        if let Err(err) = register_dictation_hotkey(&app, &validated.dictation_hotkey) {
            if hotkey_changed {
                let _ = app.global_shortcut().unregister(new_shortcut);
            }
            return Err(format!(
                "Could not register {} ({err}). The previous dictation hotkey is still active.",
                validated.dictation_hotkey
            ));
        }
    }

    let mut voice_switched = false;
    let mut engine_started = false;
    if voice_changed {
        let voice_change_result =
            match request_voice_change(runtime.inner(), PathBuf::from(&validated.voice_model_path))
            {
                Ok(Some(rx)) => match wait_for_voice_result(rx, "Voice switch") {
                    Ok(()) => {
                        voice_switched = true;
                        Ok(())
                    }
                    Err(err) => Err(err),
                },
                Ok(None) => {
                    // No engine is running yet (common after a first-run download).
                    // Start it now so the chosen voice applies without a restart.
                    match crate::app::start_speech_runtime(
                        &app,
                        state.inner(),
                        PathBuf::from(&validated.voice_model_path),
                    ) {
                        Ok(()) => {
                            engine_started = true;
                            Ok(())
                        }
                        Err(err) => Err(err),
                    }
                }
                Err(err) => Err(err),
            };

        if let Err(err) = voice_change_result {
            if hotkey_changed {
                let _ = app.global_shortcut().unregister(new_shortcut);
            }
            if dictation_hotkey_changed {
                let _ = app.global_shortcut().unregister(new_dictation_shortcut);
            }
            return Err(err);
        }
    }

    let mut updated = config.clone();
    updated.hotkey = validated.hotkey;
    updated.speed = validated.speed;
    updated.volume = validated.volume;
    updated.max_chars = validated.max_chars;
    updated.beep = validated.beep;
    updated.theme = validated.theme;
    updated.voice_model_path = validated.voice_model_path;
    updated.dictation_hotkey = validated.dictation_hotkey;
    updated.dictation_model = dictation_model;

    if let Err(err) = config::save_to_path(&state.config_path, &updated) {
        // The old shortcuts were never unregistered, so dropping the new ones
        // is enough to leave the previous hotkeys working.
        if hotkey_changed {
            let _ = app.global_shortcut().unregister(new_shortcut);
        }
        if dictation_hotkey_changed {
            let _ = app.global_shortcut().unregister(new_dictation_shortcut);
        }
        if voice_switched {
            if let Ok(Some(rx)) = request_voice_change(runtime.inner(), PathBuf::from(&old_voice)) {
                if let Err(revert_err) = wait_for_voice_result(rx, "Restore previous voice") {
                    tracing::error!(error = %revert_err, "Failed to restore the previous voice");
                }
            }
        }
        if engine_started {
            // Restore the previous "no engine" state.
            if let Ok(mut guard) = runtime.lock() {
                drop(guard.take());
            }
        }
        return Err(format!("Could not save settings: {err}"));
    }

    if hotkey_changed {
        if let Err(err) = app.global_shortcut().unregister(old_shortcut) {
            tracing::warn!(error = %err, "Failed to unregister the previous hotkey");
        }
    }
    if dictation_hotkey_changed {
        if let Err(err) = app.global_shortcut().unregister(old_dictation_shortcut) {
            tracing::warn!(
                error = %err,
                "Failed to unregister the previous dictation hotkey"
            );
        }
    }

    *config = updated.clone();
    if let Ok(mut live) = state.live.lock() {
        *live = LiveSettings::new(
            updated.piper_length_scale(),
            updated.volume as f32,
            updated.max_chars,
            updated.beep,
        );
    } else {
        tracing::warn!("Live settings lock failed; changes apply after restart");
    }

    tracing::info!(
        hotkey = %updated.hotkey,
        speed = updated.speed,
        volume = updated.volume,
        max_chars = updated.max_chars,
        beep = updated.beep,
        theme = updated.theme.as_str(),
        voice = %updated.voice_model_path,
        dictation_hotkey = %updated.dictation_hotkey,
        dictation_model = %updated.dictation_model,
        "Settings saved"
    );

    Ok(collect_view(&state, &updated))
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
