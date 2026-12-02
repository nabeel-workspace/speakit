use crate::config::{self, Config};
use crate::platform::{self, SelectionError, SelectionOutcome};
use crate::sentences::{self, has_speakable_content};
use crate::settings::{self, AppSettings};
use crate::speech::piper::PiperEngine;
use crate::speech::player::AudioPlayer;
use crate::speech::{EngineSupervisor, LiveSettings, SpeechOptions};
use std::collections::VecDeque;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tauri::{
    include_image,
    menu::{MenuBuilder, MenuItemBuilder},
    tray::{TrayIcon, TrayIconBuilder, TrayIconEvent},
    AppHandle, Manager,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};
use tauri_plugin_notification::NotificationExt;

const TRAY_SETTINGS_ID: &str = "settings";
const TRAY_QUIT_ID: &str = "quit";
const LIVENESS_POLL_INTERVAL: Duration = Duration::from_millis(500);
const MAX_LOOKAHEAD_SEGMENTS: usize = 2;
const TOOLTIP_ALERT_DURATION: Duration = Duration::from_secs(3);

/// High-level speaking state used to drive hotkey toggle and tray tooltip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechState {
    Idle,
    Speaking,
}

enum SpeechCmd {
    SpeakText { text: String, started_at: Instant },
    Shutdown,
}

struct SpeechRuntime {
    tx: Sender<SpeechCmd>,
    player: Arc<AudioPlayer>,
    state: Arc<Mutex<SpeechState>>,
    queue: Arc<Mutex<VecDeque<String>>>,
    tooltip_epoch: Arc<AtomicU64>,
    capture_in_progress: Arc<AtomicBool>,
    engine_failed: Arc<AtomicBool>,
    tray: TrayIcon,
    app: AppHandle,
    worker: Option<JoinHandle<()>>,
}

impl SpeechRuntime {
    fn start(
        app: AppHandle,
        tray: TrayIcon,
        python_exe: PathBuf,
        python_path: Option<PathBuf>,
        model_path: PathBuf,
        live: Arc<Mutex<LiveSettings>>,
    ) -> Result<Self, String> {
        let player = Arc::new(AudioPlayer::new()?);
        let player_worker = Arc::clone(&player);
        let state = Arc::new(Mutex::new(SpeechState::Idle));
        let state_worker = Arc::clone(&state);
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let queue_worker = Arc::clone(&queue);
        let tooltip_epoch = Arc::new(AtomicU64::new(0));
        let capture_in_progress = Arc::new(AtomicBool::new(false));
        let engine_failed = Arc::new(AtomicBool::new(false));
        let engine_failed_worker = Arc::clone(&engine_failed);
        let (tx, rx) = mpsc::channel::<SpeechCmd>();

        let app_worker = app.clone();
        let tray_worker = tray.clone();
        let worker = thread::Builder::new()
            .name("speakit-speech".to_string())
            .spawn(move || {
                run_speech_worker(
                    app_worker,
                    tray_worker,
                    python_exe,
                    python_path,
                    model_path,
                    live,
                    player_worker,
                    state_worker,
                    queue_worker,
                    engine_failed_worker,
                    rx,
                );
            })
            .map_err(|err| format!("Failed to spawn speech thread: {err}"))?;

        Ok(Self {
            tx,
            player,
            state,
            queue,
            tooltip_epoch,
            capture_in_progress,
            engine_failed,
            tray,
            app,
            worker: Some(worker),
        })
    }

    fn current_state(&self) -> SpeechState {
        self.state.lock().map_or(SpeechState::Idle, |guard| *guard)
    }

    fn speak(&self, text: String) {
        if let Err(err) = self.tx.send(SpeechCmd::SpeakText {
            text,
            started_at: Instant::now(),
        }) {
            tracing::error!(error = %err, "Failed to queue speech text");
        }
    }

    fn stop_speaking(&self) -> u64 {
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
        let stop_ms = self.player.stop();
        set_speaking_state(&self.app, &self.state, &self.tray, SpeechState::Idle);
        tracing::info!(stop_ms, "Playback stopped and queue cleared");
        stop_ms
    }

    fn handle_hotkey_pressed(&self) {
        let hotkey_pressed_at = Instant::now();

        if self.current_state() == SpeechState::Speaking {
            let _ = self.stop_speaking();
            return;
        }

        if self.engine_failed.load(Ordering::Acquire) {
            tracing::error!("Voice engine stopped; ignoring hotkey read request");
            notify_user(&self.app, "Voice engine stopped");
            return;
        }

        if self
            .capture_in_progress
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }

        let tx = self.tx.clone();
        let app = self.app.clone();
        let tray = self.tray.clone();
        let state = Arc::clone(&self.state);
        let tooltip_epoch = Arc::clone(&self.tooltip_epoch);
        let capture_flag = Arc::clone(&self.capture_in_progress);

        if let Err(err) = thread::Builder::new()
            .name("speakit-capture".to_string())
            .spawn(move || {
                run_selection_capture(&app, &tray, &state, &tooltip_epoch, &tx, hotkey_pressed_at);
                capture_flag.store(false, Ordering::Release);
            })
        {
            self.capture_in_progress.store(false, Ordering::Release);
            tracing::error!(error = %err, "Failed to spawn selection capture thread");
        }
    }

    fn shutdown(&mut self) {
        let _ = self.stop_speaking();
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

fn run_selection_capture(
    app: &AppHandle,
    tray: &TrayIcon,
    state: &Arc<Mutex<SpeechState>>,
    tooltip_epoch: &Arc<AtomicU64>,
    tx: &Sender<SpeechCmd>,
    hotkey_pressed_at: Instant,
) {
    let mut reader = match platform::create_selection_reader() {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(?err, "Failed to initialize selection reader");
            return;
        }
    };

    match reader.read_selection() {
        Ok(SelectionOutcome::Text(text)) => {
            let capture_ms = hotkey_pressed_at.elapsed().as_millis() as u64;
            tracing::info!(
                text_len = text.chars().count(),
                capture_ms,
                "Captured selected text"
            );
            if let Err(err) = tx.send(SpeechCmd::SpeakText {
                text,
                started_at: hotkey_pressed_at,
            }) {
                tracing::error!(error = %err, "Failed to send captured text to speech worker");
                notify_user(app, "Voice engine stopped");
            }
        }
        Ok(SelectionOutcome::NoneSelected) => {
            tracing::info!("No text selected");
            show_temp_tooltip_detached(app, tray, state, tooltip_epoch, "No text selected");
        }
        Err(SelectionError::ClipboardBusy) => {
            tracing::error!("Clipboard busy");
            show_temp_tooltip_detached(app, tray, state, tooltip_epoch, "Clipboard busy");
        }
        Err(SelectionError::Other(err)) => {
            tracing::error!(error = %err, "Selection capture failed");
        }
    }
}

fn show_temp_tooltip_detached(
    app: &AppHandle,
    tray: &TrayIcon,
    state: &Arc<Mutex<SpeechState>>,
    tooltip_epoch: &Arc<AtomicU64>,
    message: &'static str,
) {
    let epoch = tooltip_epoch.fetch_add(1, Ordering::AcqRel) + 1;
    set_tray_tooltip(app, tray, message);

    let app_c = app.clone();
    let tray_c = tray.clone();
    let state_c = Arc::clone(state);
    let epoch_c = Arc::clone(tooltip_epoch);
    let _ = thread::Builder::new()
        .name("speakit-tooltip-reset".to_string())
        .spawn(move || {
            thread::sleep(TOOLTIP_ALERT_DURATION);
            if epoch_c.load(Ordering::Acquire) == epoch {
                let idle = state_c
                    .lock()
                    .map_or(true, |guard| *guard == SpeechState::Idle);
                if idle {
                    set_tray_tooltip(&app_c, &tray_c, "SpeakIt");
                }
            }
        });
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

fn set_tray_tooltip(app: &AppHandle, tray: &TrayIcon, tooltip: &'static str) {
    let tray_handle = tray.clone();
    if let Err(err) = app.run_on_main_thread(move || {
        if let Err(err) = tray_handle.set_tooltip(Some(tooltip)) {
            tracing::debug!(error = %err, tooltip, "Tray tooltip update skipped");
        }
    }) {
        tracing::debug!(error = %err, "Failed to schedule tray tooltip update");
    }
}

fn set_speaking_state(
    app: &AppHandle,
    state: &Arc<Mutex<SpeechState>>,
    tray: &TrayIcon,
    new_state: SpeechState,
) {
    if let Ok(mut guard) = state.lock() {
        *guard = new_state;
    }
    let tooltip = match new_state {
        SpeechState::Idle => "SpeakIt",
        SpeechState::Speaking => "SpeakIt: speaking",
    };
    set_tray_tooltip(app, tray, tooltip);
}

#[allow(clippy::too_many_arguments)]
fn run_speech_worker(
    app: AppHandle,
    tray: TrayIcon,
    python_exe: PathBuf,
    python_path: Option<PathBuf>,
    model_path: PathBuf,
    live: Arc<Mutex<LiveSettings>>,
    player: Arc<AudioPlayer>,
    state: Arc<Mutex<SpeechState>>,
    queue: Arc<Mutex<VecDeque<String>>>,
    engine_failed: Arc<AtomicBool>,
    rx: Receiver<SpeechCmd>,
) {
    let engine = match PiperEngine::start(python_exe, python_path, model_path) {
        Ok(engine) => engine,
        Err(err) => {
            tracing::error!(error = %err, "Voice engine stopped");
            engine_failed.store(true, Ordering::Release);
            notify_user(&app, "Voice engine stopped");
            return;
        }
    };

    let mut supervisor = EngineSupervisor::new(Box::new(engine));

    loop {
        match rx.recv_timeout(LIVENESS_POLL_INTERVAL) {
            Ok(SpeechCmd::SpeakText { text, started_at }) => {
                let (options, max_chars) = match live.lock() {
                    Ok(settings) => (settings.options, settings.max_chars),
                    Err(err) => {
                        tracing::error!(error = %err, "Live settings lock failed; using defaults");
                        (
                            SpeechOptions {
                                length_scale: 1.0,
                                volume: 1.0,
                            },
                            config::DEFAULT_MAX_CHARS,
                        )
                    }
                };

                stream_text(
                    &app,
                    &tray,
                    &mut supervisor,
                    &player,
                    &state,
                    &queue,
                    &engine_failed,
                    &text,
                    max_chars,
                    options,
                    started_at,
                );
            }
            Ok(SpeechCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                tracing::info!("Speech worker shutting down");
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                if !supervisor.check_alive_or_recover(|| {
                    notify_user(&app, "Voice engine stopped");
                }) {
                    engine_failed.store(true, Ordering::Release);
                }
            }
        }
    }

    let _ = player.stop();
    set_speaking_state(&app, &state, &tray, SpeechState::Idle);
    supervisor.shutdown();
}

#[allow(clippy::too_many_arguments)]
fn stream_text(
    app: &AppHandle,
    tray: &TrayIcon,
    supervisor: &mut EngineSupervisor,
    player: &AudioPlayer,
    state: &Arc<Mutex<SpeechState>>,
    queue: &Arc<Mutex<VecDeque<String>>>,
    engine_failed: &Arc<AtomicBool>,
    text: &str,
    max_chars: usize,
    options: SpeechOptions,
    request_start: Instant,
) {
    if !has_speakable_content(text) {
        return;
    }

    let split = sentences::split_sentences(text, max_chars);
    if split.was_truncated {
        tracing::info!(
            original_chars = split.original_chars,
            used_chars = split.used_chars,
            max_chars,
            "Selected text exceeded max_chars and was cut at sentence boundary"
        );
    }

    if split.sentences.is_empty() {
        return;
    }

    if let Ok(mut q) = queue.lock() {
        q.clear();
        q.extend(split.sentences);
    }

    let gen_id = player.begin_session();
    let mut first_audio_logged = false;
    let mut sentence_index = 0usize;
    let mut max_inter_sentence_gap_ms = 0u64;

    set_speaking_state(app, state, tray, SpeechState::Speaking);

    loop {
        if player.current_generation() != gen_id {
            break;
        }

        let next_sentence = queue.lock().ok().and_then(|mut q| q.pop_front());
        let Some(sentence) = next_sentence else {
            break;
        };

        // Bound lookahead so we stay ahead of playback without over-buffering on long texts.
        while player.current_generation() == gen_id
            && player.queued_len(gen_id) >= MAX_LOOKAHEAD_SEGMENTS
        {
            thread::sleep(Duration::from_millis(15));
        }

        if player.current_generation() != gen_id {
            break;
        }

        let synth_res = supervisor.synthesize_with_recovery(&sentence, options, || {
            notify_user(app, "Voice engine stopped");
        });

        if player.current_generation() != gen_id {
            break;
        }

        match synth_res {
            Ok(segment) => {
                let queued_before = player.queued_len(gen_id);
                if let Err(err) = player.enqueue(gen_id, segment) {
                    tracing::error!(error = %err, "Failed to enqueue audio segment");
                    break;
                }

                if !first_audio_logged {
                    let first_audio_ms = request_start.elapsed().as_millis() as u64;
                    tracing::info!(
                        text_len = split.used_chars,
                        sentence_index,
                        first_audio_ms,
                        "Streaming playback started"
                    );
                    first_audio_logged = true;
                } else {
                    let gap_ms = if queued_before > 0 { 0 } else { 15 };
                    max_inter_sentence_gap_ms = max_inter_sentence_gap_ms.max(gap_ms);
                    tracing::debug!(
                        sentence_index,
                        queued_before,
                        gap_ms,
                        "Enqueued next sentence"
                    );
                }
                sentence_index += 1;
            }
            Err(err) => {
                tracing::error!(error = %err, "Speech synthesis failed");
                if matches!(err, crate::speech::EngineError::Dead(_)) {
                    engine_failed.store(true, Ordering::Release);
                }
                break;
            }
        }
    }

    player.wait_until_finished(gen_id);
    if let Ok(mut q) = queue.lock() {
        q.clear();
    }
    set_speaking_state(app, state, tray, SpeechState::Idle);
    tracing::info!(
        sentences_played = sentence_index,
        max_inter_sentence_gap_ms,
        "Streaming playback finished"
    );
}

fn resolve_default_voice_path(app: &tauri::App, app_dir: &Path) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = crate::speech::piper::strip_windows_verbatim(
            resource_dir
                .join("voices")
                .join(config::DEFAULT_VOICE_FILENAME),
        );
        if bundled.is_file() {
            return bundled;
        }
    }

    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let next_to_exe = crate::speech::piper::strip_windows_verbatim(
                exe_dir.join("voices").join(config::DEFAULT_VOICE_FILENAME),
            );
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

pub(crate) fn register_global_hotkey(app: &AppHandle, hotkey_str: &str) -> Result<(), String> {
    let shortcut =
        Shortcut::from_str(hotkey_str).map_err(|err| format!("Invalid hotkey: {err}"))?;

    app.global_shortcut()
        .on_shortcut(shortcut, |app_handle, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                if let Some(state) = app_handle.try_state::<Mutex<Option<SpeechRuntime>>>() {
                    if let Ok(guard) = state.lock() {
                        if let Some(runtime) = guard.as_ref() {
                            runtime.handle_hotkey_pressed();
                        }
                    }
                }
            }
        })
        .map_err(|err| format!("Could not register hotkey: {err}"))?;

    tracing::info!(hotkey = hotkey_str, "Global hotkey registered");
    Ok(())
}

/// Build and run the tray-only Tauri application.
pub fn run() -> Result<(), Box<dyn Error>> {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|_app, _argv, _cwd| {
            tracing::info!("Second instance detected; keeping existing instance active");
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            settings::get_settings,
            settings::save_settings,
            settings::close_settings
        ])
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

            let hotkey_str = loaded_cfg.hotkey.clone();
            let live = Arc::new(Mutex::new(LiveSettings::new(
                loaded_cfg.piper_length_scale(),
                loaded_cfg.volume as f32,
                loaded_cfg.max_chars,
            )));

            app.manage(AppSettings {
                config: Mutex::new(loaded_cfg.clone()),
                config_path: config_path.clone(),
                live: Arc::clone(&live),
            });

            let settings_item =
                MenuItemBuilder::with_id(TRAY_SETTINGS_ID, "Settings…").build(app)?;
            let quit_item = MenuItemBuilder::with_id(TRAY_QUIT_ID, "Quit").build(app)?;
            let tray_menu = MenuBuilder::new(app)
                .items(&[&settings_item, &quit_item])
                .build()?;
            let tray_icon = include_image!("icons/icon.png");

            let tray = TrayIconBuilder::with_id("main-tray")
                .tooltip("SpeakIt")
                .icon(tray_icon)
                .menu(&tray_menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    TRAY_SETTINGS_ID => {
                        if let Err(err) = settings::open_window(app) {
                            tracing::error!(error = %err, "Failed to open settings window");
                        }
                    }
                    TRAY_QUIT_ID => {
                        tracing::info!("Quit requested from tray menu");
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if matches!(event, TrayIconEvent::DoubleClick { .. }) {
                        if let Err(err) = settings::open_window(tray.app_handle()) {
                            tracing::error!(error = %err, "Failed to open settings window");
                        }
                    }
                })
                .build(app)?;

            let resource_dir = app.path().resource_dir().ok();
            let (python_exe, python_path) =
                PiperEngine::resolve_python_env(resource_dir.as_deref(), Some(&app_dir));

            let model_path = PathBuf::from(&loaded_cfg.voice_model_path);
            match SpeechRuntime::start(
                app.handle().clone(),
                tray,
                python_exe,
                python_path,
                model_path,
                live,
            ) {
                Ok(runtime) => {
                    if std::env::var_os("SPEAKIT_STARTUP_SAMPLE").is_some() {
                        runtime.speak("SpeakIt is ready.".to_string());
                    }
                    app.manage(Mutex::new(Some(runtime)));
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to start speech runtime");
                    notify_user(app.handle(), "Voice engine stopped");
                }
            }

            if let Err(err) = register_global_hotkey(app.handle(), &hotkey_str) {
                tracing::error!(error = %err, "Failed to register global hotkey");
                notify_user(app.handle(), "Hotkey in use: change it in Settings");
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
            if let Some(state) = app_handle.try_state::<Mutex<Option<SpeechRuntime>>>() {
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
