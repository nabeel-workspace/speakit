use crate::platform::{
    capture_selection_with, copy_text_with, insert_text_with, sleep_fn_default, ClipboardBackend,
    ClipboardError, CursorSpot, InsertError, KeySimulator, MonitorArea, SelectionError,
    SelectionOutcome, SelectionReader, TextInserter, AUTOSTART_FLAG,
};
use arboard::{Clipboard, Error as ArboardError};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const MODIFIER_POLL_INTERVAL: Duration = Duration::from_millis(10);
const SW_SHOWNORMAL: i32 = 1;
const MONITOR_DEFAULTTOPRIMARY: u32 = 1;
const MONITOR_DEFAULTTONEAREST: u32 = 2;
const MDT_EFFECTIVE_DPI: i32 = 0;
const BASE_DPI: f64 = 96.0;

const VK_SHIFT: i32 = 0x10;
const VK_CONTROL: i32 = 0x11;
const VK_MENU: i32 = 0x12;
const VK_LWIN: i32 = 0x5B;
const VK_RWIN: i32 = 0x5C;

#[repr(C)]
#[derive(Clone, Copy)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfo {
    cb_size: u32,
    rc_monitor: Rect,
    rc_work: Rect,
    dw_flags: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetAsyncKeyState(vkey: i32) -> i16;
    fn GetForegroundWindow() -> *mut std::ffi::c_void;
    #[cfg(test)]
    fn SetForegroundWindow(hwnd: *mut std::ffi::c_void) -> i32;
    #[cfg(test)]
    fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
    #[cfg(test)]
    fn GetWindowRect(hwnd: *mut std::ffi::c_void, rect: *mut Rect) -> i32;
    #[cfg(test)]
    fn SetCursorPos(x: i32, y: i32) -> i32;
    #[cfg(test)]
    fn mouse_event(flags: u32, dx: u32, dy: u32, data: u32, extra: usize);
    fn MonitorFromWindow(hwnd: *mut std::ffi::c_void, flags: u32) -> *mut std::ffi::c_void;
    fn MonitorFromPoint(pt: Point, flags: u32) -> *mut std::ffi::c_void;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn GetMonitorInfoW(monitor: *mut std::ffi::c_void, info: *mut MonitorInfo) -> i32;
}

#[link(name = "shcore")]
unsafe extern "system" {
    fn GetDpiForMonitor(
        monitor: *mut std::ffi::c_void,
        dpi_type: i32,
        dpi_x: *mut u32,
        dpi_y: *mut u32,
    ) -> i32;
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn ShellExecuteW(
        hwnd: *mut std::ffi::c_void,
        operation: *const u16,
        file: *const u16,
        parameters: *const u16,
        directory: *const u16,
        show_cmd: i32,
    ) -> isize;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegOpenKeyExW(
        hkey: *mut std::ffi::c_void,
        sub_key: *const u16,
        options: u32,
        sam: u32,
        result: *mut *mut std::ffi::c_void,
    ) -> i32;
    fn RegSetValueExW(
        hkey: *mut std::ffi::c_void,
        value_name: *const u16,
        reserved: u32,
        value_type: u32,
        data: *const u8,
        data_len: u32,
    ) -> i32;
    fn RegDeleteValueW(hkey: *mut std::ffi::c_void, value_name: *const u16) -> i32;
    fn RegCloseKey(hkey: *mut std::ffi::c_void) -> i32;
}

const HKEY_CURRENT_USER: *mut std::ffi::c_void = 0x8000_0001u32 as usize as *mut std::ffi::c_void;
const KEY_SET_VALUE: u32 = 0x0002;
const REG_SZ: u32 = 1;
const ERROR_SUCCESS: i32 = 0;
const ERROR_FILE_NOT_FOUND: i32 = 2;
const AUTOSTART_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const AUTOSTART_VALUE_NAME: &str = "SpeakIt";

/// Open an `https` link in the user's default browser.
///
/// Only `https` links are accepted; the caller also checks that the link comes
/// from the voice catalog.
pub fn open_url(url: &str) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https links can be opened.".to_string());
    }

    let operation = wide("open");
    let target = wide(url);
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };

    if result <= 32 {
        Err(format!("Could not open the link (code {result})."))
    } else {
        Ok(())
    }
}

fn wide(value: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Work area and effective DPI scale of the monitor holding the foreground window.
pub fn active_monitor_area() -> Option<MonitorArea> {
    unsafe {
        let foreground = GetForegroundWindow();
        let mut monitor = if foreground.is_null() {
            std::ptr::null_mut()
        } else {
            MonitorFromWindow(foreground, MONITOR_DEFAULTTONEAREST)
        };

        if monitor.is_null() {
            let mut cursor = Point { x: 0, y: 0 };
            if GetCursorPos(&mut cursor) != 0 {
                monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            }
        }

        if monitor.is_null() {
            monitor = MonitorFromPoint(Point { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        }

        if monitor.is_null() {
            return None;
        }

        monitor_area_from_handle(monitor)
    }
}

unsafe fn monitor_area_from_handle(monitor: *mut std::ffi::c_void) -> Option<MonitorArea> {
    if monitor.is_null() {
        return None;
    }
    let empty = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut info = MonitorInfo {
        cb_size: std::mem::size_of::<MonitorInfo>() as u32,
        rc_monitor: empty,
        rc_work: Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        dw_flags: 0,
    };
    if GetMonitorInfoW(monitor, &mut info) == 0 {
        return None;
    }

    let width = (info.rc_work.right - info.rc_work.left).max(0) as u32;
    let height = (info.rc_work.bottom - info.rc_work.top).max(0) as u32;
    if width == 0 || height == 0 {
        return None;
    }

    let mut dpi_x = 0u32;
    let mut dpi_y = 0u32;
    let scale_factor =
        if GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) == 0 && dpi_x > 0 {
            f64::from(dpi_x) / BASE_DPI
        } else {
            1.0
        };

    Some(MonitorArea {
        left: info.rc_work.left,
        top: info.rc_work.top,
        width,
        height,
        scale_factor,
    })
}

/// Cursor position and the work area of the monitor the cursor is on.
pub fn cursor_spot() -> Option<CursorSpot> {
    unsafe {
        let mut point = Point { x: 0, y: 0 };
        if GetCursorPos(&mut point) == 0 {
            return None;
        }
        let monitor = MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST);
        let area = monitor_area_from_handle(monitor)?;
        Some(CursorSpot {
            x: point.x,
            y: point.y,
            monitor: area,
        })
    }
}

/// Add or remove the current version of SpeakIt from the per-user Run key.
pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), String> {
    let subkey = wide(AUTOSTART_SUBKEY);
    let value_name = wide(AUTOSTART_VALUE_NAME);
    let mut key: *mut std::ffi::c_void = std::ptr::null_mut();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            0,
            KEY_SET_VALUE,
            &mut key,
        )
    };
    if opened != ERROR_SUCCESS {
        return Err(format!(
            "Could not open the Windows startup registry key (code {opened})."
        ));
    }

    let result = if enabled {
        let command = format!("\"{}\" {AUTOSTART_FLAG}", exe_path.display());
        let data = wide(&command);
        let bytes = (data.len() * std::mem::size_of::<u16>()) as u32;
        unsafe {
            RegSetValueExW(
                key,
                value_name.as_ptr(),
                0,
                REG_SZ,
                data.as_ptr() as *const u8,
                bytes,
            )
        }
    } else {
        let deleted = unsafe { RegDeleteValueW(key, value_name.as_ptr()) };
        if deleted == ERROR_FILE_NOT_FOUND {
            ERROR_SUCCESS
        } else {
            deleted
        }
    };
    unsafe {
        RegCloseKey(key);
    }

    if result == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(format!(
            "Could not update the Windows startup entry (code {result})."
        ))
    }
}

/// Hide the console window when spawning background helper processes on Windows.
pub fn configure_hidden_process(cmd: &mut Command) {
    cmd.creation_flags(CREATE_NO_WINDOW);
}

/// Focus a visible window by title for the live insertion test by clicking its
/// centre, then report whether it became the foreground window.
#[cfg(test)]
pub(crate) fn focus_test_window(title: &str) -> bool {
    let target = wide(title);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), target.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut rect) == 0 {
            return false;
        }
        SetCursorPos((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
        std::thread::sleep(Duration::from_millis(100));
        mouse_event(0x0002, 0, 0, 0, 0); // left button down
        std::thread::sleep(Duration::from_millis(40));
        mouse_event(0x0004, 0, 0, 0, 0); // left button up
        SetForegroundWindow(hwnd);
        let started = Instant::now();
        while started.elapsed() < Duration::from_millis(800) {
            if GetForegroundWindow() == hwnd {
                // Let the target app process the click and focus its control.
                std::thread::sleep(Duration::from_millis(250));
                return GetForegroundWindow() == hwnd;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        false
    }
}

/// Case-insensitive key for comparing Windows paths.
pub fn path_key(path: &Path) -> String {
    path.to_string_lossy().to_ascii_lowercase()
}

/// Strip the Windows extended-length `\\?\` prefix so Python and ONNX
/// Runtime receive standard paths.
pub fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(stripped) = text.strip_prefix(r"\\?\") {
        PathBuf::from(stripped)
    } else {
        path
    }
}

/// Find a bundled Python executable using the Windows virtualenv layout.
pub fn find_bundled_python(base: &Path) -> Option<PathBuf> {
    for rel in ["python-venv/Scripts/python.exe", "venv/Scripts/python.exe"] {
        let candidate = strip_windows_verbatim(base.join(rel));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn any_modifier_pressed() -> bool {
    let keys = [VK_CONTROL, VK_MENU, VK_SHIFT, VK_LWIN, VK_RWIN];
    keys.iter().any(|&vk| {
        // High-order bit indicates the key is currently held down.
        let state = unsafe { GetAsyncKeyState(vk) };
        (state as u16 & 0x8000) != 0
    })
}

struct ArboardClipboard {
    inner: Clipboard,
}

impl ArboardClipboard {
    fn new() -> Result<Self, ClipboardError> {
        let inner = Clipboard::new()
            .map_err(|err| ClipboardError::Other(format!("Failed to open clipboard: {err}")))?;
        Ok(Self { inner })
    }
}

fn map_arboard_error(err: ArboardError) -> ClipboardError {
    match err {
        ArboardError::ClipboardOccupied => ClipboardError::Busy(err.to_string()),
        other => ClipboardError::Other(other.to_string()),
    }
}

fn clipboard_error_message(err: ClipboardError) -> String {
    match err {
        ClipboardError::Busy(message) | ClipboardError::Other(message) => message,
    }
}

impl ClipboardBackend for ArboardClipboard {
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
        match self.inner.get().text() {
            Ok(text) => Ok(Some(text)),
            Err(ArboardError::ContentNotAvailable) => Ok(None),
            Err(err) => Err(map_arboard_error(err)),
        }
    }

    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.inner.set().text(text).map_err(map_arboard_error)
    }
}

struct EnigoKeySimulator {
    enigo: Enigo,
}

impl EnigoKeySimulator {
    fn new() -> Result<Self, String> {
        let enigo = Enigo::new(&Settings::default())
            .map_err(|err| format!("Failed to init input simulator: {err}"))?;
        Ok(Self { enigo })
    }

    fn send_ctrl_key(&mut self, key: Key, label: &str) -> Result<(), String> {
        self.enigo
            .key(Key::Control, Press)
            .map_err(|err| format!("Failed pressing Control: {err}"))?;
        let click_res = self.enigo.key(key, Click);
        let rel_res = self.enigo.key(Key::Control, Release);
        click_res.map_err(|err| format!("Failed clicking {label}: {err}"))?;
        rel_res.map_err(|err| format!("Failed releasing Control: {err}"))?;
        Ok(())
    }
}

impl KeySimulator for EnigoKeySimulator {
    fn wait_modifiers_released(&mut self, max_wait: Duration) {
        let start = Instant::now();
        while any_modifier_pressed() && start.elapsed() < max_wait {
            std::thread::sleep(MODIFIER_POLL_INTERVAL);
        }
    }

    fn send_copy(&mut self) -> Result<(), String> {
        self.send_ctrl_key(Key::C, "C")
    }

    fn send_paste(&mut self) -> Result<(), String> {
        self.send_ctrl_key(Key::V, "V")
    }
}

/// Windows implementation of `SelectionReader` using `arboard` and `enigo`.
pub struct WindowsSelectionReader {
    clipboard: ArboardClipboard,
    keys: EnigoKeySimulator,
}

impl WindowsSelectionReader {
    /// Construct a new Windows selection reader.
    pub fn new() -> Result<Self, SelectionError> {
        Ok(Self {
            clipboard: ArboardClipboard::new()
                .map_err(|err| SelectionError::Other(clipboard_error_message(err)))?,
            keys: EnigoKeySimulator::new().map_err(SelectionError::Other)?,
        })
    }
}

impl SelectionReader for WindowsSelectionReader {
    fn read_selection(&mut self) -> Result<SelectionOutcome, SelectionError> {
        capture_selection_with(&mut self.clipboard, &mut self.keys, sleep_fn_default)
    }
}

/// Windows implementation of `TextInserter` using `arboard` and `enigo`.
pub struct WindowsTextInserter {
    clipboard: ArboardClipboard,
    keys: EnigoKeySimulator,
}

impl WindowsTextInserter {
    /// Construct a new Windows text inserter.
    pub fn new() -> Result<Self, InsertError> {
        let clipboard = ArboardClipboard::new().map_err(|err| match err {
            ClipboardError::Busy(_) => InsertError::ClipboardBusy,
            ClipboardError::Other(message) => InsertError::InsertFailed(message),
        })?;
        let keys = EnigoKeySimulator::new().map_err(InsertError::InsertFailed)?;
        Ok(Self { clipboard, keys })
    }
}

impl TextInserter for WindowsTextInserter {
    fn insert_text(&mut self, text: &str) -> Result<(), InsertError> {
        insert_text_with(&mut self.clipboard, &mut self.keys, text, sleep_fn_default)
    }

    fn copy_text(&mut self, text: &str) -> Result<(), InsertError> {
        copy_text_with(&mut self.clipboard, text, sleep_fn_default)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_windows_verbatim_removes_unc_prefix() {
        let path = PathBuf::from(r"\\?\C:\Program Files\SpeakIt\voices");
        assert_eq!(
            strip_windows_verbatim(path),
            PathBuf::from(r"C:\Program Files\SpeakIt\voices")
        );
        let plain = PathBuf::from(r"C:\Program Files\SpeakIt\voices");
        assert_eq!(strip_windows_verbatim(plain.clone()), plain);
    }
}
