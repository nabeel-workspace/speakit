//! Hold-to-talk orchestration: press opens the microphone and shows the
//! listening HUD, release stops capture and hands the audio to a dedicated
//! worker thread, and the worker transcribes and inserts the text at the
//! active cursor.
//!
//! Only lengths, sample counts and durations are logged; the transcript and
//! audio never leave memory.

use crate::dictation::capture::{
    has_speech, AudioRecorder, CaptureError, MicrophoneRecorder, TARGET_SAMPLE_RATE,
};
use crate::dictation::engine::{TranscriptionEngine, WhisperEngine};
use crate::hud::Hud;
use crate::platform::{self, InsertError, TextInserter};
use crate::settings::AppSettings;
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

enum DictationCmd {
    Transcribe {
        model_path: PathBuf,
        samples: Vec<f32>,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Idle,
    Recording,
    Transcribing,
}

struct RuntimeState {
    phase: Phase,
    recorder: Option<Box<dyn AudioRecorder>>,
    model_path: Option<PathBuf>,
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
            model_path: None,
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

    /// Hotkey pressed: start recording unless a dictation is already running.
    pub fn handle_pressed(&self) {
        let Ok(mut state) = self.state.lock() else {
            tracing::error!("Dictation state is unavailable");
            return;
        };
        if state.phase != Phase::Idle {
            tracing::info!(phase = ?state.phase, "Ignoring dictation hotkey while busy");
            return;
        }

        let Some(model_path) = resolve_model_path(&self.app) else {
            tracing::warn!("Dictation hotkey pressed without an installed model");
            self.hud.press_error(NO_MODEL_MESSAGE);
            return;
        };

        let mut recorder = Box::new(MicrophoneRecorder::new());
        if let Err(err) = recorder.start() {
            tracing::error!(?err, "Could not start microphone capture");
            self.hud.press_error(MICROPHONE_MESSAGE);
            return;
        }

        state.phase = Phase::Recording;
        state.recorder = Some(recorder);
        state.model_path = Some(model_path);
        self.hud.show_listening();
    }

    /// Hotkey released: stop recording and hand the audio to the worker.
    pub fn handle_released(&self) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        if state.phase != Phase::Recording {
            return;
        }

        let model_path = state.model_path.take();
        let mut recorder = state.recorder.take();
        let stop_result = match recorder.take() {
            Some(mut rec) => rec.stop(),
            None => Err(CaptureError::State),
        };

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

        let Some(model_path) = model_path else {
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
                model_path,
                samples,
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
            state.model_path = None;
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
            } => {
                let result = match inserter.as_mut() {
                    Some(inserter) => {
                        transcribe_and_insert(&mut engine, inserter.as_mut(), &model_path, &samples)
                    }
                    None => DictationResult::InsertFailed("text inserter unavailable".to_string()),
                };
                finalize(&hud, &state, result);
            }
            DictationCmd::Shutdown => break,
        }
    }
}

/// Outcome of transcribing one clip and inserting it at the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DictationResult {
    Inserted { text_len: usize },
    NoSpeech,
    Failed(String),
    ClipboardBusy,
    InsertFailed(String),
}

/// Transcribe `samples` with `engine` and paste the normalized text with
/// `inserter`. Failures never touch the clipboard or the target app because
/// `insert_text` is only called for a non-empty transcript.
pub fn transcribe_and_insert(
    engine: &mut dyn TranscriptionEngine,
    inserter: &mut dyn TextInserter,
    model_path: &Path,
    samples: &[f32],
) -> DictationResult {
    let started = Instant::now();
    let raw = match engine.transcribe(model_path, samples) {
        Ok(raw) => raw,
        Err(err) => {
            tracing::error!(error = %err, "Dictation transcription failed");
            return DictationResult::Failed(err.to_string());
        }
    };

    let Some(text) = normalize_transcript(&raw) else {
        tracing::info!("Dictation produced no text");
        return DictationResult::NoSpeech;
    };
    let text_len = text.chars().count();
    let transcribe_ms = started.elapsed().as_millis() as u64;
    let insert_started = Instant::now();

    match inserter.insert_text(&text) {
        Ok(()) => {
            tracing::info!(
                text_len,
                transcribe_ms,
                insert_ms = insert_started.elapsed().as_millis() as u64,
                "Dictation inserted"
            );
            DictationResult::Inserted { text_len }
        }
        Err(InsertError::ClipboardBusy) => {
            tracing::warn!(
                text_len,
                transcribe_ms,
                "Dictation insert skipped: clipboard busy"
            );
            DictationResult::ClipboardBusy
        }
        Err(InsertError::InsertFailed(err)) => {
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
    }
    guard.phase = Phase::Idle;
    guard.model_path = None;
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
    }

    impl FakeInserter {
        fn new(result: Result<(), InsertError>) -> Self {
            Self {
                result,
                inserted: Vec::new(),
            }
        }
    }

    impl TextInserter for FakeInserter {
        fn insert_text(&mut self, text: &str) -> Result<(), InsertError> {
            self.inserted.push(text.to_string());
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

        let result = transcribe_and_insert(&mut engine, &mut inserter, &model(), &[0.1; 16_000]);

        assert_eq!(result, DictationResult::Inserted { text_len: 21 });
        assert_eq!(inserter.inserted, vec!["Hello dictated world."]);
        assert_eq!(engine.calls, 1);
    }

    #[test]
    fn empty_or_blank_transcript_never_inserts() {
        for raw in ["", "   \n\t ", "[BLANK_AUDIO]", " [blank_audio] "] {
            let mut engine = FakeEngine::returning(Ok(raw));
            let mut inserter = FakeInserter::new(Ok(()));

            let result =
                transcribe_and_insert(&mut engine, &mut inserter, &model(), &[0.1; 16_000]);

            assert_eq!(result, DictationResult::NoSpeech, "raw: {raw:?}");
            assert!(inserter.inserted.is_empty(), "raw: {raw:?}");
        }
    }

    #[test]
    fn engine_error_fails_without_touching_the_target() {
        let mut engine =
            FakeEngine::returning(Err(TranscriptionError::Inference("boom".to_string())));
        let mut inserter = FakeInserter::new(Ok(()));

        let result = transcribe_and_insert(&mut engine, &mut inserter, &model(), &[0.1; 16_000]);

        assert!(matches!(result, DictationResult::Failed(_)));
        assert!(inserter.inserted.is_empty());
    }

    #[test]
    fn clipboard_busy_and_insert_failures_are_reported_distinctly() {
        let mut engine = FakeEngine::returning(Ok("Some words."));
        let mut busy = FakeInserter::new(Err(InsertError::ClipboardBusy));
        assert_eq!(
            transcribe_and_insert(&mut engine, &mut busy, &model(), &[0.1; 16_000]),
            DictationResult::ClipboardBusy
        );

        let mut engine = FakeEngine::returning(Ok("Some words."));
        let mut failing =
            FakeInserter::new(Err(InsertError::InsertFailed("paste denied".to_string())));
        assert_eq!(
            transcribe_and_insert(&mut engine, &mut failing, &model(), &[0.1; 16_000]),
            DictationResult::InsertFailed("paste denied".to_string())
        );
    }
}
