use crate::platform;
use crate::speech::{AudioSegment, EngineError, SpeechEngine, SpeechOptions};
use serde::Serialize;
use std::borrow::Cow;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

const WORKER_SCRIPT: &str = include_str!("piper_worker.py");
const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);
/// Frame length that marks a failed synthesis request in the worker protocol.
const ERROR_FRAME: u32 = u32::MAX;
/// Upper bound for an error frame message, so a bad frame cannot allocate much.
const MAX_ERROR_MESSAGE_BYTES: usize = 4096;

#[derive(Serialize)]
struct WorkerRequest<'a> {
    text: &'a str,
    length_scale: f32,
    volume: f32,
}

#[derive(Debug)]
enum FrameError {
    Dead(String),
    Synthesis(String),
}

/// Read one worker response: PCM frames until the zero-length end frame, or
/// an error frame carrying a safe (text-free) failure reason.
fn read_response_frames(reader: &mut impl Read) -> Result<Vec<f32>, FrameError> {
    let mut samples = Vec::new();
    loop {
        let mut len_buf = [0u8; 4];
        reader
            .read_exact(&mut len_buf)
            .map_err(|err| FrameError::Dead(format!("Piper stdout read failed: {err}")))?;
        let frame_len = u32::from_le_bytes(len_buf);

        if frame_len == 0 {
            break;
        }

        if frame_len == ERROR_FRAME {
            let message = read_error_message(reader)?;
            return Err(FrameError::Synthesis(message));
        }

        let mut pcm_bytes = vec![0u8; frame_len as usize];
        reader
            .read_exact(&mut pcm_bytes)
            .map_err(|err| FrameError::Dead(format!("Piper chunk read failed: {err}")))?;
        for pair in pcm_bytes.as_chunks::<2>().0 {
            let sample_i16 = i16::from_le_bytes(*pair);
            samples.push(f32::from(sample_i16) / 32768.0);
        }
    }

    if samples.is_empty() {
        return Err(FrameError::Synthesis("Piper returned no audio".to_string()));
    }
    Ok(samples)
}

fn read_error_message(reader: &mut impl Read) -> Result<String, FrameError> {
    let mut len_buf = [0u8; 4];
    reader
        .read_exact(&mut len_buf)
        .map_err(|err| FrameError::Dead(format!("Piper error frame read failed: {err}")))?;
    let message_len = (u32::from_le_bytes(len_buf) as usize).min(MAX_ERROR_MESSAGE_BYTES);
    let mut message = vec![0u8; message_len];
    reader
        .read_exact(&mut message)
        .map_err(|err| FrameError::Dead(format!("Piper error message read failed: {err}")))?;
    let message = String::from_utf8_lossy(&message).trim().to_string();
    if message.is_empty() {
        Ok("Piper synthesis failed".to_string())
    } else {
        Ok(format!("Piper synthesis failed ({message})"))
    }
}

/// Persistent child-process Piper speech engine (started once, kept warm).
pub struct PiperEngine {
    python_exe: PathBuf,
    python_path: Option<PathBuf>,
    model_path: PathBuf,
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    stdout: Option<BufReader<ChildStdout>>,
    sample_rate: u32,
    channels: u16,
    start_count: usize,
}

impl PiperEngine {
    /// Resolve the Python executable and optional bundled `piper-site` package directory.
    pub fn resolve_python_env(
        resource_dir: Option<&Path>,
        app_dir: Option<&Path>,
    ) -> (PathBuf, Option<PathBuf>) {
        let python_exe = Self::resolve_python_exe(resource_dir, app_dir);
        let python_path = Self::resolve_piper_site(resource_dir, app_dir);
        (python_exe, python_path)
    }

    /// Resolve the Python executable path (prefers `SPEAKIT_PYTHON`, bundled venv, or `python`).
    pub fn resolve_python_exe(resource_dir: Option<&Path>, app_dir: Option<&Path>) -> PathBuf {
        if let Some(env_py) = std::env::var_os("SPEAKIT_PYTHON") {
            let candidate = platform::strip_windows_verbatim(PathBuf::from(env_py));
            if candidate.is_file() {
                return candidate;
            }
        }

        for base in [resource_dir, app_dir].into_iter().flatten() {
            if let Some(candidate) = platform::find_bundled_python(base) {
                return candidate;
            }
        }

        PathBuf::from("python")
    }

    fn resolve_piper_site(resource_dir: Option<&Path>, app_dir: Option<&Path>) -> Option<PathBuf> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(res) = resource_dir {
            candidates.push(platform::strip_windows_verbatim(res.join("piper-site")));
        }
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(exe_dir) = exe_path.parent() {
                candidates.push(platform::strip_windows_verbatim(exe_dir.join("piper-site")));
            }
        }
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("piper-site"));
        if let Some(app) = app_dir {
            candidates.push(platform::strip_windows_verbatim(app.join("piper-site")));
        }

        candidates.into_iter().find(|p| p.is_dir())
    }

    /// Spawn the persistent Piper worker and wait until the voice model is loaded.
    pub fn start(
        python_exe: PathBuf,
        python_path: Option<PathBuf>,
        model_path: PathBuf,
    ) -> Result<Self, EngineError> {
        let mut engine = Self {
            python_exe,
            python_path,
            model_path: platform::strip_windows_verbatim(model_path),
            child: None,
            stdin: None,
            stdout: None,
            sample_rate: 22_050,
            channels: 1,
            start_count: 0,
        };
        engine.spawn_worker()?;
        Ok(engine)
    }

    /// Return how many times the child process has been started during this instance's life.
    #[cfg(test)]
    pub fn start_count(&self) -> usize {
        self.start_count
    }

    fn spawn_worker(&mut self) -> Result<(), EngineError> {
        if !self.model_path.is_file() {
            return Err(EngineError::Dead(format!(
                "Voice model file not found: {}",
                self.model_path.display()
            )));
        }

        let start_ts = Instant::now();
        let mut cmd = Command::new(&self.python_exe);
        if let Some(site_dir) = &self.python_path {
            cmd.arg("-s").env("PYTHONPATH", site_dir);
        }
        cmd.arg("-u")
            .arg("-c")
            .arg(WORKER_SCRIPT)
            .arg(&self.model_path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        platform::configure_hidden_process(&mut cmd);

        let mut child = cmd
            .spawn()
            .map_err(|err| EngineError::Dead(format!("Failed to start Piper worker: {err}")))?;

        let pid = child.id();
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| EngineError::Dead("Missing Piper stdin handle".to_string()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| EngineError::Dead("Missing Piper stdout handle".to_string()))?;
        let stderr = child.stderr.take();
        let mut reader = BufReader::new(stdout);

        let mut header = [0u8; 8];
        if let Err(err) = reader.read_exact(&mut header) {
            let _ = child.kill();
            let _ = child.wait();
            let stderr_bytes = stderr.map(read_stderr_len).unwrap_or(0);
            return Err(EngineError::Dead(format!(
                "Piper worker exited during startup ({err}); stderr_bytes={stderr_bytes}"
            )));
        }

        if let Some(stderr) = stderr {
            spawn_stderr_logger(stderr);
        }

        let sample_rate = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let channels_u32 = u32::from_le_bytes([header[4], header[5], header[6], header[7]]);
        let channels = u16::try_from(channels_u32).unwrap_or(1).max(1);
        if sample_rate == 0 {
            return Err(EngineError::Dead(
                "Piper worker returned invalid sample rate 0".to_string(),
            ));
        }

        self.start_count += 1;
        self.sample_rate = sample_rate;
        self.channels = channels;
        self.child = Some(child);
        self.stdin = Some(stdin);
        self.stdout = Some(reader);

        tracing::info!(
            pid,
            start_count = self.start_count,
            sample_rate,
            channels,
            load_ms = start_ts.elapsed().as_millis() as u64,
            "Piper voice worker started and ready"
        );
        Ok(())
    }

    fn clear_handles(&mut self) {
        self.stdin = None;
        self.stdout = None;
        self.child = None;
    }
}

impl SpeechEngine for PiperEngine {
    fn synthesize(
        &mut self,
        text: &str,
        options: SpeechOptions,
    ) -> Result<AudioSegment, EngineError> {
        let text = sanitize_text(text);
        if text.trim().is_empty() {
            return Err(EngineError::Synthesis("Empty text".to_string()));
        }

        if !self.is_alive() {
            self.clear_handles();
            return Err(EngineError::Dead(
                "Piper child process is not running".to_string(),
            ));
        }

        let req_start = Instant::now();
        let payload = serde_json::to_string(&WorkerRequest {
            text: text.as_ref(),
            length_scale: options.length_scale,
            volume: options.volume,
        })
        .map_err(|err| EngineError::Synthesis(format!("Failed to serialize request: {err}")))?;

        {
            let stdin = self
                .stdin
                .as_mut()
                .ok_or_else(|| EngineError::Dead("Piper stdin closed".to_string()))?;
            if let Err(err) = writeln!(stdin, "{payload}").and_then(|()| stdin.flush()) {
                self.clear_handles();
                return Err(EngineError::Dead(format!(
                    "Failed to write to Piper stdin: {err}"
                )));
            }
        }

        let read_result = {
            let reader = self
                .stdout
                .as_mut()
                .ok_or_else(|| EngineError::Dead("Piper stdout closed".to_string()))?;
            read_response_frames(reader)
        };

        let samples = match read_result {
            Ok(samples) => samples,
            Err(FrameError::Dead(msg)) => {
                self.shutdown();
                return Err(EngineError::Dead(msg));
            }
            Err(FrameError::Synthesis(msg)) => return Err(EngineError::Synthesis(msg)),
        };
        let first_audio_ms = req_start.elapsed().as_millis() as u64;

        let total_ms = req_start.elapsed().as_millis() as u64;
        tracing::info!(
            text_len = text.chars().count(),
            first_audio_ms = first_audio_ms.min(total_ms),
            total_ms,
            sample_count = samples.len(),
            "Synthesized sentence"
        );

        Ok(AudioSegment {
            sample_rate: self.sample_rate,
            channels: self.channels,
            samples,
        })
    }

    fn is_alive(&mut self) -> bool {
        let Some(child) = self.child.as_mut() else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                tracing::warn!(?status, "Piper worker exited unexpectedly");
                false
            }
            Err(err) => {
                tracing::warn!(error = %err, "Failed to poll Piper worker status");
                false
            }
        }
    }

    fn restart(&mut self) -> Result<(), EngineError> {
        self.shutdown();
        self.spawn_worker()
    }

    fn shutdown(&mut self) {
        // Close stdin first so the Python worker exits its readline loop cleanly.
        self.stdin.take();
        self.stdout.take();

        let Some(mut child) = self.child.take() else {
            return;
        };

        let deadline = Instant::now() + SHUTDOWN_WAIT_TIMEOUT;
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    tracing::info!(?status, "Piper worker stopped cleanly");
                    return;
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    tracing::warn!(error = %err, "Failed waiting for Piper worker");
                    break;
                }
            }
        }

        if let Err(err) = child.kill() {
            tracing::warn!(error = %err, "Failed to kill Piper worker");
        }
        let _ = child.wait();
        tracing::info!("Piper worker terminated");
    }
}

impl Drop for PiperEngine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Replace NUL with a space: espeak-ng rejects embedded NUL with a ValueError.
fn sanitize_text(text: &str) -> Cow<'_, str> {
    if text.contains('\0') {
        Cow::Owned(text.replace('\0', " "))
    } else {
        Cow::Borrowed(text)
    }
}

fn read_stderr_len(mut stderr: ChildStderr) -> usize {
    let mut buf = Vec::new();
    let _ = stderr.read_to_end(&mut buf);
    buf.len()
}

/// Keep draining stderr so the pipe never fills up.
///
/// Only the line length is logged: Piper or Python diagnostics can include
/// the input text, and the selected text must never be logged.
fn spawn_stderr_logger(stderr: ChildStderr) {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(stderr);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) => break,
                Ok(_) => {
                    let line_bytes = buf.len();
                    if line_bytes > 0 {
                        tracing::warn!(
                            target: "speakit::speech::piper",
                            line_bytes,
                            "Piper worker wrote to stderr"
                        );
                    }
                }
                Err(_) => break,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_audio_frames_until_end_frame() {
        let mut wire = Vec::new();
        for sample in [1000i16, -1000i16] {
            let pcm = sample.to_le_bytes();
            wire.extend_from_slice(&(pcm.len() as u32).to_le_bytes());
            wire.extend_from_slice(&pcm);
        }
        wire.extend_from_slice(&0u32.to_le_bytes());

        let samples = read_response_frames(&mut wire.as_slice()).expect("frames");
        assert_eq!(samples.len(), 2);
        assert!((samples[0] - 1000.0 / 32768.0).abs() < 1e-6);
        assert!((samples[1] + 1000.0 / 32768.0).abs() < 1e-6);
    }

    #[test]
    fn error_frame_reports_synthesis_failure() {
        let message = b"ValueError";
        let mut wire = Vec::new();
        wire.extend_from_slice(&ERROR_FRAME.to_le_bytes());
        wire.extend_from_slice(&(message.len() as u32).to_le_bytes());
        wire.extend_from_slice(message);

        let err = read_response_frames(&mut wire.as_slice()).expect_err("error");
        match err {
            FrameError::Synthesis(msg) => assert!(msg.contains("ValueError")),
            FrameError::Dead(msg) => panic!("expected synthesis failure, got dead: {msg}"),
        }
    }

    #[test]
    fn empty_response_is_a_synthesis_failure() {
        let wire = 0u32.to_le_bytes();
        let err = read_response_frames(&mut wire.as_slice()).expect_err("error");
        assert!(matches!(err, FrameError::Synthesis(_)));
    }

    #[test]
    fn sanitize_text_replaces_nul_with_space() {
        assert_eq!(sanitize_text("Before\u{0}after.").as_ref(), "Before after.");
        assert!(matches!(sanitize_text("Clean text."), Cow::Borrowed(_)));
    }

    #[test]
    fn resolve_python_exe_defaults_to_python() {
        // Ensure default resolution works when no bundled venv exists.
        if std::env::var_os("SPEAKIT_PYTHON").is_none() {
            let exe = PiperEngine::resolve_python_exe(None, None);
            assert_eq!(exe, PathBuf::from("python"));
        }
    }

    #[test]
    fn piper_starts_once_across_five_calls_and_shuts_down() {
        let model = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("voices")
            .join("en_US-amy-medium.onnx");
        if !model.is_file() {
            return;
        }

        let (py, site) = PiperEngine::resolve_python_env(None, None);
        let mut engine = PiperEngine::start(py, site, model).expect("start PiperEngine");
        assert_eq!(engine.start_count(), 1);
        assert!(engine.is_alive());

        let opts = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };
        for idx in 1..=5 {
            let text = format!("Sentence number {idx} from SpeakIt.");
            let seg = engine.synthesize(&text, opts).expect("synthesize sentence");
            assert!(seg.sample_rate > 0);
            assert!(!seg.samples.is_empty());
        }
        assert_eq!(engine.start_count(), 1);

        engine.shutdown();
        assert!(!engine.is_alive());
    }

    #[test]
    fn piper_handles_embedded_nul_in_text() {
        let model = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("voices")
            .join("en_US-amy-medium.onnx");
        if !model.is_file() {
            return;
        }

        let (py, site) = PiperEngine::resolve_python_env(None, None);
        let mut engine = PiperEngine::start(py, site, model).expect("start PiperEngine");
        let opts = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };

        let seg = engine
            .synthesize("Before\u{0}after.", opts)
            .expect("synthesize text containing NUL");
        assert!(!seg.samples.is_empty());
        assert!(engine.is_alive());

        engine.shutdown();
    }

    #[test]
    fn piper_handles_unicode_punctuation_in_text() {
        let model = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("voices")
            .join("en_US-amy-medium.onnx");
        if !model.is_file() {
            return;
        }

        let (py, site) = PiperEngine::resolve_python_env(None, None);
        let mut engine = PiperEngine::start(py, site, model).expect("start PiperEngine");
        let opts = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };

        let seg = engine
            .synthesize(
                "She said \u{201c}No text selected\u{201d} \u{2014} then stopped.",
                opts,
            )
            .expect("synthesize text with curly quotes and em dash");
        assert!(seg.sample_rate > 0);
        assert!(!seg.samples.is_empty());
        assert!(engine.is_alive());

        engine.shutdown();
    }

    #[test]
    fn piper_five_runs_three_sentences_measure_first_audio_ms() {
        let model = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("voices")
            .join("en_US-amy-medium.onnx");
        if !model.is_file() {
            return;
        }

        let (py, site) = PiperEngine::resolve_python_env(None, None);
        let mut engine = PiperEngine::start(py, site, model).expect("start PiperEngine");
        let opts = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };
        let selection = "First sentence starts right away. \
                         Second sentence keeps the voice steady. \
                         Third sentence completes the three-sentence check.";

        for run in 1..=5 {
            let t0 = Instant::now();
            let split = crate::sentences::split_sentences(selection, 20_000);
            assert_eq!(split.sentences.len(), 3);
            let first_seg = engine
                .synthesize(&split.sentences[0], opts)
                .expect("synthesize first sentence");
            let first_audio_ms = t0.elapsed().as_millis() as u64;
            println!("THREE_SENTENCE_RUN {run}: first_audio_ms={first_audio_ms}");
            assert!(!first_seg.samples.is_empty());
        }

        engine.shutdown();
    }

    /// Manual measurement for every bundled voice. Run with:
    /// `cargo test -- --ignored --nocapture measure_bundled_voice_latency`
    #[test]
    #[ignore = "loads every bundled voice; run explicitly with --ignored"]
    fn measure_bundled_voice_latency() {
        let voices_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("voices");
        let models = [
            "en_US-amy-medium.onnx",
            "en_US-mei-high.onnx",
            "fortune-en-multi.onnx",
        ];
        let (python_exe, python_path) = PiperEngine::resolve_python_env(None, None);
        let options = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };
        let selection = "First sentence starts right away. \
                         Second sentence keeps the voice steady. \
                         Third sentence completes the three-sentence check.";
        let first_sentence = crate::sentences::split_sentences(selection, 20_000)
            .sentences
            .into_iter()
            .next()
            .expect("selection has a sentence");

        for model_name in models {
            let model = voices_dir.join(model_name);
            if !model.is_file() {
                println!("VOICE_LATENCY {model_name}: missing, skipped");
                continue;
            }

            let mut engine =
                match PiperEngine::start(python_exe.clone(), python_path.clone(), model) {
                    Ok(engine) => engine,
                    Err(err) => {
                        println!("VOICE_LATENCY {model_name}: start failed: {err}");
                        continue;
                    }
                };

            for run in 1..=3 {
                let started = Instant::now();
                let segment = match engine.synthesize(&first_sentence, options) {
                    Ok(segment) => segment,
                    Err(err) => {
                        println!("VOICE_LATENCY {model_name} run {run}: synthesize failed: {err}");
                        break;
                    }
                };
                let first_audio_ms = started.elapsed().as_millis() as u64;
                println!(
                    "VOICE_LATENCY {model_name} run {run}: first_audio_ms={first_audio_ms} samples={}",
                    segment.samples.len()
                );
            }

            engine.shutdown();
        }
    }
}
