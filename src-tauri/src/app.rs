use crate::config;
use std::error::Error;
use std::path::PathBuf;
use tauri::{
    include_image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    Manager,
};
use tauri_plugin_notification::NotificationExt;

const TRAY_QUIT_ID: &str = "quit";

fn resolve_default_voice_path(app: &tauri::App, app_dir: &std::path::Path) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir
            .join("voices")
            .join(config::DEFAULT_VOICE_FILENAME);
        if bundled.is_file() {
            return bundled;
        }
    }
    app_dir.join("voices").join(config::DEFAULT_VOICE_FILENAME)
}

/// Build and run the tray-only Tauri application.
pub fn run() -> Result<(), Box<dyn Error>> {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {
            tracing::info!("Second instance detected; keeping existing instance active");
        }))
        .plugin(tauri_plugin_notification::init())
        .setup(|app| {
            let app_dir = config::resolve_app_dir(
                std::env::var_os("APPDATA").as_deref(),
                std::env::var_os("LOCALAPPDATA").as_deref(),
            );
            let config_path = app_dir.join("config.json");
            let default_voice_path = resolve_default_voice_path(app, &app_dir);

            match config::load_or_create(&config_path, &default_voice_path) {
                Ok(outcome) => {
                    tracing::info!(
                        config_path = %config_path.display(),
                        created = outcome.created_default_file,
                        hotkey = %outcome.config.hotkey,
                        speed = outcome.config.speed,
                        length_scale = outcome.config.piper_length_scale(),
                        volume = outcome.config.volume,
                        max_chars = outcome.config.max_chars,
                        "Loaded configuration"
                    );
                    if !outcome.warnings.is_empty() {
                        let summary = outcome.warnings.join("\n");
                        if let Err(err) = app
                            .notification()
                            .builder()
                            .title("SpeakIt")
                            .body(&summary)
                            .show()
                        {
                            tracing::warn!(error = %err, "Failed to show config notification");
                        }
                    }
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to load configuration");
                }
            }

            let quit_item = MenuItemBuilder::with_id(TRAY_QUIT_ID, "Quit").build(app)?;
            let tray_menu = MenuBuilder::new(app).items(&[&quit_item]).build()?;
            let tray_icon = include_image!("icons/icon.png");

            TrayIconBuilder::with_id("main-tray")
                .tooltip("SpeakIt")
                .icon(tray_icon)
                .menu(&tray_menu)
                .on_menu_event(|app, event| {
                    if event.id().as_ref() == TRAY_QUIT_ID {
                        tracing::info!("Quit requested from tray menu");
                        app.exit(0);
                    }
                })
                .build(app)?;

            tracing::info!("Tray icon initialized");
            Ok(())
        })
        .build(tauri::generate_context!())?;

    app.run(|_app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            // Keep the tray app running unless exit was explicitly triggered (code is Some).
            if code.is_none() {
                api.prevent_exit();
            }
        }
    });

    Ok(())
}
