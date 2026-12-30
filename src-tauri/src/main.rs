#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod catalog;
mod catalog_common;
mod config;
mod dictation;
mod download;
mod hud;
mod platform;
mod sentences;
mod settings;
mod speech;
mod storage;
mod voices;

use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::ExitCode;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::EnvFilter;

fn resolve_log_dir(appdata: Option<&OsStr>, local_appdata: Option<&OsStr>) -> PathBuf {
    config::resolve_app_dir(appdata, local_appdata).join("logs")
}

fn init_logging() -> Result<(WorkerGuard, PathBuf), String> {
    let log_dir = resolve_log_dir(
        std::env::var_os("APPDATA").as_deref(),
        std::env::var_os("LOCALAPPDATA").as_deref(),
    );
    std::fs::create_dir_all(&log_dir).map_err(|err| {
        format!(
            "Failed to create log directory {}: {err}",
            log_dir.display()
        )
    })?;

    let file_appender = RollingFileAppender::new(Rotation::DAILY, &log_dir, "speakit.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(non_blocking)
        .with_ansi(false)
        .init();

    Ok((guard, log_dir))
}

fn main() -> ExitCode {
    let (_guard, log_dir) = match init_logging() {
        Ok(res) => res,
        Err(err) => {
            eprintln!("SpeakIt logging init failed: {err}");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(log_dir = %log_dir.display(), "Starting SpeakIt");

    if let Err(err) = app::run() {
        tracing::error!(error = %err, "SpeakIt exited with error");
        return ExitCode::FAILURE;
    }

    tracing::info!("SpeakIt stopped cleanly");
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::resolve_log_dir;
    use std::ffi::OsStr;
    use std::path::PathBuf;

    #[test]
    fn resolve_log_dir_prefers_appdata() {
        let dir = resolve_log_dir(
            Some(OsStr::new("C:\\Users\\Test\\AppData\\Roaming")),
            Some(OsStr::new("C:\\Users\\Test\\AppData\\Local")),
        );
        assert_eq!(
            dir,
            PathBuf::from("C:\\Users\\Test\\AppData\\Roaming")
                .join("SpeakIt")
                .join("logs")
        );
    }

    #[test]
    fn resolve_log_dir_falls_back_to_local_appdata() {
        let dir = resolve_log_dir(None, Some(OsStr::new("C:\\Users\\Test\\AppData\\Local")));
        assert_eq!(
            dir,
            PathBuf::from("C:\\Users\\Test\\AppData\\Local")
                .join("SpeakIt")
                .join("logs")
        );
    }
}
