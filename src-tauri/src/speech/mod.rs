pub mod piper;
pub mod player;

use std::fmt;

/// Decoded mono or multi-channel floating-point PCM audio ready for playback.
#[derive(Debug, Clone)]
pub struct AudioSegment {
    pub sample_rate: u32,
    pub channels: u16,
    pub samples: Vec<f32>,
}

/// Synthesis parameters mapped from `Config`.
#[derive(Debug, Clone, Copy)]
pub struct SpeechOptions {
    pub length_scale: f32,
    pub volume: f32,
}

/// Settings the speech worker reads for every new utterance, so the settings
/// window can change them without restarting the engine.
#[derive(Debug, Clone, Copy)]
pub struct LiveSettings {
    pub options: SpeechOptions,
    pub max_chars: usize,
    pub beep: bool,
}

impl LiveSettings {
    pub fn new(length_scale: f32, volume: f32, max_chars: usize, beep: bool) -> Self {
        Self {
            options: SpeechOptions {
                length_scale,
                volume,
            },
            max_chars,
            beep,
        }
    }
}

/// Errors produced by a `SpeechEngine` implementation.
#[derive(Debug, Clone)]
pub enum EngineError {
    /// The underlying engine process died or is no longer reachable.
    Dead(String),
    /// Synthesis failed for a non-fatal or input reason.
    Synthesis(String),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dead(msg) => write!(f, "Voice engine stopped: {msg}"),
            Self::Synthesis(msg) => write!(f, "Speech synthesis error: {msg}"),
        }
    }
}

impl std::error::Error for EngineError {}

/// Abstraction over a local text-to-speech engine.
pub trait SpeechEngine: Send {
    /// Synthesize one sentence or utterance into PCM audio samples.
    fn synthesize(
        &mut self,
        text: &str,
        options: SpeechOptions,
    ) -> Result<AudioSegment, EngineError>;

    /// Check whether the underlying engine is currently alive and ready.
    fn is_alive(&mut self) -> bool;

    /// Attempt to restart the underlying engine.
    fn restart(&mut self) -> Result<(), EngineError>;

    /// Cleanly stop the underlying engine and ensure no child process remains.
    fn shutdown(&mut self);
}

/// Coordinates a single `SpeechEngine` with F4 crash-recovery rules (at most one restart).
pub struct EngineSupervisor {
    engine: Box<dyn SpeechEngine>,
    restart_attempted: bool,
    permanently_failed: bool,
}

impl EngineSupervisor {
    /// Wrap a started `SpeechEngine`.
    pub fn new(engine: Box<dyn SpeechEngine>) -> Self {
        Self {
            engine,
            restart_attempted: false,
            permanently_failed: false,
        }
    }

    /// Synthesize text, trying at most one restart if the engine died.
    /// Calls `on_engine_stopped` whenever the engine is found dead.
    pub fn synthesize_with_recovery<F>(
        &mut self,
        text: &str,
        options: SpeechOptions,
        mut on_engine_stopped: F,
    ) -> Result<AudioSegment, EngineError>
    where
        F: FnMut(),
    {
        if self.permanently_failed {
            on_engine_stopped();
            return Err(EngineError::Dead(
                "Voice engine previously failed and cannot be restarted".to_string(),
            ));
        }

        if !self.engine.is_alive() {
            return self.handle_dead_engine(text, options, &mut on_engine_stopped);
        }

        match self.engine.synthesize(text, options) {
            Ok(seg) => Ok(seg),
            Err(EngineError::Dead(_)) => {
                self.handle_dead_engine(text, options, &mut on_engine_stopped)
            }
            Err(err) => Err(err),
        }
    }

    fn handle_dead_engine<F>(
        &mut self,
        text: &str,
        options: SpeechOptions,
        on_engine_stopped: &mut F,
    ) -> Result<AudioSegment, EngineError>
    where
        F: FnMut(),
    {
        tracing::error!("Voice engine stopped");
        on_engine_stopped();

        if self.restart_attempted {
            self.permanently_failed = true;
            return Err(EngineError::Dead(
                "Voice engine stopped again after restart".to_string(),
            ));
        }

        self.restart_attempted = true;
        tracing::info!("Attempting single restart of voice engine");
        if let Err(err) = self.engine.restart() {
            tracing::error!(error = %err, "Voice engine restart failed");
            self.permanently_failed = true;
            return Err(err);
        }

        match self.engine.synthesize(text, options) {
            Ok(seg) => Ok(seg),
            Err(EngineError::Dead(msg)) => {
                self.permanently_failed = true;
                Err(EngineError::Dead(msg))
            }
            Err(err) => Err(err),
        }
    }

    /// Check liveness proactively so external process termination can be surfaced immediately.
    pub fn check_alive_or_recover<F>(&mut self, mut on_engine_stopped: F) -> bool
    where
        F: FnMut(),
    {
        if self.permanently_failed {
            return false;
        }
        if self.engine.is_alive() {
            return true;
        }

        tracing::error!("Voice engine stopped");
        on_engine_stopped();

        if self.restart_attempted {
            self.permanently_failed = true;
            return false;
        }

        self.restart_attempted = true;
        tracing::info!("Attempting single restart of voice engine");
        if let Err(err) = self.engine.restart() {
            tracing::error!(error = %err, "Voice engine restart failed");
            self.permanently_failed = true;
            return false;
        }
        true
    }

    /// Shut down the supervised engine cleanly.
    pub fn shutdown(&mut self) {
        self.engine.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeEngine {
        alive: bool,
        fail_restart: bool,
        restart_calls: usize,
    }

    impl FakeEngine {
        fn new(alive: bool, fail_restart: bool) -> Self {
            Self {
                alive,
                fail_restart,
                restart_calls: 0,
            }
        }
    }

    impl SpeechEngine for FakeEngine {
        fn synthesize(
            &mut self,
            _text: &str,
            _options: SpeechOptions,
        ) -> Result<AudioSegment, EngineError> {
            if !self.alive {
                return Err(EngineError::Dead("process exited".to_string()));
            }
            Ok(AudioSegment {
                sample_rate: 22050,
                channels: 1,
                samples: vec![0.0, 0.1],
            })
        }

        fn is_alive(&mut self) -> bool {
            self.alive
        }

        fn restart(&mut self) -> Result<(), EngineError> {
            self.restart_calls += 1;
            if self.fail_restart {
                Err(EngineError::Dead("restart failed".to_string()))
            } else {
                self.alive = true;
                Ok(())
            }
        }

        fn shutdown(&mut self) {
            self.alive = false;
        }
    }

    #[test]
    fn supervisor_restarts_once_and_recovers() {
        let mut sup = EngineSupervisor::new(Box::new(FakeEngine::new(false, false)));
        let mut notifications = 0usize;
        let res = sup.synthesize_with_recovery(
            "Hello.",
            SpeechOptions {
                length_scale: 1.0,
                volume: 1.0,
            },
            || notifications += 1,
        );
        assert!(res.is_ok());
        assert_eq!(notifications, 1);
    }

    #[test]
    fn supervisor_stays_failed_after_failed_restart() {
        let mut sup = EngineSupervisor::new(Box::new(FakeEngine::new(false, true)));
        let mut notifications = 0usize;
        let opts = SpeechOptions {
            length_scale: 1.0,
            volume: 1.0,
        };
        let r1 = sup.synthesize_with_recovery("First.", opts, || notifications += 1);
        let r2 = sup.synthesize_with_recovery("Second.", opts, || notifications += 1);
        assert!(matches!(r1, Err(EngineError::Dead(_))));
        assert!(matches!(r2, Err(EngineError::Dead(_))));
        assert_eq!(notifications, 2);
    }
}
