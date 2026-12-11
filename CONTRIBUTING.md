# Contributing to SpeakIt

Thanks for your interest. SpeakIt is a small Windows tray app, so keep changes
small and focused.

## Before you start

- Open an issue first. Say what breaks, or what you want to add, and why.
- Wait for a reply before you write a large change.
- One change per pull request.

## Set up

Requirements:

- Windows 10 or 11, x64
- Rust stable (see `rust-version` in `src-tauri/Cargo.toml`)
- Node.js 18 or newer (for the Tauri CLI)
- Python 3.9 or newer (for the bundled Piper runtime)

Run the app:

```sh
npx @tauri-apps/cli@2 dev
```

Install the Piper runtime into `src-tauri/piper-site` before a local run:

```sh
python -m pip install --target src-tauri/piper-site piper-tts==1.8.0
```

The format, lint and test checks work without the runtime. Piper integration
tests skip themselves when no voice model is installed in `src-tauri/voices`.

## Checks

Run these from the repository root before you open a pull request:

```sh
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

## Code rules

- Reads stay offline. The only network code is the voice catalog download in
  `src-tauri/src/download.rs`.
- Never log the selected text. Log its length only.
- Do not add `unwrap()` or `expect()` outside tests.
- Keep Windows-specific code in `src-tauri/src/platform/windows.rs`.
- Do not add a dependency without a reason in the issue.
- Follow the words in `GLOSSARY.md` in code, UI and docs.

## Commits and pull requests

- Write a short subject line that says why the change exists.
- Reference the issue number, for example `Fix tray tooltip (#42)`.
- Describe what you tested. Say what you could not test.

## Licence

By contributing, you agree that your work is released under the MIT licence in
`LICENSE`.
