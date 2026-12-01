# SpeakIt

Tray-only Windows text-to-speech utility using Piper offline voices.

## Commands

Run all commands from `src-tauri/`:

- Format check: `cargo fmt --check`
- Format write: `cargo fmt`
- Lint: `cargo clippy -- -D warnings`
- Test: `cargo test`
- Build (debug): `cargo build`

## Logs

Runtime logs are written daily to `%APPDATA%\SpeakIt\logs\speakit.log.<date>`.
