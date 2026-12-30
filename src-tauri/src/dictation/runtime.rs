//! Dictation orchestration: hold or toggle the hotkey to record, the worker
//! transcribes locally, and the text is pasted at the cursor or put on the
//! clipboard.
//!
//! Only lengths, sample counts and durations are logged; the transcript and
//! audio never leave memory.

use crate::config::{
    DictationMode, DictationOutput, DEFAULT_DICTATION_MODE, DEFAULT_DICTATION_OUTPUT,
    DEFAULT_DICTATION_SOUND_CUE, DEFAULT_DICTATION_TRAILING_SPACE,
};
use crate::dictation::capture::{
    has_speech, AudioRecorder, CaptureError, MicrophoneRecorder, TARGET_SAMPLE_RATE,
};
use crate::dictation::engine::{TranscriptionEngine, WhisperEngine};
use crate::hud::Hud;
use crate::platform::{self, InsertError, TextInserter};
use crate::settings::AppSettings;
use crate::speech::player::{beep_segment, AudioPlayer};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use tauri::{AppHandle, Manager};

/// HUD error messages from ADR 0005.
pub const NO_MODEL_MESSAGE: &str = "No dictation model — open Settings";
pub const MICROPHONE_MESSAGE: &str = "Microphone unavailable";
pub const NO_SPEECH_MESSAGE: &str = "No speech detected";
pub const DICTATION_FAILED_MESSAGE: &str = "Dictation failed";
pub const CLIPBOARD_BUSY_MESSAGE: &str = "Clipboard busy";
pub const INSERT_FAILED_MESSAGE: &str = "Insert failed";
pub const COPY_FAILED_MESSAGE: &str = "Copy failed";

enum DictationCmd {
    Transcribe {
        model_path: PathBuf,
        samples: Vec<f32>,
        trailing_space: bool,
        output: DictationOutput,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Recording,
    Transcribing,
}

struct DictationSettings {
    mode: DictationMode,
    microphone: String,
    sound_cue: bool,
    trailing_space: bool,
    output: DictationOutput,
    volume: f32,
}

impl Default for DictationSettings {
    fn default() -> Self {
        Self {
            mode: DEFAULT_DICTATION_MODE,
            microphone: String::new(),
            sound_cue: DEFAULT_DICTATION_SOUND_CUE,
            trailing_space: DEFAULT_DICTATION_TRAILING_SPACE,
            output: DEFAULT_DICTATION_OUTPUT,
            volume: 1.0,
        }
    }
}

struct ActiveOptions {
    mode: DictationMode,
    model_path: PathBuf,
    sound_cue: bool,
    trailing_space: bool,
    output: DictationOutput,
    volume: f32,
}

struct RuntimeState {
    phase: Phase,
    recorder: Option<Box<dyn AudioRecorder>>,
    active: Option<ActiveOptions>,
}

/// Hold-to-talk controller shared by the dictation hotkey and the worker.
pub struct DictationRuntime {
    app: AppHandle,
    hud: Arc<Hud>,
    tx: Sender<DictationCmd>,
    state: Arc<Mutex<RuntimeState>>,
    worker: Option<JoinHandle<()>>,
}

impl DictationRuntime {
    /// Start the dedicated transcription worker. The Whisper model itself is
    /// loaded lazily on the first dictation, so startup stays fast and offline.
    pub fn start(app: AppHandle, hud: Arc<Hud>) -> Result<Self, String> {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(RuntimeState {
            phase: Phase::Idle,
            recorder: None,
            active: None,
        }));
        let worker_hud = Arc::clone(&hud);
        let worker_state = Arc::clone(&state);
        let worker = thread::Builder::new()
            .name("speakit-dictation".to_string())
            .spawn(move || run_worker(worker_hud, worker_state, rx))
            .map_err(|err| format!("Failed to spawn dictation worker: {err}"))?;

        Ok(Self {
            app,
            hud,
            tx,
            state,
            worker: Some(worker),
        })
    }

    /// Hotkey pressed: start recording, or stop it in toggle mode.
    pub fn handle_pressed(&self) {
        let settings = current_settings(&self.app);
        let Ok(mut state) = self.state.lock() else {
            tracing::error!("Dictation state is unavailable");
            return;
        };
        match state.phase {
            Phase::Recording => {
                let mode = state
                    .active
                    .as_ref()
                    .map_or(settings.mode, |active| active.mode);
                if mode == DictationMode::Toggle {
                    self.stop_recording(&mut state);
                } else {
                    tracing::info!(phase = ?state.phase, "Ignoring dictation hotkey while busy");
                }
                return;
            }
            Phase::Transcribing => {
                tracing::info!(phase = ?state.phase, "Ignoring dictation hotkey while busy");
                return;
            }
            Phase::Idle => {}
        }

        let Some(model_path) = resolve_model_path(&self.app) else {
            tracing::warn!("Dictation hotkey pressed without an installed model");
            self.hud.press_error(NO_MODEL_MESSAGE);
            return;
        };

        let mut recorder = Box::new(MicrophoneRecorder::new(Some(settings.microphone.clone())));
        if let Err(err) = recorder.start() {
            tracing::error!(?err, "Could not start microphone capture");
            self.hud.press_error(MICROPHONE_MESSAGE);
            return;
        }

        state.phase = Phase::Recording;
        state.recorder = Some(recorder);
        state.active = Some(ActiveOptions {
            mode: settings.mode,
            model_path,
            sound_cue: settings.sound_cue,
            trailing_space: settings.trailing_space,
            output: settings.output,
            volume: settings.volume,
        });
        self.hud.show_listening();
        if settings.sound_cue {
            play_cue(settings.volume);
        }
    }

    /// Hotkey released: stop recording in hold mode and hand the audio to the
    /// worker. Releases are ignored in toggle mode.
    pub fn handle_released(&self) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.phase != Phase::Recording {
            return;
        }
        let mode = state
            .active
            .as_ref()
            .map_or(DictationMode::Hold, |active| active.mode);
        if mode == DictationMode::Toggle {
            return;
        }
        self.stop_recording(&mut state);
    }

    fn stop_recording(&self, state: &mut RuntimeState) {
        let active = state.active.take();
        let mut recorder = state.recorder.take();
        let stop_result = match recorder.take() {
            Some(mut rec) => rec.stop(),
            None => Err(CaptureError::State),
        };

        if let Some(active) = active.as_ref() {
            if active.sound_cue {
                play_cue(active.volume);
            }
        }

        let samples = match stop_result {
            Ok(samples) => samples,
            Err(err) => {
                tracing::error!(?err, "Microphone capture failed");
                state.phase = Phase::Idle;
                self.hud.show_error(MICROPHONE_MESSAGE);
                return;
            }
        };

        let duration_ms = samples.len() as u64 * 1000 / u64::from(TARGET_SAMPLE_RATE);
        if !has_speech(&samples) {
            tracing::info!(
                samples = samples.len(),
                duration_ms,
                "Dictation clip was too short or silent"
            );
            state.phase = Phase::Idle;
            self.hud.show_error(NO_SPEECH_MESSAGE);
            return;
        }

        let Some(active) = active else {
            state.phase = Phase::Idle;
            self.hud.show_error(DICTATION_FAILED_MESSAGE);
            return;
        };

        state.phase = Phase::Transcribing;
        self.hud.show_transcribing();
        tracing::info!(
            samples = samples.len(),
            duration_ms,
            "Dictation recording stopped"
        );

        if self
            .tx
            .send(DictationCmd::Transcribe {
                model_path: active.model_path,
                samples,
                trailing_space: active.trailing_space,
                output: active.output,
            })
            .is_err()
        {
            tracing::error!("Dictation worker is unreachable");
            state.phase = Phase::Idle;
            self.hud.show_error(DICTATION_FAILED_MESSAGE);
        }
    }

    /// Stop any recording and join the worker thread.
    pub fn shutdown(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            if let Some(mut recorder) = state.recorder.take() {
                recorder.cancel();
            }
            state.phase = Phase::Idle;
            state.active = None;
        }
        let _ = self.tx.send(DictationCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for DictationRuntime {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn resolve_model_path(app: &AppHandle) -> Option<PathBuf> {
    let settings = app.try_state::<AppSettings>()?;
    let config = settings.config.lock().ok()?;
    settings
        .dictation_catalog
        .installed_model_path(&config.dictation_model, &settings.models_dir)
}

fn current_settings(app: &AppHandle) -> DictationSettings {
    let Some(settings) = app.try_state::<AppSettings>() else {
        return DictationSettings::default();
    };
    let Ok(config) = settings.config.lock() else {
        return DictationSettings::default();
    };
    DictationSettings {
        mode: config.dictation_mode,
        microphone: config.dictation_microphone.clone(),
        sound_cue: config.dictation_sound_cue,
        trailing_space: config.dictation_trailing_space,
        output: config.dictation_output,
        volume: config.volume as f32,
    }
}

fn play_cue(volume: f32) {
    let spawned = thread::Builder::new()
        .name("speakit-dictation-cue".to_string())
        .spawn(move || {
            let result = (|| -> Result<(), String> {
                let player = AudioPlayer::new()?;
                let generation = player.begin_session();
                player.enqueue(generation, beep_segment(volume))?;
                player.wait_until_finished(generation);
                Ok(())
            })();
            if let Err(err) = result {
                tracing::warn!(error = %err, "Dictation sound cue skipped");
            }
        });
    if let Err(err) = spawned {
        tracing::warn!(error = %err, "Failed to spawn dictation cue thread");
    }
}

fn run_worker(hud: Arc<Hud>, state: Arc<Mutex<RuntimeState>>, rx: Receiver<DictationCmd>) {
    let mut engine = WhisperEngine::new();
    let mut inserter: Option<Box<dyn TextInserter>> = match platform::create_text_inserter() {
        Ok(inserter) => Some(inserter),
        Err(err) => {
            tracing::warn!(error = ?err, "Text insertion is unavailable");
            None
        }
    };

    while let Ok(cmd) = rx.recv() {
        match cmd {
            DictationCmd::Transcribe {
                model_path,
                samples,
                trailing_space,
                output,
            } => {
                let result = match inserter.as_mut() {
                    Some(inserter) => transcribe_and_insert(
                        &mut engine,
                        inserter.as_mut(),
                        &model_path,
                        &samples,
                        trailing_space,
                        output,
                    ),
                    None => DictationResult::InsertFailed("text inserter unavailable".to_string()),
                };
                finalize(&hud, &state, result);
            }
            DictationCmd::Shutdown => break,
        }
    }
}

/// Outcome of transcribing one clip and inserting or copying it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationResult {
    Inserted { text_len: usize },
    NoSpeech,
    Failed(String),
    ClipboardBusy,
    InsertFailed(String),
    CopyFailed(String),
}

/// Transcribe `samples` with `engine` and paste or copy the normalized text
/// with `inserter`. Failures never touch the clipboard or the target app
/// because the output call is only made for a non-empty transcript.
pub fn transcribe_and_insert(
    engine: &mut dyn TranscriptionEngine,
    inserter: &mut dyn TextInserter,
    model_path: &Path,
    samples: &[f32],
    trailing_space: bool,
    output: DictationOutput,
) -> DictationResult {
    let started = Instant::now();
    let raw = match engine.transcribe(model_path, samples) {
        Ok(raw) => raw,
        Err(err) => {
            tracing::error!(error = %err, "Dictation transcription failed");
            return DictationResult::Failed(err.to_string());
        }
    };

    let Some(mut text) = normalize_transcript(&raw) else {
        tracing::info!("Dictation produced no text");
        return DictationResult::NoSpeech;
    };
    if trailing_space {
        text.push(' ');
    }
    let text_len = text.chars().count();
    let transcribe_ms = started.elapsed().as_millis() as u64;
    let insert_started = Instant::now();
    let copy_only = output == DictationOutput::Clipboard;

    let result = if copy_only {
        inserter.copy_text(&text)
    } else {
        inserter.insert_text(&text)
    };

    match result {
        Ok(()) => {
            tracing::info!(
                text_len,
                transcribe_ms,
                output = output.as_str(),
                insert_ms = insert_started.elapsed().as_millis() as u64,
                "Dictation delivered"
            );
            DictationResult::Inserted { text_len }
        }
        Err(InsertError::ClipboardBusy) => {
            tracing::warn!(
                text_len,
                transcribe_ms,
                output = output.as_str(),
                "Dictation skipped: clipboard busy"
            );
            DictationResult::ClipboardBusy
        }
        Err(InsertError::InsertFailed(err)) => {
            if copy_only {
                tracing::error!(
                    text_len,
                    transcribe_ms,
                    error = %err,
                    "Dictation copy failed"
                );
                DictationResult::CopyFailed(err)
            } else {
                tracing::error!(
                    text_len,
                    transcribe_ms,
                    error = %err,
                    "Dictation insert failed"
                );
                DictationResult::InsertFailed(err)
            }
        }
    }
}

/// Trim Whisper's surrounding whitespace and treat its blank-audio marker as
/// no transcript at all.
pub fn normalize_transcript(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("[BLANK_AUDIO]") {
        None
    } else {
        Some(trimmed.to_string())
    }
}

fn finalize(hud: &Hud, state: &Arc<Mutex<RuntimeState>>, result: DictationResult) {
    // Hold the state lock while updating the HUD so a new press cannot slip in
    // between the visual update and returning to Idle.
    let Ok(mut guard) = state.lock() else {
        return;
    };
    match result {
        DictationResult::Inserted { .. } => hud.show_inserted(),
        DictationResult::NoSpeech => hud.show_error(NO_SPEECH_MESSAGE),
        DictationResult::Failed(_) => hud.show_error(DICTATION_FAILED_MESSAGE),
        DictationResult::ClipboardBusy => hud.show_error(CLIPBOARD_BUSY_MESSAGE),
        DictationResult::InsertFailed(_) => hud.show_error(INSERT_FAILED_MESSAGE),
        DictationResult::CopyFailed(_) => hud.show_error(COPY_FAILED_MESSAGE),
    }
    guard.phase = Phase::Idle;
    guard.active = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dictation::engine::TranscriptionError;

    struct FakeEngine {
        result: Result<String, TranscriptionError>,
        calls: usize,
    }

    impl FakeEngine {
        fn returning(result: Result<&str, TranscriptionError>) -> Self {
            Self {
                result: result.map(str::to_string),
                calls: 0,
            }
        }
    }

    impl TranscriptionEngine for FakeEngine {
        fn transcribe(
            &mut self,
            _model_path: &Path,
            _samples_16k: &[f32],
        ) -> Result<String, TranscriptionError> {
            self.calls += 1;
            self.result.clone()
        }
    }

    struct FakeInserter {
        result: Result<(), InsertError>,
        inserted: Vec<String>,
        copied: Vec<String>,
    }

    impl FakeInserter {
        fn new(result: Result<(), InsertError>) -> Self {
            Self {
                result,
                inserted: Vec::new(),
                copied: Vec::new(),
            }
        }
    }

    impl TextInserter for FakeInserter {
        fn insert_text(&mut self, text: &str) -> Result<(), InsertError> {
            self.inserted.push(text.to_string());
            self.result.clone()
        }

        fn copy_text(&mut self, text: &str) -> Result<(), InsertError> {
            self.copied.push(text.to_string());
            self.result.clone()
        }
    }

    fn model() -> PathBuf {
        PathBuf::from("C:/models/ggml-base.en.bin")
    }

    #[test]
    fn trims_and_inserts_the_transcript() {
        let mut engine = FakeEngine::returning(Ok("  Hello dictated world.\n"));
        let mut inserter = FakeInserter::new(Ok(()));

        let result = transcribe_and_insert(
            &mut engine,
            &mut inserter,
            &model(),
            &[0.1; 16_000],
            false,
            DictationOutput::Paste,
        );

        assert_eq!(result, DictationResult::Inserted { text_len: 21 });
        assert_eq!(inserter.inserted, vec!["Hello dictated world."]);
        assert!(inserter.copied.is_empty());
        assert_eq!(engine.calls, 1);
    }

    #[test]
    fn adds_one_trailing_space_for_paste_and_clipboard_output() {
        let mut engine = FakeEngine::returning(Ok("  Hello there.\n"));

        let mut pasted = FakeInserter::new(Ok(()));
        let result = transcribe_and_insert(
            &mut engine,
            &mut pasted,
            &model(),
            &[0.1; 16_000],
            true,
            DictationOutput::Paste,
        );
        assert_eq!(result, DictationResult::Inserted { text_len: 13 });
        assert_eq!(pasted.inserted, vec!["Hello there. "]);

        let mut copied = FakeInserter::new(Ok(()));
        let result = transcribe_and_insert(
            &mut engine,
            &mut copied,
            &model(),
            &[0.1; 16_000],
            true,
            DictationOutput::Clipboard,
        );
        assert_eq!(result, DictationResult::Inserted { text_len: 13 });
        assert_eq!(copied.copied, vec!["Hello there. "]);
        assert!(copied.inserted.is_empty());
    }

    #[test]
    fn clipboard_output_copies_without_pasting() {
        let mut engine = FakeEngine::returning(Ok("Clipboard words."));
        let mut inserter = FakeInserter::new(Ok(()));

        let result = transcribe_and_insert(
            &mut engine,
            &mut inserter,
            &model(),
            &[0.1; 16_000],
            false,
            DictationOutput::Clipboard,
        );

        assert_eq!(result, DictationResult::Inserted { text_len: 16 });
        assert_eq!(inserter.copied, vec!["Clipboard words."]);
        assert!(inserter.inserted.is_empty());
    }

    #[test]
    fn empty_or_blank_transcript_never_inserts() {
        for raw in ["", "   \n\t ", "[BLANK_AUDIO]", " [blank_audio] "] {
            let mut engine = FakeEngine::returning(Ok(raw));
            let mut inserter = FakeInserter::new(Ok(()));

            let result = transcribe_and_insert(
                &mut engine,
                &mut inserter,
                &model(),
                &[0.1; 16_000],
                true,
                DictationOutput::Paste,
            );

            assert_eq!(result, DictationResult::NoSpeech, "raw: {raw:?}");
            assert!(inserter.inserted.is_empty(), "raw: {raw:?}");
            assert!(inserter.copied.is_empty(), "raw: {raw:?}");
        }
    }

    #[test]
    fn engine_error_fails_without_touching_the_target() {
        let mut engine =
            FakeEngine::returning(Err(TranscriptionError::Inference("boom".to_string())));
        let mut inserter = FakeInserter::new(Ok(()));

        let result = transcribe_and_insert(
            &mut engine,
            &mut inserter,
            &model(),
            &[0.1; 16_000],
            false,
            DictationOutput::Paste,
        );

        assert!(matches!(result, DictationResult::Failed(_)));
        assert!(inserter.inserted.is_empty());
        assert!(inserter.copied.is_empty());
    }

    #[test]
    fn clipboard_busy_and_insert_failures_are_reported_distinctly() {
        let mut engine = FakeEngine::returning(Ok("Some words."));
        let mut busy = FakeInserter::new(Err(InsertError::ClipboardBusy));
        assert_eq!(
            transcribe_and_insert(
                &mut engine,
                &mut busy,
                &model(),
                &[0.1; 16_000],
                false,
                DictationOutput::Paste
            ),
            DictationResult::ClipboardBusy
        );

        let mut engine = FakeEngine::returning(Ok("Some words."));
        let mut failing =
            FakeInserter::new(Err(InsertError::InsertFailed("paste denied".to_string())));
        assert_eq!(
            transcribe_and_insert(
                &mut engine,
                &mut failing,
                &model(),
                &[0.1; 16_000],
                false,
                DictationOutput::Paste
            ),
            DictationResult::InsertFailed("paste denied".to_string())
        );

        let mut engine = FakeEngine::returning(Ok("Some words."));
        let mut copy_failing = FakeInserter::new(Err(InsertError::InsertFailed(
            "clipboard denied".to_string(),
        )));
        assert_eq!(
            transcribe_and_insert(
                &mut engine,
                &mut copy_failing,
                &model(),
                &[0.1; 16_000],
                false,
                DictationOutput::Clipboard
            ),
            DictationResult::CopyFailed("clipboard denied".to_string())
        );
    }
}
