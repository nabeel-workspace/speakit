#[cfg(target_os = "windows")]
mod windows;

use crate::sentences::has_speakable_content;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Command-line flag used when Windows starts SpeakIt at sign-in.
pub const AUTOSTART_FLAG: &str = "--autostart";

const MAX_CLIPBOARD_RETRIES: usize = 3;
const CLIPBOARD_RETRY_GAP: Duration = Duration::from_millis(50);
const MODIFIER_RELEASE_TIMEOUT: Duration = Duration::from_millis(300);
const CLIPBOARD_POLL_INTERVAL: Duration = Duration::from_millis(20);
const CLIPBOARD_POLL_TIMEOUT: Duration = Duration::from_millis(500);
/// Time the foreground app gets to consume the transcript before the original
/// clipboard text is put back.
pub const PASTE_SETTLE: Duration = Duration::from_millis(200);

/// Physical work area and DPI scale of a monitor.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorArea {
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
}

/// Cursor position in physical screen coordinates plus its monitor work area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorSpot {
    pub x: i32,
    pub y: i32,
    pub monitor: MonitorArea,
}

/// Work area and scale of the monitor holding the foreground window.
///
/// Falls back to the cursor monitor and then the primary monitor if there is
/// no foreground window.
pub fn active_monitor_area() -> Option<MonitorArea> {
    #[cfg(target_os = "windows")]
    {
        windows::active_monitor_area()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// Current cursor position and the work area of the monitor it is on.
pub fn cursor_spot() -> Option<CursorSpot> {
    #[cfg(target_os = "windows")]
    {
        windows::cursor_spot()
    }
    #[cfg(not(target_os = "windows"))]
    {
        None
    }
}

/// True when this process was launched by the Windows startup entry.
pub fn launched_by_autostart() -> bool {
    std::env::args().any(|arg| arg == AUTOSTART_FLAG)
}

/// Add or remove the per-user Windows startup entry for the current executable.
pub fn set_autostart(enabled: bool, exe_path: &Path) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows::set_autostart(enabled, exe_path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (enabled, exe_path);
        Err("Starting with Windows is only supported on Windows in v1".to_string())
    }
}

/// Configure a child process command for background execution without a console window.
pub fn configure_hidden_process(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    windows::configure_hidden_process(cmd);
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

/// Open an `https` link in the default browser.
pub fn open_url(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        windows::open_url(url)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
        Err("Opening links is only supported on Windows in v1".to_string())
    }
}

/// Normalize a path for case-insensitive comparison on Windows.
pub fn path_key(path: &Path) -> String {
    #[cfg(target_os = "windows")]
    {
        windows::path_key(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        path.to_string_lossy().into_owned()
    }
}

/// Compare two paths using the platform's normalized key.
pub fn same_path(left: &Path, right: &Path) -> bool {
    path_key(left) == path_key(right)
}

/// Strip the Windows extended-length `\\?\` prefix from a path.
pub fn strip_windows_verbatim(path: PathBuf) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        windows::strip_windows_verbatim(path)
    }
    #[cfg(not(target_os = "windows"))]
    {
        path
    }
}

/// Find a bundled Python executable under a base directory.
pub fn find_bundled_python(base: &Path) -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    {
        windows::find_bundled_python(base)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = base;
        None
    }
}

/// Errors returned by a `ClipboardBackend`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardError {
    /// Clipboard is locked or held open by another program.
    Busy(String),
    /// Any non-busy clipboard failure.
    Other(String),
}

/// Abstract clipboard interface so selection capture can be tested with a fake clipboard.
pub trait ClipboardBackend {
    /// Read plain text from the clipboard. `Ok(None)` means empty or non-text content.
    fn get_text(&mut self) -> Result<Option<String>, ClipboardError>;

    /// Write plain text to the clipboard.
    fn set_text(&mut self, text: &str) -> Result<(), ClipboardError>;
}

/// Abstract keyboard simulation interface for Flow 1 steps 4 and 7 and
/// dictation insertion.
pub trait KeySimulator {
    /// Wait until hotkey modifier keys are released, up to `max_wait`.
    fn wait_modifiers_released(&mut self, max_wait: Duration);

    /// Simulate `Ctrl+C` in the active foreground window.
    fn send_copy(&mut self) -> Result<(), String>;

    /// Simulate `Ctrl+V` in the active foreground window.
    fn send_paste(&mut self) -> Result<(), String>;
}

/// Failure modes while inserting dictated text at the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertError {
    ClipboardBusy,
    InsertFailed(String),
}

/// Platform-agnostic interface for pasting dictation text at the cursor or
/// putting it on the clipboard.
pub trait TextInserter {
    fn insert_text(&mut self, text: &str) -> Result<(), InsertError>;
    fn copy_text(&mut self, text: &str) -> Result<(), InsertError>;
}

/// Create the platform `TextInserter` implementation.
pub fn create_text_inserter() -> Result<Box<dyn TextInserter>, InsertError> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::WindowsTextInserter::new()?))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(InsertError::InsertFailed(
            "Text insertion is only supported on Windows in v1".to_string(),
        ))
    }
}

/// Result of reading the current text selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionOutcome {
    Text(String),
    NoneSelected,
}

/// Failure modes while reading the current selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SelectionError {
    ClipboardBusy,
    Other(String),
}

/// Platform-agnostic interface for capturing selected text.
pub trait SelectionReader {
    fn read_selection(&mut self) -> Result<SelectionOutcome, SelectionError>;
}

/// Create the platform `SelectionReader` implementation.
pub fn create_selection_reader() -> Result<Box<dyn SelectionReader>, SelectionError> {
    #[cfg(target_os = "windows")]
    {
        Ok(Box::new(windows::WindowsSelectionReader::new()?))
    }
    #[cfg(not(target_os = "windows"))]
    {
        Err(SelectionError::Other(
            "Selection reading is only supported on Windows in v1".to_string(),
        ))
    }
}

fn sleep_fn_default(duration: Duration) {
    std::thread::sleep(duration);
}

fn retry_clipboard_op<T, F, S>(mut op: F, sleep: &mut S) -> Result<T, ClipboardError>
where
    F: FnMut() -> Result<T, ClipboardError>,
    S: FnMut(Duration),
{
    let mut attempt = 0usize;
    loop {
        match op() {
            Ok(val) => return Ok(val),
            Err(ClipboardError::Busy(_)) if attempt < MAX_CLIPBOARD_RETRIES => {
                attempt += 1;
                tracing::debug!(attempt, "Clipboard busy, retrying");
                sleep(CLIPBOARD_RETRY_GAP);
            }
            Err(err) => return Err(err),
        }
    }
}

fn unique_marker() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("__SPEAKIT_MARKER_{nanos}__")
}

/// Execute Flow 1 steps 4-9 against any `ClipboardBackend` and `KeySimulator`.
pub fn capture_selection_with<C, K, S>(
    clipboard: &mut C,
    keys: &mut K,
    mut sleep: S,
) -> Result<SelectionOutcome, SelectionError>
where
    C: ClipboardBackend,
    K: KeySimulator,
    S: FnMut(Duration),
{
    keys.wait_modifiers_released(MODIFIER_RELEASE_TIMEOUT);

    let saved_clipboard = match retry_clipboard_op(|| clipboard.get_text(), &mut sleep) {
        Ok(maybe_text) => {
            if maybe_text.is_none() {
                tracing::warn!("Clipboard is empty or holds non-text data; v1 restores text only");
            }
            maybe_text
        }
        Err(ClipboardError::Busy(err)) => {
            tracing::error!(error = %err, "Clipboard busy while reading initial contents");
            return Err(SelectionError::ClipboardBusy);
        }
        Err(ClipboardError::Other(err)) => {
            return Err(SelectionError::Other(err));
        }
    };

    let marker = unique_marker();
    if let Err(err) = retry_clipboard_op(|| clipboard.set_text(&marker), &mut sleep) {
        return Err(match err {
            ClipboardError::Busy(msg) => {
                tracing::error!(error = %msg, "Clipboard busy while writing marker");
                SelectionError::ClipboardBusy
            }
            ClipboardError::Other(msg) => SelectionError::Other(msg),
        });
    }

    let copy_res = keys.send_copy();
    let capture_res = if let Err(err) = copy_res {
        Err(SelectionError::Other(err))
    } else {
        poll_for_selection(clipboard, &marker, &mut sleep)
    };

    // Always restore original clipboard text before returning.
    let restore_text = saved_clipboard.as_deref().unwrap_or("");
    if let Err(err) = retry_clipboard_op(|| clipboard.set_text(restore_text), &mut sleep) {
        tracing::error!(?err, "Failed to restore clipboard after selection capture");
        if capture_res.is_ok() && matches!(err, ClipboardError::Busy(_)) {
            return Err(SelectionError::ClipboardBusy);
        }
    }

    capture_res
}

/// Paste `text` at the active cursor: save the clipboard text, write the
/// transcript, send `Ctrl+V`, let the target app consume it, then restore the
/// clipboard. Empty text never touches the clipboard or the target app.
///
/// Restore runs even when the paste fails. Text-only v1: non-text clipboard
/// content is replaced by empty text on restore.
pub fn insert_text_with<C, K, S>(
    clipboard: &mut C,
    keys: &mut K,
    text: &str,
    mut sleep: S,
) -> Result<(), InsertError>
where
    C: ClipboardBackend,
    K: KeySimulator,
    S: FnMut(Duration),
{
    if text.is_empty() {
        return Ok(());
    }

    keys.wait_modifiers_released(MODIFIER_RELEASE_TIMEOUT);

    let saved_clipboard = match retry_clipboard_op(|| clipboard.get_text(), &mut sleep) {
        Ok(maybe_text) => {
            if maybe_text.is_none() {
                tracing::warn!("Clipboard is empty or holds non-text data; v1 restores text only");
            }
            maybe_text
        }
        Err(ClipboardError::Busy(err)) => {
            tracing::error!(error = %err, "Clipboard busy while saving contents for dictation");
            return Err(InsertError::ClipboardBusy);
        }
        Err(ClipboardError::Other(err)) => {
            return Err(InsertError::InsertFailed(err));
        }
    };

    if let Err(err) = retry_clipboard_op(|| clipboard.set_text(text), &mut sleep) {
        return Err(match err {
            ClipboardError::Busy(msg) => {
                tracing::error!(error = %msg, "Clipboard busy while writing the transcript");
                InsertError::ClipboardBusy
            }
            ClipboardError::Other(msg) => InsertError::InsertFailed(msg),
        });
    }

    let paste_result = keys.send_paste();
    if paste_result.is_ok() {
        sleep(PASTE_SETTLE);
    }

    // Always restore the saved clipboard text, even when the paste failed.
    let restore_text = saved_clipboard.as_deref().unwrap_or("");
    if let Err(err) = retry_clipboard_op(|| clipboard.set_text(restore_text), &mut sleep) {
        tracing::error!(?err, "Failed to restore clipboard after dictation insert");
    }

    paste_result.map_err(InsertError::InsertFailed)
}

/// Put `text` on the clipboard without pasting or restoring anything.
///
/// Used by the clipboard-only dictation output. Empty text is a no-op.
pub fn copy_text_with<C, S>(clipboard: &mut C, text: &str, mut sleep: S) -> Result<(), InsertError>
where
    C: ClipboardBackend,
    S: FnMut(Duration),
{
    if text.is_empty() {
        return Ok(());
    }
    retry_clipboard_op(|| clipboard.set_text(text), &mut sleep).map_err(|err| match err {
        ClipboardError::Busy(_) => InsertError::ClipboardBusy,
        ClipboardError::Other(message) => InsertError::InsertFailed(message),
    })
}

fn poll_for_selection<C, S>(
    clipboard: &mut C,
    marker: &str,
    sleep: &mut S,
) -> Result<SelectionOutcome, SelectionError>
where
    C: ClipboardBackend,
    S: FnMut(Duration),
{
    let mut elapsed = Duration::ZERO;
    let poll_start = Instant::now();

    loop {
        match retry_clipboard_op(|| clipboard.get_text(), sleep) {
            Ok(Some(text)) if text != marker => {
                if has_speakable_content(&text) {
                    return Ok(SelectionOutcome::Text(text));
                }
                return Ok(SelectionOutcome::NoneSelected);
            }
            Ok(_) => {}
            Err(ClipboardError::Busy(err)) => {
                tracing::error!(error = %err, "Clipboard busy while polling selection");
                return Err(SelectionError::ClipboardBusy);
            }
            Err(ClipboardError::Other(err)) => {
                return Err(SelectionError::Other(err));
            }
        }

        if elapsed >= CLIPBOARD_POLL_TIMEOUT || poll_start.elapsed() >= CLIPBOARD_POLL_TIMEOUT {
            return Ok(SelectionOutcome::NoneSelected);
        }

        sleep(CLIPBOARD_POLL_INTERVAL);
        elapsed += CLIPBOARD_POLL_INTERVAL;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::rc::Rc;

    struct FakeClipboardState {
        current: Option<String>,
        get_failures: VecDeque<ClipboardError>,
        set_failures: VecDeque<ClipboardError>,
        set_history: Vec<String>,
    }

    #[derive(Clone)]
    struct FakeClipboard {
        inner: Rc<RefCell<FakeClipboardState>>,
    }

    impl FakeClipboard {
        fn new(initial: Option<&str>) -> Self {
            Self {
                inner: Rc::new(RefCell::new(FakeClipboardState {
                    current: initial.map(str::to_string),
                    get_failures: VecDeque::new(),
                    set_failures: VecDeque::new(),
                    set_history: Vec::new(),
                })),
            }
        }
    }

    impl ClipboardBackend for FakeClipboard {
        fn get_text(&mut self) -> Result<Option<String>, ClipboardError> {
            let mut state = self.inner.borrow_mut();
            if let Some(err) = state.get_failures.pop_front() {
                return Err(err);
            }
            Ok(state.current.clone())
        }

        fn set_text(&mut self, text: &str) -> Result<(), ClipboardError> {
            let mut state = self.inner.borrow_mut();
            if let Some(err) = state.set_failures.pop_front() {
                return Err(err);
            }
            state.current = Some(text.to_string());
            state.set_history.push(text.to_string());
            Ok(())
        }
    }

    struct FakeKeys {
        clipboard: FakeClipboard,
        copy_writes: Option<String>,
        paste_failure: Option<String>,
        waited_for_release: bool,
        pasted: bool,
    }

    impl FakeKeys {
        fn new(clipboard: FakeClipboard, copy_writes: Option<&str>) -> Self {
            Self {
                clipboard,
                copy_writes: copy_writes.map(str::to_string),
                paste_failure: None,
                waited_for_release: false,
                pasted: false,
            }
        }

        fn failing_paste(clipboard: FakeClipboard, message: &str) -> Self {
            Self {
                clipboard,
                copy_writes: None,
                paste_failure: Some(message.to_string()),
                waited_for_release: false,
                pasted: false,
            }
        }
    }

    impl KeySimulator for FakeKeys {
        fn wait_modifiers_released(&mut self, _max_wait: Duration) {
            self.waited_for_release = true;
        }

        fn send_copy(&mut self) -> Result<(), String> {
            if let Some(selected) = self.copy_writes.clone() {
                self.clipboard.inner.borrow_mut().current = Some(selected);
            }
            Ok(())
        }

        fn send_paste(&mut self) -> Result<(), String> {
            if let Some(message) = self.paste_failure.clone() {
                return Err(message);
            }
            self.pasted = true;
            Ok(())
        }
    }

    #[test]
    fn restore_on_success() {
        let mut cb = FakeClipboard::new(Some("original clipboard text"));
        let mut keys = FakeKeys::new(cb.clone(), Some("Hello from Chrome."));
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(
            res,
            Ok(SelectionOutcome::Text("Hello from Chrome.".to_string()))
        );
        assert!(keys.waited_for_release);
        let state = cb.inner.borrow();
        assert_eq!(state.current.as_deref(), Some("original clipboard text"));
        assert_eq!(state.set_history.len(), 2);
    }

    #[test]
    fn restore_on_timeout_when_nothing_selected() {
        let mut cb = FakeClipboard::new(Some("keep me safe"));
        let mut keys = FakeKeys::new(cb.clone(), None);
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(res, Ok(SelectionOutcome::NoneSelected));
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me safe"));
    }

    #[test]
    fn symbols_only_selection_returns_none_selected_and_restores() {
        let mut cb = FakeClipboard::new(Some("saved"));
        let mut keys = FakeKeys::new(cb.clone(), Some("   --- !!!   "));
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(res, Ok(SelectionOutcome::NoneSelected));
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("saved"));
    }

    #[test]
    fn retries_up_to_three_times_on_busy_then_succeeds() {
        let mut cb = FakeClipboard::new(Some("saved"));
        {
            let mut state = cb.inner.borrow_mut();
            state
                .get_failures
                .push_back(ClipboardError::Busy("locked 1".to_string()));
            state
                .get_failures
                .push_back(ClipboardError::Busy("locked 2".to_string()));
            state
                .get_failures
                .push_back(ClipboardError::Busy("locked 3".to_string()));
        }

        let mut keys = FakeKeys::new(cb.clone(), Some("Recovered selection."));
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(
            res,
            Ok(SelectionOutcome::Text("Recovered selection.".to_string()))
        );
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("saved"));
    }

    #[test]
    fn fails_with_clipboard_busy_after_more_than_three_busy_errors() {
        let mut cb = FakeClipboard::new(Some("saved"));
        {
            let mut state = cb.inner.borrow_mut();
            for i in 0..4 {
                state
                    .get_failures
                    .push_back(ClipboardError::Busy(format!("locked {i}")));
            }
        }

        let mut keys = FakeKeys::new(cb.clone(), Some("Never reached"));
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(res, Err(SelectionError::ClipboardBusy));
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("saved"));
    }

    #[test]
    fn non_text_original_clipboard_clears_marker_on_restore() {
        let mut cb = FakeClipboard::new(None);
        let mut keys = FakeKeys::new(cb.clone(), Some("Copied text"));
        let res = capture_selection_with(&mut cb, &mut keys, |_| {});
        assert_eq!(res, Ok(SelectionOutcome::Text("Copied text".to_string())));
        assert_eq!(cb.inner.borrow().current.as_deref(), Some(""));
    }

    #[test]
    fn insert_pastes_and_restores_the_clipboard() {
        let mut cb = FakeClipboard::new(Some("original clipboard"));
        let mut keys = FakeKeys::new(cb.clone(), None);
        let mut slept = Vec::new();

        let res = insert_text_with(&mut cb, &mut keys, "Hello dictated world.", |delay| {
            slept.push(delay)
        });

        assert_eq!(res, Ok(()));
        assert!(keys.waited_for_release);
        assert!(keys.pasted);
        assert_eq!(
            cb.inner.borrow().set_history,
            vec!["Hello dictated world.", "original clipboard"]
        );
        assert_eq!(
            cb.inner.borrow().current.as_deref(),
            Some("original clipboard")
        );
        assert!(slept.contains(&PASTE_SETTLE));
    }

    #[test]
    fn insert_restores_the_clipboard_when_paste_fails() {
        let mut cb = FakeClipboard::new(Some("keep me"));
        let mut keys = FakeKeys::failing_paste(cb.clone(), "paste was blocked");

        let res = insert_text_with(&mut cb, &mut keys, "Hello.", |_| {});

        assert_eq!(
            res,
            Err(InsertError::InsertFailed("paste was blocked".to_string()))
        );
        assert_eq!(cb.inner.borrow().set_history, vec!["Hello.", "keep me"]);
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));
    }

    #[test]
    fn busy_clipboard_does_not_paste_the_transcript() {
        let mut cb = FakeClipboard::new(Some("keep me"));
        {
            let mut state = cb.inner.borrow_mut();
            for i in 0..4 {
                state
                    .get_failures
                    .push_back(ClipboardError::Busy(format!("locked {i}")));
            }
        }
        let mut keys = FakeKeys::new(cb.clone(), None);

        let res = insert_text_with(&mut cb, &mut keys, "Hello.", |_| {});

        assert_eq!(res, Err(InsertError::ClipboardBusy));
        assert!(!keys.pasted);
        assert!(cb.inner.borrow().set_history.is_empty());
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));
    }

    #[test]
    fn busy_clipboard_while_writing_leaves_the_clipboard_untouched() {
        let mut cb = FakeClipboard::new(Some("keep me"));
        {
            let mut state = cb.inner.borrow_mut();
            for i in 0..4 {
                state
                    .set_failures
                    .push_back(ClipboardError::Busy(format!("locked {i}")));
            }
        }
        let mut keys = FakeKeys::new(cb.clone(), None);

        let res = insert_text_with(&mut cb, &mut keys, "Hello.", |_| {});

        assert_eq!(res, Err(InsertError::ClipboardBusy));
        assert!(!keys.pasted);
        assert!(cb.inner.borrow().set_history.is_empty());
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));
    }

    #[test]
    fn insert_restores_non_text_clipboard_as_empty_text() {
        let mut cb = FakeClipboard::new(None);
        let mut keys = FakeKeys::new(cb.clone(), None);

        let res = insert_text_with(&mut cb, &mut keys, "Dictated text", |_| {});

        assert_eq!(res, Ok(()));
        assert_eq!(cb.inner.borrow().set_history, vec!["Dictated text", ""]);
        assert_eq!(cb.inner.borrow().current.as_deref(), Some(""));
    }

    #[test]
    fn empty_insert_never_touches_the_clipboard_or_keys() {
        let mut cb = FakeClipboard::new(Some("keep me"));
        let mut keys = FakeKeys::new(cb.clone(), None);

        let res = insert_text_with(&mut cb, &mut keys, "", |_| {});

        assert_eq!(res, Ok(()));
        assert!(!keys.waited_for_release);
        assert!(!keys.pasted);
        assert!(cb.inner.borrow().set_history.is_empty());
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));
    }

    #[test]
    fn copy_text_leaves_the_transcript_on_the_clipboard_without_restoring() {
        let mut cb = FakeClipboard::new(Some("old clipboard"));
        let mut slept = Vec::new();

        let res = copy_text_with(&mut cb, "Dictated words.", |delay| slept.push(delay));

        assert_eq!(res, Ok(()));
        assert!(slept.is_empty());
        assert_eq!(
            cb.inner.borrow().set_history,
            vec!["Dictated words.".to_string()]
        );
        assert_eq!(
            cb.inner.borrow().current.as_deref(),
            Some("Dictated words.")
        );
    }

    #[test]
    fn copy_text_retries_when_the_clipboard_is_busy_then_succeeds() {
        let mut cb = FakeClipboard::new(Some("old clipboard"));
        {
            let mut state = cb.inner.borrow_mut();
            for i in 0..2 {
                state
                    .set_failures
                    .push_back(ClipboardError::Busy(format!("locked {i}")));
            }
        }
        let mut slept = Vec::new();

        let res = copy_text_with(&mut cb, "Copied.", |delay| slept.push(delay));

        assert_eq!(res, Ok(()));
        assert_eq!(slept.len(), 2);
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("Copied."));
    }

    #[test]
    fn copy_text_maps_busy_and_other_errors_and_skips_empty_text() {
        let mut cb = FakeClipboard::new(Some("keep me"));
        {
            let mut state = cb.inner.borrow_mut();
            for i in 0..4 {
                state
                    .set_failures
                    .push_back(ClipboardError::Busy(format!("locked {i}")));
            }
        }
        assert_eq!(
            copy_text_with(&mut cb, "Never copied.", |_| {}),
            Err(InsertError::ClipboardBusy)
        );
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));

        let mut cb = FakeClipboard::new(Some("keep me"));
        cb.inner
            .borrow_mut()
            .set_failures
            .push_back(ClipboardError::Other("denied".to_string()));
        assert_eq!(
            copy_text_with(&mut cb, "Never copied.", |_| {}),
            Err(InsertError::InsertFailed("denied".to_string()))
        );
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));

        let mut cb = FakeClipboard::new(Some("keep me"));
        assert_eq!(copy_text_with(&mut cb, "", |_| {}), Ok(()));
        assert!(cb.inner.borrow().set_history.is_empty());
        assert_eq!(cb.inner.borrow().current.as_deref(), Some("keep me"));
    }

    #[test]
    #[cfg(target_os = "windows")]
    #[ignore = "pastes into the foreground window; set SPEAKIT_LIVE_INSERT_TEXT and run the test binary directly"]
    fn live_insert_text_at_the_cursor() {
        let text = std::env::var("SPEAKIT_LIVE_INSERT_TEXT").expect("SPEAKIT_LIVE_INSERT_TEXT");
        let title = std::env::var("SPEAKIT_LIVE_INSERT_TITLE")
            .unwrap_or_else(|_| "SpeakIt insert target".to_string());
        assert!(
            crate::platform::windows::focus_test_window(&title),
            "could not focus a window titled {title:?}; nothing was pasted"
        );
        let mut inserter = create_text_inserter().expect("text inserter");
        inserter.insert_text(&text).expect("insert at cursor");
    }
}
