# Third-party notices

SpeakIt code is MIT licensed (see `LICENSE`). It uses and bundles other
components with their own licences.

## Bundled at install time

| Component | Licence | Source |
| --- | --- | --- |
| Piper TTS (`piper-tts` 1.8.0), bundled in the installer | GPL-3.0 | https://github.com/OHF-Voice/piper1-gpl |
| Piper voice models, downloaded on request from the catalog | Per voice, listed in `src-tauri/voices-catalog.json` | https://huggingface.co/rhasspy/piper-voices |
| whisper-rs (`whisper-rs-sys` with whisper.cpp 1.8.3), statically linked into the app | MIT (whisper.cpp); whisper-rs is Unlicense | https://github.com/ggerganov/whisper.cpp |
| Whisper dictation models, downloaded on request from the catalog | MIT, listed in `src-tauri/dictation-models.json` | https://huggingface.co/ggerganov/whisper.cpp |

The installer ships the Piper runtime as a separate Python package. The GPL-3.0
terms apply to that runtime and its files. The Piper source is available at the
link above. The installer places a copy of the GPL-3.0 text at
`licenses\GPL-3.0.txt` under the install directory, and the Python packages in
`piper-site` keep their own licence files (`numpy` BSD-3-Clause, `onnxruntime`
MIT, `protobuf` BSD-3-Clause, `packaging` Apache-2.0 or BSD-2-Clause,
`pathvalidate` MIT).

## Rust crates

The full list of crates and versions is in `src-tauri/Cargo.lock`. The main
direct dependencies are:

| Crate | Licence |
| --- | --- |
| Tauri 2 | MIT or Apache-2.0 |
| tauri-plugin-global-shortcut | MIT or Apache-2.0 |
| tauri-plugin-notification | MIT or Apache-2.0 |
| tauri-plugin-single-instance | MIT or Apache-2.0 |
| arboard | MIT or Apache-2.0 |
| enigo | MIT |
| reqwest | MIT or Apache-2.0 |
| rodio | MIT or Apache-2.0 |
| whisper-rs | Unlicense (bundles whisper.cpp, MIT) |
| serde, serde_json | MIT or Apache-2.0 |
| sha2 | MIT or Apache-2.0 |
| tracing, tracing-appender, tracing-subscriber | MIT |

## Fonts and images

The app icon is part of this repository and is MIT licensed with the code.
The UI uses system fonts only.
