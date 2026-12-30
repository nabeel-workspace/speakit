//! Hold-to-talk microphone capture.
//!
//! Audio is recorded through `rodio`'s microphone source, mixed to mono,
//! resampled to the 16 kHz rate Whisper expects and kept in memory only.
//! Nothing here writes to disk, and the buffer is dropped after transcription.

use rodio::microphone::{available_inputs, Input, Microphone, MicrophoneBuilder};
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Sample rate required by Whisper.
pub const TARGET_SAMPLE_RATE: u32 = 16_000;
/// Longest single dictation, in seconds.
pub const MAX_CAPTURE_SECONDS: u32 = 120;
/// Longest single dictation, in 16 kHz samples.
pub const MAX_CAPTURE_SAMPLES: usize = TARGET_SAMPLE_RATE as usize * MAX_CAPTURE_SECONDS as usize;
/// Shortest usable hold: shorter clips cannot contain a spoken word.
pub const MIN_SPEECH_SAMPLES: usize = TARGET_SAMPLE_RATE as usize / 4;
/// Overall RMS below this is treated as silence, so quiet clips that fail the
/// gate never load Whisper. Noisier microphones can pass it and are rejected
/// by Whisper's empty-transcript check instead.
pub const MIN_SPEECH_RMS: f32 = 0.003;

const OPEN_WAIT: Duration = Duration::from_secs(2);

/// Errors returned while opening or stopping a recording.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureError {
    /// No usable input device could be opened, or the stream stopped.
    Unavailable,
    /// A recording is already running or none is running.
    State,
}

/// Platform-agnostic microphone recorder used by the dictation runtime.
///
/// `stop` returns mono 16 kHz f32 samples, truncated to the 120 second cap.
pub trait AudioRecorder: Send {
    fn start(&mut self) -> Result<(), CaptureError>;
    fn stop(&mut self) -> Result<Vec<f32>, CaptureError>;
    fn cancel(&mut self);
}

struct RecordingSession {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<Result<Vec<f32>, CaptureError>>>,
}

/// Display names of the microphone input devices available right now.
///
/// A failure to enumerate devices returns an empty list, which the picker
/// shows as Default only.
pub fn available_microphone_names() -> Vec<String> {
    match available_inputs() {
        Ok(inputs) => {
            let mut names = Vec::new();
            for input in inputs {
                let name = input.to_string();
                if !name.trim().is_empty()
                    && !names
                        .iter()
                        .any(|existing: &String| existing.eq_ignore_ascii_case(&name))
                {
                    names.push(name);
                }
            }
            names
        }
        Err(err) => {
            tracing::warn!(error = %err, "Could not list microphone inputs");
            Vec::new()
        }
    }
}

/// Microphone recorder backed by `rodio`.
pub struct MicrophoneRecorder {
    device_name: Option<String>,
    session: Option<RecordingSession>,
}

impl MicrophoneRecorder {
    pub fn new(device_name: Option<String>) -> Self {
        let device_name = device_name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty());
        Self {
            device_name,
            session: None,
        }
    }
}

impl Default for MicrophoneRecorder {
    fn default() -> Self {
        Self::new(None)
    }
}

impl AudioRecorder for MicrophoneRecorder {
    fn start(&mut self) -> Result<(), CaptureError> {
        if self.session.is_some() {
            return Err(CaptureError::State);
        }

        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let device_name = self.device_name.clone();
        let (open_tx, open_rx) = mpsc::channel::<Result<(), CaptureError>>();

        let handle = thread::Builder::new()
            .name("speakit-mic".to_string())
            .spawn(move || match open_microphone(device_name.as_deref()) {
                Ok(mic) => {
                    let _ = open_tx.send(Ok(()));
                    capture_loop(mic, &stop_thread)
                }
                Err(err) => {
                    let _ = open_tx.send(Err(err.clone()));
                    Err(err)
                }
            })
            .map_err(|err| {
                tracing::error!(error = %err, "Failed to spawn microphone thread");
                CaptureError::Unavailable
            })?;

        match open_rx.recv_timeout(OPEN_WAIT) {
            Ok(Ok(())) => {
                self.session = Some(RecordingSession {
                    stop,
                    handle: Some(handle),
                });
                Ok(())
            }
            Ok(Err(err)) => {
                let _ = handle.join();
                Err(err)
            }
            Err(_) => {
                // Never leave a capture thread running if the device open hung.
                stop.store(true, Ordering::Release);
                tracing::warn!("Timed out while opening the microphone");
                Err(CaptureError::Unavailable)
            }
        }
    }

    fn stop(&mut self) -> Result<Vec<f32>, CaptureError> {
        let Some(mut session) = self.session.take() else {
            return Err(CaptureError::State);
        };
        session.stop.store(true, Ordering::Release);
        let Some(handle) = session.handle.take() else {
            return Err(CaptureError::State);
        };
        match handle.join() {
            Ok(result) => result,
            Err(_) => {
                tracing::error!("Microphone capture thread panicked");
                Err(CaptureError::Unavailable)
            }
        }
    }

    fn cancel(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.stop.store(true, Ordering::Release);
            if let Some(handle) = session.handle.take() {
                let _ = handle.join();
            }
        }
    }
}

fn selected_input(device_name: Option<&str>) -> Option<Input> {
    let wanted = device_name?.trim();
    if wanted.is_empty() {
        return None;
    }
    match available_inputs() {
        Ok(inputs) => {
            let mut chosen = None;
            for input in inputs {
                if input.to_string().eq_ignore_ascii_case(wanted) {
                    chosen = Some(input);
                    break;
                }
            }
            if chosen.is_none() {
                tracing::warn!(device = %wanted, "Saved microphone not found; using the default");
            }
            chosen
        }
        Err(err) => {
            tracing::warn!(error = %err, "Could not list microphones; using the default");
            None
        }
    }
}

fn open_microphone(device_name: Option<&str>) -> Result<Microphone, CaptureError> {
    let selected = selected_input(device_name);
    let builder = match selected {
        Some(input) => match MicrophoneBuilder::new().device(input) {
            Ok(builder) => builder,
            Err(err) => {
                tracing::warn!(error = %err, "Could not use the selected microphone; trying the default");
                MicrophoneBuilder::new().default_device().map_err(|err| {
                    tracing::warn!(error = %err, "Could not open the default microphone");
                    CaptureError::Unavailable
                })?
            }
        },
        None => MicrophoneBuilder::new().default_device().map_err(|err| {
            tracing::warn!(error = %err, "Could not open the default microphone");
            CaptureError::Unavailable
        })?,
    };
    let builder = builder.default_config().map_err(|err| {
        tracing::warn!(error = %err, "Could not read the microphone configuration");
        CaptureError::Unavailable
    })?;

    let channels = [1u16, 2].into_iter().filter_map(NonZeroU16::new);
    let rates = [TARGET_SAMPLE_RATE].into_iter().filter_map(NonZeroU32::new);
    let builder = builder
        .prefer_channel_counts(channels)
        .prefer_sample_rates(rates);

    builder.open_stream().map_err(|err| {
        tracing::warn!(error = %err, "Could not start microphone capture");
        CaptureError::Unavailable
    })
}

const CAPTURE_CHUNK_FRAMES: usize = 4096;

fn capture_loop(mut mic: Microphone, stop: &AtomicBool) -> Result<Vec<f32>, CaptureError> {
    let config = *mic.config();
    let channels = config.channel_count.get() as usize;
    let input_rate = config.sample_rate.get();
    let max_mono = max_mono_samples(input_rate);
    let mut mono: Vec<f32> = Vec::new();
    let mut chunk: Vec<f32> = Vec::with_capacity(CAPTURE_CHUNK_FRAMES * channels);
    let chunk_len = CAPTURE_CHUNK_FRAMES * channels;

    while !stop.load(Ordering::Acquire) && mono.len() < max_mono {
        let Some(sample) = mic.next() else {
            tracing::warn!("Microphone stream stopped before the hotkey was released");
            return Err(CaptureError::Unavailable);
        };
        chunk.push(sample);
        if chunk.len() == chunk_len {
            mono.extend(mix_to_mono(&chunk, channels));
            chunk.clear();
        }
    }
    if !chunk.is_empty() {
        // Finish the buffered frames even when the cap was reached mid-chunk;
        // the final slice is truncated to the 120 second cap below.
        mono.extend(mix_to_mono(&chunk, channels));
    }

    let input_ms = mono.len() as u64 * 1000 / u64::from(input_rate.max(1));
    let mut samples = resample_to_target(&mono, input_rate);
    if samples.len() > MAX_CAPTURE_SAMPLES {
        samples.truncate(MAX_CAPTURE_SAMPLES);
    }
    tracing::debug!(
        input_rate,
        channels,
        input_ms,
        output_samples = samples.len(),
        "Microphone capture finished"
    );
    Ok(samples)
}

fn max_mono_samples(input_rate: u32) -> usize {
    (input_rate as usize).saturating_mul(MAX_CAPTURE_SECONDS as usize)
}

/// Average interleaved frames down to mono. A trailing partial frame is dropped.
pub fn mix_to_mono(interleaved: &[f32], channels: usize) -> Vec<f32> {
    if channels == 0 {
        return Vec::new();
    }
    if channels == 1 {
        return interleaved.to_vec();
    }
    interleaved
        .chunks_exact(channels)
        .map(|frame| frame.iter().sum::<f32>() / channels as f32)
        .collect()
}

/// Resample mono samples from `input_rate` to 16 kHz with linear interpolation.
pub fn resample_to_target(input: &[f32], input_rate: u32) -> Vec<f32> {
    resample_linear(input, input_rate, TARGET_SAMPLE_RATE)
}

fn resample_linear(input: &[f32], input_rate: u32, output_rate: u32) -> Vec<f32> {
    if input.is_empty() || input_rate == 0 || output_rate == 0 {
        return Vec::new();
    }
    if input_rate == output_rate {
        return input.to_vec();
    }

    let step = f64::from(input_rate) / f64::from(output_rate);
    let output_len = ((input.len() as f64) / step).floor() as usize;
    let last = input.len() - 1;
    let mut output = Vec::with_capacity(output_len);
    for index in 0..output_len {
        let position = index as f64 * step;
        let base = (position.floor() as usize).min(last);
        let next = (base + 1).min(last);
        let frac = (position - base as f64) as f32;
        let a = input[base];
        let b = input[next];
        output.push(a + (b - a) * frac);
    }
    output
}

/// True when the clip is long enough and loud enough to try transcription.
///
/// This is a cheap energy gate before Whisper: short or quiet holds fail with
/// "No speech detected" and never touch the clipboard or the model.
pub fn has_speech(samples: &[f32]) -> bool {
    if samples.len() < MIN_SPEECH_SAMPLES {
        return false;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&sample| f64::from(sample) * f64::from(sample))
        .sum();
    let rms = (sum_sq / samples.len() as f64).sqrt();
    rms.is_finite() && rms >= f64::from(MIN_SPEECH_RMS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_stereo_and_multi_channel_to_mono() {
        assert_eq!(mix_to_mono(&[0.2, 0.4, -0.2, 0.0], 2), vec![0.3, -0.1]);
        assert_eq!(mix_to_mono(&[0.5, 0.25, 0.0], 3), vec![0.25]);
        assert_eq!(mix_to_mono(&[0.1, 0.2], 1), vec![0.1, 0.2]);
        assert_eq!(mix_to_mono(&[0.1, 0.2], 2), vec![0.15]);
        assert_eq!(mix_to_mono(&[0.1, 0.2, 0.3], 2), vec![0.15]);
        assert!(mix_to_mono(&[0.1, 0.2], 0).is_empty());
    }

    #[test]
    fn same_rate_resample_is_a_copy() {
        let input = vec![0.1, -0.2, 0.3];
        assert_eq!(resample_to_target(&input, TARGET_SAMPLE_RATE), input);
        assert!(resample_to_target(&[], TARGET_SAMPLE_RATE).is_empty());
        assert!(resample_to_target(&input, 0).is_empty());
    }

    #[test]
    fn downsamples_48khz_to_16khz_with_preserved_level() {
        let input: Vec<f32> = (0..48_000)
            .map(|i| {
                let phase = 2.0 * std::f32::consts::PI * 220.0 * i as f32 / 48_000.0;
                0.5 * phase.sin()
            })
            .collect();

        let output = resample_to_target(&input, 48_000);
        assert_eq!(output.len(), 16_000);
        let peak = output.iter().fold(0.0f32, |acc, s| acc.max(s.abs()));
        assert!((0.45..=0.55).contains(&peak), "peak was {peak}");
    }

    #[test]
    fn upsamples_8khz_to_16khz() {
        let input = vec![0.0, 1.0, 0.0, -1.0];
        let output = resample_to_target(&input, 8_000);
        assert_eq!(output.len(), 8);
        assert!((output[0] - 0.0).abs() < 1e-6);
        assert!((output[1] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn has_speech_rejects_short_or_quiet_clips() {
        let rate = TARGET_SAMPLE_RATE as usize;
        let speech: Vec<f32> = (0..rate).map(|i| 0.1 * (i as f32 * 0.1).sin()).collect();

        assert!(has_speech(&speech));
        assert!(!has_speech(&vec![0.0; rate]));
        assert!(!has_speech(&vec![0.001; rate]));
        assert!(!has_speech(&speech[..MIN_SPEECH_SAMPLES - 1]));
        assert!(!has_speech(&[]));
    }

    #[test]
    fn capture_is_capped_at_two_minutes() {
        assert_eq!(MAX_CAPTURE_SAMPLES, 1_920_000);
        assert_eq!(max_mono_samples(TARGET_SAMPLE_RATE), MAX_CAPTURE_SAMPLES);

        let long = vec![0.25f32; 48_000 * (MAX_CAPTURE_SECONDS as usize + 5)];
        let mono = mix_to_mono(&long, 1);
        let mut resampled = resample_to_target(&mono, 48_000);
        assert!(resampled.len() > MAX_CAPTURE_SAMPLES);
        resampled.truncate(MAX_CAPTURE_SAMPLES);
        assert_eq!(resampled.len(), MAX_CAPTURE_SAMPLES);
    }
}
