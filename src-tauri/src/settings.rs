use crate::app::register_global_hotkey;
use crate::config::{self, Config};
use crate::speech::LiveSettings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut};

const SETTINGS_WINDOW_LABEL: &str = "settings";

/// Shared, mutable application settings used by the window and the speech worker.
pub struct AppSettings {
    pub config: Mutex<Config>,
    pub config_path: PathBuf,
    pub live: Arc<Mutex<LiveSettings>>,
}

/// Values shown in the settings window.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
    pub voice_model_path: String,
    pub config_path: String,
}

impl SettingsView {
    fn from_config(config: &Config, config_path: &Path) -> Self {
        Self {
            hotkey: config.hotkey.clone(),
            speed: config.speed,
            volume: config.volume,
            max_chars: config.max_chars,
            voice_model_path: config.voice_model_path.clone(),
            config_path: config_path.display().to_string(),
        }
    }
}

/// Values posted by the settings window.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsInput {
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
}

/// Settings that passed validation, with a trimmed hotkey.
#[derive(Debug, Clone, PartialEq)]
pub struct ValidatedSettings {
    pub hotkey: String,
    pub speed: f64,
    pub volume: f64,
    pub max_chars: usize,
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
    if !has_modifier(&hotkey) {
        return Err("Hotkey needs at least one modifier: Ctrl, Alt, Shift or Super.".to_string());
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

    Ok(ValidatedSettings {
        hotkey,
        speed: input.speed,
        volume: input.volume,
        max_chars: input.max_chars,
    })
}

/// A global hotkey without Ctrl/Alt/Shift/Super would fire on every key press.
fn has_modifier(hotkey: &str) -> bool {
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
    .inner_size(540.0, 680.0)
    .resizable(false)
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

/// Return the current settings to the window.
#[tauri::command]
pub fn get_settings(state: State<'_, AppSettings>) -> Result<SettingsView, String> {
    let config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;
    Ok(SettingsView::from_config(&config, &state.config_path))
}

/// Validate, persist, and apply settings without restarting the app.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, AppSettings>,
    input: SettingsInput,
) -> Result<SettingsView, String> {
    let validated = validate_input(&input)?;

    let mut config = state
        .config
        .lock()
        .map_err(|_| "Settings are unavailable.".to_string())?;

    let old_shortcut = Shortcut::from_str(&config.hotkey)
        .map_err(|err| format!("Current hotkey is invalid: {err}"))?;
    let new_shortcut = Shortcut::from_str(&validated.hotkey)
        .map_err(|err| format!("Hotkey is not valid: {err}"))?;
    let hotkey_changed = old_shortcut != new_shortcut;

    // Register the new hotkey while the old one still works, so a conflict
    // leaves the app unchanged.
    if hotkey_changed {
        register_global_hotkey(&app, &validated.hotkey).map_err(|err| {
            format!(
                "Could not register {} ({err}). The previous hotkey is still active.",
                validated.hotkey
            )
        })?;
    }

    let mut updated = config.clone();
    updated.hotkey = validated.hotkey;
    updated.speed = validated.speed;
    updated.volume = validated.volume;
    updated.max_chars = validated.max_chars;

    if let Err(err) = config::save_to_path(&state.config_path, &updated) {
        // The old shortcut was never unregistered, so dropping the new one is
        // enough to leave the previous hotkey working.
        if hotkey_changed {
            let _ = app.global_shortcut().unregister(new_shortcut);
        }
        return Err(format!("Could not save settings: {err}"));
    }

    if hotkey_changed {
        if let Err(err) = app.global_shortcut().unregister(old_shortcut) {
            tracing::warn!(error = %err, "Failed to unregister the previous hotkey");
        }
    }

    *config = updated.clone();
    if let Ok(mut live) = state.live.lock() {
        *live = LiveSettings::new(
            updated.piper_length_scale(),
            updated.volume as f32,
            updated.max_chars,
        );
    } else {
        tracing::warn!("Live settings lock failed; changes apply after restart");
    }

    tracing::info!(
        hotkey = %updated.hotkey,
        speed = updated.speed,
        volume = updated.volume,
        max_chars = updated.max_chars,
        "Settings saved"
    );

    Ok(SettingsView::from_config(&updated, &state.config_path))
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

    fn input(hotkey: &str, speed: f64, volume: f64, max_chars: usize) -> SettingsInput {
        SettingsInput {
            hotkey: hotkey.to_string(),
            speed,
            volume,
            max_chars,
        }
    }

    #[test]
    fn accepts_defaults_and_trims_hotkey() {
        let validated =
            validate_input(&input("  Ctrl+Alt+R  ", 1.0, 1.0, 20_000)).expect("valid settings");
        assert_eq!(validated.hotkey, "Ctrl+Alt+R");
        assert_eq!(validated.speed, 1.0);
        assert_eq!(validated.volume, 1.0);
        assert_eq!(validated.max_chars, 20_000);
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
}
