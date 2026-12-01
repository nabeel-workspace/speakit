use std::error::Error;
use tauri::{
    include_image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
};

const TRAY_QUIT_ID: &str = "quit";

/// Build and run the tray-only Tauri application.
pub fn run() -> Result<(), Box<dyn Error>> {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {
            tracing::info!("Second instance detected; keeping existing instance active");
        }))
        .setup(|app| {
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
