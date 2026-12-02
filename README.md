# SpeakIt

Tray-only Windows text-to-speech utility using Piper offline voices.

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
3. Build installer:
   `npx @tauri-apps/cli@2 build`

Output: `src-tauri/target/release/bundle/nsis/SpeakIt_0.1.0_x64-setup.exe`.

## Logs

Runtime logs are written daily to `%APPDATA%\SpeakIt\logs\speakit.log.<date>`.
