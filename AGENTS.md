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
- Never add network calls, HTTP client crates, telemetry, or fallback voices.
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

## Agent skills

### Issue tracker

Issues live in GitHub Issues on `nabeel-workspace/speakit`, managed with the `gh` CLI. See `docs/agents/issue-tracker.md`.

Workflow: register first. Every agent creates or selects the issue before starting work, references it in the commit, then comments on it and closes it when done.

### Triage labels

Five canonical triage roles, each label named after its role. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` at the repo root, decisions in `docs/adr/`. See `docs/agents/domain.md`.
