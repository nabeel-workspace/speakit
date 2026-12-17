# Hotkey shows a top-of-screen HUD and plays a sound

When the user presses the hotkey, SpeakIt currently gives feedback only through the tray tooltip and the read-aloud beep. We decided to add a small transparent, always-on-top, click-through overlay at the top of the screen (the "HUD") that animates on hotkey press and while speaking, plus a short sound on hotkey press. The goal is to make the hotkey feel responsive even before speech starts, and to mirror the feedback style of Hex, which the user liked.

The HUD is a Tauri webview window (label `hud`) created in `setup()` in `app.rs`. It loads `dist/hud.html` and listens for emitted events (`hud:show`, `hud:speaking`, `hud:idle`, `hud:hide`). It is transparent, undecorated, always on top, skips the taskbar, is not focusable, and has cursor events ignored so it never blocks clicks. Position is computed from the active monitor at hotkey press: the monitor holding the foreground window (falling back to the cursor monitor and then primary), using that monitor's work area and DPI scale factor. The press sound is planned to reuse the existing `AudioPlayer` and `beep_segment` generator (or a small variant of it), so no new dependency would be needed; it is deferred to a separate change and is not part of the HUD release.

## Considered Options

- **Tray tooltip only (current):** no new window, but feedback is weak and easy to miss, and there is no animation. Rejected: does not meet the user's request.
- **Native Win32 overlay (GDI/Direct2D):** maximum control and performance, but adds a large amount of Windows-only code and a second rendering path. Rejected: Tauri webview is already available and keeps the frontend in HTML/CSS.
- **OS notification on every press:** simple, but noisy, slow, and not an animation. Rejected.
- **Tauri HUD window + rodio tone (chosen):** reuses existing stack, keeps styling in CSS, and stays inside the project rules (no new crate). Cost: one more window to create, position, and clean up, and transparency on Windows needs careful flags.

## Consequences

- A second window is created at startup and hidden/shown via events; it must be destroyed or hidden on quit so no window stays behind.
- The HUD must never take focus or block the hotkey/capture flow; emits are fire-and-forget and must not block `handle_hotkey_pressed`.
- Positioning follows the active monitor at each hotkey press. The HUD is placed on the foreground window's monitor, scaled to that monitor's DPI and work area, and stays there for the duration of that read/HUD session; the next press follows the active monitor again. Windows positioning lives in `platform/windows.rs`; window creation and placement math live in `hud.rs`.
- The sound on press is separate from the read-aloud beep: when implemented, a press that results in "No text selected" or "Clipboard busy" should still play the press sound, because the press itself happened. The existing read beep remains unchanged until then.
- No new config field in v1; the HUD is always on. A toggle can be added later if needed.
- This is a UI feature and does not change speech, clipboard, or hotkey registration logic.
- Windows-specific positioning code stays behind the platform boundary in `platform/windows.rs`; window creation and Tauri placement calls live in `hud.rs`.

## Settled HUD details (2026-12-18, issue #28)

- **When:** every hotkey press shows the HUD (normal read, switch, stop, "No text selected", "Clipboard busy", engine failure, and a hotkey press stopping a Settings voice preview). Settings **Preview** and catalog **Sample** buttons do not show it.
- **Look:** transparent 304x80 logical px window at top-centre with a 12 logical px gap, a dark rounded pill (~140x32) with a white dotted Canvas 2D waveform, ~150 ms fade/slide in and ~200 ms fade out.
- **Timing:** pending waveform appears immediately on press, stays while speaking, then lingers ~600 ms and fades ~200 ms after finish/stop. Non-starting presses show a brief stop pulse for ~800 ms. Error presses show the existing message in the pill for ~1.8 s including fade.
- **Errors:** "No text selected", "Clipboard busy", "Voice engine stopped" (plus "No voice installed — open Settings" when no runtime is installed, and "Selection failed" for other capture failures).
- **Events:** `hud:show` with `{mode, message?, durationMs?}`, `hud:speaking`, `hud:idle`, `hud:hide`, guarded by an epoch so stale finish timers cannot hide a newer press.
- **Sound:** press sound deferred; the existing read beep is kept.