# Voice catalog and download pipeline

With voices no longer bundled (ADR 0003), the app needs a list of installable voices and a trustworthy way to fetch them. We decided on a curated catalog shipped inside the app, with every model and sidecar pinned by SHA-256, plus a Rust download pipeline that streams to a temporary file, hashes while writing, and only then moves the files into `%APPDATA%\SpeakIt\voices`.

The catalog is `src-tauri/voices-catalog.json`, bundled as a resource. Adding a voice is a JSON edit, not a code change. Each entry carries `id`, `name`, `language`, `quality`, `speaker`, `size_bytes`, `model_url`, `model_sha256`, `sidecar_url`, `sidecar_sha256`, `sample_url`, `license`, `license_url` and `homepage`. At startup the file is parsed and validated: URLs must be `https`, hashes must be 64 hex characters, file names are derived from the URL and sanitised, and any invalid entry is skipped and logged. A unit test asserts that every shipped entry passes the same validation.

Source for now is Hugging Face. Facts verified 2026-12-09:

- `rhasspy/piper-voices` is canonical and ships a sample mp3 per speaker per voice at `<voice dir>/samples/speaker_<n>.mp3`.
- `en_US-amy-medium`: 63,221,984 bytes, SHA-256 `cf9ccdec59f05adee47173f6fb4d89e8b0c5f30c178748d2572fe4efd1d2724c`, sample `speaker_0.mp3` = 104,584 bytes.
- `fortune-en-multi`: 77,066,341 bytes, SHA-256 `951476855732b4e3102025779a6359eff0a57e0dcf9de07c50ded5d456e7a079`, from the third-party repo `fox3000foxy/piper-checkpoints-fortune-en-multi`, 7 speakers.
- `en_US-mei-high` has no public source and is therefore not in the catalog; it still loads from the local drop-in folder.

Downloads go through `resolve/main/...`, which answers 302 to a signed CDN URL. Anonymous access is allowed; the true SHA-256 is the `X-Linked-ETag` header of the pre-redirect response or `lfs.oid` from the tree API — the CDN `ETag` after the redirect is a xet hash and must not be used. `Accept-Ranges: bytes` exists, but v1 restarts a failed download instead of resuming.

## Considered Options

- **Fetch `voices.json` from Hugging Face at runtime:** adds voices without a release, but the list is unpinned, carries only MD5, has no licence data, and can change shape without notice. Rejected: a shipped catalog is reviewable and reproducible.
- **Trust the index's `md5_digest` only:** simpler, but a weaker digest and still requires a second source for the sidecar. Rejected in favour of pinned SHA-256 for both files.
- **Download, then re-read the file to hash it:** one extra full read of up to 129 MB. Rejected: hash while streaming.
- **HTTP Range resume in v1:** the CDN URL is signed for about an hour and resume adds `.part` state, retry bookkeeping and re-resolution. Rejected for now; restarting is correct and simpler.
- **Speaker selector for multi-speaker voices:** Fortune exposes 7 speakers. Rejected for v1: pin `speaker: 0` and keep the existing "no speaker selector" rule.
- **Curated catalog, streamed SHA-256, atomic rename (chosen):** deterministic, verifiable, and fully testable without the network.

## Consequences

- Download state machine: `idle -> downloading -> verifying -> installed | failed`. One download at a time; a second request replaces the first; Cancel or app exit deletes the `.part` file; a failure logs sizes only and shows Retry.
- Both files must verify before either is visible: write `<name>.onnx.part` and `<name>.onnx.json.part`, verify, then rename. A `.part` file is never listed by voice discovery and is deleted at startup if left behind.
- Progress is a Tauri event with `downloaded` and `total` bytes, throttled to about ten events per second. The window stays responsive because the work is async.
- After a successful install the voice is written into `config.json` and the Piper engine starts, so the next hotkey press reads normally. The process is otherwise unchanged.
- The Voices section lives in the existing settings window and auto-opens when the configured voice is empty, missing, or missing its sidecar. It shows the catalog, a sample Preview per entry, progress, and a licence link. `dist/` still makes no network requests; all URLs are opened by Rust or by the user's browser.
- Licence display is mandatory: Piper grants no licence over the models, each voice's `MODEL_CARD` does, and Amy's is CC BY 4.0. The catalog therefore stores `license` and `license_url` and the UI shows them next to Download.
- Hugging Face rate limits (about 3,000 resolver requests per 5 minutes per IP anonymously) are far above what one user needs; a 429 shows the normal failure state with Retry.
- A future self-hosted source needs only new `https` URLs in the catalog; no code change is implied by this design.
- No delete-voice UI in v1: models are removed by hand from `%APPDATA%\SpeakIt\voices`.
- Test strategy: pure unit tests for catalog validation, file-name derivation, hash formatting and the state machine; one `#[ignore]` live-download test for a real HF entry, run manually.
