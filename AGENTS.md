# SpeakIt
Tray-only Windows app (Tauri 2 + Rust). Select text, press hotkey, hear it in a Piper voice.
Docs: docs/GOAL.md, docs/SPEC.md, docs/PHASES.md, docs/ASSUMPTIONS.md. Read them first.

## Commands (Phase 1 exact commands from repo root)
- build: cargo build --manifest-path src-tauri/Cargo.toml
- test:  cargo test --manifest-path src-tauri/Cargo.toml
- lint:  cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
- fmt:   cargo fmt --manifest-path src-tauri/Cargo.toml --check

## Hard rules
- File the GitHub issue FIRST: before any bug fix, feature, or task, create or select an issue with `gh issue create`, label it, and note its number. Do not start work without an issue. Reference the issue number in the commit message.
- Work on ONE phase at a time. Do not touch files outside the current phase.
- Plan first: write a short plan and list your assumptions BEFORE writing code.
- Ask before adding any dependency not listed in SPEC 2.2.
- Reads stay offline. The only network use is the voice and dictation model catalog downloads: `reqwest` + `sha2`, confined to `src-tauri/src/download.rs`, for sample previews and voice/model downloads (ADR 0003/0004/0005). Never add telemetry, an auto-updater, a fallback voice, or any other HTTP client or network call.
- Never log the selected text. Log only its length.
- No unwrap()/expect() outside tests.
- Windows-specific code only in src-tauri/src/platform/windows.rs.
- Speech only through the SpeechEngine trait.
- Never delete or overwrite files without confirming.
- Do not state versions or API behavior from memory. Check official docs, and record in ASSUMPTIONS.md.
- Commit after each phase with the message given in PHASES.md. Use a branch for risky work.

## Working agreement
- If the spec is silent: choose the simplest option, append it to docs/ASSUMPTIONS.md, continue.
- Ask the user only when blocked.
- Before saying a phase is done: run fmt, clippy, test, build. Then report what PHASES.md asks for.

## Releases and rollback
- Every feature build gets a new version. Run `scripts/release.ps1` (minor bump by default; `-Part patch` for fixes, `-Version x.y.z` when needed). It runs fmt, clippy and tests, keeps `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json` in sync, builds the installer, and archives it under `installers/`.
- Do not build a new feature with an unchanged version. An archived installer is never overwritten; if the same version produces different bytes, bump the version.
- To roll back, run an older `installers/SpeakIt_<version>_x64-setup.exe`. Tauri's NSIS installer allows downgrades by default.
- The user-facing feature is not done until the versioned installer has been built and archived.

## Agent skills

### Issue tracker

Issues live in GitHub Issues on `nabeel-workspace/speakit`, managed with the `gh` CLI. See `docs/agents/issue-tracker.md`.

Workflow: register first. Every agent creates or selects the issue before starting work, references it in the commit, then comments on it and closes it when done.

### Triage labels

Five canonical triage roles, each label named after its role. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` at the repo root, decisions in `docs/adr/`. See `docs/agents/domain.md`.
