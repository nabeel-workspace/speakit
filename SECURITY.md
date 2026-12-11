# Security Policy

## Supported versions

Only the newest release gets security fixes.

## Report a problem

Do not open a public issue for a security problem. Send a private report to the
maintainers through the repository's **Security** tab (**Report a
vulnerability**), with:

- the version you use,
- what an attacker can do,
- the steps to reproduce it.

We will confirm the report, fix the problem, and credit you if you want.

## What SpeakIt does with your data

- It reads the current selection through the clipboard, and restores your
  clipboard text afterwards.
- It never logs the selected text. Logs hold the text length only.
- It does not send data anywhere. Voice downloads happen only when you ask for
  a voice, and only from the links in `src-tauri/voices-catalog.json`.
- Settings and logs stay in `%APPDATA%\SpeakIt`.

## Scope

The installer, the app binary, the settings window and the update and download
paths are in scope.
