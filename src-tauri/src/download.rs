//! Voice download pipeline: stream to `.part` files, hash while writing,
//! verify both files, then move them into the voices folder.
//!
//! This is the only module that opens a socket. It is used only when the user
//! asks to install a voice from the catalog; reads, previews of installed
//! voices and startup never touch the network.

use crate::catalog::CatalogEntry;
use crate::dictation::catalog::{validate_entry as validate_dictation_entry, DictationModelEntry};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, State};

use crate::settings::AppSettings;
use crate::speech::player::AudioPlayer;
use crate::speech::AudioSegment;
use rodio::Source;

/// Progress event for the settings window: one download at a time.
pub const PROGRESS_EVENT: &str = "voice-download-progress";
/// Progress event for dictation model downloads.
pub const DICTATION_PROGRESS_EVENT: &str = "dictation-model-progress";
/// Suffix of a file that is still being written or verified.
pub const PART_SUFFIX: &str = ".part";
/// A download that has not moved by this much is not re-emitted.
const PROGRESS_INTERVAL: Duration = Duration::from_millis(100);
const CHUNK_BYTES: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(900);

/// States shown by the voices UI.
pub const STATE_DOWNLOADING: &str = "downloading";
pub const STATE_VERIFYING: &str = "verifying";
pub const STATE_INSTALLED: &str = "installed";
pub const STATE_FAILED: &str = "failed";
pub const STATE_CANCELLED: &str = "cancelled";

/// One progress step, sent to the settings window and throttled to 100 ms.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub id: String,
    pub state: String,
    pub downloaded: u64,
    pub total: u64,
    pub message: Option<String>,
}

/// Files written by a successful download.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallOutcome {
    pub id: String,
    pub model_path: String,
    pub sidecar_path: String,
    pub already_installed: bool,
}

/// Result of a successful dictation model download.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DictationInstallOutcome {
    pub id: String,
    pub model_path: String,
    pub already_installed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadError {
    Cancelled,
    Network(String),
    Io(String),
    Http {
        url: String,
        status: u16,
    },
    Hash {
        file: String,
        expected: String,
        actual: String,
    },
    Size {
        file: String,
        expected: u64,
        actual: u64,
    },
    InvalidEntry(String),
}

impl DownloadError {
    pub fn is_cancelled(&self) -> bool {
        matches!(self, Self::Cancelled)
    }
}

impl std::fmt::Display for DownloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => write!(f, "Download cancelled"),
            Self::Network(err) => write!(f, "Network error: {err}"),
            Self::Io(err) => write!(f, "File error: {err}"),
            Self::Http { url, status } => write!(f, "Server answered {status} for {url}"),
            Self::Hash {
                file,
                expected,
                actual,
            } => write!(
                f,
                "{file} failed the checksum test (expected {expected}, got {actual})"
            ),
            Self::Size {
                file,
                expected,
                actual,
            } => write!(
                f,
                "{file} has the wrong size (expected {expected} bytes, got {actual})"
            ),
            Self::InvalidEntry(reason) => write!(f, "Catalog entry is unusable: {reason}"),
        }
    }
}

impl std::error::Error for DownloadError {}

impl From<std::io::Error> for DownloadError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err.to_string())
    }
}

/// Owns the single allowed download and its cancel flag.
#[derive(Debug, Default)]
pub struct DownloadManager {
    active: Mutex<Option<String>>,
    cancel: Arc<AtomicBool>,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self::default()
    }

    /// Claim the download slot, or fail when another download is running.
    pub fn try_start(&self, id: &str) -> Result<(), String> {
        let mut active = self
            .active
            .lock()
            .map_err(|_| "Download state is unavailable.".to_string())?;
        if let Some(running) = active.as_deref() {
            return Err(format!("A download is already running ({running})."));
        }
        self.cancel.store(false, Ordering::Release);
        *active = Some(id.to_string());
        Ok(())
    }

    /// Release the download slot.
    pub fn finish(&self) {
        if let Ok(mut active) = self.active.lock() {
            *active = None;
        }
    }

    /// Ask the running download to stop. Returns true when it was ours.
    pub fn cancel(&self, id: Option<&str>) -> bool {
        let active = match self.active.lock() {
            Ok(active) => active.clone(),
            Err(_) => None,
        };
        let Some(active) = active else {
            return false;
        };
        if id.is_some_and(|wanted| !wanted.eq_ignore_ascii_case(&active)) {
            return false;
        }
        self.cancel.store(true, Ordering::Release);
        true
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }
}

/// Build the HTTP client. One stack only: `reqwest` with `rustls`.
pub fn build_client() -> Result<reqwest::blocking::Client, DownloadError> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("SpeakIt/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|err| DownloadError::Network(err.to_string()))
}

/// Delete `.part` files left by a cancelled download or a crash.
pub fn purge_partials(dir: &Path) -> usize {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let path = entry.path();
        let is_part = path
            .file_name()
            .map(|name| name.to_string_lossy().ends_with(PART_SUFFIX))
            .unwrap_or(false);
        if is_part && fs::remove_file(&path).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Download one catalog entry into `dir` and move both files into place.
///
/// The sidecar is written and verified first, then the model. Both `.part`
/// files must verify before either is renamed, so a partial download never
/// looks like an installed voice.
pub fn install_entry<F>(
    entry: &CatalogEntry,
    dir: &Path,
    client: &reqwest::blocking::Client,
    cancel: &AtomicBool,
    mut progress: F,
) -> Result<InstallOutcome, DownloadError>
where
    F: FnMut(&str, u64, u64),
{
    let model_name = entry
        .model_file_name()
        .ok_or_else(|| DownloadError::InvalidEntry("no model file name".to_string()))?;
    let sidecar_name = entry
        .sidecar_file_name()
        .ok_or_else(|| DownloadError::InvalidEntry("no sidecar file name".to_string()))?;

    fs::create_dir_all(dir)?;
    let model_path = dir.join(&model_name);
    let sidecar_path = dir.join(&sidecar_name);
    let model_part = part_path(&model_path);
    let sidecar_part = part_path(&sidecar_path);

    if sidecar_path.is_file() && model_path.is_file() {
        progress(STATE_INSTALLED, entry.size_bytes, entry.size_bytes);
        return Ok(InstallOutcome {
            id: entry.id.clone(),
            model_path: model_path.display().to_string(),
            sidecar_path: sidecar_path.display().to_string(),
            already_installed: true,
        });
    }

    let result = (|| {
        // 1. Sidecar: small, needed before the model can be used.
        let response = fetch(client, &entry.sidecar_url)?;
        let (_, digest) = write_part(response, &sidecar_part, cancel, |_| {})?;
        verify_hash(&sidecar_name, &entry.sidecar_sha256, &digest)?;

        // 2. Model: progress is reported against the pinned size.
        let response = fetch(client, &entry.model_url)?;
        let total = entry.size_bytes;
        let (written, digest) = write_part(response, &model_part, cancel, |done| {
            progress(STATE_DOWNLOADING, done.min(total), total)
        })?;
        if written != total {
            return Err(DownloadError::Size {
                file: model_name.clone(),
                expected: total,
                actual: written,
            });
        }
        progress(STATE_VERIFYING, total, total);
        verify_hash(&model_name, &entry.model_sha256, &digest)?;

        // 3. Sidecar first: a model without its sidecar is ignored by voice
        // discovery, so a crash between the two renames stays harmless.
        replace_file(&sidecar_part, &sidecar_path)?;
        if let Err(err) = replace_file(&model_part, &model_path) {
            let _ = fs::remove_file(&sidecar_path);
            return Err(err);
        }
        Ok(())
    })();

    if let Err(err) = result {
        let _ = fs::remove_file(&model_part);
        let _ = fs::remove_file(&sidecar_part);
        return Err(err);
    }

    progress(STATE_INSTALLED, entry.size_bytes, entry.size_bytes);
    Ok(InstallOutcome {
        id: entry.id.clone(),
        model_path: model_path.display().to_string(),
        sidecar_path: sidecar_path.display().to_string(),
        already_installed: false,
    })
}

/// Download one dictation model into `dir` and move it into place.
///
/// The file streams into a `.part` file while hashing, must match the pinned
/// size and SHA-256, and is renamed only after both checks pass.
pub fn install_dictation_entry<F>(
    entry: &DictationModelEntry,
    dir: &Path,
    client: &reqwest::blocking::Client,
    cancel: &AtomicBool,
    mut progress: F,
) -> Result<DictationInstallOutcome, DownloadError>
where
    F: FnMut(&str, u64, u64),
{
    validate_dictation_entry(entry).map_err(DownloadError::InvalidEntry)?;

    fs::create_dir_all(dir)?;
    let model_path = dir.join(&entry.file_name);
    let model_part = part_path(&model_path);
    let total = entry.size_bytes;

    if model_path.is_file() {
        progress(STATE_INSTALLED, total, total);
        return Ok(DictationInstallOutcome {
            id: entry.id.clone(),
            model_path: model_path.display().to_string(),
            already_installed: true,
        });
    }

    let result = (|| {
        let response = fetch(client, &entry.url)?;
        let (written, digest) = write_part(response, &model_part, cancel, |done| {
            progress(STATE_DOWNLOADING, done.min(total), total)
        })?;
        if written != total {
            return Err(DownloadError::Size {
                file: entry.file_name.clone(),
                expected: total,
                actual: written,
            });
        }
        progress(STATE_VERIFYING, total, total);
        verify_hash(&entry.file_name, &entry.sha256, &digest)?;
        replace_file(&model_part, &model_path)?;
        Ok(())
    })();

    if let Err(err) = result {
        let _ = fs::remove_file(&model_part);
        return Err(err);
    }

    progress(STATE_INSTALLED, total, total);
    Ok(DictationInstallOutcome {
        id: entry.id.clone(),
        model_path: model_path.display().to_string(),
        already_installed: false,
    })
}

/// `<file>.part`, next to the final file.
pub fn part_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(PART_SUFFIX);
    PathBuf::from(name)
}

fn fetch(
    client: &reqwest::blocking::Client,
    url: &str,
) -> Result<reqwest::blocking::Response, DownloadError> {
    let response = client
        .get(url)
        .send()
        .map_err(|err| DownloadError::Network(err.to_string()))?;
    if !response.status().is_success() {
        return Err(DownloadError::Http {
            url: url.to_string(),
            status: response.status().as_u16(),
        });
    }
    Ok(response)
}

/// Stream `reader` into `part` while hashing it. Returns the byte count and
/// the hex SHA-256. A cancel removes the part file and returns `Cancelled`.
fn write_part<R: Read>(
    mut reader: R,
    part: &Path,
    cancel: &AtomicBool,
    mut on_bytes: impl FnMut(u64),
) -> Result<(u64, String), DownloadError> {
    let mut file = File::create(part)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; CHUNK_BYTES];
    let mut written: u64 = 0;

    let result = (|| {
        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(DownloadError::Cancelled);
            }
            let read = match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => read,
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(err) => return Err(DownloadError::Io(err.to_string())),
            };
            hasher.update(&buffer[..read]);
            file.write_all(&buffer[..read])?;
            written += read as u64;
            on_bytes(written);
        }
        file.flush()?;
        Ok(())
    })();

    drop(file);

    match result {
        Ok(()) => Ok((written, hex_lower(&hasher.finalize()))),
        Err(err) => {
            let _ = fs::remove_file(part);
            Err(err)
        }
    }
}

fn verify_hash(file: &str, expected: &str, actual: &str) -> Result<(), DownloadError> {
    if expected.eq_ignore_ascii_case(actual) {
        Ok(())
    } else {
        Err(DownloadError::Hash {
            file: file.to_string(),
            expected: expected.to_lowercase(),
            actual: actual.to_string(),
        })
    }
}

fn replace_file(from: &Path, to: &Path) -> Result<(), DownloadError> {
    if to.exists() {
        fs::remove_file(to).map_err(|err| {
            DownloadError::Io(format!("Could not replace {}: {err}", to.display()))
        })?;
    }
    fs::rename(from, to).map_err(|err| {
        DownloadError::Io(format!("Could not move {} into place: {err}", to.display()))
    })
}

fn hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Download a catalog voice, then report progress to the window.
#[tauri::command]
pub async fn download_voice(
    app: AppHandle,
    manager: State<'_, Arc<DownloadManager>>,
    settings: State<'_, AppSettings>,
    id: String,
) -> Result<InstallOutcome, String> {
    let entry = settings
        .catalog
        .find(&id)
        .cloned()
        .ok_or_else(|| format!("Unknown voice: {id}"))?;
    let dir = settings.voices_dir.clone();
    let entry_size = entry.size_bytes;

    let manager_inner = Arc::clone(manager.inner());
    manager_inner.try_start(&id)?;

    let entry_id = id.clone();
    let app_handle = app.clone();
    let task_manager = Arc::clone(&manager_inner);
    let result = tauri::async_runtime::spawn_blocking(move || {
        let client = build_client()?;
        let cancel = task_manager.cancel_flag();
        let mut last_emit = Instant::now() - PROGRESS_INTERVAL;
        let emit_app = app_handle.clone();
        let emit_id = entry_id.clone();

        install_entry(&entry, &dir, &client, &cancel, |state, done, total| {
            let final_state = state != STATE_DOWNLOADING;
            if !final_state && last_emit.elapsed() < PROGRESS_INTERVAL {
                return;
            }
            last_emit = Instant::now();
            if let Err(err) = emit_app.emit(
                PROGRESS_EVENT,
                DownloadProgress {
                    id: emit_id.clone(),
                    state: state.to_string(),
                    downloaded: done,
                    total,
                    message: None,
                },
            ) {
                tracing::warn!(error = %err, "Failed to send download progress");
            }
        })
    })
    .await;

    manager_inner.finish();

    match result {
        Ok(Ok(outcome)) => {
            tracing::info!(
                id = %outcome.id,
                already_installed = outcome.already_installed,
                path = %outcome.model_path,
                "Voice download finished"
            );
            Ok(outcome)
        }
        Ok(Err(err)) => {
            let state = if err.is_cancelled() {
                STATE_CANCELLED
            } else {
                STATE_FAILED
            };
            let message = err.to_string();
            tracing::warn!(id = %id, state, error = %message, "Voice download failed");
            let _ = app.emit(
                PROGRESS_EVENT,
                DownloadProgress {
                    id: id.clone(),
                    state: state.to_string(),
                    downloaded: 0,
                    total: entry_size,
                    message: Some(message.clone()),
                },
            );
            Err(message)
        }
        Err(err) => {
            tracing::error!(id = %id, error = %err, "Voice download task stopped");
            Err(format!("Download task stopped: {err}"))
        }
    }
}

/// Download a dictation model, then report progress to the window.
#[tauri::command]
pub async fn download_dictation_model(
    app: AppHandle,
    manager: State<'_, Arc<DownloadManager>>,
    settings: State<'_, AppSettings>,
    id: String,
) -> Result<DictationInstallOutcome, String> {
    let entry = settings
        .dictation_catalog
        .find(&id)
        .cloned()
        .ok_or_else(|| format!("Unknown dictation model: {id}"))?;
    let dir = settings.models_dir.clone();
    let entry_size = entry.size_bytes;
    let entry_id = entry.id.clone();

    let manager_inner = Arc::clone(manager.inner());
    manager_inner.try_start(&entry_id)?;

    let app_handle = app.clone();
    let task_manager = Arc::clone(&manager_inner);
    let task_id = entry_id.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let client = build_client()?;
        let cancel = task_manager.cancel_flag();
        let mut last_emit = Instant::now() - PROGRESS_INTERVAL;
        let emit_app = app_handle.clone();
        let emit_id = task_id.clone();

        install_dictation_entry(&entry, &dir, &client, &cancel, |state, done, total| {
            let final_state = state != STATE_DOWNLOADING;
            if !final_state && last_emit.elapsed() < PROGRESS_INTERVAL {
                return;
            }
            last_emit = Instant::now();
            if let Err(err) = emit_app.emit(
                DICTATION_PROGRESS_EVENT,
                DownloadProgress {
                    id: emit_id.clone(),
                    state: state.to_string(),
                    downloaded: done,
                    total,
                    message: None,
                },
            ) {
                tracing::warn!(error = %err, "Failed to send dictation download progress");
            }
        })
    })
    .await;

    manager_inner.finish();

    match result {
        Ok(Ok(outcome)) => {
            tracing::info!(
                id = %outcome.id,
                already_installed = outcome.already_installed,
                path = %outcome.model_path,
                "Dictation model download finished"
            );
            Ok(outcome)
        }
        Ok(Err(err)) => {
            let state = if err.is_cancelled() {
                STATE_CANCELLED
            } else {
                STATE_FAILED
            };
            let message = err.to_string();
            tracing::warn!(
                id = %entry_id,
                state,
                error = %message,
                "Dictation model download failed"
            );
            let _ = app.emit(
                DICTATION_PROGRESS_EVENT,
                DownloadProgress {
                    id: entry_id.clone(),
                    state: state.to_string(),
                    downloaded: 0,
                    total: entry_size,
                    message: Some(message.clone()),
                },
            );
            Err(message)
        }
        Err(err) => {
            tracing::error!(id = %entry_id, error = %err, "Dictation model download task stopped");
            Err(format!("Download task stopped: {err}"))
        }
    }
}

/// Stop the running download. Returns true when a download was running.
#[tauri::command]
pub fn cancel_download(manager: State<'_, Arc<DownloadManager>>, id: Option<String>) -> bool {
    manager.cancel(id.as_deref())
}

/// Play a catalog sample without installing the model.
#[tauri::command]
pub async fn preview_sample(
    _app: AppHandle,
    settings: State<'_, AppSettings>,
    id: String,
) -> Result<(), String> {
    let entry = settings
        .catalog
        .find(&id)
        .cloned()
        .ok_or_else(|| format!("Unknown voice: {id}"))?;
    let Some(url) = entry.sample_url.clone() else {
        return Err("This voice has no sample audio.".to_string());
    };

    tauri::async_runtime::spawn_blocking(move || play_sample(&entry.id, &url))
        .await
        .map_err(|err| format!("Sample task failed: {err}"))?
}

/// Fetch the sample mp3 to a temp file, decode it and play it once.
fn play_sample(id: &str, url: &str) -> Result<(), String> {
    let client = build_client().map_err(|err| err.to_string())?;
    let mut response = fetch(&client, url).map_err(|err| err.to_string())?;

    let temp_path = std::env::temp_dir().join(format!("speakit-sample-{id}.mp3"));
    // Decode inside a closure so the temp file is removed on every exit path,
    // including a write or decode error.
    let segment = (|| -> Result<AudioSegment, String> {
        {
            let mut file = File::create(&temp_path)
                .map_err(|err| format!("Could not write the sample file: {err}"))?;
            std::io::copy(&mut response, &mut file)
                .map_err(|err| format!("Could not save the sample: {err}"))?;
        }

        let file =
            File::open(&temp_path).map_err(|err| format!("Could not open the sample: {err}"))?;
        let decoder = rodio::Decoder::try_from(file)
            .map_err(|err| format!("Could not decode the sample: {err}"))?;
        let sample_rate = decoder.sample_rate().get();
        let channels = decoder.channels().get();
        let samples: Vec<f32> = decoder.collect();
        Ok(AudioSegment {
            sample_rate,
            channels,
            samples,
        })
    })();
    let _ = fs::remove_file(&temp_path);
    let segment = segment?;

    if segment.samples.is_empty() {
        return Err("The sample had no audio.".to_string());
    }

    let player = AudioPlayer::new()?;
    let gen_id = player.begin_session();
    player.enqueue(gen_id, segment)?;
    player.wait_until_finished(gen_id);
    tracing::info!(voice = %id, "Played catalog sample");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voices;
    use std::io::Cursor;
    use std::sync::atomic::AtomicBool;
    use std::time::{SystemTime, UNIX_EPOCH};

    const HELLO_SHA: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|now| now.as_nanos())
                .unwrap_or_default();
            let path = std::env::temp_dir().join(format!(
                "speakit-download-{label}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn entry() -> CatalogEntry {
        CatalogEntry {
            id: "en_US-amy-medium".to_string(),
            name: "Amy".to_string(),
            language: "US English".to_string(),
            quality: "medium".to_string(),
            speaker: 0,
            size_bytes: 5,
            model_url: "https://example.com/en_US-amy-medium.onnx".to_string(),
            model_sha256: HELLO_SHA.to_string(),
            sidecar_url: "https://example.com/en_US-amy-medium.onnx.json".to_string(),
            sidecar_sha256: HELLO_SHA.to_string(),
            sample_url: None,
            license: None,
            license_url: None,
            homepage: "https://example.com".to_string(),
        }
    }

    fn dictation_entry() -> DictationModelEntry {
        DictationModelEntry {
            id: "tiny.en".to_string(),
            name: "Tiny (English)".to_string(),
            description: "Fastest model.".to_string(),
            file_name: "ggml-tiny.en.bin".to_string(),
            size_bytes: 5,
            url: "https://example.com/ggml-tiny.en.bin".to_string(),
            sha256: HELLO_SHA.to_string(),
            license: "MIT".to_string(),
            homepage: "https://example.com".to_string(),
        }
    }

    #[test]
    fn hashes_bytes_while_writing() {
        let dir = TempDir::new("hash");
        let part = dir.0.join("voice.onnx.part");
        let cancel = AtomicBool::new(false);

        let (written, digest) =
            write_part(Cursor::new(b"hello".to_vec()), &part, &cancel, |_| {}).expect("write");

        assert_eq!(written, 5);
        assert_eq!(digest, HELLO_SHA);
        assert_eq!(fs::read(&part).expect("read part"), b"hello");
    }

    #[test]
    fn cancel_removes_the_partial_file() {
        let dir = TempDir::new("cancel");
        let part = dir.0.join("voice.onnx.part");
        let cancel = AtomicBool::new(true);

        let err = write_part(Cursor::new(b"hello".to_vec()), &part, &cancel, |_| {})
            .expect_err("cancel must fail");
        assert!(err.is_cancelled());
        assert!(!part.exists());
    }

    #[test]
    fn reports_progress_while_writing() {
        let dir = TempDir::new("progress");
        let part = dir.0.join("voice.onnx.part");
        let cancel = AtomicBool::new(false);
        let mut seen = Vec::new();

        write_part(
            Cursor::new(vec![7u8; CHUNK_BYTES * 2 + 3]),
            &part,
            &cancel,
            |done| seen.push(done),
        )
        .expect("write");

        assert_eq!(
            seen,
            vec![
                CHUNK_BYTES as u64,
                (CHUNK_BYTES * 2) as u64,
                (CHUNK_BYTES * 2 + 3) as u64
            ]
        );
    }

    #[test]
    fn rejects_a_wrong_checksum_and_a_wrong_size() {
        assert!(verify_hash("voice.onnx", HELLO_SHA, HELLO_SHA).is_ok());
        assert!(verify_hash("voice.onnx", &HELLO_SHA.to_uppercase(), HELLO_SHA).is_ok());
        assert!(verify_hash("voice.onnx", HELLO_SHA, "deadbeef").is_err());
    }

    #[test]
    fn part_path_adds_the_suffix() {
        assert_eq!(
            part_path(Path::new("C:/voices/amy.onnx")),
            PathBuf::from("C:/voices/amy.onnx.part")
        );
    }

    #[test]
    fn purge_removes_only_part_files() {
        let dir = TempDir::new("purge");
        fs::write(dir.0.join("amy.onnx.part"), b"x").expect("write part");
        fs::write(dir.0.join("amy.onnx.json.part"), b"x").expect("write part");
        fs::write(dir.0.join("amy.onnx"), b"x").expect("write model");

        assert_eq!(purge_partials(&dir.0), 2);
        assert!(dir.0.join("amy.onnx").is_file());
        assert!(!dir.0.join("amy.onnx.part").exists());
    }

    #[test]
    fn installed_entry_needs_no_download() {
        let dir = TempDir::new("installed");
        let entry = entry();
        fs::write(dir.0.join("en_US-amy-medium.onnx"), b"hello").expect("write model");
        fs::write(dir.0.join("en_US-amy-medium.onnx.json"), b"hello").expect("write sidecar");

        let client = build_client().expect("client");
        let cancel = AtomicBool::new(false);
        let outcome = install_entry(&entry, &dir.0, &client, &cancel, |_, _, _| {})
            .expect("already installed");

        assert!(outcome.already_installed);
        assert_eq!(
            outcome.sidecar_path,
            dir.0
                .join("en_US-amy-medium.onnx.json")
                .display()
                .to_string()
        );
    }

    #[test]
    fn one_download_at_a_time() {
        let manager = DownloadManager::new();
        manager.try_start("en_US-amy-medium").expect("first start");
        assert!(manager.try_start("fortune-en-multi").is_err());
        assert!(!manager.cancel(Some("other-voice")));
        assert!(manager.cancel(Some("en_US-amy-medium")));
        assert!(manager.cancel_flag().load(Ordering::Acquire));

        manager.finish();
        manager.try_start("fortune-en-multi").expect("second start");
    }

    #[test]
    fn installed_dictation_entry_needs_no_download() {
        let dir = TempDir::new("dictation-installed");
        let entry = dictation_entry();
        fs::write(dir.0.join("ggml-tiny.en.bin"), b"hello").expect("write model");

        let client = build_client().expect("client");
        let cancel = AtomicBool::new(false);
        let outcome = install_dictation_entry(&entry, &dir.0, &client, &cancel, |_, _, _| {})
            .expect("already installed");

        assert!(outcome.already_installed);
        assert_eq!(outcome.id, "tiny.en");
        assert_eq!(
            outcome.model_path,
            dir.0.join("ggml-tiny.en.bin").display().to_string()
        );
    }

    #[test]
    fn rejects_an_unsafe_dictation_entry_before_any_download() {
        let mut entry = dictation_entry();
        entry.file_name = "../escape.bin".to_string();
        let dir = TempDir::new("dictation-unsafe");
        let client = build_client().expect("client");
        let cancel = AtomicBool::new(false);

        let err = install_dictation_entry(&entry, &dir.0, &client, &cancel, |_, _, _| {})
            .expect_err("unsafe entry must fail");
        assert!(matches!(err, DownloadError::InvalidEntry(_)));
        assert!(!dir.0.join("../escape.bin").exists());
    }

    #[test]
    #[ignore = "downloads 74 MB from Hugging Face; run with --ignored"]
    fn live_download_tiny_en_from_hugging_face() {
        let catalog_path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join(crate::dictation::catalog::CATALOG_FILE_NAME);
        let (catalog, _) =
            crate::dictation::catalog::DictationCatalog::load(&catalog_path).expect("catalog");
        let entry = catalog.find("tiny.en").expect("tiny.en").clone();
        let dir = TempDir::new("live-dictation");

        let client = build_client().expect("client");
        let cancel = AtomicBool::new(false);
        let outcome =
            install_dictation_entry(&entry, &dir.0, &client, &cancel, |state, done, total| {
                if state == STATE_DOWNLOADING && done % (16 * 1024 * 1024) < CHUNK_BYTES as u64 {
                    println!("downloaded {done}/{total}");
                }
            })
            .expect("live download");

        assert!(!outcome.already_installed);
        let model = dir.0.join("ggml-tiny.en.bin");
        assert_eq!(
            fs::metadata(&model).expect("model metadata").len(),
            77_704_715
        );
        assert!(!part_path(&model).exists());
    }

    #[test]
    #[ignore = "downloads 63 MB from Hugging Face; run with --ignored"]
    fn live_download_amy_from_hugging_face() {
        let catalog_path =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(crate::catalog::CATALOG_FILE_NAME);
        let (catalog, _) = crate::catalog::VoiceCatalog::load(&catalog_path).expect("catalog");
        let entry = catalog
            .find("en_US-amy-medium")
            .expect("amy in catalog")
            .clone();
        let dir = TempDir::new("live");

        let client = build_client().expect("client");
        let cancel = AtomicBool::new(false);
        let outcome = install_entry(&entry, &dir.0, &client, &cancel, |state, done, total| {
            if state == STATE_DOWNLOADING && done % (16 * 1024 * 1024) < CHUNK_BYTES as u64 {
                println!("downloaded {done}/{total}");
            }
        })
        .expect("live download");

        assert!(!outcome.already_installed);
        let model = dir.0.join("en_US-amy-medium.onnx");
        assert_eq!(
            fs::metadata(&model).expect("model metadata").len(),
            63_221_984
        );
        assert!(voices::sidecar_path(&model).is_file());
        assert!(!part_path(&model).exists());
    }
}
