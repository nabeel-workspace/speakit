//! Built-in offline dictation: model catalog, microphone capture, the
//! Whisper transcription engine and the hold-to-talk orchestration.
//!
//! Audio and transcripts never touch the network. The only network path is
//! the shared download module, used when the user asks for a dictation model.

pub mod capture;
pub mod catalog;
pub mod engine;
pub mod runtime;
