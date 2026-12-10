# Voice catalog and download pipeline

With voices no longer bundled (ADR 0003), the app needs a list of installable voices and a trustworthy way to fetch them. We decided on a curated catalog shipped inside the app, with every model and sidecar pinned by SHA-256, plus a Rust download pipeline that streams to a temporary file, hashes while writing, and only then moves the files into `%APPDATA%\SpeakIt\voices`.

The catalog is `src-tauri/voices-catalog.json`, bundled as a resource. Adding a voice is a JSON edit, not a code change. Each entry carries `id`, `name`, `language`, `quality`, `speaker`, `size_bytes`, `model_url`, `model_sha256`, `sidecar_url`, `sidecar_sha256` and `homepage`. Three fields are optional because sources differ: `sample_url`, `license` and `license_url`. `size_bytes` is the model size; the sidecar is small and only its hash is pinned.

At startup the file is parsed and validated: URLs must be `https`, hashes must be 64 hex characters (compared case-insensitively), every URL must end in a file name, and file names are reduced to their basename before use. `sidecar_url`'s file name must equal the model's file name plus `.json` (`fortune-en-multi.onnx` -> `fortune-en-multi.onnx.json`); an entry that breaks the pairing is rejected, because Piper requires the sidecar next to the model under that name. Entries with a duplicate model file name are rejected too. A few bounds keep a typo from producing an unusable voice: `id` must be a short safe identifier, `name` must be non-empty and at most 60 characters, `quality` must be one of the known tiers, `speaker` must be at most 64, `license` at most 120 characters, and `sample_url` must end in `.mp3`. Invalid entries are skipped and logged. A unit test asserts that every shipped entry passes the same validation.

If the catalog file itself is missing or unparsable, the app logs a warning and runs with an empty catalog. It is read from the bundled resource; a development run or a damaged install also checks the source tree and the app-data folder before giving up. The window lists no voices and keeps the normal "no voice installed" state; there is no separate error banner in v1. It never falls back to a bundled voice or to a different catalog.

Source for now is Hugging Face. Facts verified 2026-12-09:

- `rhasspy/piper-voices` is canonical and ships a sample mp3 per speaker per voice at `<voice dir>/samples/speaker_<n>.mp3`.
- `en_US-amy-medium`: 63,221,984 bytes, SHA-256 `cf9ccdec59f05adee47173f6fb4d89e8b0c5f30c178748d2572fe4efd1d2724c`, sample `speaker_0.mp3` = 104,584 bytes. Sidecar `en_US-amy-medium.onnx.json`: 6,289 bytes, SHA-256 `27490c2197e3e7b566b051fc0b1dae21200e72b44c209731419effdbbe0789e5`.
- `fortune-en-multi`: 77,066,341 bytes, SHA-256 `951476855732b4e3102025779a6359eff0a57e0dcf9de07c50ded5d456e7a079`, from the third-party repo `fox3000foxy/piper-checkpoints-fortune-en-multi`, 7 speakers. Sidecar `fortune-en-multi.onnx.json`: 5,438 bytes, SHA-256 `0c1b34a34065c2eaf1893ac009de25300d126b19db6a7c5ae72bb16513713523`. The repo has no `samples/` directory and no `MODEL_CARD`, so its entry has no `sample_url`, no `license`, and the UI hides Preview and shows "Licence not stated" with a link to `homepage`.
- `en_US-mei-high` has no public source and is therefore not in the catalog; it still loads from the local drop-in folder.

Every hash above was verified by fetching the remote file and comparing its SHA-256 with the local copy in `src-tauri/voices/`: model hashes on 2026-12-09, sidecar hashes on 2026-12-10. Each pair matches byte for byte.

Downloads go through `resolve/main/...`, which answers 302 to a signed CDN URL. Anonymous access is allowed; the true SHA-256 is the `X-Linked-ETag` header of the pre-redirect response or `lfs.oid` from the tree API — the CDN `ETag` after the redirect is a xet hash and must not be used. `Accept-Ranges: bytes` exists, but v1 restarts a failed download instead of resuming.

## Considered Options

- **Fetch `voices.json` from Hugging Face at runtime:** adds voices without a release, but the list is unpinned, carries only MD5, has no licence data, and can change shape without notice. Rejected: a shipped catalog is reviewable and reproducible.
- **Trust the index's `md5_digest` only:** simpler, but a weaker digest and still requires a second source for the sidecar. Rejected in favour of pinned SHA-256 for both files.
- **Download, then re-read the file to hash it:** one extra full read of up to 129 MB. Rejected: hash while streaming.
- **HTTP Range resume in v1:** the CDN URL is signed for about an hour and resume adds `.part` state, retry bookkeeping and re-resolution. Rejected for now; restarting is correct and simpler.
- **Speaker selector for multi-speaker voices:** Fortune exposes 7 speakers. Rejected for v1: pin `speaker: 0` and keep the existing "no speaker selector" rule.
- **Curated catalog, streamed SHA-256, atomic rename (chosen):** deterministic, verifiable, and fully testable without the network.

## Consequences

- Download state machine: `idle -> downloading -> verifying -> installed | failed | cancelled`. One download at a time; a second request is refused and the running id is returned; Cancel or app exit stops the download and deletes its `.part` files; a crash can leave one, which the next startup purges. A failure logs sizes only and shows Retry.
- Both files must verify before either is visible: write `<name>.onnx.part` and `<name>.onnx.json.part`, verify, then rename. A hash mismatch deletes both parts and reports the failure. A `.part` file is never listed by voice discovery and is deleted at startup if left behind.
- Hiding the settings window does **not** cancel a download; only Cancel or app exit does. Reopening the window shows current progress.
- Progress is a Tauri event with `downloaded` and `total` bytes, throttled to about ten events per second. The HTTP client is `reqwest::blocking`, run on `spawn_blocking`, so the settings window stays responsive.
- After a successful install the voice is written into `config.json` and the Piper engine starts, so the next hotkey press reads normally. The process is otherwise unchanged.
- The Voices section lives in the existing settings window and auto-opens when the configured voice is empty, missing, or missing its sidecar. It shows the catalog, a sample Preview where the source provides one, progress, and a licence link. `dist/` still makes no network requests; all URLs are opened by Rust or by the user's browser.
- Sample preview: `sample_url` is downloaded by Rust into `%TEMP%`, decoded with `rodio` and played once. Nothing is cached, so each click re-downloads the mp3 (about 100 KB); no cleanup or uninstall step is needed. A 404 or decode failure shows an error and does not substitute another voice; an entry without `sample_url` hides the button.
- Fortune is pinned to `speaker: 0` in its catalog entry; the installed voice uses speaker 0, and where a sample exists it is speaker 0's. v1 has no speaker selector.
- Licence display is mandatory: Piper grants no licence over the models, each voice's `MODEL_CARD` does, and Amy's is CC BY 4.0. `fortune-en-multi` has no stated licence. The catalog stores optional `license` and `license_url`, and the UI shows the name, or "Licence not stated", next to a homepage link.
- Hugging Face rate limits (about 3,000 resolver requests per 5 minutes per IP anonymously) are far above what one user needs; a 429 shows the normal failure state with Retry.
- A future self-hosted source needs only new `https` URLs in the catalog; no code change is implied by this design.
- No delete-voice UI in v1: models are removed by hand from `%APPDATA%\SpeakIt\voices`.
- Test strategy: pure unit tests for catalog validation, file-name pairing, hash formatting and the state machine; one `#[ignore]` live-download test for a real HF entry, run manually.
