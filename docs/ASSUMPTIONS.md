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

- `en_US-lessac-medium` -> `spike\en_US-lessac-medium.wav`
  - Model load time: `12136.7 ms`
  - 3-sentence sample synthesis: `4835.8 ms`
- `en_US-amy-medium` -> `spike\en_US-amy-medium.wav`
  - Model load time: `7236.3 ms`
  - 3-sentence sample synthesis: `1593.8 ms`
- `en_GB-alba-medium` -> `spike\en_GB-alba-medium.wav`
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

### High-quality voice check (requested by user)

Checked `python -m piper.download_voices`: `en_US-amy` only exists in `low` and `medium` (no `en_US-amy-high`). Available `high` English voices are `en_US-lessac-high`, `en_US-ljspeech-high`, `en_GB-cori-high`, `en_US-ryan-high`, and `en_US-libritts-high`.

Generated 3-sentence samples for female `high` voices:
- `en_US-lessac-high` -> `spike\en_US-lessac-high.wav` (`load=7276.5 ms`, `synth_3_sentences=6342.4 ms`)
- `en_US-ljspeech-high` -> `spike\en_US-ljspeech-high.wav` (`load=5523.7 ms`, `synth_3_sentences=5911.1 ms`)
- `en_GB-cori-high` -> `spike\en_GB-cori-high.wav` (`load=6178.8 ms`, `synth_3_sentences=5128.5 ms`)

Warm worker single-sentence latency (`en_US-lessac-high`):
- Worker ready: `5645.7 ms`
- Run 1: `first_audio_ms = 1902.3 ms`
- Run 2: `first_audio_ms = 1778.3 ms`
- Run 3: `first_audio_ms = 1910.4 ms`

Note: `high` models exceed the `1500 ms` `first_audio_ms` target on CPU (`1778–1910 ms`), whereas `en_US-amy-medium` synthesized all 3 sentences in `1593.8 ms`.

### Phase 0 Decisions (confirmed by user)

- **Primary voice:** `en_US-amy-medium` (chosen for <1.5s latency and natural quality).
- **Secondary alternative voice (manual `config.json` override only, never automatic fallback):** `en_GB-cori-high`.
- **Phase 1 crates:** `tauri` (`2.13.0`, feature `tray-icon`), `tauri-build` (`2.8.0`), `tauri-plugin-single-instance` (`2.5.5`), `tracing` (`0.1.44`), `tracing-subscriber` (`0.3.23`), `tracing-appender` (`0.2.5`).
- **Tray icon & minimal frontend:** `tauri.conf.json` sets `"windows": []` and `"frontendDist": "../dist"` with a blank placeholder `dist/index.html`. Tray icon is embedded via `include_bytes!("../icons/icon.png")` and Windows executable icon uses `icons/icon.ico`.

### Phase 2 Decisions (Config)

- **Config location:** `%APPDATA%\SpeakIt\config.json` (same base app directory as `logs/`).
- **Default `voice_model_path`:** resolves to `<resource_dir>/voices/en_US-amy-medium.onnx` when present, otherwise `%APPDATA%\SpeakIt\voices\en_US-amy-medium.onnx`.
- **Piper speed mapping:** `length_scale = 1.0 / speed` (`speed` in `0.5..=2.0`, so `speed = 2.0` -> `length_scale = 0.5` faster speech; `speed = 0.5` -> `length_scale = 2.0` slower speech).
- **`max_chars` minimum:** positive integer (`>= 1`, default `20000`).
- **Field-level validation:** `config.json` is parsed via `serde_json::Value` object inspection so one invalid field (wrong type or out of range) falls back to that field's default only, logs a warning, and triggers one startup notification without discarding other valid fields.
- **Hotkey validation:** `tauri_plugin_global_shortcut::Shortcut::from_str` validates the configured `hotkey` string directly against Tauri's shortcut parser.

### Phase 3 Decisions (Speech Engine & Playback)

- **Audio playback (`rodio 0.23.0`):** Uses `rodio::DeviceSinkBuilder::open_default_sink()`, `rodio::Player::connect_new(sink.mixer())`, and `rodio::buffer::SamplesBuffer::new(NonZero<u16>, NonZero<u32>, Vec<f32>)`.
- **Piper worker script:** `piper_worker.py` is embedded via `include_str!` and launched with `python -u -c` (overridable via `SPEAKIT_PYTHON` env var or bundled venv). Protocol: startup outputs 8-byte little-endian `(sample_rate: u32, channels: u32)`; each request is one JSON line `{"text", "length_scale", "volume"}`; response is length-prefixed `<I` 16-bit signed PCM chunks terminated by `0`.
- **Windows child process hiding:** `CREATE_NO_WINDOW` (`0x0800_0000`) is isolated in `platform/windows.rs` so spawning the Python Piper worker never flashes a console window.
- **Voice asset location in dev:** `en_US-amy-medium.onnx` and `en_US-amy-medium.onnx.json` are placed in `src-tauri/voices/` (`*.onnx` gitignored to keep repository history small).

### Phase 4 Decisions (Sentence Splitting & Streaming)

- **Long-sentence wrapping:** A single sentence without punctuation or line breaks longer than `400` characters is split at the nearest word boundary (comma/semicolon/space) so synthesis stays responsive while keeping normal sentences intact.
- **`max_chars` cut rule:** Input exceeding `max_chars` is cut at the last sentence end within `max_chars` (or at a word boundary within `max_chars` if even the first sentence exceeds `max_chars`).
- **Gapless streaming:** Sentences are synthesized sequentially on `speakit-speech` with bounded lookahead (`<= 2` buffered segments in `rodio::Player`) and appended directly to the active `rodio::Player` queue so sentence `N+1` is generated while sentence `N` plays.
- **Fast stop:** Calling `stop()` increments an `AtomicU64` generation counter, clears the sentence queue, and calls `rodio::Player::stop()`, discarding any in-flight synthesis result for the cancelled generation.

### Phase 5 Decisions (Hotkey & Selection Capture)

- **Clipboard (`arboard 3.7.0`):** Wrapped behind `ClipboardBackend` trait in `platform/mod.rs` so Flow 1 steps 5-9 and all F1 retry/restore edge cases are unit-tested with `FakeClipboard`.
- **Keyboard simulation & release wait (`enigo 0.6.1` + `GetAsyncKeyState`):** Modifier release polling (Ctrl, Alt, Shift, Win) in `platform/windows.rs` uses `user32.dll`'s `GetAsyncKeyState` via FFI (no extra crate), polling every `10 ms` up to `300 ms` before sending `Ctrl+C`.
- **Non-text original clipboard:** When original clipboard contains non-text data (e.g., an image), SpeakIt logs a warning and restores `""` so the temporary marker string never remains on the clipboard.

### Phase 7 Decisions (Windows NSIS Packaging)

- **Bundled Python packages (`piper-site/`):** `piper-tts==1.8.0` and its runtime dependencies (`onnxruntime`, `numpy`, `pathvalidate`, `protobuf`, `flatbuffers`, `packaging`, `espeak-ng-data`) are installed via `pip install --target src-tauri/piper-site` and bundled under `bundle.resources` (`"piper-site/"`) alongside `voices/en_US-amy-medium.onnx` and `.onnx.json`.
- **Clean user profile isolation:** When `piper-site/` is found next to the app resources, `PiperEngine` spawns `python -s` (ignoring user `%APPDATA%\Python` site-packages) with `PYTHONPATH` pointing to the bundled `piper-site` directory. Note: target Windows machine needs Python 3.14 installed (or `C:\Python314\python.exe` / `python` on PATH).
- **Windows verbatim path normalization:** `\\?\` prefixes returned by `app.path().resource_dir()` are stripped before writing `config.json` or passing paths to `Command` / Python / ONNX Runtime.
- **NSIS installer temp error — root cause and fix (2026-12-02, confirmed by user 2026-12-02):** `Error writing temporary file. Make sure your temp folder is valid.` occurs at install time, not build time. The folder `C:\Users\<user>\Documents\GitHub` carries an explicit `Mandatory Label\Low Mandatory Level:(OI)(CI)(NW)` from the sandboxed environment (ACL group `CodexSandboxUsers`), so every file built under it inherits Low. Per Microsoft Learn (Mandatory Integrity Control, checked 2026-12-02): a process starts at the lower of the user's and the executable's integrity level, and a Low-integrity principal cannot write to a Medium-integrity object even when the DACL allows it. NSIS therefore cannot create its `%TEMP%` extraction directory. Running the installer as administrator works because elevation gives High integrity, which may write to Medium objects — this is the workaround the user confirmed, not the fix. `installMode: "currentUser"` does not help because the label is on the file, not controlled by the NSIS script. Durable fix: `scripts/build-installer.ps1` runs the Tauri build and then `icacls <setup.exe> /setintegritylevel M`, verifying the result; `-SkipBuild` relabels an existing installer. One-time machine-level option that also covers future repos: `icacls "$HOME\Documents\GitHub" /setintegritylevel '(OI)(CI)M' /T /C /Q`. Measured on 2026-12-02: the recursive run is a slow whole-tree SACL rewrite (stopped after ~20 minutes at roughly 35 of 54 repos), so it was scoped to `speakit` instead. `icacls` on a folder alone does not relabel children that carry an explicit label; the slow part is Windows propagating the inheritable ACE to children. The scoped run `icacls <repo> /setintegritylevel '(OI)(CI)M' /T /C /Q` processed 25,620 files, and a new file created under `src-tauri/target` inherited Medium. The `Documents\GitHub` root was left explicit Low by user decision, so new top-level repos will still inherit Low. Do not switch to `installMode: "perMachine"` just to force UAC: that installs an unnecessarily elevated app and does not address the label.

### Voice engine crash on embedded NUL (fixed 2026-12-02)

- **Symptom:** the tray showed "Voice engine stopped", and afterwards every hotkey logged `Voice engine stopped; ignoring hotkey read request` until the app was restarted. It happened twice with the same 712-character selection.
- **Evidence (`%APPDATA%\SpeakIt\logs\speakit.log.2026-12-02`):** after three sentences, `Piper worker stopped cleanly status=ExitStatus(ExitStatus(1))`; the single restart reported `started and ready`, then exited 1 again, and the app logged `Speech synthesis failed error=Voice engine stopped: Piper stdout read failed: failed to fill whole buffer`.
- **Root cause:** Piper 1.8.0's `espeakbridge` raises `ValueError: embedded null character` for a sentence containing U+0000. `piper_worker.py` had no exception handling, so the worker exited with code 1. The supervisor retried the same sentence, so the restarted worker crashed again and the engine was marked permanently failed. The app piped stderr but never read it after startup, so the traceback was invisible.
- **Repro:** a temporary probe sent `"a\x00b"` to the same worker and captured `ValueError: embedded null character`; the Rust regression test failed with the same `failed to fill whole buffer` error as the log.
- **Fix:** `piper.rs::sanitize_text` replaces NUL with a space before the request is serialized (unit test `sanitize_text_replaces_nul_with_space`). `piper_worker.py` also replaces NUL and wraps each request in `try/except`, prints the traceback to stderr, and closes the utterance with a zero-length frame, so one bad sentence cannot kill the engine. `piper.rs` now drains worker stderr on a background thread and logs it. End-to-end regression test: `piper_handles_embedded_nul_in_text`.
- **Related environment note:** the `Documents\GitHub` Low integrity label (Phase 7) also affects build output: the `config` tests failed with `create temp test dir: Access is denied` until the test executable was relabeled Medium, because a Low process cannot write to the Medium `%TEMP%`. Same root cause as the installer issue. On 2026-12-02 the `speakit` repo (root + 25,620 files) was relabeled Medium; the `Documents\GitHub` root stays Low, so only this repo is fixed and new top-level repos would still inherit Low.

### Phase 8 Decisions (Settings Window)

- **No new dependencies:** the window is plain HTML/CSS/JS in `dist/` (already the Tauri `frontendDist`) with `withGlobalTauri: true`; no framework, package manager, dev server, or HTTP client.
- **Window lifecycle:** one `settings` webview is created lazily on first open (540 x 680, non-resizable, centered) and reused afterwards. The close button and **Cancel** hide it; the tray app keeps running. Hiding emits `settings-hidden`, so the form reloads from config and unsaved edits are discarded. It opens from the tray **Settings…** item or a tray double-click.
- **Editable fields:** `hotkey`, `speed`, `volume`, `max_chars`. `voice_model_path` is displayed read-only, preserving the one-voice rule. Ranges mirror `config.rs`: speed `0.5..=2.0`, volume `0.0..=1.5`, `max_chars >= 1`.
- **Hotkey entry:** the window records a key chord (at least one of Ctrl/Alt/Shift/Super) and writes it in the shortcut parser's `Ctrl+Alt+R` form. `Escape` cancels recording. The backend re-validates with `Shortcut::from_str` plus a modifier check.
- **Apply on save:** the new hotkey is registered while the old one is still active. If registration fails (already in use), nothing is saved and the old hotkey keeps working. On success the old shortcut is unregistered. If the config write then fails, the new shortcut is unregistered and the old one is left active.
- **Live speech options:** `LiveSettings` (`length_scale`, `volume`, `max_chars`) sits behind an `Arc<Mutex<_>>` shared with the speech worker. The worker reads it for every new utterance, so saved speed, volume and `max_chars` apply to the next read without restarting Piper.
- **Atomic config save:** `config::save_to_path` serializes to a sibling `.json.tmp` file and renames it over `config.json`, creating the parent directory when needed.
- **CSP:** `tauri.conf.json` sets `default-src 'self'; connect-src ipc: http://ipc.localhost; img-src 'self' data:; style-src 'self'`. The window has no remote URLs and makes no network requests.
- **Capability:** the default capability lists both `main` and `settings` window labels. The three commands are app commands registered with `tauri::generate_handler!`.

### Phase 9 Decisions (Voice Switcher)

- **Voice folders:** `%APPDATA%\SpeakIt\voices` (created at startup) plus the installed `<resource_dir>\voices` folder. The current voice's own folder is also scanned so a voice chosen from another location stays visible. Duplicate paths and same-named files are listed once; the configured voice's folder is scanned first so the copy the user selected wins.
- **Eligibility:** a voice is listed only when `<name>.onnx` exists and its `<name>.onnx.json` sidecar exists. No files are copied, moved, downloaded, or validated against a network service.
- **Friendly names:** Piper filenames such as `en_US-amy-medium.onnx` become `Amy (US English, medium)`. The language label comes from the `xx_YY` prefix; quality comes from the sidecar's `audio.quality` when present, otherwise from the filename. Files whose first segment is not an `xx_YY` language code use the sidecar's `language.code` when present (so `fortune-en-multi.onnx` becomes `Fortune (US English, medium)`), otherwise the stem with dashes replaced by spaces (so `my-custom-voice.onnx` stays `my custom voice`).
- **Preview:** speaks the fixed sample `Hello. This is a preview of the selected voice.` with the current speed and volume. The saved voice and `config.json` are untouched. The current voice reuses the running engine; another voice uses a temporary `PiperEngine` that is shut down after the sample. Preview sets `SpeechState::Speaking`, so the normal hotkey stops it.
- **Live switch:** the worker starts the new `PiperEngine` first, then shuts down the old supervisor and replaces it. If the new model fails to load, the old engine keeps running. `config.json` is written only after the switch succeeds; if the write fails, the worker switches back to the previous voice.
- **Threading:** `preview_voice` is async and waits on a blocking task so a long sample does not block the Tauri main thread. `save_settings` stays synchronous and waits up to 90 seconds for the worker.
- **No new dependencies:** discovery uses `std::fs` and the already-present `serde_json`. No file-dialog, HTTP, telemetry, or voice-download code was added.

### Phase 10 Decisions (Optional Beep)

- **Plan:** add `beep` (default `true`) to `Config`, `SettingsView`, `SettingsInput`, `LiveSettings` and the settings checkbox; play one short generated tone before the first sentence and one after playback finishes; skip beeps for previews, empty selections, stopped reads, and failed reads; document the toggle.
- **No new dependencies:** the beep is a 120 ms 880 Hz mono sine wave generated in Rust with 5 ms fades and played through the existing `AudioPlayer`. No Windows `Beep` API, no audio files, no network.
- **Volume:** the beep amplitude follows the saved volume setting and is clamped below clipping. Volume `0` makes the beep silent, matching speech.
- **Live toggle:** `LiveSettings` carries `beep`, so saving the checkbox applies to the next read without restarting Piper.
- **End-beep rule:** the closing beep plays only when the same playback generation is still active, so pressing the hotkey to stop does not add a trailing beep.

### Phase 11 Decisions (Versioned Releases & Rollback)

- **Version source of truth:** `src-tauri/tauri.conf.json` drives the installer filename; `src-tauri/Cargo.toml` drives `env!("CARGO_PKG_VERSION")`, which the Settings footer shows. `scripts/release.ps1` updates both together and refuses a version that is not greater than the current one.
- **Version policy before 1.0.0:** a new feature bumps the minor version (`0.1.0` -> `0.2.0`), a bug fix bumps the patch version (`0.2.0` -> `0.2.1`), and a breaking change bumps the major version. `-Version x.y.z` is available for an explicit release.
- **Release command:** `scripts/release.ps1` runs `cargo fmt --check`, `cargo clippy -- -D warnings`, and `cargo test`, then bumps the version and calls `scripts/build-installer.ps1`. `-SkipChecks` exists only for retrying a failed build; `-SkipBuild` updates the version files only.
- **Installer archive:** `scripts/build-installer.ps1` copies the built installer to `installers/SpeakIt_<version>_x64-setup.exe` and relabels the copy Medium. `installers/` is gitignored because each file is about 110 MB. An existing archive is never overwritten: if the same version produces different bytes, the script stops and asks for a version bump.
- **Rollback:** running an older installer replaces the current install. Tauri's config reference (checked 2026-12-03, https://v2.tauri.app/reference/config/#windowsconfig) documents `bundle.windows.allowDowngrades` defaulting to `true`, and the generated `src-tauri/target/release/nsis/x64/installer.nsi` contains `!define ALLOWDOWNGRADES "true"`. Settings in `%APPDATA%\SpeakIt\config.json` are not removed by the installer.
- **Visibility:** the Settings footer shows `SpeakIt <version>` next to the config path, so the installed version is visible without opening Apps & features.

### Hotkey switch-on-new-selection (issue #9, 2026-12-05)

- **Behavior:** pressing the hotkey while `Speaking` stops the current read immediately, then captures the current selection. A different selection starts a new read; nothing, whitespace/symbols only, or the exact same text leaves the app `Idle`.
- **Why stop first:** capturing before stopping would delay a stop by up to the 300 ms key-release wait plus the 500 ms clipboard poll, breaking the 300 ms stop target in `GOAL.md`.
- **Accepted cost:** every press while speaking now sends `Ctrl+C` and briefly writes a marker to the clipboard, including presses meant only to stop. In a terminal, that Ctrl+C can interrupt a running command. Windows UI Automation was rejected for v1 because it needs a new dependency and is not universal across apps.
- **Same-text rule:** exact string match against the selection text of the read that was actively speaking when the hotkey was pressed. The snapshot is cleared after the decision, so after a stop the same text reads normally again.
- **Feedback:** a no-selection or same-text stop is silent. A busy clipboard shows the existing "Clipboard busy" tooltip; other capture errors are logged. A switch plays the normal opening beep for the new read and no closing beep for the interrupted read.
- **Scope:** the behavior is always on (no new config field). A voice preview is not a read: the hotkey only stops it. A press in the short window after a switch capture finishes and before the new read sets `Speaking` (while the worker finishes any in-flight synthesis) is ignored so the selection is not read twice, and an extra press during the switch capture is ignored.
- **Switch latency:** the new read starts after any in-flight sentence synthesis finishes because the speech worker is single-threaded. The audio stop itself is still within 300 ms.
- **No new dependencies:** the existing selection capture and clipboard restore path is reused.

### Voice discovery hardening and bundled-voice latency (issues #13, #12, #14, 2026-12-09)

- **Bundled voices (0.4.2):** `en_US-amy-medium`, `en_US-mei-high` and `fortune-en-multi` are shipped from `src-tauri/voices/` through `bundle.resources`. Models stay gitignored; the `.onnx.json` sidecars are tracked. Installer sizes: `0.4.2` = 305,243,449 bytes, `0.4.3` = 305,226,011 bytes and `0.4.4` = 305,235,915 bytes (~291 MiB). Size work is deliberately deferred to #11.
- **Duplicate names:** the configured voice's own folder is scanned first, then `%APPDATA%\SpeakIt\voices`, then the installed `voices` folder. One entry is shown per file name, so the configured copy wins over an identical bundled file. `dist/settings.js` adds the configured path only when the scanned list does not contain it; the Rust side owns the configured-copy preference.
- **Sidecar-only names:** when the filename has no `xx_YY` prefix, `language.code` from the sidecar supplies the language. The language token and voice-metadata tokens are removed: quality tokens (`x_low`, `low`, `medium`, `high`) and the `multi` variant. Meaningful tokens after the language are kept. `fortune-en-multi` -> `Fortune (US English, medium)`; `my-voice-en-podcast` -> `My voice podcast (US English)`; `my-cool-voice` -> `My cool voice (US English)`; a bare `en` sidecar code is accepted and labelled `English`.
- **Multi-speaker voice:** `fortune-en-multi` has 7 speakers in its sidecar; the app always uses Piper's default speaker 0. A speaker selector is not in v1.
- **Measured latency (0.4.3, warm worker, first sentence of the 3-sentence sample, 2026-12-09):**

  | Voice | run 1 | run 2 | run 3 |
  |---|---|---|---|
  | `en_US-amy-medium` | 384 ms | 279 ms | 272 ms |
  | `en_US-mei-high` | 894 ms | 827 ms | 760 ms |
  | `fortune-en-multi` | 305 ms | 214 ms | 208 ms |

  All are under the 1500 ms target. Reproduce with `cargo test --manifest-path src-tauri/Cargo.toml measure_bundled_voice_latency -- --ignored --nocapture`.

### On-demand voice catalog (ADR 0003, ADR 0004, issue #15, checked 2026-12-09)

- **Voice hosting:** `rhasspy/piper-voices` is canonical. Its root `voices.json` (190 entries) has `language`, `quality`, `num_speakers`, `speaker_id_map` and `files{size_bytes, md5_digest}`. It has **no** SHA-256 field, no per-voice licence field, and no sample entries.
- **Download URLs:** `https://huggingface.co/rhasspy/piper-voices/resolve/main/<family>/<locale>/<name>/<quality>/<file>`. Anonymous access works; the response is 302 to a signed CDN URL. `Accept-Ranges: bytes` is supported.
- **Integrity:** the true SHA-256 is `X-Linked-ETag` on the pre-redirect response, or `lfs.oid` in the tree API. The CDN `ETag` after the redirect is a xet hash and is **not** the SHA-256.
- **Samples:** every voice directory ships `<voice dir>/samples/speaker_<n>.mp3` (one per speaker). `en_US-amy-medium` sample 0 is 104,584 bytes, `audio/mpeg`.
- **Verified entries:** `en_US-amy-medium` is 63,221,984 bytes with SHA-256 `cf9ccdec59f05adee47173f6fb4d89e8b0c5f30c178748d2572fe4efd1d2724c`; its sidecar is 6,289 bytes with SHA-256 `27490c2197e3e7b566b051fc0b1dae21200e72b44c209731419effdbbe0789e5`. `fortune-en-multi` is 77,066,341 bytes with SHA-256 `951476855732b4e3102025779a6359eff0a57e0dcf9de07c50ded5d456e7a079` in the third-party repo `fox3000foxy/piper-checkpoints-fortune-en-multi`; its sidecar is 5,438 bytes with SHA-256 `0c1b34a34065c2eaf1893ac009de25300d126b19db6a7c5ae72bb16513713523`. All four hashes match the local files byte-for-byte.
- **No public source:** `en_US-mei-high` is absent from the Piper index, the HF model search and all aliases. It stays a local drop-in voice and is not in the catalog.
- **Licences:** Piper's `docs/LICENSING.md` grants no licence over voice models; each voice's `MODEL_CARD` does. `en_US-amy-medium` is CC BY 4.0, so attribution is required. `fox3000foxy/piper-checkpoints-fortune-en-multi` states no licence; its catalog entry records `unknown (third-party upload)` with a link to that repo. The catalog stores `license` and `license_url` and the UI shows them.
- **Rust client:** `reqwest` 0.13.5 uses the `rustls` feature (not `rustls-tls`, which was 0.12.x), MSRV 1.85.0. `sha2` 0.11.3 has MSRV 1.88. Both fit the project's `rust-version = "1.92"`. `tauri-plugin-http` 2.10.0 is for frontend fetch only and is not needed.
- **Bonuses not in the catalog:** resume is technically possible (`206`), but v1 restarts a failed download to avoid signed-URL expiry handling.

### Voice catalog file and sidecar hashes (checked 2026-12-10)

- **Catalog shape:** `src-tauri/voices-catalog.json` is `{"voices": [...]}`. Adding a voice is one object in that array. Optional fields are `sample_url`, `license` and `license_url`; all other fields are required. Invalid entries are skipped with a log line, so one typo cannot hide the rest.
- **Sidecar SHA-256 (model bytes verified earlier):** `en_US-amy-medium.onnx.json` is 6,289 B with SHA-256 `27490c2197e3e7b566b051fc0b1dae21200e72b44c209731419effdbbe0789e5`; `fortune-en-multi.onnx.json` is 5,438 B with SHA-256 `0c1b34a34065c2eaf1893ac009de25300d126b19db6a7c5ae72bb16513713523`. Both downloaded from the pinned URLs and diffed byte-for-byte against `src-tauri/voices/`.
- **Sidecars are not stored in LFS in the Fortune repo:** its sidecar answers with a 40-hex git blob id in `X-Linked-ETag` (`b6bac623…`), not a SHA-256. The true SHA-256 must be computed from the file body, which is what the catalog pins. Only the model responses carry the LFS SHA-256.
- **Fortune has no sample and no model card:** `samples/speaker_0.mp3` and `MODEL_CARD` both answer 404 in `fox3000foxy/piper-checkpoints-fortune-en-multi`; its tree holds only `.gitattributes`, the `.ckpt`, the `.onnx` and the `.onnx.json`. Samples exist only in the canonical `rhasspy/piper-voices` layout. So `sample_url` and licence are optional in the catalog, and the UI omits the Sample button and shows the licence as not stated with a link to `homepage`.
- **Amy licence:** its `MODEL_CARD` says "License: See URL" and points to `github.com/MycroftAI/mimic3-voices` (CC BY 4.0), so the catalog pins `license: "CC BY 4.0"` with the Creative Commons deed as `license_url` and the HF voice folder as `homepage`.
- **Hash comparison:** the catalog accepts upper- or lower-case hex and the download check compares case-insensitively.

### Phase 12 implementation decisions (2026-12-10)

- **Download files:** the sidecar is fetched and verified first, then the model, each into `<file>.part` next to its final name. Both `.part` files must verify before either is renamed; the sidecar is renamed first, so a crash between the two renames leaves a model that voice discovery ignores. Cancel, failure and task errors delete both `.part` files, and leftover `.part` files are deleted at startup.
- **Streaming:** 64 KiB chunks, SHA-256 updated while writing, 100 ms progress throttle, 20 s connect timeout and 900 s whole-request timeout. `DownloadManager` allows one download at a time and a second request is refused with the running id.
- **Download states:** `downloading -> verifying -> installed | failed | cancelled`, sent as the `voice-download-progress` event with `{id, state, downloaded, total, message}`. Progress counts model bytes only, because the sidecar size is not in the catalog.
- **Sample preview:** the mp3 is fetched to `%TEMP%`, decoded with `rodio::Decoder` and played once through a temporary `AudioPlayer`. `rodio` already pulls `symphonia-bundle-mp3`, so no feature and no new crate were added. The hotkey stops reads and voice previews but not a catalog sample.
- **Opening links:** licence and source links open in the default browser through `ShellExecuteW` in `platform/windows.rs`. No shell or opener plugin was added. `settings::open_link` only accepts a `https` URL that appears in the shipped catalog.
- **Settings window size:** 560 x 780, fixed. The content scrolls under a fixed footer so Save is always visible. On a first run with no usable voice, the Voices panel is moved to the top so the catalog is the first thing shown.
- **No voice at startup:** no Piper process is started, the tray keeps running, the settings window opens on the Voices section, and the hotkey shows "No voice installed — open Settings". Downloading or picking a voice starts the engine through `app::start_speech_runtime` and then writes `config.json`.
- **Bundled voices removed:** `bundle.resources` now holds only `voices-catalog.json` and `piper-site/`. The tracked `.onnx.json` sidecars stay in `src-tauri/voices/` for development; the models stay gitignored. The generated `installer.nsi` was checked: it lists zero voice models, zero `tashkeel/model.onnx` and the catalog twice.
- **Installer size (measured 2026-12-10):** removing the models alone gave **59,688,908 B** (~57 MB), over the 40 MB gate: the ONNX weights barely compress, so the earlier "36 MB" estimate was optimistic. `scripts/prune-piper-site.ps1` now removes 25.3 MB that an English build never loads — `piper/hebrew` (20.4 MB, Hebrew niqqud model), `piper/tashkeel/model.onnx` (4.6 MB, Arabic diacritics) and `piper/train` (0.3 MB). Both are imported lazily inside the Hebrew and Arabic phonemizer branches, and `cargo test piper_` still synthesizes real audio afterwards. The 0.5.1 installer measured **35,584,145 B** (33.94 MiB); the pre-review-fix 0.5.0 build was 35,559,191 B. Restore the full bundle with `python -m pip install --target src-tauri/piper-site piper-tts==1.8.0`.
- **Live download test:** `cargo test live_download_amy_from_hugging_face -- --ignored` downloaded Amy's 63,221,984 bytes in 35.7 s, verified both SHA-256 values, installed both files and left no `.part` file. `cargo test` itself stays network-free; this test is ignored.

### Open-source release prep (2026-12-11)

- **Licence:** the SpeakIt source is MIT. The installer bundles the GPL-3.0 Piper runtime as a separate program, so the GPL text ships with it at `licenses\GPL-3.0.txt`; `LICENSE` and `THIRD_PARTY_NOTICES.md` state that the MIT grant covers only the SpeakIt source.
- **Clean-clone builds:** `tauri-build` copies every `bundle.resources` entry during the build script, so a missing `src-tauri/piper-site/` fails `cargo check`, `clippy` and `test`. The folder keeps a tracked `.gitkeep` and ignores its contents; the Piper runtime is installed only for local runs and releases.
- **CI:** the workflow runs fmt, clippy and test on a clean clone. Piper integration tests skip when the ignored voice models are absent, so CI needs no download.
- **Repository metadata:** description, homepage and topics are set, Discussions is enabled, and private vulnerability reporting is enabled once the repository is public.
- **Installer size (measured 2026-12-12):** 0.6.1 is **35,586,150 B**, still under the 40 MiB gate after adding `licenses/GPL-3.0.txt` (35.8 KB) and the `piper-site/.gitkeep` placeholder (shipped as a 3-line file, 264 B). The earlier 0.6.0 build (35,587,125 B) is superseded and not published.

### Settings UI polish (2026-12-14)

- **Explicit save stays.** F5 defines Save and Cancel, so the window keeps them; the footer is fixed below the scrolling content so both are always reachable, and Save is disabled while the form is clean or invalid.
- **One voice surface.** The catalog rows and a new "Other voices on this PC" list replace the "On this PC" select and its separate Preview row. A catalog row uses "Use" for the installed copy and "Preview" for the local voice; a not-installed row keeps "Download" and the hosted "Sample". "Rescan" replaces "Refresh" but still rescans both folders.
- **Rescan does not reset the form.** It calls `get_settings` and applies only the voice fields, so unsaved speed, volume, hotkey and max-chars edits survive.
- **Voice switching does not reset the form.** `select_voice` returns a full view, but only the voice fields are applied. The existing behaviour (selecting a voice persists it immediately) is unchanged.
- **Config path is not a UI row.** The masthead shows `v<version>` with the config path in its tooltip; the 10 px config line is gone.
- **Keyboard:** Esc closes the window when not recording a hotkey; Ctrl+S saves when the form is dirty and valid.
- **Readability:** 14 px base, 12 px hints, muted text darkened to at least 4.5:1 on both the page and card backgrounds. No new dependency and no network change.
- **Installer size (measured 2026-12-15):** 0.7.0 is **35,587,449 B** (33.94 MiB), under the 40 MiB gate. SHA-256 `FF888264071E42B029F049EC944FA0FCB5945CB6ABA3661C63CFFF0F91AB19DC`.



### Sidebar and About view (2026-12-15)

- **Window size:** opens at 960 x 540 (16:9) and is resizable and maximizable, with a 760 x 480 minimum. The views fill the height between masthead and footer; content is capped at 900 px wide and centered on wide windows, and any view taller than the space scrolls inside its own region. This replaces the fixed 560 x 780 and 720 x 800 sizes.
- **About layout:** the two About panels sit side by side above an 860 px window width and stack below it. At 960 x 540 all five views fit without scrolling at 100 % scaling.
- **Sidebar, not anchor links.** Hotkey, Reading, Voices, Appearance and About are separate views in one form. One form keeps a single dirty flag and one Save, so switching views never drops unsaved edits. The footer sits outside the views, so status, unsaved state, Cancel and Save are always visible.
- **No deep links.** A view is a DOM switch, not a route, so the window never needs a URL or a history stack. The first view is chosen once per window: Voices when no usable voice is installed, Hotkey otherwise.
- **Invalid fields are visible from any view.** An invalid max-chars value marks the Reading nav item with a dot and repeats the message in the footer, so Save being disabled is never a dead end.
- **About links:** `open_link` now accepts the five fixed project URLs (source, new issue, LICENSE, THIRD_PARTY_NOTICES.md, SECURITY.md) plus the catalog `license_url` and `homepage` values. `PROJECT_LINKS` in `settings.rs` is the only source, and `is_allowed_link` is unit-tested. Still https-only, still no shell or opener plugin.
- **About content:** version, a privacy note, the project links, and the config and voices paths. The paths are read-only text; there is still no file picker and no "open folder" command.
- **Accessibility:** the active nav item carries `aria-current="page"`, nav items are real buttons with visible focus rings, and disabled buttons keep 4.5:1 contrast instead of using opacity. Lighthouse accessibility is 100 on the About view.
### Theme selection (2026-12-15)

- **Theme is stored, not derived.** `config.json` keeps `theme` as `system`, `light` or `dark`, defaulting to `system`. A missing field keeps the default with no warning, so older config files need no migration; an unknown value warns and falls back to `system`.
- **Preview now, persist on Save.** Picking a theme repaints the window immediately so the choice can be judged, but only Save writes it. Cancel and the close button put the saved theme back, which keeps the one-form, one-Save model of every other field.
- **Theme before first paint.** CSS keys off `html[data-theme="light"|"dark"]`, and a tiny inline script in `index.html` sets it from a `localStorage` mirror of the saved choice (resolving `system` with `matchMedia`) before the stylesheet loads. The mirror is a paint hint only: `config.json` stays the source of truth, and `get_settings` corrects the window if the two disagree.
- **System follows Windows live.** A `matchMedia("(prefers-color-scheme: dark)")` listener repaints while `system` is selected, including an unsaved preview. The radio group is native inputs, so arrow keys switch themes and the swatch cards carry the checked state via `data-checked` rather than `:has`, which older WebView2 builds lack.
- **No new surface.** The theme is one more field in the existing settings commands; no dependency, no network call, no extra window.
- **Installer icon:** NSIS does not inherit the app icon by default. `bundle.windows.nsis.installerIcon` and `uninstallerIcon` now point at `icons/icon.ico`, so the setup and uninstaller executables show the SpeakIt logo instead of the default NSIS icon. No extra image files or dependencies are added.
- **Installer size (measured 2026-12-15):** 0.8.0 is **35,581,067 B** (33.93 MiB), under the 40 MiB gate. SHA-256 `AA7F0BCEACEB352C57C272ED7230E18C82F354E2EDA6669364FBA58EDAD8413B`.
- **Installer size (measured 2026-12-16):** 0.9.0 is **35,578,844 B** (33.93 MiB), under the 40 MiB gate. SHA-256 `BFB19F65EA3B88D0056E5E66E7F9185CABB8438B8044BC1428BD566EA98F5CD3`.

### Hotkey HUD (ADR 0002, issue #28, 2026-12-18)

- **Window:** Tauri webview label `hud` loading `dist/hud.html`, created hidden in `setup()`, transparent, undecorated, always on top, skips the taskbar, non-focusable, and click-through (`set_ignore_cursor_events(true)`). No new dependency and no config field.
- **Placement:** transparent 304x80 logical px window at top-centre of the monitor holding the foreground window at hotkey press, with a 12 logical px top gap. Win32 `GetForegroundWindow` + `GetMonitorInfoW` (work area) + `GetDpiForMonitor` in `platform/windows.rs` supply physical coordinates and DPI scale; the monitor chosen at press is kept for that read/HUD session, and the next press follows the active monitor again. Fallback is cursor monitor, then primary monitor via Tauri if the platform helper is unavailable.
- **Feedback timing:** pending waveform immediately on press; full waveform while speaking (`hud:speaking`); after finish, lingers 600 ms then fades 200 ms (`hud:idle`, native hide after 800 ms). Non-starting presses show a stop pulse for 800 ms. Errors show a short text label in the pill for 1.8 s including fade. Fade/slide in is 150 ms and fade out 200 ms.
- **Messages:** error labels reuse "No text selected", "Clipboard busy", and "Voice engine stopped"; no installed voice uses "No voice installed — open Settings"; other capture failures use "Selection failed". Settings Preview/Sample buttons do not show the HUD; pressing the hotkey to stop a voice preview shows the brief stop pulse.
- **Events:** `hud:show` (`mode` pending/stop/error, optional `message` and `durationMs`), `hud:speaking`, `hud:idle`, `hud:hide`. An epoch counter guards hide timers so a stale speech-worker finish cannot hide a newer hotkey press. `capabilities/default.json` includes the `hud` window label.
- **Scope:** HUD only; existing read beep unchanged. A distinct press sound is deferred to a later issue.

### Non-ASCII text mangled on Windows (issue #27, fixed 2026-12-18)

- **Symptom:** selected text containing typographic punctuation such as `”` (U+201D) logged `UnicodeEncodeError: 'utf-8' codec can't encode character '\udc9d' ... surrogates not allowed` and `sample_count=0`, so that sentence was silent.
- **Root cause:** Rust writes the request as raw UTF-8 JSON, but Windows piped stdin in `piper_worker.py` defaulted to cp1252 with `surrogateescape`. The byte `0x9D` of U+201D is undefined in cp1252 and became the lone surrogate `\udc9d`, which Piper's `espeakbridge` rejects. Most ASCII text was unaffected.
- **Fix:** `piper_worker.py` reads raw stdin bytes (`sys.stdin.buffer.readline()`) and lets `json.loads` decode UTF-8, independent of the Windows code page. Regression test `piper_handles_unicode_punctuation_in_text` synthesizes curly quotes and an em dash and asserts non-empty audio.
- **Installer size (measured 2026-12-18):** 0.9.1 is **35,572,627 B** (33.92 MiB), under the 40 MiB gate. SHA-256 `5F3E6443A01C2A621F649A5A9B637EC299209F023DDBB44AB2FD3D551B5CCBD6`.
- **Installer size (measured 2026-12-18):** 0.10.0 is **35,605,624 B** (33.96 MiB), under the 40 MiB gate. SHA-256 `A1D5A38F7CD41B9C2CFDD15434D6783539A85D936E3AE837D36BBB0873976992`.

### Built-in offline dictation (ADR 0005, issue #32, 2026-12-23)

- **Approved engine:** `whisper-rs` 0.16.0 (`Unlicense`) with `whisper-rs-sys` 0.15.0 / whisper.cpp 1.8.3 (MIT), CPU only. It is not in SPEC 2.2's original table, so this is the explicit approved exception recorded here and in ADR 0005.
- **Build prerequisite:** Windows builds must generate bindgen bindings because the crate's bundled `src/bindings.rs` is Linux ABI (`_G_fpos_t` size assertions fail on Windows). Verified locally 2026-12-23: with `LIBCLANG_PATH=C:\Program Files\LLVM\bin` and `BINDGEN_EXTRA_CLANG_ARGS="--target=x86_64-pc-windows-msvc -isystem \"<MSVC include>\" -isystem \"<SDK ucrt>\" -isystem \"<SDK shared>\" -isystem \"<SDK um>\" -isystem \"<SDK winrt>\" -isystem \"<SDK cppwinrt>\""`, a scratch crate using `whisper-rs 0.16.0` compiled and linked (debug exe ~1.0 MB). LLVM 23.1.7 is installed locally (`winget install --id LLVM.LLVM --exact`). LLVM is build-only and never bundled.
- **CI:** `.github/workflows/ci.yml` runs on `windows-latest` with Rust 1.93.1; the workflow sets the same LLVM/MSVC/SDK env via `scripts/build-env.ps1` before Cargo. `scripts/release.ps1` dot-sources the same helper.
- **Model catalog verified 2026-12-23:** Hugging Face `ggerganov/whisper.cpp` repo card declares `mit`. `https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base.en.bin`: 147,964,211 bytes, SHA-256 `a03779c86df3323075f5e796cb2ce5029f00ec8869eee3fdfb897afe36c6d002`; `ggml-tiny.en.bin`: 77,704,715 bytes, SHA-256 `921e4cf8686fdd993dcd081a5da5b6c365bfde1162e72b08d75ac75289920b1f`. HTTP HEAD returned 200 with matching Content-Length for both.
- **Approved UX:** hold-to-talk hotkey default `Ctrl+Alt+D`; `base.en` default model, optional `tiny.en`; both downloaded on demand into `%APPDATA%\SpeakIt\models` via the existing download pipeline (pinned SHA-256, `.part`, cancel/retry/cleanup, one download at a time). Insertion uses clipboard save/paste/restore with `Ctrl+V`; failed/empty transcription leaves clipboard and target app unchanged.
- **Default input:** Windows default microphone; no picker in v1. Audio is mixed to mono, resampled to 16 kHz in memory, capped at 120 s, never saved to disk. No new audio crate (`rodio` 0.23.0 `recording` feature is already available).
- **Config:** new fields `dictation_hotkey` (default `Ctrl+Alt+D`) and `dictation_model` (default `base.en`). Missing fields default without warnings so existing `config.json` files need no migration. A present `dictation_hotkey` must carry a modifier and differ from `hotkey`; a present `dictation_model` must exist in `dictation-models.json`. Invalid present values log a warning and fall back to their defaults, with the model checked after the catalog loads (issue #33).
- **Not logged:** dictated audio and transcript text are never logged; only sample counts, durations and transcript length.
- **Engine logging:** `whisper_rs::install_logging_hooks()` is called before the first model load so whisper.cpp does not print decoded tokens to stderr (verified silent on a live transcription).
- **Capture gate:** the speech gate requires at least 250 ms of audio and an overall RMS of 0.003 or more; shorter or quieter clips show "No speech detected" without loading Whisper. On a noisier microphone, a silent hold can pass the RMS gate and still run Whisper; the empty result is then reported as "No speech detected" without touching the clipboard or target app. Linear interpolation resamples the default device rate to 16 kHz.
- **Installed model verification (issue #33):** Settings views and already-installed checks verify a model file's pinned size and SHA-256; the hotkey-time lookup checks only the pinned size so pressing the hotkey never hashes a large model. A truncated or corrupt model is shown as not installed with a Download/Retry action, and downloading replaces it.
- **HUD timing:** "Transcribing…" stays until the worker answers; "Inserted" shows for 1 s; error labels keep the existing 1.8 s duration. Error texts are the six messages listed in ADR 0005.
- **Installer size (measured 2026-12-24):** 0.11.0 is **36,066,502 B** (34.40 MiB), under the 40 MiB gate. SHA-256 `315C4A14E52FCEC881A87F341CD53956D9182B38B0883C4CC632E6DF31C7B5DC`.
- **Installer size (measured 2026-12-29):** 0.11.1 is **36,068,744 B** (34.40 MiB), under the 40 MiB gate. SHA-256 `74CA48438E84B86BFB66C8E09FEE780EC38C0378C38D1CC5952D142F4D7BC57F`. Live check of the corrupt-model repair (issue #33): a 100-byte `ggml-tiny.en.bin` showed as not installed with a Download action, and re-downloading replaced it with the pinned 77,704,715-byte model (SHA-256 matched).

### Code review fixes (issue #35, 2026-12-29)

- **Piper worker failure protocol:** a zero-length frame remains the normal end of a sentence, but now an empty response is rejected as `EngineError::Synthesis`. Synthesis exceptions send a separate error frame (`0xFFFFFFFF` followed by a length-prefixed message). The message carries only the Python exception class name, never the exception text or traceback, because either can echo the selected text. Rust validates the frame length against a small cap and reports `Synthesis` instead of treating failure as empty success. Read failures set the HUD error and skip the closing beep; the worker stays alive for the next sentence.
- **Stderr redaction:** worker stderr is still drained so the pipe cannot fill, but only the byte count of each line is logged. Startup failure reports the stderr byte count instead of the raw text.
- **Config validation:** `load_or_create` uses `voices::validate_voice_path` for both the configured voice and the default voice, so a `.onnx` without its `.onnx.json` sidecar is treated as unusable and falls back with a warning.
- **Preview without runtime:** `preview_voice` keeps using the live runtime when present. When no runtime exists (for example after a first-run download), it starts a temporary `PiperEngine` with the saved Python paths, synthesizes the fixed sample, shuts it down, and plays through a temporary `AudioPlayer`.
- **Vocabulary:** user-facing/log strings avoid "playback", "utterance", "job" and "fetch"; the glossary terms "read", "sentence", "download" and "install" are used instead.
- **Platform boundary:** Windows verbatim-path stripping and bundled Python venv lookup live in `platform/windows.rs` behind `platform::strip_windows_verbatim` and `platform::find_bundled_python`. Path comparisons use one `platform::same_path` helper.
- **Deduplication:** shared catalog parsing/validation lives in `catalog_common.rs`; the download pipeline uses one `InstallFile`/`install_files` path for voices and dictation models; supervisor dead-engine handling has one recovery helper; speech functions take shared context structs instead of long argument lists; and `dist/settings.js` shares progress-bar, installed-tag, download, and progress-listener helpers.
- **Installer size (measured 2026-12-29):** 0.11.2 is **36,083,314 B** (34.41 MiB), under the 40 MiB gate. SHA-256 `62735449F32BC1A100D0FE9FA3D5BD44062538B34DC83E426C5DA18898F5A711`.

### Simplified Settings sidebar (issue #36, 2026-12-29)

- **Six sections in one form.** General, Reading, Dictation, Appearance, What's New and About replace the older Hotkey, Reading, Dictation, Voices, Appearance and About sidebar. The sidebar divider separates the four settings pages from the two info pages. Switching pages still never drops unsaved edits.
- **General owns the main shortcut.** The Read hotkey and the "How a read works" steps live in General, so the first page explains the primary action. The page is titled General; the hotkey field has its own "Read hotkey" panel heading and keeps `aria-labelledby`.
- **Reading owns the whole listening surface.** The Voice panel (voice summary, Rescan voices, catalog, other local voices, add-from-file help) sits above the Sound panel (speed, volume, max characters, beep). The separate Voices view and nav item are removed. "Rescan" is labelled "Rescan voices" in the button, help text and status message.
- **What's New is static and offline.** `view-whats-new` is bundled HTML with three release cards (0.12.0, 0.11.2, 0.11.0). The newest card has the `release-latest` class, a stronger border and a "Latest" tag. There is no new backend command, no network request and no markdown parser; future releases update the static cards in `dist/index.html`.
- **Navigation targets:** the first view is General when a usable voice is installed and Reading otherwise (the voice panel is first, so the download action is visible). A missing voice on Save or an invalid max-chars value also routes to Reading. The max-chars invalid dot still targets the Reading nav item.
- **No backend or id changes.** Every existing control id, Tauri command, config field and save/validation rule is unchanged. Only `dist/index.html`, `dist/settings.js` and `dist/settings.css` change for the layout.
- **Installer size (measured 2026-12-29):** 0.12.0 is **36,083,399 B** (34.41 MiB), under the 40 MiB gate. SHA-256 `8D2F0EF4C34658F1D1284EF909F9504630FA939A9F1F56FCCCBF5F38FFEF86D0`.

### Settings layout polish (issue #37, 2026-12-30)

- **Both hotkeys in General and Dictation.** The Read hotkey and Hold-to-talk hotkey panels are one shared DOM group (`#hotkey-panels`) with unique control ids and one set of JS listeners. `showPage` moves the group into `#general-hotkey-slot` or `#dictation-hotkey-slot` (both `display: contents`), so both pages show both hotkeys without duplicating ids or controls.
- **Matching guides.** "How reading works" moves from General to the bottom of Reading, mirroring "How dictation works" at the bottom of Dictation. General is now just the shortcut panels.
- **Footer status shares the button row.** `#status` sits inside `.footer-row` alongside the dirty indicator and Save/Cancel buttons, with `flex: 1`, so errors and saved messages align with the buttons instead of appearing above them.
- **Sidebar note wraps naturally.** The forced `<br />` in `.sidebar-note` is removed; the note is a single sentence that wraps by available width.
- **What's New adds 0.12.1.** The static release list gains a latest 0.12.1 card; 0.12.0, 0.11.2 and 0.11.0 stay below it. No backend, command or config changes.
- **Installer size (measured 2026-12-30):** 0.12.1 is **36,087,577 B** (34.42 MiB), under the 40 MiB gate. SHA-256 `6D8E8F66C0F1F63D4D71CA1527B4AA9E2E706CC432D5310BEAC79ED41CB8D98D`.

### Landing page refresh (issue #38, 2026-12-30)

- **Source location:** the landing page lives in `site/` on the `feat/landing-page-29` branch; `main` had no `site/` files. The branch was synced with `main` before editing so it carries the current app version and docs.
- **Current product copy:** the hero, meta tags, feature grid and FAQ now cover both reading (`Ctrl+Alt+R`, offline Piper voices) and dictation (`Ctrl+Alt+D`, local Whisper Base/Tiny models). The page reflects the six Settings sections (General, Reading, Dictation, Appearance, What's New, About), the shared hotkeys in General and Dictation, and the offline What's New page.
- **Download link:** hero and footer point at `v0.12.1/SpeakIt_0.12.1_x64-setup.exe` and say "About 35 MB" (actual 36,087,577 B). Because the repository had GitHub Releases only through v0.10.0, v0.12.1 was published as a GitHub Release with the archived installer so the link resolves.
- **Static site scope:** no build step, no new dependencies, no app version bump. Only `site/index.html` and `docs/ASSUMPTIONS.md` changed; CSS/JS, `vercel.json` and `.vercelignore` stay as they were. Theme switching and the shared design tokens still match Settings.
- **Vercel root directory is `site/`.** The project now builds from the `site` folder through the GitHub integration, so `vercel.json` moved with it (`site/vercel.json`) and no longer sets `outputDirectory`; setting it to `site` would have resolved to `site/site`. Cache and security headers, `cleanUrls` and the no-framework static setup are unchanged. Pushes to `main` trigger production deploys; the local Vercel CLI token is not needed.
- **External links open in a new tab.** Every GitHub link on the landing page (header, hero, download and footer links) uses `target="_blank"` with `rel="noopener noreferrer"`, so clicking one keeps the landing page open. In-page section links stay in the same tab.
- **Repository About and README (issue #41, 2026-12-30).** The GitHub About description now covers both offline Piper reading and local Whisper dictation, with homepage `https://speakit-omega.vercel.app` and added topics `dictation`, `whisper` and `speech-to-text`. The README Settings and Voices sections were rewritten for the six 0.12.1 views (General, Reading, Dictation, Appearance, What's New, About), shared hotkeys, Save changes/Cancel behavior, immediate voice Use/download selection, and the hosted voice samples plus model downloads as the only network use.

### Deferred Settings (issue #42, 2026-12-30)

Plan before code: extend `Config` with compatible defaults and validation; add platform helpers (HKCU Run autostart, cursor position, clipboard-only copy); add HUD enable/position; add sentence pause, dictation mode/microphone/cue/trailing space/output mode; add `storage.rs` for downloaded-size and unused-file cleanup; add Settings controls + Reset/Remove commands; update tests, SPEC, What's New, then release a new minor version via `scripts/release.ps1` and push.

- **No new dependencies.** Autostart uses `advapi32` registry FFI (already allowed Win32 FFI in `platform/windows.rs`), microphone selection uses the existing `rodio::microphone::available_inputs()` and `MicrophoneBuilder::device`, cues reuse `beep_segment`, storage uses `std::fs`, and clipboard-only copy reuses `arboard`.
- **Autostart command.** HKCU `Software\Microsoft\Windows\CurrentVersion\Run`, value `SpeakIt` = `"<exe path>" --autostart`. No admin rights and no Task Scheduler entry. At startup, if `autostart` is true the entry is refreshed so reinstalling/moving the exe keeps the current path; a refresh failure is logged and notified but does not stop startup. Saving a change writes the registry before `config.json` and rolls back the registry change if saving fails. Reset to defaults removes the entry.
- **Autostart launch.** `--autostart` skips opening Settings at startup and leaves SpeakIt in the tray. Normal launches and second-instance launches still open Settings.
- **New config fields.** `autostart` (`false`), `hud_enabled` (`true`), `hud_position` (`top`), `sentence_pause_ms` (`0`, 0..=500), `dictation_mode` (`hold`), `dictation_microphone` (`""`, default device), `dictation_sound_cue` (`true`), `dictation_trailing_space` (`false`), `dictation_output` (`paste`). Missing fields default silently so old configs need no migration; invalid present values warn and fall back per field; unknown fields stay ignored.
- **Reset to defaults.** Resets every setting to its documented default immediately after a confirmation: hotkeys, speed, volume, max_chars, beep, theme, sentence pause, autostart off, HUD on/top, dictation hold/default mic/cue on/no trailing space/paste, dictation model `base.en`. The voice resets to the bundled default voice when it is usable, otherwise the current voice is kept. Installed voices/models and files are kept. Hotkey/voice/autostart changes roll back on conflict or write failure.
- **HUD visibility and position.** With `hud_enabled` false no pill is shown; error messages are sent as tray notifications instead (title "SpeakIt"). With it on, existing HUD behavior stays. `top` is top-centre of the active monitor work area (12 px gap); `bottom` is bottom-centre (12 px gap); `cursor` centres on the cursor horizontally, places the pill 12 px below the cursor if it fits, otherwise 12 px above, clamped to the cursor's monitor work area. The position is read at each show, so Save applies immediately.
- **Sentence pause.** Inserted as a silent `AudioSegment` (22,050 Hz mono) between sentences in the playback queue, not as a sleep in the synthesis worker, so playback gaps are real and Stop still cancels within 300 ms. Range 0..=500 ms, default 0; applies to the next read.
- **Dictation modes.** `hold` keeps hold-to-talk (release stops). `toggle` starts recording on press, stops and queues on the next press, and ignores releases; presses during transcription are ignored in both modes. Settings apply on the next hotkey press.
- **Microphone picker.** Lists Default plus `rodio::microphone::available_inputs()` display names. The selected device is stored by display name because `rodio::Input` exposes no stable id. If the saved device is no longer present when dictation starts, SpeakIt logs a warning and uses the default device; if listing devices fails the list still offers Default.
- **Cue and trailing space.** The recording cue is the existing generated beep at the current volume, played when recording actually starts (after the mic opens) and when recording stops. If audio output is unavailable the cue is skipped with a warning and dictation still works. The trailing space is a single ASCII space appended to the trimmed transcript when enabled and applies to both paste and clipboard output.
- **Clipboard-only output.** Writes the transcript to the clipboard with the existing busy retries, never sends `Ctrl+V`, never saves or restores the previous clipboard, and leaves the transcript on the clipboard. Clipboard errors map to "Clipboard busy" and "Copy failed"; success still shows the `inserted` HUD confirmation. Paste remains the default.
- **Storage and cleanup.** About shows the total bytes in `%APPDATA%\SpeakIt\voices` and `%APPDATA%\SpeakIt\models` (downloaded folders only; bundled voices are not counted). Unused files are the model/sidecar pairs of catalog voices and model files of catalog dictation models other than the selected voice and selected dictation model, plus stale `.part` files. Hand-added files not in a shipped catalog are never removed. Cleanup asks for confirmation, refuses while a download is running (user cancels first), removes files only (no network), and refreshes storage/voice/model lists without discarding unsaved form edits. The open window also sends its current voice path and dictation model with the cleanup call, so a selected-but-not-yet-saved pick is protected too.
- **HUD/notification tests and registry.** Pure logic (config parsing, validation, placement math, storage selection, transcript spacing/copy routing) is unit-tested. Unit tests never modify the real HKCU Run key.
- **Installer size (measured 2026-12-30):** 0.13.0 is **36,109,479 B** (34.44 MiB), under the 40 MiB gate. SHA-256 `E7D1A45A592C4E2585F2D336A6987A41C228A473F434737006494B414B38D0D7`.
- **Docs and landing page.** What's New adds a 0.13.0 card above 0.12.1. README Settings/Use/Dictation describe the new controls, and the `site/index.html` hero and footer download links point at `v0.13.0/SpeakIt_0.13.0_x64-setup.exe`.

### Usage mode and header online/offline status (issue #43, 2026-12-31)

Plan before code: add a compatible `usage_mode` config field (`both`, `reading`, `dictation`; default `both`); validate and apply only the active feature's settings; gate startup/runtime/hotkey setup and Save mode switches (stop/start Piper and Whisper runtimes and register/unregister hotkeys) with rollback on failure; add the General "Use SpeakIt for" choice and hide the inactive nav item, view and hotkey panel; replace the static header badge with "Online: downloads only" plus a dynamic "Offline: ..." badge for active features; update SPEC, tests, What's New, README/site, then release a new minor version via `scripts/release.ps1`.

- **No new dependencies.** Uses the existing config, hotkey registration, runtime and settings window code.
- **Compatible default.** Missing `usage_mode` silently stays `both` so old configs need no migration; an unknown value warns and falls back to `both`. Disabled feature settings keep their saved values and return unchanged when re-enabled.
- **Mode-aware validation.** Reading enabled validates the read hotkey, voice path, speed, volume, max chars and sentence pause. Dictation enabled validates the dictation hotkey and model, dictation mode, microphone and output. The two hotkeys must differ only when both features are enabled. Dictation only does not require an installed voice.
- **Immediate switch.** Saving a mode change registers needed hotkeys and starts needed runtimes before writing `config.json`; on failure old hotkeys/runtimes stay active and nothing is saved. After save, disabled hotkeys are unregistered and their runtime is shut down (Piper speech runtime for Reading, dictation worker for Dictation).
- **Hidden surfaces.** Reading only hides the Dictation nav item/view and dictation hotkey panel; Dictation only hides the Reading nav item/view and read hotkey panel. An unsaved choice previews the hidden surfaces and header, and Cancel/close discards it. The Dictation only initial view is Dictation; Reading opens when no usable voice exists and Reading is enabled.
- **Header status.** The masthead shows two pills: "Online: downloads only" (samples and voice/model downloads, only on request) and "Offline: Reading & dictation" / "Offline: Reading" / "Offline: Dictation" as the mode changes. No new network use.
- **Reset without a voice.** Reset restores `usage_mode` to `both` like other defaults. If Reading was off and no usable voice is installed, the reset cannot enable Reading and reports "Choose a voice." instead of changing anything; install a voice first.
- **Installer size (measured 2026-12-31):** 0.14.0 is **36,105,704 B** (34.43 MiB), under the 40 MiB gate. SHA-256 `FE9C734B65A61DC495269FEDB9E74A6587B2196682FA368908EDF8635FFCCBCF`.
- **Docs and landing page.** What's New adds a 0.14.0 card above 0.13.0. README Settings/Use/Privacy describe usage mode and the header pills, and the `site/index.html` hero and footer download links point at `v0.14.0/SpeakIt_0.14.0_x64-setup.exe`.
