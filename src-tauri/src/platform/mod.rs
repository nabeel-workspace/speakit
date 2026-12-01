#[cfg(target_os = "windows")]
mod windows;

use std::process::Command;

/// Configure a child process command for background execution without a console window.
pub fn configure_hidden_process(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    windows::configure_hidden_process(cmd);
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}
