# SpeakIt

Tray-first Windows text-to-speech utility using Piper offline voices.

## Settings

Open **Settings…** from the tray menu, or double-click the tray icon. The window edits:

- **Hotkey** — click **Record**, then press a combination with at least one modifier (`Ctrl`, `Alt`, `Shift`, `Super`). Esc cancels.
- **Speed** — `0.5` to `2.0`.
- **Volume** — `0%` to `150%`.
- **Max characters** — selections longer than this are cut at the last sentence before the limit.
- **Voice** — pick a Piper voice, **Refresh** the list, or **Preview** the selection.
- **Beep** — play a short tone before and after each read. On by default; turn it off for silent starts and ends.

## Voices

SpeakIt scans `%APPDATA%\SpeakIt\voices` and the installed `voices` folder. To add a
voice, drop its `.onnx` file and matching `.onnx.json` sidecar into
`%APPDATA%\SpeakIt\voices`, then click **Refresh**. Only files with both parts are
listed, and each entry gets a friendly name such as `Amy (US English, medium)`.

**Preview** speaks a short sample with the current speed and volume without
changing the saved voice. Press your normal hotkey to stop it.

Saved settings are written to `%APPDATA%\SpeakIt\config.json` and apply
immediately: a new hotkey works without a restart, speed, volume and max
characters apply to the next read, and a new voice starts loading before the old
one stops. If the new hotkey is already used by another app, or the new voice
cannot be loaded, nothing is saved and the previous hotkey and voice keep
working. Closing the window hides it; SpeakIt keeps running in the tray.

## Commands

Run all commands from `src-tauri/`:

- Format check: `cargo fmt --check`
- Format write: `cargo fmt`
- Lint: `cargo clippy -- -D warnings`
- Test: `cargo test`
- Build (debug): `cargo build`

## Windows Installer (Phase 7)

Bundle `piper-tts` runtime dependencies and build the NSIS installer from `speakit/`:

1. Install Piper runtime packages into `src-tauri/piper-site`:
   `python -m pip install --target src-tauri/piper-site piper-tts==1.8.0`
2. Ensure `src-tauri/voices/en_US-amy-medium.onnx` and `.onnx.json` are present.
3. Build a versioned release (bumps the version, checks the code, builds, and archives):
   `powershell -ExecutionPolicy Bypass -File scripts/release.ps1`

Output: `src-tauri/target/release/bundle/nsis/SpeakIt_<version>_x64-setup.exe`,
archived as `installers/SpeakIt_<version>_x64-setup.exe`.

Do not build with `npx @tauri-apps/cli@2 build` alone: files created under
`Documents\GitHub` inherit a Low integrity label, and a Low-integrity installer
cannot write to the Medium-integrity `%TEMP%` folder. NSIS then reports
`Error writing temporary file. Make sure your temp folder is valid.` Running the
installer as administrator hides the problem; the script fixes it. To relabel an
existing installer without rebuilding, pass `-SkipBuild`.

## Versions and rollback

Every feature release gets its own version. Run:

`powershell -ExecutionPolicy Bypass -File scripts/release.ps1`

This bumps the minor version by default (`0.1.0` → `0.2.0`), keeps
`src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync, runs fmt, clippy
and tests, builds the installer, and archives it under `installers/`. Use
`-Part patch` for a bug fix, `-Part major` for a breaking change, or
`-Version 0.3.0` for an explicit version. An archived installer is never
overwritten.

To roll back, run the older `installers/SpeakIt_<version>_x64-setup.exe`. Tauri's
NSIS installer allows downgrades by default (`bundle.windows.allowDowngrades` is
`true`), so it replaces the newer install. Your settings in
`%APPDATA%\SpeakIt\config.json` are kept. The footer of the Settings window shows
the running version.

## Logs

Runtime logs are written daily to `%APPDATA%\SpeakIt\logs\speakit.log.<date>`.
