# ASSUMPTIONS

Running log of verified facts, versions, architecture decisions, and assumptions.

## Initial project assumptions

| Date | Assumption or decision | Reason |
|---|---|---|
| 2026-12-02 | Windows 10/11 x64 only | v1 scope |
| 2026-12-02 | English only, one voice | simplest v1 |
| 2026-12-02 | Piper is the only engine; behind a `SpeechEngine` trait | future engines may be added later |
| 2026-12-02 | Esc does not stop speech | a global Esc hook would break Esc in other apps |
| 2026-12-02 | Tauri 2 chosen over a no-framework Rust app | tray, hotkey and installer already solved |

## Phase 0: Verified versions (checked 2026-12-02)

Verified against `crates.io` registry API and local toolchain (`rustup show` / `rustc --version` / `python -m pip list`):

| Component | Exact Version | MSRV / Runtime | Notes |
|---|---|---|---|
| Rust toolchain | `1.93.1` (`stable-x86_64-pc-windows-msvc`) | — | `rust-version = "1.92"` in `Cargo.toml` |
| `tauri` | `2.13.0` | MSRV `1.92` | `tray-icon` feature for tray menu + tooltip |
| `tauri-build` | `2.8.0` | MSRV `1.92` | build script |
| `tauri-plugin-global-shortcut` | `2.4.1` | MSRV `1.90` | global shortcut registration (`GlobalShortcutExt` / `Builder`) |
| `tauri-plugin-single-instance` | `2.5.5` | MSRV `1.90` | required by SPEC F3 (second launch exits immediately); ask before adding |
| `tauri-plugin-notification` | `2.8.1` | MSRV `1.90` | required by SPEC F1/F4/2.4 for Windows tray/toast notifications; ask before adding |
| `arboard` | `3.7.0` | MSRV `1.71.0` | Windows native clipboard via `Clipboard::new()`, `.get().text()`, `.set().text()` |
| `enigo` | `0.6.1` | MSRV `1.85` | keyboard simulation via `Keyboard::key(Key, Direction)` |
| `rodio` | `0.23.0` | MSRV `1.87` | WASAPI/CPAL playback via `OutputStreamBuilder::open_default_stream()`, `Sink::connect_new()`, `SamplesBuffer` |
| `serde` | `1.0.229` | MSRV `1.56` | derive macros for `Config` |
| `serde_json` | `1.0.154` | MSRV `1.71` | `config.json` read/write |
| `tracing` | `0.1.44` | MSRV `1.65.0` | structured logging |
| `tracing-subscriber` | `0.3.23` | MSRV `1.65.0` | log formatting / subscriber (needed with `tracing`); ask before adding |
| `tracing-appender` | `0.2.5` | MSRV `1.63.0` | rolling/file log writer in `%APPDATA%\SpeakIt\logs\`; ask before adding |
| Python | `3.14.4` | Windows x64 | pre-installed on target PC |
| `piper-tts` | `1.8.0` | `onnxruntime 1.31.1`, `numpy 2.5.4` | `OHF-Voice/piper1-gpl` `v1.8.0` |

## Phase 0: Piper integration evaluation (SPEC 2.3)

Tested options in order A -> B -> C:

1. **Option A (standalone Windows executable from `OHF-Voice/piper1-gpl`):** Not available. Verified `OHF-Voice/piper1-gpl` release `v1.8.0` ships only Python wheels (`piper_tts-1.8.0-cp39-abi3-win_amd64.whl` etc.) and source `.tar.gz`, with no standalone Windows `.exe`. (The `piper.exe` in Python `Scripts\` is a pip console entry-point launcher for `python -m piper`, and `piper --output-raw` lacks per-sentence framing boundaries on stdout.)
2. **Option B (`libpiper` CLI built for Windows):** Not practical on this PC without additional toolchain setup (`cmake` is not installed, and building `libpiper` from source still requires adding custom sentence framing over stdout).
3. **Option C (Python `piper-tts` in a virtual environment as a persistent child process) — CHOSEN:** `Python 3.14.4` and `piper-tts 1.8.0` (`onnxruntime 1.31.1`) work natively on this PC. Running a small persistent Python worker script (`python -u`) that loads `PiperVoice.load(...)` once at startup, reads one JSON request per line from `stdin` (`{"text", "length_scale", "volume"}`), and writes length-prefixed 16-bit mono PCM chunks (`<I` byte length + PCM bytes, terminated by `0`) to `stdout`:
   - Keeps the ONNX voice model loaded in memory across reads (never restarted per read).
   - Gives deterministic per-sentence boundaries so sentence 2 can be synthesized while sentence 1 plays.
   - Allows `speed` (`length_scale = 1.0 / speed`) and `volume` from `config.json` without restarting the process.
   - Runs 100% offline with zero network calls.

## Phase 0: Voice samples and latency measurements

Tested 3 English voices downloaded from `rhasspy/piper-voices` via `python -m piper.download_voices` into `spike/voices/`:

- `en_US-lessac-medium` -> `C:\Users\Dpointed-1\Documents\GitHub\speakit\spike\en_US-lessac-medium.wav`
  - Model load time: `12136.7 ms`
  - 3-sentence sample synthesis: `4835.8 ms`
- `en_US-amy-medium` -> `C:\Users\Dpointed-1\Documents\GitHub\speakit\spike\en_US-amy-medium.wav`
  - Model load time: `7236.3 ms`
  - 3-sentence sample synthesis: `1593.8 ms`
- `en_GB-alba-medium` -> `C:\Users\Dpointed-1\Documents\GitHub\speakit\spike\en_GB-alba-medium.wav`
  - Model load time: `6314.7 ms`
  - 3-sentence sample synthesis: `1224.4 ms`

Sample text used for all 3 WAV files:
> "SpeakIt reads your selected text aloud using a local voice engine. This test compares three English voices at normal speaking speed. Press the hotkey again at any time to stop playback."

### Warm worker time-to-first-audio (`en_US-lessac-medium`, single sentence)

Persistent Python worker spawned once (`9003.8 ms` startup + ONNX model load), then sent `"SpeakIt reads your selected text aloud using a local voice engine."` 4 times:

- Run 1 (first utterance after model load): `first_audio_ms = 739.6 ms`, `total_ms = 739.6 ms`, `164864` PCM bytes
- Run 2: `first_audio_ms = 405.1 ms`, `total_ms = 405.2 ms`, `173056` PCM bytes
- Run 3: `first_audio_ms = 455.3 ms`, `total_ms = 455.4 ms`, `183808` PCM bytes
- Run 4: `first_audio_ms = 437.6 ms`, `total_ms = 437.8 ms`, `174592` PCM bytes

Warm synthesis latency (`405 ms` to `740 ms`) is well under the `1500 ms` target.

### Open decision for Phase 1

- **Voice selection:** waiting for user choice among `en_US-lessac-medium`, `en_US-amy-medium`, and `en_GB-alba-medium`.
- **Additional crates implied by SPEC F1/F3/F4/2.2 (not explicitly listed in SPEC 2.2 table):** `tauri-plugin-single-instance` (`2.5.5`), `tauri-plugin-notification` (`2.8.1`), `serde` (`1.0.229`), `tracing-subscriber` (`0.3.23`), `tracing-appender` (`0.2.5`).
