# SPEC

## 2.1 Context
- **App:** tray-first Windows app with one small settings window. No main window.
- **User:** anyone on Windows 10/11 x64 who wants selected text read aloud or speech dictated to text offline.
- **Problem:** hear selected text in a good offline voice with no lag, and dictate at the cursor without another app.

## 2.2 Tech stack (fixed)
Exact versions are NOT guessed here. Phase 0 reads the official sources and writes the exact versions into `ASSUMPTIONS.md`. After that, they are fixed.

| Part | Choice | Note |
|---|---|---|
| App framework | Tauri 2.x | tray + installer. Do not use Tauri v1. |
| Language | Rust (stable) | `rust-version` set in `Cargo.toml` |
| Hotkey | `tauri-plugin-global-shortcut` | Phase 0 confirms current API |
| Clipboard | `arboard` crate | candidate, Phase 0 confirms |
| Simulate Ctrl+C | `enigo` crate | candidate, Phase 0 confirms |
| Speech engine | Piper, run as a **child process**, started once at app start | integration method decided in Phase 0 (see 2.3) |
| Audio playback | `rodio` crate | candidate, Phase 0 confirms |
| Config | `config.json` read/written with `serde_json` | edited through the settings window |
| Logging | `tracing` + file in `%APPDATA%\SpeakIt\logs\` | |
| Frontend | vanilla HTML/CSS/JS in `dist/`, Tauri webview (settings window only) | no framework, no build step, no network |
| Voice catalog | `src-tauri/voices-catalog.json`, shipped as a resource | adding a voice is a JSON edit |
| Voice download | `reqwest` 0.13.5 (`rustls`) + `sha2`, Rust-side only | the only place that opens a socket; see ADR 0003 and ADR 0004 |
| Dictation engine | `whisper-rs` 0.16.0 (whisper.cpp, CPU only, statically linked) | approved for issue #32; see ADR 0005. Build needs LLVM/libclang and MSVC/SDK headers, users do not |
| Dictation catalog | `src-tauri/dictation-models.json`, shipped as a resource | models downloaded on demand into `%APPDATA%\SpeakIt\models`; nothing bundled |
| Microphone capture | `rodio` input stream (`MicrophoneBuilder`) | existing playback crate; audio stays in memory |

Forbidden: any HTTP client other than `reqwest` inside `download.rs`, any telemetry, any auto-updater, any remote catalog.
Rule: ask before adding any dependency not in this table.

## 2.3 Piper integration (decided in Phase 0)
Why this is open: the old `rhasspy/piper` repo is archived. The active repo is `OHF-Voice/piper1-gpl` (GPL-3.0). It is mainly a Python package, and it also has a C++ library/CLI (`libpiper`). It is not clear which of these gives a simple Windows program that can stay running.

Phase 0 tests these options in this order and picks the first that works:
- **A.** A Windows executable that reads text from stdin and writes raw audio to stdout, started once and kept running.
- **B.** `libpiper` CLI built for Windows.
- **C.** Python `piper-tts` inside a bundled virtual environment, started once as a child process.
- **D (last resort, needs my approval):** a local-only HTTP mode on 127.0.0.1. This would break "no server", so it needs a clear yes from me.

The decision and reasons go in `ASSUMPTIONS.md`.

Licence note: Piper is GPL-3.0. This is fine for personal use. If I ever share the app, I must check the licence terms first.

## 2.4 Data model
No database. There are four small structures.

**Config** (`%APPDATA%\SpeakIt\config.json`)

| Field | Type | Default | Rules |
|---|---|---|---|
| `hotkey` | string | `"Ctrl+Alt+R"` | must parse as a valid shortcut |
| `dictation_hotkey` | string | `"Ctrl+Alt+D"` | must parse as a valid shortcut with a modifier; different from `hotkey` |
| `dictation_model` | string | `"base.en"` | id of an entry in `dictation-models.json`; missing field silently uses the default |
| `voice_model_path` | string | set in Phase 0 | path to the `.onnx` voice file; the file and its `.onnx.json` sidecar must exist. Changed from Settings. |
| `speed` | number | `1.0` | allowed range 0.5 to 2.0. Higher = faster speech. Map this to Piper's own setting. |
| `volume` | number | `1.0` | allowed range 0.0 to 1.5 |
| `max_chars` | integer | `20000` | text longer than this is cut at the last sentence end before the limit |
| `beep` | boolean | `true` | play a short beep before and after each read |
| `theme` | string | `"system"` | `system`, `light` or `dark` |
| `autostart` | boolean | `false` | start SpeakIt when Windows starts; mirrored in the HKCU Run key |
| `hud_enabled` | boolean | `true` | show the floating indicator; when false, errors go to tray notifications |
| `hud_position` | string | `"top"` | `top`, `cursor` or `bottom` on the active monitor |
| `sentence_pause_ms` | integer | `0` | silent pause between sentences, 0 to 500 ms |
| `dictation_mode` | string | `"hold"` | `hold` (hold to talk) or `toggle` (press to start and stop) |
| `dictation_microphone` | string | `""` | device name from the picker; empty means the default microphone |
| `dictation_sound_cue` | boolean | `true` | short cue when recording starts and stops |
| `dictation_trailing_space` | boolean | `false` | add one space after each dictation |
| `dictation_output` | string | `"paste"` | `paste` at the cursor or `clipboard` only |
| `usage_mode` | string | `"both"` | `both` (reading and dictation), `reading` (reading only) or `dictation` (dictation only); missing field silently uses the default |

Rules:
- Missing file: create it with defaults.
- Invalid field: log it, show a tray notification once, use the default for that field only.
- Unknown extra fields: ignore.

**SpeechState** (in memory): `Idle` or `Speaking`.

**Interrupted read snapshot** (in memory): the captured selection text of the read that was speaking when the hotkey was pressed. Used only to detect a same-text stop. Cleared after the decision. Never logged.

**Sentence queue** (in memory): ordered list of sentence strings for the current read. Cleared on stop.

## 2.5 User flows

**Flow 1: read selection**
1. App is running in the tray, Piper is loaded, state is `Idle`.
2. User selects text in any app.
3. User presses the hotkey.
4. App waits until the hotkey keys are released (max 300 ms).
5. App saves the current clipboard text.
6. App puts a unique marker string in the clipboard.
7. App simulates Ctrl+C.
8. App polls the clipboard every 20 ms for up to 500 ms until it differs from the marker.
9. App reads the new text, then restores the saved clipboard text.
10. App splits the text into sentences, state becomes `Speaking`, and playback starts.
11. When all sentences are done, state becomes `Idle`.

**Flow 2: hotkey while speaking**
1. State is `Speaking`. User presses the hotkey again.
2. App stops audio and clears the queue immediately. State becomes `Idle`.
3. Unless the active sound is a **Preview**, the app captures the current selection (Flow 1 steps 4-9).
4. If the captured text has speakable content and differs from the interrupted read's text, the app splits it into sentences, state becomes `Speaking`, and playback starts.
5. If nothing (or only spaces/symbols) is selected, or the captured text is exactly the same as the interrupted read, the app stays `Idle`. No "No text selected" tooltip is shown.
6. If the clipboard is busy, the app stays `Idle` and shows the existing tooltip ("Clipboard busy"). Other capture errors are logged.

Stopping happens before capture, so the 300 ms stop target is kept. Every press while speaking sends Ctrl+C and touches the clipboard.

**Flow 3: quit**
1. Right-click tray icon, Quit.
2. App stops audio, stops the Piper process, exits. No Piper process stays behind. A running download is cancelled and its `.part` files are deleted.

**Flow 4: install a voice (first run)**
1. The app starts with no usable voice. The tray stays, the settings window opens on the Voices view, and the hotkey shows "No voice installed — open Settings".
2. The catalog lists the voices. Nothing is downloaded by itself.
3. **Sample** plays the catalog mp3 for that voice. No model is installed.
4. **Download** streams the sidecar, then the model, shows progress, checks both SHA-256 values and the size, then moves both files into `%APPDATA%\SpeakIt\voices`.
5. The new voice becomes the saved voice and the engine starts without a restart.
6. Cancel or a failure deletes the `.part` files and leaves no usable partial file. **Retry** starts from zero.

**Flow 5: dictation** (see ADR 0005)
1. User puts the cursor in any app and uses the dictation hotkey. In the default **hold** mode they hold it and speak; in **toggle** mode they press once to start and press again to stop.
2. On start, the runtime opens the selected input device (or the default), records in memory (mixed to mono, resampled to 16 kHz, capped at 120 s), shows the `listening` HUD and, when sound cue is on, plays the start cue. A press while transcribing is ignored; in hold mode a press while recording is ignored.
3. On stop (release in hold mode, next press in toggle mode), the recording stops and, when sound cue is on, plays the stop cue. Short or quiet audio shows "No speech detected" and leaves the clipboard and cursor untouched.
4. Otherwise the buffered audio goes to the dictation worker, which lazily loads and caches the selected Whisper model, transcribes locally (English, greedy, no context or timestamps) and shows the `transcribing` HUD.
5. The trimmed transcript gets one trailing space when "Add a space" is on. In the default **paste** output it is inserted at the cursor through clipboard save, `Ctrl+V`, settle, and restore; in **clipboard** output it is written to the clipboard only. The HUD briefly shows `inserted`. Empty, failed, clipboard-busy, paste-failed or copy-failed outcomes show an error (HUD, or tray notification when the HUD is off) and leave the target untouched where possible.
6. Audio and transcripts are never logged or written to disk; nothing is downloaded automatically.

**Flow 6: usage mode**
1. General's **Use SpeakIt for** chooses **Reading and dictation** (default), **Reading only** or **Dictation only**.
2. Reading only hides the Dictation view and dictation hotkey controls, does not register the dictation hotkey and stops the dictation runtime. Dictation only hides the Reading view and reading hotkey controls, does not register the read hotkey and stops the speech runtime.
3. The choice applies on Save without a restart. Cancel or closing the window discards an unsaved choice. Disabled settings keep their saved values and return when re-enabled.

## 2.6 Features and acceptance criteria

### F1: Hotkey reads the selection
- Given state is `Idle` and text is selected, when the user presses the hotkey, then speech starts and the log shows `first_audio_ms`.
- Given nothing is selected (clipboard does not change within 500 ms), when the user presses the hotkey, then nothing is spoken, the tray tooltip shows "No text selected" for 3 seconds, and the clipboard is restored.
- Given the selection is longer than `max_chars`, then only the text up to the last sentence end before the limit is spoken, and a log line says it was cut.
- Edge: selection is only spaces or symbols with no letters or digits: nothing is spoken, same tooltip as "No text selected".
- Edge: another program holds the clipboard open and the app cannot read it: retry up to 3 times with 50 ms gaps, then log an error and show tooltip "Clipboard busy".
- Edge: the hotkey is already used by another app: on startup, show a tray notification "Hotkey in use: change it in Settings" and keep running (tray + Quit still work).

### F2: Hotkey while speaking switches or stops
- Given state is `Speaking` and a different selection is captured, when the user presses the hotkey, then the old sound stops within 300 ms and the new selection starts playing.
- Given state is `Speaking` and nothing (or only spaces/symbols) is selected, when the user presses the hotkey, then sound stops within 300 ms, state is `Idle`, no new read starts, and no "No text selected" tooltip appears.
- Given state is `Speaking` and the captured text is exactly the same as the interrupted read, when the user presses the hotkey, then sound stops and does not restart.
- Given state is `Speaking` and the clipboard is busy, when the user presses the hotkey, then sound stops and the existing error tooltip ("Clipboard busy") appears. Other capture errors are logged.
- Given state is `Speaking` and a voice preview is playing, when the user presses the hotkey, then the preview stops and no selection capture runs.
- Edge: an extra hotkey press during the switch capture is ignored.
- Edge: a press in the short window after a switch capture finishes and before the new read sets `Speaking` (while the worker finishes any in-flight synthesis) is ignored, so the new selection is not read twice.
- Every press while speaking that is not a voice preview sends Ctrl+C and touches the clipboard. This is accepted so any app can be read.
- A switch starts the new read after any in-flight sentence synthesis finishes. The audio stop itself is still within 300 ms.
- Given a switch with `beep` on, the new read plays the opening beep and the interrupted read does not play a closing beep.

### F6: Built-in offline dictation
- A fresh install has no dictation model; nothing downloads by itself. Pressing the dictation hotkey without a model shows "No dictation model — open Settings" and never touches the clipboard or target app.
- The **Dictation** view lists the catalog models (`base.en`, `tiny.en`) with size, licence, source link, installed state, selection radio, Download/Cancel/Retry and progress. A model is renamed into `%APPDATA%\SpeakIt\models` only after size and SHA-256 verify.
- In hold mode, holding the dictation hotkey records from the selected or default microphone in memory only (up to 120 s) with the `listening` HUD; releasing transcribes with the chosen model and inserts the text at the cursor via clipboard save/paste/restore, then shows `inserted`. The previous clipboard text is restored even when paste fails. Toggle mode starts on one press and stops on the next; releases are ignored.
- The Dictation view offers Hold to talk / Press to start & stop, a microphone picker (Default plus available microphones), a sound cue toggle for recording start and stop (the existing beep tone), an add-a-space-after-each-dictation toggle, and Paste at cursor / Copy to clipboard only. Clipboard-only output writes the transcript to the clipboard and does not paste or restore.
- Short, silent or blank-transcript audio shows "No speech detected" and leaves the clipboard and target app untouched. Missing model, microphone failure, transcription failure, clipboard busy, paste failure and copy failure each show their error (HUD, or tray notification when the HUD is off).
- The dictation model is loaded lazily and cached across dictations until the selected model changes. Dictation runs offline after the model download.
- Saving a dictation hotkey that lacks a modifier, is invalid, or equals the read hotkey is rejected; a conflicting global shortcut rolls back with nothing saved.

### F3: Tray icon
- The tray menu has two items: **Settings…** and **Quit**.
- Double-clicking the tray icon opens Settings.
- Tooltip text is "SpeakIt" when idle and "SpeakIt: speaking" when speaking.
- Only one copy of the app can run. A second launch (desktop or Start menu
  shortcut) exits immediately and opens Settings in the running copy.
- A normal launch opens Settings. This is how first install shows the voice
  catalog, and how the desktop and Start menu shortcuts open the window.
- A Windows autostart launch (launched with `--autostart` from the HKCU Run key)
  starts in the tray without opening Settings; a second launch while running
  still opens Settings in the existing copy.

### F4: Piper stays loaded, sentence by sentence
- Given the app has started, then the Piper process is started once per selected voice and kept alive. It is never restarted per read.
- Given a read of several sentences, then sentence 2 is generated while sentence 1 plays.
- Given the Piper process dies, then show a tray notification "Voice engine stopped", log it, and try to restart it **once**. If that fails, stay in an error state: hotkey shows the same notification. No other voice is used.

### F5: Settings window
- Given the app is running, when the user chooses **Settings…** from the tray or double-clicks the tray icon, then one centered window titled "SpeakIt Settings" opens. Closing it hides the window and leaves the app running.
- The window opens at 960 x 540 (16:9) and can be resized or maximized, down to a 760 x 480 minimum so the sidebar and footer never collapse. The sidebar stays fixed and the footer stays pinned; when a view does not fit, that view scrolls.
- The masthead shows what is online and what is offline: an **Online: downloads only** pill (voice samples and voice/model downloads, only when asked) and an **Offline** pill listing the active features (**Reading & dictation**, **Reading** or **Dictation**). Both follow the chosen usage mode.
- The window has a left sidebar with **General**, **Reading**, **Dictation**, **Appearance**, **What's New** and **About**. Each is a separate view; the footer with status, unsaved state, Cancel and Save stays visible on every view. Reading only hides the Dictation nav item and Dictation view; Dictation only hides the Reading nav item and Reading view.
- The window edits the usage mode, hotkey, dictation hotkey and model, speed, volume, max characters, voice, whether to beep before and after a read, the theme, start-with-Windows, HUD visibility and position, sentence pause, dictation mode, microphone, cue, trailing space and output mode. Hidden feature controls are not validated or applied on Save.
- **General** starts with **Use SpeakIt for**: Reading and dictation (default), Reading only or Dictation only. Reading only requires a valid voice and read hotkey and ignores dictation settings; Dictation only requires a valid dictation hotkey and model and does not require a voice. General also has Start SpeakIt when Windows starts and Reset settings to defaults. Reset asks for confirmation, restores the documented defaults immediately (including usage mode, usage of both features and clearing the startup entry), keeps installed voices and models, and keeps the current voice if the default voice is not usable.
- **Appearance** offers **System**, **Light** and **Dark**, plus the floating indicator toggle and position **Top centre**, **Near cursor** or **Bottom centre**. System follows the Windows app theme and follows a change to it while the window is open. The theme choice applies as soon as it is picked, is written by Save, and Cancel leaves the saved theme in place. When the floating indicator is off, errors still reach tray notifications.
- Given the beep is on, a short tone plays before the first sentence and again when playback finishes. Stopping with the hotkey, a failed read, a preview and an empty selection do not add a trailing beep.
- The voice list is built by scanning `%APPDATA%\SpeakIt\voices` and the installed `voices` folder for `.onnx` files that have a matching `.onnx.json` sidecar. Each entry shows a friendly name such as `Amy (US English, medium)`. **Rescan** rescans the folders, so adding files by hand needs no restart.
- **Preview** on an installed voice speaks a fixed sample with that voice using the current speed and volume. It does not change the saved voice or `config.json`, and the normal hotkey stops it. Catalog **Sample** plays the hosted mp3 before a download.
- **Reading** offers a sentence pause from 0 to 500 ms (default 0) between sentences.
- **About** shows the version, a privacy note, the config, voices and models paths, downloaded files size, a Remove unused voices/models button (with confirmation; never deletes the voice or model in use, hand-added files or files while a download is running), and links to the source, issue tracker, licence, third-party notices and security policy. Only those fixed links and links that appear in the shipped catalog can be opened.
- On first run with no usable voice and reading enabled, the Reading view opens first so the download choice is the first thing in the window. In Dictation only mode the Dictation view opens first instead.
- Switching usage mode on Save applies immediately: enabling Reading starts the speech runtime (when a usable voice exists) and registers the read hotkey; disabling Reading unregisters it and stops the speech runtime. Enabling Dictation starts the dictation runtime and registers the dictation hotkey; disabling Dictation unregisters it and stops the dictation runtime. A registration or engine failure leaves the previous mode and hotkeys working.
- Closing the window or Cancel discards unsaved edits. Save is disabled while the form is clean or invalid, and switching or previewing a voice does not reset unsaved speed, volume, hotkey or max-chars edits. An invalid max-chars value marks the Reading nav item and shows the message in the footer on any view.
- The hotkey is entered by pressing a combination with at least one modifier. Esc cancels recording. The value is shown in a form such as `Ctrl+Alt+R`.
- Given valid values, when the user saves, then `config.json` is replaced atomically and the values apply immediately: a changed hotkey is registered without a restart, speed, volume and max characters apply to the next read, and a changed voice starts the new Piper engine before the old one stops.
- Given the new hotkey or dictation hotkey is already used by another app, or the new voice cannot be loaded, then nothing is written, the previous hotkey, dictation hotkey and voice keep working, and the window shows an error.
- Given speed outside `0.5`-`2.0`, volume outside `0.0`-`1.5`, or `max_chars < 1`, then nothing is written and the window shows an error.
- The window makes no network requests. The app stays fully offline.

## 2.7 Screens / API surface
- One screen: the settings window (F5), opened from the tray and hidden on close. There is no main window.
- The window talks to the app through thirteen Tauri commands (`get_settings`, `save_settings`, `close_settings`, `reset_settings`, `list_voices`, `preview_voice`, `select_voice`, `open_link`, `download_voice`, `cancel_download`, `preview_sample`, `download_dictation_model`, `remove_unused_files`) and two progress events (`voice-download-progress`, `dictation-model-progress`) plus `settings-hidden`, which resets unsaved edits when the window is hidden.
- Esc to stop is **not** in v1. Reason: a global Esc hook would break Esc in other apps. Only the hotkey stops speech or switches to a new selection.

## 2.8 Non-goals for v1
- macOS and Linux builds
- Voice training, or a native file picker (voices come from the catalog or from files dropped into the voices folder)
- Automatic voice switching or voice fallback
- Kokoro or any second engine
- Highlighting the spoken word
- Reading queue or history
- Auto-update
- Saving audio to a file

## 2.9 Constraints and rules
Folder structure:
```
src-tauri/src/
  main.rs            start-up only
  app.rs             wiring: hotkey -> flow -> state
  config.rs          Config load/validate/save (pure parts unit-tested)
  catalog.rs         shipped voice catalog: parse, validate, views
  download.rs        the only network code: stream, hash, verify, install
  settings.rs        settings window commands + validation (pure parts unit-tested)
  storage.rs         downloaded files size and unused voice/model cleanup
  voices.rs          voice discovery, friendly names, path validation
  sentences.rs       sentence splitter (pure, unit-tested)
  dictation/
    mod.rs
    catalog.rs       dictation model catalog: parse, validate, views
    capture.rs       microphone capture, mono mix, resample, speech gate
    engine.rs        trait TranscriptionEngine + Whisper engine (lazy cache)
    runtime.rs       hold-to-talk state machine, worker, HUD errors
  speech/
    mod.rs           trait SpeechEngine
    piper.rs         Piper child-process engine
    player.rs        audio playback + stop
  platform/
    mod.rs           trait SelectionReader, TextInserter, clipboard/cursor/autostart wrappers
    windows.rs       Ctrl+C trick, clipboard save/restore, Ctrl+V paste, HKCU Run, cursor
```
- All Windows-specific code lives in `platform/windows.rs`. This keeps later macOS and Linux work small.
- The settings window is the only UI: plain HTML/CSS/JS in `dist/`, loaded by Tauri. No frontend framework, dev server, or network access.
- Settings are validated before they are persisted; `config.json` is replaced atomically. A hotkey change is registered before the old hotkey is removed, and a voice change starts the new engine before the old one is stopped, so a conflict or load failure leaves the app unchanged.
- Voice models are not bundled. `voices-catalog.json` lists what can be installed; each entry pins the byte size and the SHA-256 of both the model and its sidecar. A download streams to `.part` files, verifies both hashes, then renames both files into `%APPDATA%\SpeakIt\voices`. Voices are downloaded only when the user asks, and are never substituted or fallen back to.
- Voices are discovered from `%APPDATA%\SpeakIt\voices` plus the installed `voices` folder. A file is listed only when `<name>.onnx` has a matching `<name>.onnx.json` sidecar, so a hand-dropped voice such as `en_US-mei-high` stays usable.
- The app talks to speech only through the `SpeechEngine` trait, and to transcription only through the `TranscriptionEngine` trait, so engines can be swapped later.
- Never log the selected text or the dictated transcript. Log only lengths, counts, timings and durations.
- Dictation models are not bundled; `dictation-models.json` is shipped as a resource and pins the size and SHA-256 of each model, which download on request into `%APPDATA%\SpeakIt\models`. The 40 MiB installer gate still applies.
- No `unwrap()` or `expect()` outside tests. Return errors and log them.
- Never log the selected text. Log only its length. (The text may be private.)
- Clipboard: if the clipboard held non-text data (like an image), v1 restores text only and logs a warning. This is a known limit.
- Do not modify files outside the current phase.

## 2.10 Open questions (each has a default; use the default unless instructed otherwise)
1. Default hotkey `Ctrl+Alt+R`. Is there a conflict on the target PC? (Default: use it.)
2. Which English voice? (Default: Phase 0 listening test, user picks from 3.)
3. Clipboard with images: restore text only? (Default: yes, text only.)
4. Does Phase 0 find a Piper method that avoids bundling Python? (Default: prefer A or B over C.)
