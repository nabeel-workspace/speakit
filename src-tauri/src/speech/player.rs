use crate::speech::AudioSegment;
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, Player};
use std::num::NonZero;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

enum PlayerCmd {
    Play {
        segment: AudioSegment,
        done: Sender<()>,
    },
    Shutdown,
}

/// Thread-safe audio playback wrapper backed by `rodio` (`DeviceSinkBuilder` + `Player`).
pub struct AudioPlayer {
    tx: Sender<PlayerCmd>,
    active_player: Arc<Mutex<Option<Player>>>,
    worker: Option<JoinHandle<()>>,
}

impl AudioPlayer {
    /// Initialize the default audio output sink and playback thread.
    pub fn new() -> Result<Self, String> {
        let (tx, rx) = mpsc::channel::<PlayerCmd>();
        let (init_tx, init_rx) = mpsc::channel::<Result<(), String>>();
        let active_player: Arc<Mutex<Option<Player>>> = Arc::new(Mutex::new(None));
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
                // Keep log quiet when sink drops on normal shutdown.
                sink.log_on_drop(false);

                while let Ok(cmd) = rx.recv() {
                    match cmd {
                        PlayerCmd::Play { segment, done } => {
                            let Some(channels) = NonZero::new(segment.channels) else {
                                let _ = done.send(());
                                continue;
                            };
                            let Some(sample_rate) = NonZero::new(segment.sample_rate) else {
                                let _ = done.send(());
                                continue;
                            };

                            let player = Player::connect_new(sink.mixer());
                            let source = SamplesBuffer::new(channels, sample_rate, segment.samples);
                            player.append(source);

                            if let Ok(mut guard) = active_player_ref.lock() {
                                *guard = Some(player);
                            } else {
                                let _ = done.send(());
                                continue;
                            }

                            // Poll briefly so `stop()` can lock and stop the player immediately.
                            loop {
                                let finished = active_player_ref
                                    .lock()
                                    .map(|guard| guard.as_ref().is_none_or(Player::empty))
                                    .unwrap_or(true);
                                if finished {
                                    break;
                                }
                                thread::sleep(Duration::from_millis(15));
                            }

                            if let Ok(mut guard) = active_player_ref.lock() {
                                *guard = None;
                            }
                            let _ = done.send(());
                        }
                        PlayerCmd::Shutdown => break,
                    }
                }
            })
            .map_err(|err| format!("Failed to spawn audio thread: {err}"))?;

        match init_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                tx,
                active_player,
                worker: Some(worker),
            }),
            Ok(Err(err)) => Err(err),
            Err(err) => Err(format!("Audio initialization thread failed: {err}")),
        }
    }

    /// Play one audio segment synchronously until completion or `stop()`.
    pub fn play_blocking(&self, segment: AudioSegment) -> Result<(), String> {
        let (done_tx, done_rx) = mpsc::channel();
        self.tx
            .send(PlayerCmd::Play {
                segment,
                done: done_tx,
            })
            .map_err(|err| format!("Audio thread unreachable: {err}"))?;
        done_rx
            .recv()
            .map_err(|err| format!("Audio playback interrupted: {err}"))
    }

    /// Immediately halt any currently playing audio.
    pub fn stop(&self) {
        let start = Instant::now();
        if let Ok(mut guard) = self.active_player.lock() {
            if let Some(player) = guard.take() {
                player.stop();
            }
        }
        tracing::debug!(
            stop_ms = start.elapsed().as_millis() as u64,
            "Audio playback stopped"
        );
    }

    /// Stop playback and join the audio worker thread.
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
