use crate::config::{self, Config};
use crate::speech::piper::PiperEngine;
use crate::speech::player::AudioPlayer;
use crate::speech::{EngineSupervisor, SpeechOptions};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{
    include_image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::TrayIconBuilder,
    AppHandle, Manager,
};
use tauri_plugin_notification::NotificationExt;

const TRAY_QUIT_ID: &str = "quit";
const LIVENESS_POLL_INTERVAL: Duration = Duration::from_millis(500);
const STARTUP_DEBUG_SENTENCE: &str = "SpeakIt voice engine is ready.";

enum SpeechCmd {
    Speak(String),
    Shutdown,
}

struct SpeechRuntime {
    tx: Sender<SpeechCmd>,
    player: Arc<AudioPlayer>,
    worker: Option<JoinHandle<()>>,
}

impl SpeechRuntime {
    fn start(app: AppHandle, python_exe: PathBuf, cfg: Config) -> Result<Self, String> {
        let player = Arc::new(AudioPlayer::new()?);
        let player_worker = Arc::clone(&player);
        let (tx, rx) = mpsc::channel::<SpeechCmd>();

        let worker = thread::Builder::new()
            .name("speakit-speech".to_string())
            .spawn(move || {
                run_speech_worker(app, python_exe, cfg, player_worker, rx);
            })
            .map_err(|err| format!("Failed to spawn speech thread: {err}"))?;

        Ok(Self {
            tx,
            player,
            worker: Some(worker),
        })
    }

    fn speak(&self, text: String) {
        if let Err(err) = self.tx.send(SpeechCmd::Speak(text)) {
            tracing::error!(error = %err, "Failed to queue speech utterance");
        }
    }

    fn shutdown(&mut self) {
        self.player.stop();
        let _ = self.tx.send(SpeechCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for SpeechRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn notify_user(app: &AppHandle, body: &str) {
    if let Err(err) = app
        .notification()
        .builder()
        .title("SpeakIt")
        .body(body)
        .show()
    {
        tracing::warn!(error = %err, "Failed to show tray notification");
    }
}

fn run_speech_worker(
    app: AppHandle,
    python_exe: PathBuf,
    cfg: Config,
    player: Arc<AudioPlayer>,
    rx: Receiver<SpeechCmd>,
) {
    let model_path = PathBuf::from(&cfg.voice_model_path);
    let engine = match PiperEngine::start(python_exe, model_path) {
        Ok(engine) => engine,
        Err(err) => {
            tracing::error!(error = %err, "Voice engine stopped");
            notify_user(&app, "Voice engine stopped");
            return;
        }
    };

    let mut supervisor = EngineSupervisor::new(Box::new(engine));
    let options = SpeechOptions {
        length_scale: cfg.piper_length_scale(),
        volume: cfg.volume as f32,
    };

    loop {
        match rx.recv_timeout(LIVENESS_POLL_INTERVAL) {
            Ok(SpeechCmd::Speak(text)) => {
                speak_text(&app, &mut supervisor, &player, &text, options);
            }
            Ok(SpeechCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                tracing::info!("Speech worker shutting down");
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                let _ = supervisor.check_alive_or_recover(|| {
                    notify_user(&app, "Voice engine stopped");
                });
            }
        }
    }

    player.stop();
    supervisor.shutdown();
}

fn speak_text(
    app: &AppHandle,
    supervisor: &mut EngineSupervisor,
    player: &AudioPlayer,
    text: &str,
    options: SpeechOptions,
) {
    let start = Instant::now();
    match supervisor.synthesize_with_recovery(text, options, || {
        notify_user(app, "Voice engine stopped");
    }) {
        Ok(segment) => {
            let first_audio_ms = start.elapsed().as_millis() as u64;
            tracing::info!(
                text_len = text.chars().count(),
                first_audio_ms,
                "Starting audio playback"
            );
            if let Err(err) = player.play_blocking(segment) {
                tracing::error!(error = %err, "Audio playback failed");
            }
        }
        Err(err) => {
            tracing::error!(error = %err, "Speech synthesis failed");
        }
    }
}

fn resolve_default_voice_path(app: &tauri::App, app_dir: &Path) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = resource_dir
            .join("voices")
            .join(config::DEFAULT_VOICE_FILENAME);
        if bundled.is_file() {
            return bundled;
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let next_to_exe = exe_dir.join("voices").join(config::DEFAULT_VOICE_FILENAME);
            if next_to_exe.is_file() {
                return next_to_exe;
            }
        }
    }

    let manifest_voice = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("voices")
        .join(config::DEFAULT_VOICE_FILENAME);
    if manifest_voice.is_file() {
        return manifest_voice;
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

            let loaded_cfg = match config::load_or_create(&config_path, &default_voice_path) {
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
                        notify_user(app.handle(), &outcome.warnings.join("\n"));
                    }
                    outcome.config
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to load configuration");
                    Config::default_with_voice(&default_voice_path)
                }
            };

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

            let resource_dir = app.path().resource_dir().ok();
            let python_exe =
                PiperEngine::resolve_python_exe(resource_dir.as_deref(), Some(&app_dir));
            let speak_startup = std::env::var_os("SPEAKIT_NO_STARTUP_SPEECH").is_none();

            match SpeechRuntime::start(app.handle().clone(), python_exe, loaded_cfg) {
                Ok(runtime) => {
                    if speak_startup {
                        runtime.speak(STARTUP_DEBUG_SENTENCE.to_string());
                    }
                    app.manage(std::sync::Mutex::new(Some(runtime)));
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to start speech runtime");
                    notify_user(app.handle(), "Voice engine stopped");
                }
            }

            tracing::info!("Tray icon initialized");
            Ok(())
        })
        .build(tauri::generate_context!())?;

    app.run(move |app_handle, event| match event {
        tauri::RunEvent::ExitRequested { api, code, .. } => {
            if code.is_none() {
                api.prevent_exit();
            }
        }
        tauri::RunEvent::Exit => {
            if let Some(state) = app_handle.try_state::<std::sync::Mutex<Option<SpeechRuntime>>>() {
                if let Ok(mut guard) = state.lock() {
                    if let Some(mut runtime) = guard.take() {
                        runtime.shutdown();
                    }
                }
            }
        }
        _ => {}
    });

    Ok(())
}
