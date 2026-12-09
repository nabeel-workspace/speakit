# Voices are downloaded on demand instead of shipped in the installer

SpeakIt currently bundles three Piper voices and produces a 305,235,915 byte installer, of which 269,396,028 bytes are `.onnx` models (#11). We decided to stop bundling voices: the installer ships none, and a fresh install cannot read until the user opens the voice catalog, auditions a voice, and downloads it. This is the Hex-style onboarding the user asked for (#15). The app stays offline for every read; the network is used only while the voice catalog is open, to fetch sample audio and to download a model. The trade-off is that first use now needs a connection, and an upgrade from 0.4.4 removes the models the installed app was pointed at.

The narrow network exception replaces three existing rules:

- `GOAL.md`: "No server, no cloud voices, no network calls." becomes "no server, no cloud speech, no network calls during a **Read**."
- `SPEC.md` 2.2: the blanket ban on HTTP client crates is replaced by "one HTTP client, confined to the voice download module".
- `SPEC.md` 2.8/2.9: "Voice download" is no longer a non-goal, and "Voices are never downloaded or silently substituted" becomes "voices are downloaded only when the user asks; they are never substituted".

## Considered Options

- **Keep bundling all voices (current):** one download, works offline out of the box. Rejected: this is the 291 MiB installer the user asked to shrink, and it grows with every voice added to the catalog.
- **Two installers, lite and full:** keeps an offline-out-of-the-box build, but doubles the release and archive work and the full installer keeps the size problem. Rejected: two products to maintain for one user.
- **Download the models at build time:** the installer still contains them; only the moment of the wait moves. Rejected: does not change installer size.
- **Bundle one small starter voice plus the catalog:** first run works without a network, but every user pays for a voice they may not want, and it weakens the "one voice, chosen by you" rule. Rejected.
- **On-demand catalog with no bundled voice (chosen):** smallest installer, matches the requested flow, keeps reads offline. Cost: first run needs a connection, and upgrade users must re-download.

## Consequences

- Installer release gate: **≤ 40 MB**. Baseline on 2026-12-09 is ~36 MB (305,235,915 minus 269,396,028 bytes of voice models), before compression savings.
- With no voice configured, missing, or missing its sidecar, the app keeps running in the tray, opens the Voices section, and the hotkey shows "No voice installed — open Settings". Nothing is auto-downloaded and no voice is substituted or fallen back to.
- Upgrading from 0.4.4 deletes the install-directory models. The app lands in the same "no voice installed" state; `config.json` is left untouched until the user picks a downloaded voice.
- Reads, startup, hotkey handling, settings and preview of an installed voice never use the network. Phase 12 repeats the firewall check *after* a voice is installed.
- Network access is Rust-side only, through `reqwest` 0.13.5 with the `rustls` feature (verified 2026-12-09); the frontend still makes no requests and `tauri-plugin-http` is not added. Hashing uses `sha2`, pinned to a version checked at implementation time.
- The download module is the only place that opens a socket. A `cargo tree` check keeps a second HTTP stack out.
- No telemetry, no auto-update, no remote catalog, no cloud speech. The catalog is a file in this repository.
- Local drop-in still works: `.onnx` files copied into `%APPDATA%\SpeakIt\voices` with their sidecars continue to appear in Settings, so voices without a public source (currently `en_US-mei-high`) remain usable.
- First release of this behaviour is **0.5.0**, a minor bump: the installer contents and the first-run flow both change.
