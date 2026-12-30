use crate::config::{HudPosition, DEFAULT_HUD_ENABLED, DEFAULT_HUD_POSITION};
use crate::platform::{self, MonitorArea};
use crate::settings::AppSettings;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;
use tauri::{
    AppHandle, Emitter, EventTarget, Manager, PhysicalPosition, PhysicalSize, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder,
};
use tauri_plugin_notification::NotificationExt;

pub const HUD_WINDOW_LABEL: &str = "hud";
const HUD_WIDTH_LOGICAL: f64 = 304.0;
const HUD_HEIGHT_LOGICAL: f64 = 80.0;
const HUD_TOP_GAP_LOGICAL: f64 = 12.0;
const FINISH_LINGER: Duration = Duration::from_millis(600);
const FADE_OUT: Duration = Duration::from_millis(200);
const BRIEF_STOP: Duration = Duration::from_millis(800);
const INSERTED_CONFIRM: Duration = Duration::from_millis(1000);
const ERROR_MESSAGE: Duration = Duration::from_millis(1800);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct HudShowPayload {
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    duration_ms: Option<u64>,
}

struct HudState {
    epoch: u64,
    target: Option<MonitorArea>,
}

/// Hidden transparent overlay window driven by `hud:*` events.
pub struct Hud {
    app: AppHandle,
    window: Option<WebviewWindow>,
    state: Arc<Mutex<HudState>>,
}

impl Hud {
    /// Create the hidden HUD window. A failure is logged so the rest of the
    /// app keeps working without visual feedback.
    pub fn create(app: &AppHandle) -> Arc<Self> {
        let window = match build_window(app) {
            Ok(window) => Some(window),
            Err(err) => {
                tracing::warn!(error = %err, "HUD window could not be created");
                None
            }
        };
        Arc::new(Self {
            app: app.clone(),
            window,
            state: Arc::new(Mutex::new(HudState {
                epoch: 0,
                target: None,
            })),
        })
    }

    /// Current HUD visibility and position from the saved settings.
    fn config(&self) -> HudConfig {
        let fallback = HudConfig {
            enabled: DEFAULT_HUD_ENABLED,
            position: DEFAULT_HUD_POSITION,
        };
        let Some(settings) = self.app.try_state::<AppSettings>() else {
            return fallback;
        };
        let config = match settings.config.lock() {
            Ok(config) => HudConfig {
                enabled: config.hud_enabled,
                position: config.hud_position,
            },
            Err(_) => fallback,
        };
        config
    }

    fn hide_window(&self) {
        if let Some(window) = self.window.as_ref() {
            if let Err(err) = window.hide() {
                tracing::warn!(error = %err, "Failed to hide HUD window");
            }
        }
    }

    /// Hide the pill immediately, e.g. when the indicator is turned off.
    pub fn hide_now(&self) {
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        bump_epoch(&mut state);
        state.target = None;
        self.hide_window();
    }

    fn notify_error(&self, message: &str) {
        if let Err(err) = self
            .app
            .notification()
            .builder()
            .title("SpeakIt")
            .body(message)
            .show()
        {
            tracing::warn!(error = %err, "Failed to show tray notification");
        }
    }

    /// Show the pending waveform on the active monitor immediately at hotkey press.
    pub fn press_pending(&self) {
        let config = self.config();
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        bump_epoch(&mut state);
        if !config.enabled {
            return;
        }
        place_and_show(&mut state, self.window.as_ref(), true, config.position);
        self.emit_show("pending", None, None);
    }

    /// Switch the visible pill to the active speaking waveform and return the
    /// epoch token used to guard the later idle transition.
    pub fn show_speaking(&self) -> u64 {
        let config = self.config();
        let Ok(mut state) = self.state.lock() else {
            return 0;
        };
        let token = bump_epoch(&mut state);
        if !config.enabled {
            return token;
        }
        place_and_show(&mut state, self.window.as_ref(), false, config.position);
        self.emit("hud:speaking", ());
        token
    }

    /// Show the dictation listening waveform. A press always refreshes the
    /// monitor so a read pill on another screen never wins.
    pub fn show_listening(&self) {
        let config = self.config();
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        bump_epoch(&mut state);
        if !config.enabled {
            return;
        }
        place_and_show(&mut state, self.window.as_ref(), true, config.position);
        self.emit_show("listening", None, None);
    }

    /// Show the "Transcribing…" label while the worker runs.
    pub fn show_transcribing(&self) {
        let config = self.config();
        let Ok(mut state) = self.state.lock() else {
            return;
        };
        bump_epoch(&mut state);
        if !config.enabled {
            return;
        }
        place_and_show(&mut state, self.window.as_ref(), false, config.position);
        self.emit_show("transcribing", None, None);
    }

    /// Show a brief "Inserted" confirmation that fades by itself.
    pub fn show_inserted(&self) {
        let config = self.config();
        let token = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let token = bump_epoch(&mut state);
            if config.enabled {
                place_and_show(&mut state, self.window.as_ref(), false, config.position);
                self.emit_show("inserted", None, Some(INSERTED_CONFIRM.as_millis() as u64));
            }
            token
        };
        if config.enabled {
            self.spawn_hide(INSERTED_CONFIRM, token);
        }
    }

    /// Show the brief stopped pulse used for presses that do not begin a read.
    pub fn show_brief_stop(&self) {
        let config = self.config();
        let token = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let token = bump_epoch(&mut state);
            if config.enabled {
                place_and_show(&mut state, self.window.as_ref(), false, config.position);
                self.emit_show("stop", None, Some(BRIEF_STOP.as_millis() as u64));
            }
            token
        };
        if config.enabled {
            self.spawn_hide(BRIEF_STOP, token);
        }
    }

    /// Show a message in the pill for a hotkey press that already placed the HUD.
    pub fn show_error(&self, message: &str) {
        let config = self.config();
        if !config.enabled {
            self.notify_error(message);
            return;
        }
        let token = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let token = bump_epoch(&mut state);
            place_and_show(&mut state, self.window.as_ref(), false, config.position);
            self.emit_show(
                "error",
                Some(message.to_string()),
                Some(ERROR_MESSAGE.as_millis() as u64),
            );
            token
        };
        self.spawn_hide(ERROR_MESSAGE, token);
    }

    /// Show an error directly on the active monitor (for a press with no runtime).
    pub fn press_error(&self, message: &str) {
        let config = self.config();
        if !config.enabled {
            self.notify_error(message);
            return;
        }
        let token = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let token = bump_epoch(&mut state);
            place_and_show(&mut state, self.window.as_ref(), true, config.position);
            self.emit_show(
                "error",
                Some(message.to_string()),
                Some(ERROR_MESSAGE.as_millis() as u64),
            );
            token
        };
        self.spawn_hide(ERROR_MESSAGE, token);
    }

    /// Fade out the current pill quickly when there is nothing more to show.
    pub fn dismiss(&self) {
        let token = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            let token = bump_epoch(&mut state);
            self.emit("hud:hide", ());
            token
        };
        self.spawn_hide(FADE_OUT, token);
    }

    /// End a read: linger for 600 ms then fade out, or show an engine error.
    /// Ignored when a newer hotkey press already owns the HUD.
    pub fn finish_reading(&self, read_epoch: u64, failure: Option<&str>) {
        let config = self.config();
        let (token, delay) = {
            let Ok(mut state) = self.state.lock() else {
                return;
            };
            if state.epoch != read_epoch {
                return;
            }
            let token = bump_epoch(&mut state);
            if let Some(message) = failure {
                if !config.enabled {
                    drop(state);
                    self.hide_window();
                    self.notify_error(message);
                    return;
                }
                place_and_show(&mut state, self.window.as_ref(), false, config.position);
                self.emit_show(
                    "error",
                    Some(message.to_string()),
                    Some(ERROR_MESSAGE.as_millis() as u64),
                );
                (token, ERROR_MESSAGE)
            } else {
                if !config.enabled {
                    drop(state);
                    self.hide_window();
                    return;
                }
                self.emit("hud:idle", ());
                (token, FINISH_LINGER + FADE_OUT)
            }
        };
        self.spawn_hide(delay, token);
    }

    fn emit_show(&self, mode: &'static str, message: Option<String>, duration_ms: Option<u64>) {
        self.emit(
            "hud:show",
            HudShowPayload {
                mode,
                message,
                duration_ms,
            },
        );
    }

    fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) {
        if let Err(err) = self
            .app
            .emit_to(EventTarget::labeled(HUD_WINDOW_LABEL), event, payload)
        {
            tracing::debug!(error = %err, event, "HUD event not delivered");
        }
    }

    fn spawn_hide(&self, delay: Duration, token: u64) {
        let window = self.window.clone();
        let state = Arc::clone(&self.state);
        let spawned = thread::Builder::new()
            .name("speakit-hud-hide".to_string())
            .spawn(move || {
                thread::sleep(delay);
                let Ok(mut guard) = state.lock() else {
                    return;
                };
                if guard.epoch != token {
                    return;
                }
                guard.target = None;
                if let Some(window) = window {
                    if let Err(err) = window.hide() {
                        tracing::warn!(error = %err, "Failed to hide HUD window");
                    }
                }
            });
        if let Err(err) = spawned {
            tracing::warn!(error = %err, "Failed to schedule HUD hide");
        }
    }
}

fn build_window(app: &AppHandle) -> Result<WebviewWindow, String> {
    let window =
        WebviewWindowBuilder::new(app, HUD_WINDOW_LABEL, WebviewUrl::App("hud.html".into()))
            .title("SpeakIt HUD")
            .inner_size(HUD_WIDTH_LOGICAL, HUD_HEIGHT_LOGICAL)
            .resizable(false)
            .maximizable(false)
            .minimizable(false)
            .closable(false)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .focusable(false)
            .no_redirection_bitmap(true)
            .visible(false)
            .build()
            .map_err(|err| format!("Failed to create HUD window: {err}"))?;

    if let Err(err) = window.set_ignore_cursor_events(true) {
        tracing::warn!(error = %err, "HUD could not ignore cursor events");
    }

    Ok(window)
}

fn bump_epoch(state: &mut HudState) -> u64 {
    state.epoch = state.epoch.wrapping_add(1);
    state.epoch
}

#[derive(Debug, Clone, Copy)]
struct HudConfig {
    enabled: bool,
    position: HudPosition,
}

fn place_and_show(
    state: &mut HudState,
    window: Option<&WebviewWindow>,
    refresh_monitor: bool,
    position: HudPosition,
) {
    let mut cursor = None;
    if position == HudPosition::Cursor {
        if let Some(spot) = platform::cursor_spot() {
            state.target = Some(spot.monitor);
            cursor = Some((spot.x, spot.y));
        }
    }
    if cursor.is_none() && (refresh_monitor || state.target.is_none()) {
        state.target = resolve_active_area(window);
    }

    let Some(window) = window else {
        return;
    };

    if let Some(area) = state.target {
        apply_placement(window, area, position, cursor);
    }
    if let Err(err) = window.show() {
        tracing::warn!(error = %err, "Failed to show HUD window");
    }
}

fn resolve_active_area(window: Option<&WebviewWindow>) -> Option<MonitorArea> {
    platform::active_monitor_area().or_else(|| primary_monitor_area(window))
}

fn primary_monitor_area(window: Option<&WebviewWindow>) -> Option<MonitorArea> {
    let window = window?;
    let monitor = window.primary_monitor().ok().flatten()?;
    let position = monitor.position();
    let size = monitor.size();
    Some(MonitorArea {
        left: position.x,
        top: position.y,
        width: size.width,
        height: size.height,
        scale_factor: monitor.scale_factor(),
    })
}

fn apply_placement(
    window: &WebviewWindow,
    area: MonitorArea,
    position: HudPosition,
    cursor: Option<(i32, i32)>,
) {
    let placement = compute_placement(area, position, cursor);
    if let Err(err) = window.set_position(PhysicalPosition::new(placement.x, placement.y)) {
        tracing::warn!(error = %err, "Failed to position HUD window");
    }
    if let Err(err) = window.set_size(PhysicalSize::new(placement.width, placement.height)) {
        tracing::warn!(error = %err, "Failed to size HUD window");
    }
}

fn compute_placement(
    area: MonitorArea,
    position: HudPosition,
    cursor: Option<(i32, i32)>,
) -> Placement {
    let scale = if area.scale_factor.is_finite() && area.scale_factor > 0.0 {
        area.scale_factor
    } else {
        1.0
    };
    let width = (HUD_WIDTH_LOGICAL * scale).round().max(1.0) as i64;
    let height = (HUD_HEIGHT_LOGICAL * scale).round().max(1.0) as i64;
    let gap = (HUD_TOP_GAP_LOGICAL * scale).round() as i64;

    let left = i64::from(area.left);
    let top = i64::from(area.top);
    let area_width = i64::from(area.width);
    let area_height = i64::from(area.height);
    let bottom = top + area_height;

    let max_x = left + (area_width - width).max(0);
    let max_y = top + (area_height - height).max(0);
    let centered_x = (left + (area_width - width) / 2).clamp(left, max_x);

    let (x, y) = match position {
        HudPosition::Top => (centered_x, (top + gap).clamp(top, max_y)),
        HudPosition::Bottom => (centered_x, (bottom - height - gap).clamp(top, max_y)),
        HudPosition::Cursor => match cursor {
            Some((cursor_x, cursor_y)) => {
                let x = (i64::from(cursor_x) - width / 2).clamp(left, max_x);
                let below = i64::from(cursor_y) + gap;
                let above = i64::from(cursor_y) - gap - height;
                let y = if below + height <= bottom {
                    below
                } else {
                    above
                }
                .clamp(top, max_y);
                (x, y)
            }
            None => (centered_x, (top + gap).clamp(top, max_y)),
        },
    };

    Placement {
        x: x as i32,
        y: y as i32,
        width: width as u32,
        height: height as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(left: i32, top: i32, width: u32, height: u32, scale_factor: f64) -> MonitorArea {
        MonitorArea {
            left,
            top,
            width,
            height,
            scale_factor,
        }
    }

    #[test]
    fn centers_on_a_100_percent_monitor() {
        assert_eq!(
            compute_placement(area(0, 0, 1920, 1080, 1.0), HudPosition::Top, None),
            Placement {
                x: 808,
                y: 12,
                width: 304,
                height: 80,
            }
        );
    }

    #[test]
    fn scales_size_and_gap_at_125_percent() {
        assert_eq!(
            compute_placement(area(0, 0, 1536, 864, 1.25), HudPosition::Top, None),
            Placement {
                x: 578,
                y: 15,
                width: 380,
                height: 100,
            }
        );
    }

    #[test]
    fn handles_a_monitor_left_of_primary_with_negative_x() {
        assert_eq!(
            compute_placement(area(-1920, 0, 1920, 1040, 1.0), HudPosition::Top, None),
            Placement {
                x: -1112,
                y: 12,
                width: 304,
                height: 80,
            }
        );
    }

    #[test]
    fn clamps_inside_a_tiny_work_area() {
        assert_eq!(
            compute_placement(area(100, 50, 300, 60, 1.0), HudPosition::Top, None),
            Placement {
                x: 100,
                y: 50,
                width: 304,
                height: 80,
            }
        );
    }

    #[test]
    fn bottom_places_the_pill_above_the_bottom_edge() {
        assert_eq!(
            compute_placement(area(0, 0, 1920, 1080, 1.0), HudPosition::Bottom, None),
            Placement {
                x: 808,
                y: 988,
                width: 304,
                height: 80,
            }
        );
    }

    #[test]
    fn cursor_places_below_when_it_fits_and_clamps_x() {
        let placement = compute_placement(
            area(0, 0, 1920, 1080, 1.0),
            HudPosition::Cursor,
            Some((10, 100)),
        );
        assert_eq!(
            placement,
            Placement {
                x: 0,
                y: 112,
                width: 304,
                height: 80,
            }
        );

        let centered = compute_placement(
            area(0, 0, 1920, 1080, 1.0),
            HudPosition::Cursor,
            Some((900, 100)),
        );
        assert_eq!(centered.x, 748);
        assert_eq!(centered.y, 112);
    }

    #[test]
    fn cursor_places_above_when_there_is_no_room_below() {
        let placement = compute_placement(
            area(0, 0, 1920, 1080, 1.0),
            HudPosition::Cursor,
            Some((900, 1050)),
        );
        assert_eq!(
            placement,
            Placement {
                x: 748,
                y: 958,
                width: 304,
                height: 80,
            }
        );
    }

    #[test]
    fn cursor_on_a_negative_monitor_clamps_to_that_monitor() {
        let placement = compute_placement(
            area(-1920, 0, 1920, 1040, 1.0),
            HudPosition::Cursor,
            Some((-1, 500)),
        );
        assert_eq!(
            placement,
            Placement {
                x: -304,
                y: 512,
                width: 304,
                height: 80,
            }
        );
    }
}
