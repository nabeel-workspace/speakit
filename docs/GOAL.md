# Goal

A small Windows tray app. You select text in any app (browser, PDF, Word), press one hotkey, and hear the text in a natural Piper voice. Press the hotkey again while it is speaking: if you have selected different text, it switches to that text; if nothing (or the same text) is selected, it stops. Reads run fully offline on your own PC. There is no server and no account. The only network use is the voice catalog: you listen to a sample and download a voice once. A small settings window, opened from the tray, lets you change the hotkey, speech options, and the voice you hear.

The reason this app exists: the free tool FluentVoice Pro switched voices often and lagged. This app must use **one voice at a time, chosen by you, with no fallback and no lag**.

## One-sentence version
Select text anywhere, press a hotkey, hear it in the Piper voice you picked.

## Priority order (when things conflict)
1. Works correctly and never changes voice by itself
2. Low delay (hotkey to first sound)
3. Simplicity (fewer features, fewer files)
4. Keeping the user's clipboard safe
5. Looks and polish
6. Cross-OS support (later)

## Success tests
Automatic:
- `cargo test` passes (sentence splitter, config parsing, clipboard-restore logic).
- `cargo clippy -- -D warnings` and `cargo fmt --check` pass.
- App works with outbound network blocked (see Phase 6) once a voice is installed.
- `cargo tree` shows one HTTP stack (`reqwest`), used only by the voice download module.

Human-checked (on your PC):
- Select text in Chrome/Edge, a PDF reader and Notepad. Press the hotkey. You hear the text.
- Time from hotkey to first sound is under **1.5 seconds** for a 3-sentence selection (the app writes this number to the log as `first_audio_ms`).
- Press the hotkey during speech with nothing selected. Sound stops within **300 ms**.
- Select different text during speech and press the hotkey. The old sound stops and the new text starts.
- Your clipboard has the same text as before after each read, switch and stop.
- The voice never changes between two reads unless you pick another voice in Settings.
- With the network blocked after a voice is installed, a read works.
- A cancelled or failed download leaves no usable partial file in the voices folder.

## What NOT to do
- No server, no cloud speech, no network calls during a **Read**. Only the voice catalog may use the network, to play a sample and to download the voice you ask for. Nothing is downloaded by itself.
- No fallback voice. If Piper fails, show an error. Never silently use another voice.
- No main window. A small settings window is fine; no history and no word highlighting in v1.
- No macOS or Linux build in v1.
- Do not add features "just in case".

## How to communicate
- Short. Lead with what changed.
- Conflicts: write `Conflict: X vs goal. Proposing: Y.`
