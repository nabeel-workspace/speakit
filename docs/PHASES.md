# PHASES

Rules for every phase: plan first and list assumptions before code. Run `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test` and `cargo build` before saying done. One commit per phase. Do not work on `main` directly for risky changes (use a branch).

## Phase 0: Verify facts and Piper spike (no app code yet)
- **Goal:** replace every guess with a checked fact.
- **Tasks:**
  1. Read official docs. Record exact current versions: Tauri 2.x, `tauri-plugin-global-shortcut`, `arboard`, `enigo`, `rodio`, Rust toolchain. Confirm each crate works on Windows and still fits the table in 2.2.
  2. Test Piper integration options A, B, C (see 2.3) on this PC. Pick one.
  3. Download 3 English voices. Make a short test WAV with each, using the same 3 sentences.
  4. Measure Piper time-to-first-audio for one sentence with the engine already running.
- **Files likely touched:** `docs/ASSUMPTIONS.md`, a throwaway `spike/` folder (not kept).
- **Done when:** `ASSUMPTIONS.md` has exact versions, the chosen Piper method, the 3 WAV file paths for listening, and the measured numbers.
- **Report back:** the table of versions, the chosen method with reasons, and the measured delay. **Then stop and wait for voice choice.**
- **Commit:** `docs: phase 0 verified versions and piper method`

## Phase 1: Project setup
- **Goal:** empty tray app builds and runs.
- **Tasks:** create Tauri 2 project with no visible window; tray icon with Quit; single-instance; logging to file; set up `cargo fmt`, `clippy`, `test`; add `README` with the exact commands.
- **Files likely touched:** `Cargo.toml`, `tauri.conf.json`, `main.rs`, `app.rs`.
- **Done when:** `cargo build` passes; app starts, shows tray icon; Quit exits and the process is gone; second launch exits at once.
- **Report back:** commands used; description of the tray menu.
- **Commit:** `chore: tray-only tauri 2 skeleton`

## Phase 2: Config
- **Goal:** load and validate `config.json`.
- **Tasks:** implement `config.rs` per 2.4; create default file when missing; unit tests for every rule.
- **Done when:** tests cover: missing file, invalid hotkey, speed out of range, missing voice file, unknown fields. All pass.
- **Report back:** list of tests and what each checks.
- **Commit:** `feat: config loading and validation`

## Phase 3: Speech engine and playback (hardcoded text)
- **Goal:** the app speaks a fixed sentence at start-up in the chosen voice.
- **Tasks:** `SpeechEngine` trait; `piper.rs` using the method chosen in Phase 0; start once; `player.rs` playback and stop; handle Piper crash per F4.
- **Done when:** a temporary debug command speaks one sentence; Piper is started only once across 5 calls (log shows one start); killing the Piper process in Task Manager gives the tray notification.
- **Report back:** measured `first_audio_ms`; how the child process is stopped on Quit.
- **Commit:** `feat: piper engine and audio playback`

## Phase 4: Sentence splitter and streaming
- **Goal:** long text plays sentence by sentence without gaps.
- **Tasks:** `sentences.rs` (split on `. ! ?` and line breaks; keep abbreviations like "e.g." and decimals like "3.5" together); queue; generate next sentence while the current plays; stop clears the queue.
- **Done when:** unit tests pass for: normal text, abbreviations, decimals, no punctuation, very long sentence, empty text. A 10-sentence text has no audible gap longer than 300 ms. Stop works within 300 ms.
- **Report back:** test list; gap and stop measurements.
- **Commit:** `feat: sentence streaming and stop`

## Phase 5: Hotkey and selection capture
- **Goal:** read the selection from any app and restore the clipboard.
- **Tasks:** `platform/windows.rs` per Flow 1 steps 4-9; register hotkey; all F1 edge cases. Put clipboard logic behind a trait so it can be unit-tested with a fake clipboard.
- **Done when:** unit tests pass with a fake clipboard (restore on success, on timeout, on busy). Manual: works in Chrome, Edge, Notepad and a PDF reader; clipboard text is the same before and after.
- **Report back:** which apps were tested and results. Any app where it failed.
- **Commit:** `feat: global hotkey and selection capture`

## Phase 6: Wire it together and verify
- **Goal:** the full flow works and meets the numbers.
- **Tasks:** connect hotkey, capture, speech and stop with `SpeechState`; tooltips; hotkey-in-use notification; verify offline.
- **Done when:**
  - All Success tests in section 1 pass.
  - Offline check: add a Windows Firewall outbound block rule for the app exe, run the full flow, it works.
  - `cargo tree` shows none of the forbidden crates as direct dependencies.
- **Report back:** `first_audio_ms` for 5 runs; the offline test result.
- **Commit:** `feat: full read-aloud flow`

## Phase 7: Package
- **Goal:** one Windows installer that includes the Piper files and the voice.
- **Tasks:** Tauri bundle config; include the Piper files and voice model as resources; test install on a clean user profile.
- **Done when:** the installer runs; the app works after install with the default config; uninstall removes the app.
- **Report back:** installer size; any manual steps still needed.
- **Commit:** `build: windows installer`

## Phase 8: Settings window
- **Goal:** change the hotkey and speech options without editing `config.json`.
- **Tasks:** tray **Settings…** item and tray double-click; vanilla HTML/CSS/JS window in `dist/`; Tauri commands `get_settings`, `save_settings`, `close_settings`; validate before saving; write `config.json` atomically; re-register the hotkey with old-hotkey rollback; apply speed, volume and `max_chars` to the next read; keep the voice read-only.
- **Files likely touched:** `dist/`, `settings.rs`, `app.rs`, `config.rs`, `speech/mod.rs`, `tauri.conf.json`, `capabilities/default.json`.
- **Done when:** hotkey, speed, volume and max characters can be changed and survive a restart; a conflicting hotkey is rejected with the old hotkey still working; the voice path is read-only; the window makes no network requests; fmt, clippy, test and build pass.
- **Report back:** editable fields and ranges; how hotkey conflicts are handled; a description or screenshot of the window.
- **Commit:** `feat: settings window for hotkey and speech options`

## Phase 9: Voice switcher
- **Goal:** choose and preview a Piper voice in the settings window without editing `config.json`.
- **Tasks:** scan `%APPDATA%\SpeakIt\voices` and the installed `voices` folder for `.onnx` files with a matching `.onnx.json`; show friendly names; add **Refresh**; add **Preview** using the current speed and volume; add `list_voices` and `preview_voice` commands; start the new engine before stopping the old one; roll back the voice if the switch or config save fails.
- **Files likely touched:** `dist/`, `settings.rs`, `voices.rs`, `app.rs`, `speech/mod.rs`, `speech/piper.rs`, `config.rs`.
- **Done when:** the selected voice survives a restart; a missing sidecar or unloadable voice is rejected with the previous voice still working; Preview does not change `config.json` and the hotkey stops it; the window makes no network requests; fmt, clippy, test and build pass.
- **Report back:** how voices are discovered and named; preview and rollback behavior; the installer size.
- **Commit:** `feat: voice switcher with preview`

## Phase 10: Optional read-aloud beep
- **Goal:** give audible feedback at the start and end of a read, with a Settings switch.
- **Tasks:** add `beep` (default `true`) to `Config`, `LiveSettings`, the settings view/input and the settings checkbox; generate a short 880 Hz tone in Rust and play it through `AudioPlayer` before the first sentence and after a normal finish; skip the closing beep on stop, failure, preview or empty selection; update docs and tests.
- **Files likely touched:** `config.rs`, `settings.rs`, `app.rs`, `speech/mod.rs`, `speech/player.rs`, `dist/`.
- **Done when:** the beep plays on both ends of a normal read; turning it off removes both; the choice survives a restart and applies to the next read; stopping mid-read does not add a trailing beep; no new dependencies; fmt, clippy, test and build pass.
- **Report back:** beep shape and volume rule; where the toggle lives; test results.
- **Commit:** `feat: optional read-aloud beep`

## Phase 11: Versioned releases and rollback
- **Goal:** give every feature build a distinct version and keep old installers so a bad build can be rolled back.
- **Tasks:** add `scripts/release.ps1` to bump the minor version by default (patch for fixes, explicit version on request), keep `Cargo.toml` and `tauri.conf.json` in sync, run fmt/clippy/test, and call the build script; archive each installer under `installers/SpeakIt_<version>_x64-setup.exe` without overwriting older ones; show the running version in the Settings footer; document rollback and update `AGENTS.md`.
- **Files likely touched:** `scripts/release.ps1`, `scripts/build-installer.ps1`, `.gitignore`, `README.md`, `AGENTS.md`, `settings.rs`, `dist/settings.js`, docs.
- **Done when:** a feature release gets a new version in both files; the installer filename and archive use that version; re-running the same version cannot overwrite the archived installer; an older installer can be run to downgrade; Settings shows the running version; fmt, clippy, test and build pass.
- **Report back:** versioning rules, archive path, rollback steps, and the released version.
- **Commit:** `chore: version every release and archive installers`
