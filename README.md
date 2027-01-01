# SpeakIt

SpeakIt reads selected text aloud and dictates speech to text on Windows. Select
text in any app and press a hotkey to hear it in an offline Piper voice, or hold
a key, speak, and release to write the transcript at the cursor with a local
Whisper model. It lives in the tray, has one small Settings window, and makes
network requests only for hosted voice samples and voice or dictation model
downloads.

## Install

1. Download the newest `SpeakIt_<version>_x64-setup.exe` from
   [Releases](https://github.com/nabeel-workspace/speakit/releases).
2. Run the installer. It installs for the current user and needs no admin
   rights.
3. SpeakIt starts and opens Settings. Pick a voice, listen to a sample, then
   click **Download**. Download a dictation model from the **Dictation** view
   when you want dictation. Hosted voice samples and model downloads are the
   only network use.

Requires Windows 10 or 11, x64.

## Use

- Select text in any app, then press **Ctrl+Alt+R**. Press the hotkey again to
  stop, or select other text and press it to switch.
- A small waveform pill appears at the top of the active monitor on each
  hotkey press. It follows the monitor where you are working, including
  multi-monitor setups with different scaling.
- **Dictation** — put the cursor where the text should go, hold **Ctrl+Alt+D**
  (or switch to press-to-start-and-stop in Settings), speak, and finish. The
  transcript is pasted at the cursor and the clipboard is put back, or copied
  to the clipboard only if you choose that. Pick the model to use (Base for
  accuracy, Tiny for speed) and download it here; nothing downloads on its own.
- Double-click the tray icon, use **Settings…** in the tray menu, or start
  SpeakIt again from the desktop or Start menu to open Settings.
- Closing Settings hides it. SpeakIt keeps running in the tray.

## Settings

The masthead shows what is online and what is offline: **Online: downloads
only** (voice samples and voice or dictation model downloads, only when you
ask) and an **Offline** pill naming the active features. The window has a
sidebar with six views:

- **General** — **Use SpeakIt for**: **Reading and dictation** (default),
  **Reading only** or **Dictation only**. The unused feature's view and
  hotkey controls hide, its hotkey is turned off and its engine stops when you
  save. Hidden settings keep their values and return when you turn the feature
  back on. Below that are the **Read hotkey** and **Dictation hotkey** panels.
  Click **Record**, then press a combination with at least one modifier
  (`Ctrl`, `Alt`, `Shift`, `Super`). Esc cancels. The two hotkeys must be
  different. Both panels also appear in **Dictation**, so you can change either
  hotkey from either view. **Startup** starts SpeakIt with Windows in the tray,
  and **Reset** restores every setting to its default after a confirmation
  while keeping installed voices and models.
- **Reading** — the **Voice** panel (catalog voices, voices already on this PC,
  **Rescan voices**, **Preview**, **Use**, **Download**, **Sample**, and an
  **Add a voice from a file** note), the **Sound** panel (speed `0.5` to `2.0`,
  volume `0%` to `150%`, max characters — longer selections are cut at the last
  sentence before the limit — pause between sentences `0` to `500 ms`, and the
  beep before and after each read), and a **How reading works** guide.
- **Dictation** — the same hotkey panels, **Controls** (Hold to talk or Press to
  start & stop, microphone picker, start/stop sound cue, space after each
  dictation, and Paste at cursor or Copy to clipboard only), **Models** cards
  for Base (English) and Tiny (English) with download, cancel and retry, and a
  **How dictation works** guide.
- **Appearance** — **System** follows the Windows app theme, or pin **Light** or
  **Dark**. The window changes as you pick; **Save changes** keeps it. The
  **Floating indicator** can be turned off (errors still appear as tray
  notifications) and placed at **Top centre**, **Near cursor** or **Bottom
  centre**.
- **What's New** — bundled offline highlights for the current and recent
  releases, with the latest version marked **Latest**.
- **About** — the version, a privacy note, the settings, voices and dictation
  models paths, links to the source code, issue tracker, licence, third-party
  notices and security policy, and **Storage** with the downloaded file size
  and **Remove unused voices/models…** for catalog files not in use.

Edits stay unsaved until you click **Save changes** (or press `Ctrl+S`), and the
footer shows **Unsaved changes** while you have pending edits. **Cancel** or
`Esc` closes the window and discards them. Switching views, previewing a voice
or rescanning does not reset unsaved edits. Status and error messages share the
footer row with **Cancel** and **Save changes** on every view.

With **Reading only**, the **Dictation** view is hidden and the dictation
hotkey is not registered; the whisper worker is not started. With **Dictation
only**, the **Reading** view is hidden, the read hotkey is not registered, the
Piper engine is not started and no voice is required. Saving a change of usage
mode applies right away without a restart, and closing Settings without saving
keeps the previous mode.

## Voices

SpeakIt scans `%APPDATA%\SpeakIt\voices` and the installed `voices` folder. To
add a voice by hand, drop its `.onnx` file and matching `.onnx.json` sidecar
into `%APPDATA%\SpeakIt\voices`, then click **Rescan voices**. Only files with
both parts are listed, and each entry gets a friendly name such as
`Amy (US English, medium)`.

Catalog voices that are not installed offer **Download** and, when one exists,
a hosted **Sample**. Installed voices, including ones added by hand, show
**Preview** and **Use**. **Preview** speaks a short sample with the current
speed and volume without changing the saved voice; press your normal hotkey to
stop it. **Use** switches the voice and saves that choice at once, and
downloading a catalog voice installs it and switches to it.

Other settings are written to `%APPDATA%\SpeakIt\config.json` when you click
**Save changes** and apply without a restart: a new hotkey works right away,
speed, volume, max characters, sentence pause and the beep apply to the next
read, the floating indicator setting and position apply on the next show, and
the dictation mode, microphone, cue, trailing space, output and model apply to
the next dictation. If a new hotkey is already used by another app, or the new
voice cannot load, nothing is saved and the previous hotkey, dictation hotkey
and voice keep working.

## Dictation

Dictation uses a local Whisper model from `%APPDATA%\SpeakIt\models`. Both
models are English only and download on request from the Dictation view; the
chosen model loads on the first dictation and stays in memory, and audio is
kept in memory only — never written to disk or sent anywhere. Hold the
dictation hotkey (default `Ctrl+Alt+D`) while you speak, up to 120 seconds, and
release to transcribe, or choose Press to start & stop in Settings. The text is
inserted at the cursor through the clipboard (the previous clipboard text is
put back afterward), or left on the clipboard when Copy to clipboard only is
chosen, so non-text clipboard contents such as images are not preserved — the
same text-only limit as reading selected text. A press while a dictation is
still recording or transcribing is ignored.

## Privacy

- Selected text is read through the clipboard and is never logged or sent.
- Dictated audio is processed locally and is never logged, sent or written to
  disk. Transcripts are not logged; logs hold lengths and timings only.
- Active features are fully offline after their model downloads. Hosted voice
  samples and the voice and dictation model downloads are the only network use,
  and only when you ask. The Settings header shows this online/offline split
  and which features are active.
- Settings, logs, voices and dictation models stay in `%APPDATA%\SpeakIt`.

## Build from source

Requirements: Rust stable, Node.js 18 or newer, Python 3.9 or newer. Building
the dictation engine on Windows also needs LLVM/libclang and the Visual Studio
C++ build tools with the Windows SDK (bindgen reads the MSVC and SDK headers).
`scripts/build-env.ps1` finds LLVM and those headers and sets the variables
Cargo needs; it is not needed at runtime. Dot-source it in the same PowerShell
session before running Cargo and Tauri, from the repository root:

```powershell
. .\scripts\build-env.ps1
```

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
the Piper runtime (GPL-3.0) and whisper.cpp (MIT), keep their own licences. See
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
