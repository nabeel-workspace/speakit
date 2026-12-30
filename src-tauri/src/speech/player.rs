use crate::speech::AudioSegment;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, Player};
use std::num::NonZero;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

enum PlayerCmd {
    Enqueue {
        gen_id: u64,
        segment: AudioSegment,
        ack: Sender<()>,
    },
    Shutdown,
}

/// Thread-safe streaming audio output controller backed by `rodio`.
pub struct AudioPlayer {
    tx: Sender<PlayerCmd>,
    generation: Arc<AtomicU64>,
    active_player: Arc<Mutex<Option<(u64, Player)>>>,
    worker: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    /// Initialize the default audio output sink and background audio worker thread.
    pub fn new() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<PlayerCmd>();
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
        let generation = Arc::new(AtomicU64::new(1));
        let generation_ref = Arc::clone(&generation);
        let active_player: Arc<Mutex<Option<(u64, Player)>>> = Arc::new(Mutex::new(None));
        let active_player_ref = Arc::clone(&active_player);

        let worker = thread::Builder::new()
            .name("speakit-audio".to_string())
            .spawn(move || {
                let mut sink = match DeviceSinkBuilder::open_default_sink() {
                    Ok(s) => {
                        let _ = init_tx.send(Ok(()));
                        s
                    }
                    Err(err) => {
                        let _ = init_tx.send(Err(format!("Failed to open audio device: {err}")));
                        return;
                    }
                };
                sink.log_on_drop(false);

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        PlayerCmd::Enqueue {
                            gen_id,
                            segment,
                            ack,
                        } => {
                            if generation_ref.load(Ordering::Acquire) != gen_id {
                                let _ = ack.send(());
                                continue;
                            }

                            let Some(channels) = NonZero::new(segment.channels) else {
                                let _ = ack.send(());
                                continue;
                            };
                            let Some(sample_rate) = NonZero::new(segment.sample_rate) else {
                                let _ = ack.send(());
                                continue;
                            };

                            let source = SamplesBuffer::new(channels, sample_rate, segment.samples);

                            if let Ok(mut guard) = active_player_ref.lock() {
                                if generation_ref.load(Ordering::Acquire) == gen_id {
                                    let needs_new = match guard.as_ref() {
                                        Some((active_gen, _)) => *active_gen != gen_id,
                                        None => true,
                                    };
                                    if needs_new {
                                        if let Some((_, old_player)) = guard.take() {
                                            old_player.stop();
                                        }
                                        let player = Player::connect_new(sink.mixer());
                                        player.append(source);
                                        *guard = Some((gen_id, player));
                                    } else if let Some((_, player)) = guard.as_ref() {
                                        player.append(source);
                                    }
                                }
                            }
                            let _ = ack.send(());
                        }
                        PlayerCmd::Shutdown => break,
                    }
                }

                if let Ok(mut guard) = active_player_ref.lock() {
                    if let Some((_, player)) = guard.take() {
                        player.stop();
                    }
                }
            })
            .map_err(|err| format!("Failed to spawn audio thread: {err}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx,
                generation,
                active_player,
                worker: Some(worker),
            }),
            Ok(Err(err)) => Err(err),
            Err(err) => Err(format!("Audio initialization thread failed: {err}")),
        }
    }

    /// Start a new generation, cancelling any older queued segments.
    pub fn begin_session(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// Return the currently active generation identifier.
    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Append a synthesized segment to the active player queue for `gen_id` without blocking audio output.
    pub fn enqueue(&self, gen_id: u64, segment: AudioSegment) -> Result<(), String> {
        if self.generation.load(Ordering::Acquire) != gen_id {
            return Ok(());
        }
        let (ack_tx, ack_rx) = mpsc::channel();
        self.tx
            .send(PlayerCmd::Enqueue {
                gen_id,
                segment,
                ack: ack_tx,
            })
            .map_err(|err| format!("Audio thread unreachable: {err}"))?;
        let _ = ack_rx.recv();
        Ok(())
    }

    /// Number of audio sources currently queued or playing for `gen_id`.
    pub fn queued_len(&self, gen_id: u64) -> usize {
        self.active_player
            .lock()
            .ok()
            .and_then(|guard| {
                guard
                    .as_ref()
                    .filter(|(active_gen, _)| *active_gen == gen_id)
                    .map(|(_, player)| player.len())
            })
            .unwrap_or(0)
    }

    /// Block until all queued segments for `gen_id` finish playing or `stop()` cancels the session.
    pub fn wait_until_finished(&self, gen_id: u64) {
        loop {
            if self.generation.load(Ordering::Acquire) != gen_id {
                break;
            }
            if self.queued_len(gen_id) == 0 {
                break;
            }
            thread::sleep(Duration::from_millis(15));
        }
    }

    /// Immediately stop audio output and invalidate any in-flight generation. Returns stop duration in ms.
    pub fn stop(&self) -> u64 {
        let start = Instant::now();
        self.generation.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut guard) = self.active_player.lock() {
            if let Some((_, player)) = guard.take() {
                player.stop();
            }
        }
        let stop_ms = start.elapsed().as_millis() as u64;
        tracing::debug!(stop_ms, "Audio output stopped");
        stop_ms
    }

    /// Stop audio output and join the audio worker thread.
    pub fn shutdown(&mut self) {
        self.stop();
        let _ = self.tx.send(PlayerCmd::Shutdown);
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for AudioPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Silent mono PCM used as the configurable pause between read sentences.
pub fn silence_segment(duration_ms: u64) -> AudioSegment {
    const SAMPLE_RATE: u32 = 22_050;
    let sample_count = (u64::from(SAMPLE_RATE) * duration_ms / 1000) as usize;
    AudioSegment {
        sample_rate: SAMPLE_RATE,
        channels: 1,
        samples: vec![0.0; sample_count],
    }
}

/// Build a short, click-free sine beep scaled by `volume` (`0.0..=1.5`).
pub fn beep_segment(volume: f32) -> AudioSegment {
    const SAMPLE_RATE: u32 = 44_100;
    const DURATION_MS: u32 = 120;
    const FREQUENCY_HZ: f32 = 880.0;
    const FADE_MS: u32 = 5;

    let total = (SAMPLE_RATE * DURATION_MS / 1000) as usize;
    let fade = (SAMPLE_RATE * FADE_MS / 1000) as usize;
    let amplitude = (volume.clamp(0.0, 1.5) * 0.25).min(0.4);
    let mut samples = Vec::with_capacity(total);

    for index in 0..total {
        let envelope = if index < fade {
            index as f32 / fade as f32
        } else if index + fade >= total {
            (total - index) as f32 / fade as f32
        } else {
            1.0
        }
        .clamp(0.0, 1.0);
        let phase = std::f32::consts::TAU * FREQUENCY_HZ * index as f32 / SAMPLE_RATE as f32;
        samples.push(phase.sin() * amplitude * envelope);
    }

    AudioSegment {
        sample_rate: SAMPLE_RATE,
        channels: 1,
        samples,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn stop_completes_under_300ms_and_cancels_generation() {
        let Ok(mut player) = AudioPlayer::new() else {
            return;
        };

        let gen1 = player.begin_session();
        // 2 seconds of silence at 22050 Hz.
        let segment = AudioSegment {
            sample_rate: 22_050,
            channels: 1,
            samples: vec![0.0; 44_100],
        };
        player.enqueue(gen1, segment.clone()).expect("enqueue 1");
        player.enqueue(gen1, segment).expect("enqueue 2");
        assert!(player.queued_len(gen1) >= 1);

        let t0 = Instant::now();
        let stop_ms = player.stop();
        let elapsed_ms = t0.elapsed().as_millis() as u64;
        assert!(stop_ms < 300, "stop_ms was {stop_ms}");
        assert!(elapsed_ms < 300, "elapsed_ms was {elapsed_ms}");
        assert_ne!(player.current_generation(), gen1);
        assert_eq!(player.queued_len(gen1), 0);

        player.shutdown();
    }

    #[test]
    fn beep_has_expected_shape_and_respects_volume() {
        let beep = beep_segment(1.0);
        assert_eq!(beep.sample_rate, 44_100);
        assert_eq!(beep.channels, 1);
        assert_eq!(beep.samples.len(), 44_100 * 120 / 1000);
        assert!(beep.samples.iter().any(|sample| sample.abs() > 0.05));
        assert!(beep.samples.iter().all(|sample| sample.abs() <= 0.4));
        assert_eq!(beep.samples.first().copied(), Some(0.0));
    }

    #[test]
    fn silence_segment_has_requested_duration_and_no_sound() {
        let pause = silence_segment(250);
        assert_eq!(pause.sample_rate, 22_050);
        assert_eq!(pause.channels, 1);
        assert_eq!(pause.samples.len(), 5_512);
        assert!(pause.samples.iter().all(|sample| *sample == 0.0));
        assert!(silence_segment(0).samples.is_empty());
    }

    #[test]
    fn beep_is_silent_at_zero_volume() {
        let beep = beep_segment(0.0);
        assert!(beep.samples.iter().all(|sample| *sample == 0.0));
    }
}
