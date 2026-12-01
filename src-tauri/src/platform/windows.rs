use std::os::windows::process::CommandExt;
use std::process::Command;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Hide the console window when spawning background helper processes on Windows.
pub fn configure_hidden_process(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}
