# SpeakIt

SpeakIt reads selected text aloud on Windows. Select text in any app, press a
hotkey, and hear it in an offline Piper voice. It lives in the tray, has one
small settings window, and sends no data anywhere.

## Install

1. Download the newest `SpeakIt_<version>_x64-setup.exe` from
   [Releases](https://github.com/nabeel-workspace/speakit/releases).
2. Run the installer. It installs for the current user and needs no admin
   rights.
3. SpeakIt starts and opens Settings. Pick a voice, listen to a sample, then
   click **Download**. The voice download is the only network use.

Requires Windows 10 or 11, x64.

## Use

- Select text in any app, then press **Ctrl+Alt+R**. Press the hotkey again to
  stop, or select other text and press it to switch.
- A small waveform pill appears at the top of the active monitor on each
  hotkey press. It follows the monitor where you are working, including
  multi-monitor setups with different scaling.
- Double-click the tray icon, use **Settings…** in the tray menu, or start
  SpeakIt again from the desktop or Start menu to open Settings.
- Closing Settings hides it. SpeakIt keeps running in the tray.

## Settings

The window has a sidebar with five views:

- **Hotkey** — click **Record**, then press a combination with at least one
  modifier (`Ctrl`, `Alt`, `Shift`, `Super`). Esc cancels.
- **Reading** — speed from `0.5` to `2.0`, volume from `0%` to `150%`, the max
  character limit (longer selections are cut at the last sentence before the
  limit), and the beep before and after each read.
- **Voices** — pick a catalog voice or any voice already on this PC, **Rescan**
  to pick up files added by hand, or **Preview** a voice before using it.
- **Appearance** — **System** follows the Windows app theme, or pin **Light** or
  **Dark**. The window changes as you pick; **Save** keeps it.
- **About** — the version, a privacy note, the config and voices paths, and
  links to the source, issue tracker, licence, third-party notices and security
  policy.

Changes stay unsaved until you click **Save changes** (or press `Ctrl+S`).
**Cancel** or `Esc` closes the window and discards them. Switching views or
previewing a voice does not reset unsaved edits, and the footer stays visible on
every view.

## Voices

SpeakIt scans `%APPDATA%\SpeakIt\voices` and the installed `voices` folder. To
add a voice by hand, drop its `.onnx` file and matching `.onnx.json` sidecar
into `%APPDATA%\SpeakIt\voices`, then click **Rescan**. Only files with both
parts are listed, and each entry gets a friendly name such as
`Amy (US English, medium)`.

Catalog voices that are not installed offer **Download** and, when one exists,
a hosted **Sample**. Installed voices, including ones added by hand, show
**Preview** and **Use**. **Preview** speaks a short sample with the current
speed and volume without changing the saved voice; press your normal hotkey to
stop it. **Use** switches the voice at once.

Saved settings are written to `%APPDATA%\SpeakIt\config.json` and apply at
once: a new hotkey works without a restart, speed, volume and max characters
apply to the next read, and a new voice starts loading before the old one
stops. If the new hotkey is already used by another app, or the new voice
cannot load, nothing is saved and the previous hotkey and voice keep working.

## Privacy

- Selected text is read through the clipboard and is never logged or sent.
- Logs hold the text length only.
- Reads are fully offline after a voice download.
- Settings and logs stay in `%APPDATA%\SpeakIt`.

## Build from source

Requirements: Rust stable, Node.js 18 or newer, Python 3.9 or newer.

Run all commands from `src-tauri/`:

- Format check: `cargo fmt --check`
- Lint: `cargo clippy -- -D warnings`
- Test: `cargo test`
- Build (debug): `cargo build`

Run the app:

```sh
npx @tauri-apps/cli@2 dev
```

## Windows installer

Bundle the `piper-tts` runtime and build the NSIS installer from the repository
root:

1. Install the Piper runtime into `src-tauri/piper-site`:
   `python -m pip install --target src-tauri/piper-site piper-tts==1.8.0`
2. Ensure `src-tauri/voices/en_US-amy-medium.onnx` and `.onnx.json` are
   present.
3. Build a versioned release:
   `powershell -ExecutionPolicy Bypass -File scripts/release.ps1`

Output:
`src-tauri/target/release/bundle/nsis/SpeakIt_<version>_x64-setup.exe`,
archived as `installers/SpeakIt_<version>_x64-setup.exe`.

Do not build with `npx @tauri-apps/cli@2 build` alone: files created under
`Documents\GitHub` inherit a Low integrity label, and a Low-integrity installer
cannot write to the Medium-integrity `%TEMP%` folder. NSIS then reports
`Error writing temporary file. Make sure your temp folder is valid.` Running
the installer as administrator hides the problem; the script fixes it. To
relabel an existing installer without rebuilding, pass `-SkipBuild`.

## Versions and rollback

Every feature release gets its own version. Run:

`powershell -ExecutionPolicy Bypass -File scripts/release.ps1`

This bumps the minor version by default (`0.1.0` → `0.2.0`), keeps
`src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync, runs fmt,
clippy and tests, builds the installer, and archives it under `installers/`.
Use `-Part patch` for a bug fix, `-Part major` for a breaking change, or
`-Version 0.3.0` for an explicit version. An archived installer is never
overwritten.

To roll back, run the older `installers/SpeakIt_<version>_x64-setup.exe`.
Tauri's NSIS installer allows downgrades by default
(`bundle.windows.allowDowngrades` is `true`), so it replaces the newer install.
Your settings in `%APPDATA%\SpeakIt\config.json` are kept. The masthead of the
Settings window shows the running version, and hovering over it shows the
config path.

## Logs

Runtime logs are written daily to `%APPDATA%\SpeakIt\logs\speakit.log.<date>`.

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md) and open an issue before a large
change. By taking part you agree to the
[Code of Conduct](CODE_OF_CONDUCT.md).

## Licence

The SpeakIt source is [MIT licensed](LICENSE). Bundled components, including
the Piper runtime (GPL-3.0), keep their own licences. See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
