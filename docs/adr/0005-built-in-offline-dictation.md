# Built-in offline voice dictation

Issue #32 adds local hold-to-talk dictation so SpeakIt can turn speech into text at the active cursor without another app such as Hex. The user approved the engine, hotkey, models, insertion method and build tooling before implementation. Reads and startup keep their offline/no-telemetry guarantees: the only network code stays in `src-tauri/src/download.rs`, and the only new network use is downloading a chosen dictation model from its pinned catalog entry.

## Engine and build tooling

- **Engine:** `whisper-rs` 0.16.0 (`Unlicense`) pulls `whisper-rs-sys` 0.15.0 and whisper.cpp 1.8.3 (MIT), CPU only. No GPU features are enabled. It fits the project MSRV (`rust-version = "1.92"`, `whisper-rs-sys` requires Rust 1.88), and it is a pure Rust API over a statically linked whisper.cpp, so the installer gains no separate runtime or DLL and stays under the 40 MiB gate.
- **Build-only LLVM:** `whisper-rs-sys` runs `bindgen` against `whisper.h`. Its bundled `src/bindings.rs` is Linux ABI and fails compile-time size assertions on Windows, so Windows builds must generate bindings. That needs `libclang` (`LIBCLANG_PATH`, e.g. `C:\Program Files\LLVM\bin`) plus the MSVC and Windows SDK include directories in `BINDGEN_EXTRA_CLANG_ARGS`. LLVM is a developer/CI tool only: it is not bundled, and installed users never need it. `scripts/build-env.ps1` discovers LLVM and Visual Studio/Windows Kits paths for release builds and CI sets the same variables before running Cargo. The resulting app runs offline with no clang dependency.
- **Why not another engine:** Windows SAPI/Windows.Media.SpeechRecognition needs a different API surface and often a language pack; cloud STT violates the privacy/offline rule; bundling any model breaks the 40 MiB installer gate. whisper.cpp with on-demand models was approved and keeps the app self-contained.

## Models

- **Catalog:** `src-tauri/dictation-models.json` is bundled like `voices-catalog.json`. It lists two English models, downloaded on demand only:
  - `base.en` (default, `ggml-base.en.bin`): 147,964,211 bytes, SHA-256 `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002`.
  - `tiny.en` (`ggml-tiny.en.bin`): 77,704,715 bytes, SHA-256 `921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f`.
- **Source:** `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/<file>` (HTTP HEAD checked 2026-12-23: both return 200 with those Content-Length values; the repository card declares `mit`). The files are pinned by SHA-256 and size in the catalog; entries are validated at load (https only, safe id/file name, 64-hex hashes, positive size) and invalid entries are skipped and logged.
- **Storage:** `%APPDATA%\SpeakIt\models\`. Download reuses the existing `DownloadManager`, 64 KiB streaming, hash-while-writing, `.part` file, cancel, startup/exit cleanup, one download at a time, and throttled progress events (`dictation-model-progress`). A model is renamed into place only after size and SHA-256 verify. Nothing is downloaded automatically.
- **Config:** `dictation_hotkey` defaults to `Ctrl+Alt+D` and `dictation_model` defaults to `base.en`. Missing fields keep defaults silently (old configs need no migration); invalid values warn and fall back. The model id is stored, and the path is resolved inside the models folder by the catalog entry's file name.

## Capture, transcription and insertion

- **Hold-to-talk:** pressing the dictation hotkey opens the Windows default input device with `rodio::microphone::MicrophoneBuilder` (already available through existing `rodio 0.23.0`, no new audio crate), records in memory, and releasing the hotkey stops capture. A press while a dictation is recording/transcribing is ignored. Audio may be mono or multi-channel and any supported sample rate; it is mixed to mono and resampled to 16 kHz f32 for Whisper. Capture is capped at 120 seconds. No audio or history is written to disk; buffers are dropped after transcription.
- **Short/empty audio:** recordings shorter than a minimum hold or with no speech produce a "No speech detected" HUD error and never touch the clipboard or target app.
- **Transcription:** a dedicated worker thread lazily loads `WhisperContext::new_with_params` for the selected model path and caches it until the path changes, so repeated dictations avoid reloading. Parameters: English language, greedy sampling, no context from earlier utterances, no timestamps. A dedicated `TranscriptionEngine` trait keeps Whisper behind an interface for tests (parallel to the read path's `SpeechEngine` trait). Logs contain only sample counts, audio duration, inference duration and transcript character count; never the transcript or audio.
- **Failure handling:** missing model, microphone open failure, Whisper load/inference failure, empty transcript, clipboard busy and paste failure show a HUD error (`No dictation model — open Settings`, `Microphone unavailable`, `No speech detected`, `Dictation failed`, `Clipboard busy` or `Insert failed`). Failed/empty transcriptions leave clipboard and target app untouched.
- **Insertion:** platform-agnostic clipboard save/paste/restore logic in `platform/mod.rs`, with the Windows implementation in `platform/windows.rs` (the only Windows-specific code). It saves the current clipboard text (same text-only v1 limitation as selection capture: non-text content is not preserved), waits for hotkey modifiers to be released, sets the transcript, sends `Ctrl+V` through `enigo`, waits a short settle interval (200 ms) so the foreground app can consume the clipboard, then restores the original clipboard text. Restore also runs when paste fails; if clipboard busy, the HUD reports the error and the transcript is not pasted. No new dependency is added.
- **HUD:** the visible pill gains dictation modes `listening` (waveform), `transcribing` (label), `inserted` (brief "Inserted" confirmation) and reuses `error`. The same epoch guard prevents a late read-hide or dictation timer from hiding a newer pill. The HUD stays top-centre on the active monitor and non-focusable, so the cursor stays in the target app.

## Settings

- The vanilla settings window gains a **Dictation** view: hold-to-talk hotkey recorder, model cards for `base.en` and `tiny.en` with size, licence, source link, installed tag, radio selection, Download/Cancel/Retry and progress, plus a short how-it-works panel. `save_settings` validates both hotkeys (at least one modifier, distinct from each other) and the model id, registers changed shortcuts with rollback if either conflicts, and persists all fields atomically.
- The About privacy note is updated: read text and dictated audio are never logged or sent, dictation runs locally after its model download, and the voice and dictation model catalogs are the only network use.

## Considered options

- **Bundle a Whisper model:** rejected because the installer gate is 40 MiB and even `tiny.en` is ~74 MiB.
- **Call an external CLI or Python whisper package:** rejected; adds a runtime dependency, process plumbing and installer weight, and `whisper-rs` already links locally.
- **Stream partial transcripts while holding the key:** rejected for v1; hold/release batch transcription keeps the state machine simple and avoids inserting half sentences.
- **Save every clipboard format:** rejected for v1; `arboard` text restore mirrors the existing selection-capture behavior and avoids new Win32 clipboard APIs. This can be revisited if non-text clipboard preservation becomes a requirement.
- **Language selector / multilingual models:** rejected for v1; both approved models are English-only and the interface is English.

## Consequences

- Developers need LLVM/libclang plus MSVC/SDK headers to build on Windows; CI and release scripts configure those paths, and users do not need them.
- The binary grows by the static whisper.cpp runtime (no models bundled); the installer size gate still applies on the next release and must be measured.
- The first dictation after startup pays model-load time (cached afterwards); subsequent dictations stay local and offline.
- Settings still has one explicit Save for hotkeys, reading options, dictation model choice and theme; downloads are independent actions with their own progress/cancel like the voice catalog.
