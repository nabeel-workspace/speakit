//! Whisper transcription worker.
//!
//! `TranscriptionEngine` keeps Whisper behind a trait, parallel to the read
//! path's `SpeechEngine`. `WhisperEngine` lazily loads the selected model and
//! caches the context until the model path changes, so repeated dictations do
//! not reload the file.

use crate::dictation::capture::TARGET_SAMPLE_RATE;
use std::path::{Path, PathBuf};
use std::time::Instant;
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperState};

/// Errors returned by a transcription engine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscriptionError {
    /// The model file could not be loaded.
    Load(String),
    /// Inference failed after the model was loaded.
    Inference(String),
}

impl std::fmt::Display for TranscriptionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Load(msg) => write!(f, "Could not load dictation model: {msg}"),
            Self::Inference(msg) => write!(f, "Dictation inference failed: {msg}"),
        }
    }
}

impl std::error::Error for TranscriptionError {}

/// Abstraction over a local speech-to-text engine.
pub trait TranscriptionEngine: Send {
    /// Transcribe mono 16 kHz f32 audio with the model at `model_path`.
    fn transcribe(
        &mut self,
        model_path: &Path,
        samples_16k: &[f32],
    ) -> Result<String, TranscriptionError>;
}

struct LoadedModel {
    path: PathBuf,
    context: WhisperContext,
}

/// Offline Whisper engine backed by `whisper-rs` (CPU only).
pub struct WhisperEngine {
    loaded: Option<LoadedModel>,
}

impl WhisperEngine {
    pub fn new() -> Self {
        Self { loaded: None }
    }

    fn context_for(&mut self, model_path: &Path) -> Result<&WhisperContext, TranscriptionError> {
        let needs_load = self
            .loaded
            .as_ref()
            .is_none_or(|loaded| !same_path(&loaded.path, model_path));
        if needs_load {
            // Silence whisper.cpp's own stderr diagnostics: they include decoded
            // token text, and the transcript must never be printed or logged.
            whisper_rs::install_logging_hooks();
            let started = Instant::now();
            let mut params = whisper_rs::WhisperContextParameters::default();
            params.use_gpu(false);
            let context = WhisperContext::new_with_params(model_path, params).map_err(|err| {
                tracing::error!(
                    model = %model_path.display(),
                    error = %err,
                    "Could not load dictation model"
                );
                TranscriptionError::Load(err.to_string())
            })?;
            tracing::info!(
                model = %model_path.display(),
                load_ms = started.elapsed().as_millis() as u64,
                "Loaded dictation model"
            );
            self.loaded = Some(LoadedModel {
                path: model_path.to_path_buf(),
                context,
            });
        }
        self.loaded
            .as_ref()
            .map(|loaded| &loaded.context)
            .ok_or_else(|| TranscriptionError::Load("model context is not loaded".to_string()))
    }
}

impl Default for WhisperEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl TranscriptionEngine for WhisperEngine {
    fn transcribe(
        &mut self,
        model_path: &Path,
        samples_16k: &[f32],
    ) -> Result<String, TranscriptionError> {
        let context = self.context_for(model_path)?;
        let mut state = context
            .create_state()
            .map_err(|err| TranscriptionError::Inference(err.to_string()))?;
        run_inference(&mut state, samples_16k)
    }
}

fn run_inference(
    state: &mut WhisperState,
    samples_16k: &[f32],
) -> Result<String, TranscriptionError> {
    let mut params = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    params.set_language(Some("en"));
    params.set_n_threads(thread_count());
    params.set_translate(false);
    params.set_no_context(true);
    params.set_no_timestamps(true);
    params.set_print_special(false);
    params.set_print_progress(false);
    params.set_print_realtime(false);
    params.set_print_timestamps(false);

    let started = Instant::now();
    state
        .full(params, samples_16k)
        .map_err(|err| TranscriptionError::Inference(err.to_string()))?;

    let mut text = String::new();
    for segment in state.as_iter() {
        let piece = segment
            .to_str()
            .map_err(|err| TranscriptionError::Inference(err.to_string()))?;
        text.push_str(piece);
    }

    tracing::info!(
        samples = samples_16k.len(),
        audio_ms = samples_16k.len() as u64 * 1000 / u64::from(TARGET_SAMPLE_RATE),
        inference_ms = started.elapsed().as_millis() as u64,
        "Dictation transcription finished"
    );
    Ok(text)
}

fn thread_count() -> i32 {
    let available = std::thread::available_parallelism()
        .map(|count| count.get())
        .unwrap_or(2);
    i32::try_from(available.min(8)).unwrap_or(4)
}

fn same_path(left: &Path, right: &Path) -> bool {
    crate::platform::path_key(left) == crate::platform::path_key(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeEngine {
        result: Result<String, TranscriptionError>,
        calls: usize,
        last_samples: usize,
    }

    impl FakeEngine {
        fn returning(result: Result<&str, TranscriptionError>) -> Self {
            Self {
                result: result.map(str::to_string),
                calls: 0,
                last_samples: 0,
            }
        }
    }

    impl TranscriptionEngine for FakeEngine {
        fn transcribe(
            &mut self,
            _model_path: &Path,
            samples_16k: &[f32],
        ) -> Result<String, TranscriptionError> {
            self.calls += 1;
            self.last_samples = samples_16k.len();
            self.result.clone()
        }
    }

    #[test]
    fn trait_can_be_used_as_a_trait_object() {
        let mut engine: Box<dyn TranscriptionEngine> = Box::new(FakeEngine::returning(Ok("hi")));
        let result = engine.transcribe(Path::new("model.bin"), &[0.0, 0.1]);
        assert_eq!(result, Ok("hi".to_string()));
    }

    #[test]
    fn missing_model_file_is_a_load_error() {
        let dir =
            std::env::temp_dir().join(format!("speakit-whisper-missing-{}", std::process::id()));
        let missing = dir.join("does-not-exist.bin");
        let mut engine = WhisperEngine::new();
        let err = engine
            .transcribe(&missing, &[0.0; 16_000])
            .expect_err("missing model must fail");
        assert!(matches!(err, TranscriptionError::Load(_)), "got {err:?}");
        assert!(engine.loaded.is_none());
    }

    #[test]
    fn same_path_ignores_windows_case() {
        assert!(same_path(
            Path::new("C:/Models/ggml.bin"),
            Path::new("c:/models/ggml.bin")
        ));
        assert!(!same_path(Path::new("a/ggml.bin"), Path::new("b/ggml.bin")));
    }

    #[test]
    fn thread_count_is_bounded() {
        let count = thread_count();
        assert!((1..=8).contains(&count));
    }

    #[test]
    #[ignore = "needs SPEAKIT_DICTATION_MODEL and SPEAKIT_DICTATION_SAMPLE (raw 16 kHz f32)"]
    fn live_transcribe_sample() {
        let model = std::env::var("SPEAKIT_DICTATION_MODEL").expect("SPEAKIT_DICTATION_MODEL");
        let sample = std::env::var("SPEAKIT_DICTATION_SAMPLE").expect("SPEAKIT_DICTATION_SAMPLE");
        let raw = std::fs::read(&sample).expect("read sample");
        let samples: Vec<f32> = raw
            .chunks_exact(4)
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect();
        let mut engine = WhisperEngine::new();
        let text = engine
            .transcribe(Path::new(&model), &samples)
            .expect("transcribe");
        let expected = std::env::var("SPEAKIT_DICTATION_EXPECT").unwrap_or_else(|_| "hello".into());
        let normalized = text.to_lowercase();
        assert!(
            normalized.contains(&expected.to_lowercase()),
            "transcript of {} chars did not contain the expected word",
            text.chars().count()
        );
        // Second call reuses the cached model.
        let again = engine
            .transcribe(Path::new(&model), &samples)
            .expect("transcribe again");
        assert_eq!(again, text);
        assert!(engine.loaded.is_some());
    }
}
