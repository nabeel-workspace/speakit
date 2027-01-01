use crate::catalog;
use crate::config::{self, Config};
use crate::dictation;
use crate::download;
use crate::hud::Hud;
use crate::platform::{self, SelectionError, SelectionOutcome};
use crate::sentences::{self, has_speakable_content};
use crate::settings::{self, AppSettings};
use crate::speech::piper::PiperEngine;
use crate::speech::player::{beep_segment, silence_segment, AudioPlayer};
use crate::speech::{EngineError, EngineSupervisor, LiveSettings, SpeechEngine, SpeechOptions};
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
const PREVIEW_SAMPLE: &str = "Hello. This is a preview of the selected voice.";

/// High-level speaking state used to drive hotkey toggle and tray tooltip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeechState {
    Idle,
    Speaking,
}

/// What is currently producing sound, so the hotkey can tell a selection read
/// from a preview and compare a new selection with the interrupted read.
#[derive(Clone, PartialEq, Eq)]
enum SpeakingSource {
    Selection(String),
    Preview,
}

impl std::fmt::Debug for SpeakingSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Selection(text) => write!(f, "Selection(text_len={})", text.chars().count()),
            Self::Preview => write!(f, "Preview"),
        }
    }
}

enum SpeechCmd {
    SpeakText {
        text: String,
        started_at: Instant,
    },
    ChangeVoice {
        path: PathBuf,
        reply: Sender<Result<(), String>>,
    },
    PreviewVoice {
        path: PathBuf,
        reply: Sender<Result<(), String>>,
    },
    Shutdown,
}

/// Shared handles used by the speech worker and its command helpers.
struct SpeechContext {
    app: AppHandle,
    tray: TrayIcon,
    hud: Arc<Hud>,
    player: Arc<AudioPlayer>,
    state: Arc<Mutex<SpeechState>>,
    active_source: Arc<Mutex<Option<SpeakingSource>>>,
    switch_pending: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<String>>>,
    engine_failed: Arc<AtomicBool>,
}

/// Borrowed handles used while capturing one selection on its own thread.
struct CaptureContext<'a> {
    app: &'a AppHandle,
    tray: &'a TrayIcon,
    hud: &'a Hud,
    state: &'a Arc<Mutex<SpeechState>>,
    tooltip_epoch: &'a Arc<AtomicU64>,
    switch_pending: &'a Arc<AtomicBool>,
    tx: &'a Sender<SpeechCmd>,
}

pub(crate) struct SpeechRuntime {
    tx: Sender<SpeechCmd>,
    player: Arc<AudioPlayer>,
    state: Arc<Mutex<SpeechState>>,
    active_source: Arc<Mutex<Option<SpeakingSource>>>,
    switch_pending: Arc<AtomicBool>,
    queue: Arc<Mutex<VecDeque<String>>>,
    tooltip_epoch: Arc<AtomicU64>,
    capture_in_progress: Arc<AtomicBool>,
    engine_failed: Arc<AtomicBool>,
    tray: TrayIcon,
    app: AppHandle,
    hud: Arc<Hud>,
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
        hud: Arc<Hud>,
    ) -> Result<Self, String> {
        let player = Arc::new(AudioPlayer::new()?);
        let state = Arc::new(Mutex::new(SpeechState::Idle));
        let active_source = Arc::new(Mutex::new(None));
        let switch_pending = Arc::new(AtomicBool::new(false));
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let tooltip_epoch = Arc::new(AtomicU64::new(0));
        let capture_in_progress = Arc::new(AtomicBool::new(false));
        let engine_failed = Arc::new(AtomicBool::new(false));
        let (tx, rx) = mpsc::channel::<SpeechCmd>();

        let ctx = SpeechContext {
            app: app.clone(),
            tray: tray.clone(),
            hud: Arc::clone(&hud),
            player: Arc::clone(&player),
            state: Arc::clone(&state),
            active_source: Arc::clone(&active_source),
            switch_pending: Arc::clone(&switch_pending),
            queue: Arc::clone(&queue),
            engine_failed: Arc::clone(&engine_failed),
        };
        let worker = thread::Builder::new()
            .name("speakit-speech".to_string())
            .spawn(move || {
                run_speech_worker(ctx, python_exe, python_path, model_path, live, rx);
            })
            .map_err(|err| format!("Failed to spawn speech thread: {err}"))?;

        Ok(Self {
            tx,
            player,
            state,
            active_source,
            switch_pending,
            queue,
            tooltip_epoch,
            capture_in_progress,
            engine_failed,
            tray,
            app,
            hud,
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

    /// Queue a live voice change and return the result channel.
    pub(crate) fn begin_voice_change(
        &self,
        path: PathBuf,
    ) -> Result<Receiver<Result<(), String>>, String> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(SpeechCmd::ChangeVoice { path, reply })
            .map_err(|err| format!("Speech worker unreachable: {err}"))?;
        Ok(rx)
    }

    /// Queue a short voice preview and return the result channel.
    pub(crate) fn begin_voice_preview(
        &self,
        path: PathBuf,
    ) -> Result<Receiver<Result<(), String>>, String> {
        let (reply, rx) = mpsc::channel();
        self.tx
            .send(SpeechCmd::PreviewVoice { path, reply })
            .map_err(|err| format!("Speech worker unreachable: {err}"))?;
        Ok(rx)
    }

    fn stop_speaking(&self) -> u64 {
        if let Ok(mut q) = self.queue.lock() {
            q.clear();
        }
        let stop_ms = self.player.stop();
        set_idle_state(&self.app, &self.state, &self.tray, &self.active_source);
        tracing::info!(stop_ms, "Read stopped and queue cleared");
        stop_ms
    }

    fn handle_hotkey_pressed(&self) {
        let hotkey_pressed_at = Instant::now();
        // Every press gives immediate visual feedback and follows the active
        // monitor, even if the action below is ignored as a duplicate.
        self.hud.press_pending();

        // A switch has queued the new read but the speech worker has not started
        // it yet. Ignore presses here instead of treating the app as idle and
        // queueing the same selection twice.
        if self.switch_pending.load(Ordering::Acquire) {
            tracing::info!("Ignoring hotkey while the new read is starting");
            return;
        }

        let speaking = self.current_state() == SpeechState::Speaking;

        if speaking {
            let source = active_source_snapshot(&self.active_source);
            let _ = self.stop_speaking();

            match source {
                Some(SpeakingSource::Preview) => {
                    self.hud.show_brief_stop();
                    return;
                }
                Some(SpeakingSource::Selection(interrupted)) => {
                    if self.engine_failed_guard() {
                        return;
                    }
                    self.start_capture(hotkey_pressed_at, Some(interrupted));
                }
                None => {
                    tracing::warn!(
                        "Speaking without a recorded source; treating the hotkey as a stop"
                    );
                    self.hud.show_brief_stop();
                }
            }
            return;
        }

        if self.engine_failed_guard() {
            return;
        }

        self.start_capture(hotkey_pressed_at, None);
    }

    /// Report a dead voice engine and tell the caller to skip the read request.
    fn engine_failed_guard(&self) -> bool {
        if !self.engine_failed.load(Ordering::Acquire) {
            return false;
        }
        tracing::error!("Voice engine stopped; ignoring hotkey read request");
        notify_user(&self.app, "Voice engine stopped");
        self.hud.show_error("Voice engine stopped");
        true
    }

    fn start_capture(&self, hotkey_pressed_at: Instant, interrupted: Option<String>) {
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
        let switch_pending = Arc::clone(&self.switch_pending);
        let hud = Arc::clone(&self.hud);

        if let Err(err) = thread::Builder::new()
            .name("speakit-capture".to_string())
            .spawn(move || {
                let ctx = CaptureContext {
                    app: &app,
                    tray: &tray,
                    hud: &hud,
                    state: &state,
                    tooltip_epoch: &tooltip_epoch,
                    switch_pending: &switch_pending,
                    tx: &tx,
                };
                run_selection_capture(&ctx, hotkey_pressed_at, interrupted);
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

/// Result of applying the switch-vs-stop rule to one selection capture.
#[derive(Debug, PartialEq, Eq)]
enum CaptureAction {
    Speak(String),
    StayStopped { text_len: Option<usize> },
    NoTextSelected,
    ClipboardBusy,
    LogFailure(String),
}

/// Decide what a hotkey press should do after the selection capture returns.
///
/// `interrupted` is the text of the read that was speaking when the hotkey was
/// pressed, or `None` when the press started from `Idle`.
fn decide_after_capture(
    outcome: Result<SelectionOutcome, SelectionError>,
    interrupted: Option<&str>,
) -> CaptureAction {
    match outcome {
        Ok(SelectionOutcome::Text(text)) => {
            if interrupted == Some(text.as_str()) {
                CaptureAction::StayStopped {
                    text_len: Some(text.chars().count()),
                }
            } else {
                CaptureAction::Speak(text)
            }
        }
        Ok(SelectionOutcome::NoneSelected) => {
            if interrupted.is_some() {
                CaptureAction::StayStopped { text_len: None }
            } else {
                CaptureAction::NoTextSelected
            }
        }
        Err(SelectionError::ClipboardBusy) => CaptureAction::ClipboardBusy,
        Err(SelectionError::Other(err)) => CaptureAction::LogFailure(err),
    }
}

fn run_selection_capture(
    ctx: &CaptureContext<'_>,
    hotkey_pressed_at: Instant,
    interrupted: Option<String>,
) {
    let mut reader = match platform::create_selection_reader() {
        Ok(r) => r,
        Err(err) => {
            tracing::error!(?err, "Failed to initialize selection reader");
            ctx.hud.show_error("Selection failed");
            return;
        }
    };

    let action = decide_after_capture(reader.read_selection(), interrupted.as_deref());
    match action {
        CaptureAction::Speak(text) => {
            let capture_ms = hotkey_pressed_at.elapsed().as_millis() as u64;
            tracing::info!(
                text_len = text.chars().count(),
                capture_ms,
                "Captured selected text"
            );
            let is_switch = interrupted.is_some();
            if is_switch {
                // Set before the worker can see the command, so a press in the
                // gap before `stream_text` marks the app as speaking is ignored.
                ctx.switch_pending.store(true, Ordering::Release);
            }
            if let Err(err) = ctx.tx.send(SpeechCmd::SpeakText {
                text,
                started_at: hotkey_pressed_at,
            }) {
                if is_switch {
                    ctx.switch_pending.store(false, Ordering::Release);
                }
                tracing::error!(error = %err, "Failed to send captured text to speech worker");
                notify_user(ctx.app, "Voice engine stopped");
                ctx.hud.show_error("Voice engine stopped");
            }
        }
        CaptureAction::StayStopped { text_len } => {
            match text_len {
                Some(text_len) => tracing::info!(text_len, "Same selection; staying stopped"),
                None => tracing::info!("No text selected; staying stopped"),
            }
            ctx.hud.show_brief_stop();
        }
        CaptureAction::NoTextSelected => {
            tracing::info!("No text selected");
            show_temp_tooltip_detached(
                ctx.app,
                ctx.tray,
                ctx.state,
                ctx.tooltip_epoch,
                "No text selected",
            );
            ctx.hud.show_error("No text selected");
        }
        CaptureAction::ClipboardBusy => {
            tracing::error!("Clipboard busy");
            show_temp_tooltip_detached(
                ctx.app,
                ctx.tray,
                ctx.state,
                ctx.tooltip_epoch,
                "Clipboard busy",
            );
            ctx.hud.show_error("Clipboard busy");
        }
        CaptureAction::LogFailure(err) => {
            tracing::error!(error = %err, "Selection capture failed");
            ctx.hud.show_error("Selection failed");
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

/// Mark the app idle and clear the source that the hotkey compares against.
fn set_idle_state(
    app: &AppHandle,
    state: &Arc<Mutex<SpeechState>>,
    tray: &TrayIcon,
    active_source: &Arc<Mutex<Option<SpeakingSource>>>,
) {
    set_speaking_state(app, state, tray, SpeechState::Idle);
    set_active_source(active_source, None);
}

fn set_active_source(
    active_source: &Arc<Mutex<Option<SpeakingSource>>>,
    source: Option<SpeakingSource>,
) {
    if let Ok(mut guard) = active_source.lock() {
        *guard = source;
    }
}

fn active_source_snapshot(
    active_source: &Arc<Mutex<Option<SpeakingSource>>>,
) -> Option<SpeakingSource> {
    active_source.lock().ok().and_then(|guard| guard.clone())
}

fn run_speech_worker(
    ctx: SpeechContext,
    python_exe: PathBuf,
    python_path: Option<PathBuf>,
    model_path: PathBuf,
    live: Arc<Mutex<LiveSettings>>,
    rx: Receiver<SpeechCmd>,
) {
    let engine =
        match PiperEngine::start(python_exe.clone(), python_path.clone(), model_path.clone()) {
            Ok(engine) => engine,
            Err(err) => {
                tracing::error!(error = %err, "Voice engine stopped");
                ctx.engine_failed.store(true, Ordering::Release);
                notify_user(&ctx.app, "Voice engine stopped");
                return;
            }
        };

    let mut supervisor = EngineSupervisor::new(Box::new(engine));
    let mut current_model_path = model_path;

    loop {
        match rx.recv_timeout(LIVENESS_POLL_INTERVAL) {
            Ok(SpeechCmd::SpeakText { text, started_at }) => {
                let (options, max_chars, beep, sentence_pause_ms) = match live.lock() {
                    Ok(settings) => (
                        settings.options,
                        settings.max_chars,
                        settings.beep,
                        settings.sentence_pause_ms,
                    ),
                    Err(err) => {
                        tracing::error!(error = %err, "Live settings lock failed; using defaults");
                        (
                            SpeechOptions {
                                length_scale: 1.0,
                                volume: 1.0,
                            },
                            config::DEFAULT_MAX_CHARS,
                            config::DEFAULT_BEEP,
                            config::DEFAULT_SENTENCE_PAUSE_MS,
                        )
                    }
                };

                stream_text(
                    &ctx,
                    &mut supervisor,
                    &text,
                    max_chars,
                    options,
                    beep,
                    sentence_pause_ms,
                    started_at,
                );
            }
            Ok(SpeechCmd::ChangeVoice { path, reply }) => {
                let result = change_voice(
                    &ctx,
                    &python_exe,
                    python_path.as_deref(),
                    &mut supervisor,
                    &path,
                );
                if result.is_ok() {
                    current_model_path = path;
                }
                let _ = reply.send(result);
            }
            Ok(SpeechCmd::PreviewVoice { path, reply }) => {
                let result = preview_voice(
                    &ctx,
                    &live,
                    &python_exe,
                    python_path.as_deref(),
                    &current_model_path,
                    &mut supervisor,
                    &path,
                );
                let _ = reply.send(result);
            }
            Ok(SpeechCmd::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                tracing::info!("Speech worker shutting down");
                break;
            }
            Err(RecvTimeoutError::Timeout) => {
                if !supervisor.check_alive_or_recover(|| {
                    notify_user(&ctx.app, "Voice engine stopped");
                }) {
                    ctx.engine_failed.store(true, Ordering::Release);
                }
            }
        }
    }

    let _ = ctx.player.stop();
    set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
    supervisor.shutdown();
}

fn change_voice(
    ctx: &SpeechContext,
    python_exe: &Path,
    python_path: Option<&Path>,
    supervisor: &mut EngineSupervisor,
    path: &Path,
) -> Result<(), String> {
    if let Ok(mut q) = ctx.queue.lock() {
        q.clear();
    }
    let _ = ctx.player.stop();
    set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);

    // Start the new model first. If it cannot load, the old engine is still
    // running and the previous voice remains usable.
    let engine = PiperEngine::start(
        python_exe.to_path_buf(),
        python_path.map(Path::to_path_buf),
        path.to_path_buf(),
    )
    .map_err(|err| format!("Could not load {}: {err}", path.display()))?;

    supervisor.shutdown();
    *supervisor = EngineSupervisor::new(Box::new(engine));
    ctx.engine_failed.store(false, Ordering::Release);
    tracing::info!(voice = %path.display(), "Voice switched");
    Ok(())
}

fn preview_voice(
    ctx: &SpeechContext,
    live: &Arc<Mutex<LiveSettings>>,
    python_exe: &Path,
    python_path: Option<&Path>,
    current_model_path: &Path,
    supervisor: &mut EngineSupervisor,
    path: &Path,
) -> Result<(), String> {
    let options = preview_options(live);
    let same_voice = platform::same_path(current_model_path, path);

    if let Ok(mut q) = ctx.queue.lock() {
        q.clear();
    }
    let _ = ctx.player.stop();
    let gen_id = ctx.player.begin_session();
    set_active_source(&ctx.active_source, Some(SpeakingSource::Preview));
    set_speaking_state(&ctx.app, &ctx.state, &ctx.tray, SpeechState::Speaking);

    let synthesized = if same_voice {
        supervisor.synthesize_with_recovery(PREVIEW_SAMPLE, options, || {
            notify_user(&ctx.app, "Voice engine stopped");
        })
    } else {
        match PiperEngine::start(
            python_exe.to_path_buf(),
            python_path.map(Path::to_path_buf),
            path.to_path_buf(),
        ) {
            Ok(mut engine) => {
                let result = engine.synthesize(PREVIEW_SAMPLE, options);
                engine.shutdown();
                result
            }
            Err(err) => {
                set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
                return Err(format!("Could not load {}: {err}", path.display()));
            }
        }
    };

    let segment = match synthesized {
        Ok(segment) => segment,
        Err(err) => {
            set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
            if same_voice && matches!(err, EngineError::Dead(_)) {
                ctx.engine_failed.store(true, Ordering::Release);
            }
            return Err(format!("Preview failed: {err}"));
        }
    };

    if ctx.player.current_generation() != gen_id {
        set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
        return Ok(());
    }

    if let Err(err) = ctx.player.enqueue(gen_id, segment) {
        set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
        return Err(format!("Could not play preview: {err}"));
    }

    ctx.player.wait_until_finished(gen_id);
    set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
    Ok(())
}

fn preview_options(live: &Arc<Mutex<LiveSettings>>) -> SpeechOptions {
    live.lock().map_or(
        SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        },
        |settings| settings.options,
    )
}

/// Synthesize and play the preview sample with a temporary engine.
///
/// Used when the speech runtime is absent, for example when no voice was
/// selected at startup. The engine is shut down before returning.
pub(crate) fn preview_without_runtime(
    python_exe: &Path,
    python_path: Option<&Path>,
    live: &Arc<Mutex<LiveSettings>>,
    path: &Path,
) -> Result<(), String> {
    let options = preview_options(live);
    let mut engine = PiperEngine::start(
        python_exe.to_path_buf(),
        python_path.map(Path::to_path_buf),
        path.to_path_buf(),
    )
    .map_err(|err| format!("Could not load {}: {err}", path.display()))?;

    let segment = engine.synthesize(PREVIEW_SAMPLE, options);
    engine.shutdown();
    let segment = segment.map_err(|err| format!("Preview failed: {err}"))?;

    let player = AudioPlayer::new()?;
    let gen_id = player.begin_session();
    player.enqueue(gen_id, segment)?;
    player.wait_until_finished(gen_id);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn stream_text(
    ctx: &SpeechContext,
    supervisor: &mut EngineSupervisor,
    text: &str,
    max_chars: usize,
    options: SpeechOptions,
    beep: bool,
    sentence_pause_ms: u64,
    request_start: Instant,
) {
    if !has_speakable_content(text) {
        ctx.switch_pending.store(false, Ordering::Release);
        ctx.hud.dismiss();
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
        ctx.switch_pending.store(false, Ordering::Release);
        ctx.hud.dismiss();
        return;
    }

    if let Ok(mut q) = ctx.queue.lock() {
        q.clear();
        q.extend(split.sentences);
    }

    let gen_id = ctx.player.begin_session();
    let mut first_audio_logged = false;
    let mut sentence_index = 0usize;
    let mut max_inter_sentence_gap_ms = 0u64;
    let mut failed = false;
    let mut hud_failure: Option<&'static str> = None;

    set_active_source(
        &ctx.active_source,
        Some(SpeakingSource::Selection(text.to_string())),
    );
    set_speaking_state(&ctx.app, &ctx.state, &ctx.tray, SpeechState::Speaking);
    let hud_epoch = ctx.hud.show_speaking();
    // The worker is now the active read, so the hotkey must stop treating the
    // press window as a pending switch.
    ctx.switch_pending.store(false, Ordering::Release);

    if beep {
        if let Err(err) = ctx.player.enqueue(gen_id, beep_segment(options.volume)) {
            tracing::warn!(error = %err, "Could not queue the opening beep");
        }
    }

    loop {
        if ctx.player.current_generation() != gen_id {
            break;
        }

        let next_sentence = ctx.queue.lock().ok().and_then(|mut q| q.pop_front());
        let Some(sentence) = next_sentence else {
            break;
        };

        // Bound lookahead so we stay ahead of the audio output without over-buffering on long texts.
        while ctx.player.current_generation() == gen_id
            && ctx.player.queued_len(gen_id) >= MAX_LOOKAHEAD_SEGMENTS
        {
            thread::sleep(Duration::from_millis(15));
        }

        if ctx.player.current_generation() != gen_id {
            break;
        }

        let synth_res = supervisor.synthesize_with_recovery(&sentence, options, || {
            notify_user(&ctx.app, "Voice engine stopped");
        });

        if ctx.player.current_generation() != gen_id {
            break;
        }

        match synth_res {
            Ok(segment) => {
                let queued_before = ctx.player.queued_len(gen_id);
                if let Err(err) = ctx.player.enqueue(gen_id, segment) {
                    tracing::error!(error = %err, "Failed to enqueue audio segment");
                    failed = true;
                    break;
                }

                if !first_audio_logged {
                    let first_audio_ms = request_start.elapsed().as_millis() as u64;
                    tracing::info!(
                        text_len = split.used_chars,
                        sentence_index,
                        first_audio_ms,
                        "Streaming read started"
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
                if sentence_pause_ms > 0 && ctx.queue.lock().map(|q| !q.is_empty()).unwrap_or(false)
                {
                    if let Err(err) = ctx
                        .player
                        .enqueue(gen_id, silence_segment(sentence_pause_ms))
                    {
                        tracing::error!(error = %err, "Failed to enqueue the sentence pause");
                        failed = true;
                        break;
                    }
                }
                sentence_index += 1;
            }
            Err(err) => {
                tracing::error!(error = %err, "Speech synthesis failed");
                match err {
                    EngineError::Dead(_) => {
                        ctx.engine_failed.store(true, Ordering::Release);
                        hud_failure = Some("Voice engine stopped");
                    }
                    EngineError::Synthesis(_) => {
                        notify_user(&ctx.app, "Speech failed");
                        hud_failure = Some("Speech failed");
                    }
                }
                failed = true;
                break;
            }
        }
    }

    ctx.player.wait_until_finished(gen_id);

    // Close the read with the same beep, but only when it finished normally.
    // A stop (generation changed) or a failure must stay silent.
    if beep && !failed && sentence_index > 0 && ctx.player.current_generation() == gen_id {
        if let Err(err) = ctx.player.enqueue(gen_id, beep_segment(options.volume)) {
            tracing::warn!(error = %err, "Could not queue the closing beep");
        } else {
            ctx.player.wait_until_finished(gen_id);
        }
    }

    if let Ok(mut q) = ctx.queue.lock() {
        q.clear();
    }
    set_idle_state(&ctx.app, &ctx.state, &ctx.tray, &ctx.active_source);
    ctx.hud.finish_reading(hud_epoch, hud_failure);
    tracing::info!(
        sentences_played = sentence_index,
        max_inter_sentence_gap_ms,
        "Streaming read finished"
    );
}

/// Find a shipped catalog: app resources first, then the source tree, then
/// the app data folder (for a hand-placed copy).
fn resolve_catalog_path(
    file_name: &str,
    resource_dir: Option<&PathBuf>,
    app_dir: &Path,
) -> PathBuf {
    if let Some(dir) = resource_dir {
        let candidate = platform::strip_windows_verbatim(dir.join(file_name));
        if candidate.is_file() {
            return candidate;
        }
    }

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(file_name);
    if manifest.is_file() {
        return manifest;
    }

    app_dir.join(file_name)
}

fn resolve_default_voice_path(app: &tauri::App, app_dir: &Path) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        let bundled = platform::strip_windows_verbatim(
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
            let next_to_exe = platform::strip_windows_verbatim(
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
                        match guard.as_ref() {
                            Some(runtime) => runtime.handle_hotkey_pressed(),
                            None => {
                                notify_user(app_handle, "No voice installed — open Settings");
                                if let Some(hud) = app_handle.try_state::<Arc<Hud>>() {
                                    hud.inner()
                                        .press_error("No voice installed — open Settings");
                                }
                            }
                        }
                    }
                }
            }
        })
        .map_err(|err| format!("Could not register hotkey: {err}"))?;

    tracing::info!(hotkey = hotkey_str, "Global hotkey registered");
    Ok(())
}

pub(crate) fn register_dictation_hotkey(app: &AppHandle, hotkey_str: &str) -> Result<(), String> {
    let shortcut =
        Shortcut::from_str(hotkey_str).map_err(|err| format!("Invalid dictation hotkey: {err}"))?;

    app.global_shortcut()
        .on_shortcut(shortcut, |app_handle, _shortcut, event| {
            if let Some(state) =
                app_handle.try_state::<Mutex<Option<dictation::runtime::DictationRuntime>>>()
            {
                if let Ok(guard) = state.lock() {
                    if let Some(runtime) = guard.as_ref() {
                        match event.state {
                            ShortcutState::Pressed => runtime.handle_pressed(),
                            ShortcutState::Released => runtime.handle_released(),
                        }
                    }
                }
            }
        })
        .map_err(|err| format!("Could not register dictation hotkey: {err}"))?;

    tracing::info!(hotkey = hotkey_str, "Dictation hotkey registered");
    Ok(())
}

/// Stop and drop the running speech runtime, if any.
pub(crate) fn stop_speech_runtime(app: &AppHandle) {
    if let Some(holder) = app.try_state::<Mutex<Option<SpeechRuntime>>>() {
        if let Ok(mut guard) = holder.lock() {
            if let Some(mut runtime) = guard.take() {
                runtime.shutdown();
            }
        }
    }
}

/// Start the dictation worker for the first time or after Dictation is enabled.
pub(crate) fn start_dictation_runtime(app: &AppHandle) -> Result<(), String> {
    let hud = app
        .try_state::<Arc<Hud>>()
        .map(|state| Arc::clone(state.inner()))
        .ok_or_else(|| "The HUD is not available.".to_string())?;
    let runtime = dictation::runtime::DictationRuntime::start(app.clone(), hud)?;
    let holder = app
        .try_state::<Mutex<Option<dictation::runtime::DictationRuntime>>>()
        .ok_or_else(|| "The dictation state is not available.".to_string())?;
    let mut guard = holder
        .lock()
        .map_err(|_| "The dictation state is unavailable.".to_string())?;
    *guard = Some(runtime);
    Ok(())
}

/// Stop and drop the running dictation worker, if any.
pub(crate) fn stop_dictation_runtime(app: &AppHandle) {
    if let Some(holder) = app.try_state::<Mutex<Option<dictation::runtime::DictationRuntime>>>() {
        if let Ok(mut guard) = holder.lock() {
            if let Some(mut runtime) = guard.take() {
                runtime.shutdown();
            }
        }
    }
}

/// Start the speech engine for `model_path` after a voice is installed.
///
/// Used when the app started with no voice and the user downloads or picks
/// one. On failure nothing is replaced, so the previous state is kept.
pub(crate) fn start_speech_runtime(
    app: &AppHandle,
    settings: &AppSettings,
    model_path: PathBuf,
) -> Result<(), String> {
    let tray = app
        .tray_by_id("main-tray")
        .ok_or_else(|| "The tray icon is not available.".to_string())?;
    let hud = app
        .try_state::<Arc<Hud>>()
        .map(|state| Arc::clone(state.inner()))
        .ok_or_else(|| "The HUD is not available.".to_string())?;

    let runtime = SpeechRuntime::start(
        app.clone(),
        tray,
        settings.python_exe.clone(),
        settings.python_path.clone(),
        model_path,
        Arc::clone(&settings.live),
        hud,
    )?;

    let holder = app
        .try_state::<Mutex<Option<SpeechRuntime>>>()
        .ok_or_else(|| "The speech state is not available.".to_string())?;
    let mut guard = holder
        .lock()
        .map_err(|_| "The speech state is unavailable.".to_string())?;
    *guard = Some(runtime);
    Ok(())
}

/// Build and run the tray-only Tauri application.
pub fn run() -> Result<(), Box<dyn Error>> {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            // A second launch (desktop shortcut, Start menu) opens Settings in
            // the copy that is already running.
            tracing::info!("Second instance detected; opening settings in the running app");
            if let Err(err) = settings::open_window(app) {
                tracing::error!(error = %err, "Failed to open settings window");
            }
        }))
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            settings::get_settings,
            settings::save_settings,
            settings::close_settings,
            settings::reset_settings,
            settings::list_voices,
            settings::preview_voice,
            settings::select_voice,
            settings::open_link,
            settings::remove_unused_files,
            download::download_voice,
            download::cancel_download,
            download::preview_sample,
            download::download_dictation_model
        ])
        .setup(|app| {
            let app_dir = config::resolve_app_dir(
                std::env::var_os("APPDATA").as_deref(),
                std::env::var_os("LOCALAPPDATA").as_deref(),
            );
            let config_path = app_dir.join("config.json");
            let default_voice_path = resolve_default_voice_path(app, &app_dir);

            let mut config_warnings = Vec::new();
            let mut loaded_cfg = match config::load_or_create(&config_path, &default_voice_path) {
                Ok(outcome) => {
                    tracing::info!(
                        config_path = %config_path.display(),
                        created = outcome.created_default_file,
                        hotkey = %outcome.config.hotkey,
                        speed = outcome.config.speed,
                        length_scale = outcome.config.piper_length_scale(),
                        volume = outcome.config.volume,
                        max_chars = outcome.config.max_chars,
                        beep = outcome.config.beep,
                        usage_mode = outcome.config.usage_mode.as_str(),
                        "Loaded configuration"
                    );
                    config_warnings = outcome.warnings;
                    outcome.config
                }
                Err(err) => {
                    tracing::error!(error = %err, "Failed to load configuration");
                    Config::default_with_voice(&default_voice_path)
                }
            };

            let live = Arc::new(Mutex::new(LiveSettings::new(
                loaded_cfg.piper_length_scale(),
                loaded_cfg.volume as f32,
                loaded_cfg.max_chars,
                loaded_cfg.beep,
                loaded_cfg.sentence_pause_ms,
            )));

            let voices_dir = app_dir.join("voices");
            if let Err(err) = std::fs::create_dir_all(&voices_dir) {
                tracing::warn!(error = %err, "Failed to create voices folder");
            }
            let resource_dir = app.path().resource_dir().ok();
            let mut voice_dirs = vec![voices_dir.clone()];
            if let Some(dir) = resource_dir.as_ref() {
                voice_dirs.push(platform::strip_windows_verbatim(dir.join("voices")));
            }

            let removed_partials = download::purge_partials(&voices_dir);
            if removed_partials > 0 {
                tracing::info!(removed_partials, "Removed partial voice downloads");
            }

            let models_dir = app_dir.join("models");
            if let Err(err) = std::fs::create_dir_all(&models_dir) {
                tracing::warn!(error = %err, "Failed to create dictation models folder");
            }
            let removed_model_partials = download::purge_partials(&models_dir);
            if removed_model_partials > 0 {
                tracing::info!(
                    removed_partials = removed_model_partials,
                    "Removed partial dictation model downloads"
                );
            }

            let (python_exe, python_path) =
                PiperEngine::resolve_python_env(resource_dir.as_deref(), Some(&app_dir));

            let catalog_path =
                resolve_catalog_path(catalog::CATALOG_FILE_NAME, resource_dir.as_ref(), &app_dir);
            let voice_catalog = match catalog::VoiceCatalog::load(&catalog_path) {
                Ok((voice_catalog, warnings)) => {
                    for warning in &warnings {
                        tracing::warn!(
                            catalog = %catalog_path.display(),
                            reason = %warning,
                            "Skipped an invalid voice catalog entry"
                        );
                    }
                    tracing::info!(
                        catalog = %catalog_path.display(),
                        entries = voice_catalog.entries().len(),
                        "Loaded voice catalog"
                    );
                    for entry in voice_catalog.entries() {
                        tracing::info!(
                            id = %entry.id,
                            name = %entry.name,
                            language = %entry.language,
                            quality = %entry.quality,
                            speaker = entry.speaker,
                            bytes = entry.size_bytes,
                            "Voice available to install"
                        );
                    }
                    voice_catalog
                }
                Err(err) => {
                    tracing::warn!(
                        catalog = %catalog_path.display(),
                        error = %err,
                        "Voice catalog could not be loaded"
                    );
                    catalog::VoiceCatalog::default()
                }
            };

            let dictation_catalog_path = resolve_catalog_path(
                dictation::catalog::CATALOG_FILE_NAME,
                resource_dir.as_ref(),
                &app_dir,
            );
            let dictation_catalog =
                match dictation::catalog::DictationCatalog::load(&dictation_catalog_path) {
                    Ok((dictation_catalog, warnings)) => {
                        for warning in &warnings {
                            tracing::warn!(
                                catalog = %dictation_catalog_path.display(),
                                reason = %warning,
                                "Skipped an invalid dictation model catalog entry"
                            );
                        }
                        tracing::info!(
                            catalog = %dictation_catalog_path.display(),
                            entries = dictation_catalog.entries().len(),
                            "Loaded dictation model catalog"
                        );
                        dictation_catalog
                    }
                    Err(err) => {
                        tracing::warn!(
                            catalog = %dictation_catalog_path.display(),
                            error = %err,
                            "Dictation model catalog could not be loaded"
                        );
                        dictation::catalog::DictationCatalog::default()
                    }
                };

            let (dictation_model, model_warning) = dictation_catalog
                .resolve_configured(&loaded_cfg.dictation_model, config::DEFAULT_DICTATION_MODEL);
            loaded_cfg.dictation_model = dictation_model;
            if let Some(message) = model_warning {
                tracing::warn!("{message}");
                config_warnings.push(message);
            }
            if !config_warnings.is_empty() {
                notify_user(app.handle(), &config_warnings.join("\n"));
            }

            app.manage(AppSettings {
                config: Mutex::new(loaded_cfg.clone()),
                config_path: config_path.clone(),
                live: Arc::clone(&live),
                voice_dirs,
                voices_dir: voices_dir.clone(),
                catalog: voice_catalog,
                models_dir: models_dir.clone(),
                dictation_catalog,
                python_exe: python_exe.clone(),
                python_path: python_path.clone(),
                default_voice_path: default_voice_path.clone(),
            });
            let hud = Hud::create(app.handle());
            app.manage(Arc::clone(&hud));
            app.manage(Arc::new(download::DownloadManager::new()));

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

            let model_path = PathBuf::from(&loaded_cfg.voice_model_path);
            let reading_enabled = loaded_cfg.usage_mode.reading_enabled();
            let dictation_enabled = loaded_cfg.usage_mode.dictation_enabled();
            let runtime = if !reading_enabled {
                tracing::info!("Reading is off in the saved usage mode");
                None
            } else {
                let voice_ready = crate::voices::validate_voice_path(&model_path).is_ok();
                if voice_ready {
                    match SpeechRuntime::start(
                        app.handle().clone(),
                        tray,
                        python_exe.clone(),
                        python_path.clone(),
                        model_path.clone(),
                        live,
                        Arc::clone(&hud),
                    ) {
                        Ok(runtime) => {
                            if std::env::var_os("SPEAKIT_STARTUP_SAMPLE").is_some() {
                                runtime.speak("SpeakIt is ready.".to_string());
                            }
                            Some(runtime)
                        }
                        Err(err) => {
                            tracing::error!(error = %err, "Failed to start speech runtime");
                            notify_user(app.handle(), "Voice engine stopped");
                            None
                        }
                    }
                } else {
                    // No voice installed: keep the tray app running, open the
                    // catalog, and never download anything without the user's ask.
                    tracing::warn!(
                        voice = %model_path.display(),
                        "No voice installed; waiting for a voice download"
                    );
                    notify_user(app.handle(), "No voice installed — open Settings");
                    None
                }
            };
            app.manage(Mutex::new(runtime));

            let dictation_runtime = if dictation_enabled {
                match dictation::runtime::DictationRuntime::start(
                    app.handle().clone(),
                    Arc::clone(&hud),
                ) {
                    Ok(runtime) => Some(runtime),
                    Err(err) => {
                        tracing::error!(error = %err, "Failed to start dictation runtime");
                        notify_user(app.handle(), "Dictation unavailable");
                        None
                    }
                }
            } else {
                tracing::info!("Dictation is off in the saved usage mode");
                None
            };
            app.manage(Mutex::new(dictation_runtime));

            let hotkey_str = loaded_cfg.hotkey.clone();
            let dictation_hotkey_str = loaded_cfg.dictation_hotkey.clone();
            if reading_enabled {
                if let Err(err) = register_global_hotkey(app.handle(), &hotkey_str) {
                    tracing::error!(error = %err, "Failed to register global hotkey");
                    notify_user(app.handle(), "Hotkey in use: change it in Settings");
                }
            }
            if dictation_enabled {
                if let Err(err) = register_dictation_hotkey(app.handle(), &dictation_hotkey_str) {
                    tracing::error!(error = %err, "Failed to register dictation hotkey");
                    notify_user(
                        app.handle(),
                        "Dictation hotkey in use: change it in Settings",
                    );
                }
            }

            if loaded_cfg.autostart {
                match std::env::current_exe() {
                    Ok(exe_path) => {
                        if let Err(err) = platform::set_autostart(true, &exe_path) {
                            tracing::warn!(
                                error = %err,
                                "Could not refresh the Windows startup entry"
                            );
                            notify_user(app.handle(), "Could not update the Windows startup entry");
                        }
                    }
                    Err(err) => {
                        tracing::warn!(
                            error = %err,
                            "Could not resolve the executable path for autostart"
                        );
                        notify_user(app.handle(), "Could not update the Windows startup entry");
                    }
                }
            }

            // A sign-in launch stays in the tray without opening a window; a
            // user launch (desktop shortcut, Start menu) opens Settings.
            if platform::launched_by_autostart() {
                tracing::info!("Started by Windows at sign-in; staying in the tray");
            } else if let Err(err) = settings::open_window(app.handle()) {
                tracing::error!(error = %err, "Failed to open settings window");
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
            // Stop a running download and remove its partial files. A crash can
            // still leave one behind; `purge_partials` runs again at startup.
            if let Some(manager) = app_handle.try_state::<Arc<download::DownloadManager>>() {
                manager.cancel(None);
            }
            if let Some(settings) = app_handle.try_state::<AppSettings>() {
                let removed = download::purge_partials(&settings.voices_dir);
                if removed > 0 {
                    tracing::info!(removed, "Removed partial downloads on exit");
                }
                let removed_models = download::purge_partials(&settings.models_dir);
                if removed_models > 0 {
                    tracing::info!(
                        removed = removed_models,
                        "Removed partial model downloads on exit"
                    );
                }
            }
            if let Some(state) = app_handle.try_state::<Mutex<Option<SpeechRuntime>>>() {
                if let Ok(mut guard) = state.lock() {
                    if let Some(mut runtime) = guard.take() {
                        runtime.shutdown();
                    }
                }
            }
            if let Some(state) =
                app_handle.try_state::<Mutex<Option<dictation::runtime::DictationRuntime>>>()
            {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Result<SelectionOutcome, SelectionError> {
        Ok(SelectionOutcome::Text(value.to_string()))
    }

    #[test]
    fn different_selection_starts_a_new_read() {
        assert_eq!(
            decide_after_capture(text("new text"), Some("old text")),
            CaptureAction::Speak("new text".to_string())
        );
    }

    #[test]
    fn same_selection_stays_stopped() {
        assert_eq!(
            decide_after_capture(text("same text"), Some("same text")),
            CaptureAction::StayStopped {
                text_len: Some("same text".chars().count())
            }
        );
    }

    #[test]
    fn same_text_while_idle_reads_normally() {
        assert_eq!(
            decide_after_capture(text("same text"), None),
            CaptureAction::Speak("same text".to_string())
        );
    }

    #[test]
    fn exact_match_is_not_whitespace_normalized() {
        assert_eq!(
            decide_after_capture(text("a  b"), Some("a b")),
            CaptureAction::Speak("a  b".to_string())
        );
    }

    #[test]
    fn no_selection_while_switching_stays_silent() {
        assert_eq!(
            decide_after_capture(Ok(SelectionOutcome::NoneSelected), Some("old")),
            CaptureAction::StayStopped { text_len: None }
        );
    }

    #[test]
    fn no_selection_while_idle_shows_the_tooltip() {
        assert_eq!(
            decide_after_capture(Ok(SelectionOutcome::NoneSelected), None),
            CaptureAction::NoTextSelected
        );
    }

    #[test]
    fn clipboard_busy_shows_the_error_tooltip_for_both_paths() {
        assert_eq!(
            decide_after_capture(Err(SelectionError::ClipboardBusy), Some("old")),
            CaptureAction::ClipboardBusy
        );
        assert_eq!(
            decide_after_capture(Err(SelectionError::ClipboardBusy), None),
            CaptureAction::ClipboardBusy
        );
    }

    #[test]
    fn other_capture_errors_are_logged() {
        assert_eq!(
            decide_after_capture(Err(SelectionError::Other("boom".to_string())), None),
            CaptureAction::LogFailure("boom".to_string())
        );
    }
}
