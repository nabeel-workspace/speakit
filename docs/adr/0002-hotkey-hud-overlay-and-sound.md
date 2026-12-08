# Hotkey shows a top-of-screen HUD and plays a sound

When the user presses the hotkey, SpeakIt currently gives feedback only through the tray tooltip and the read-aloud beep. We decided to add a small transparent, always-on-top, click-through overlay at the top of the screen (the "HUD") that animates on hotkey press and while speaking, plus a short sound on hotkey press. The goal is to make the hotkey feel responsive even before speech starts, and to mirror the feedback style of Hex, which the user liked.

The HUD is a Tauri webview window (label `hud`) created in `setup()` in `app.rs`. It loads `dist/hud.html` and listens for emitted events (`hud:show`, `hud:hide`, `hud:speaking`, `hud:idle`). It is transparent, undecorated, always on top, skips the taskbar, is not focusable, and has cursor events ignored so it never blocks clicks. Position is computed from the primary monitor size and set near the top centre. The press sound reuses the existing `AudioPlayer` and `beep_segment` generator (or a small variant of it), so no new dependency is needed.

## Considered Options

- **Tray tooltip only (current):** no new window, but feedback is weak and easy to miss, and there is no animation. Rejected: does not meet the user's request.
- **Native Win32 overlay (GDI/Direct2D):** maximum control and performance, but adds a large amount of Windows-only code and a second rendering path. Rejected: Tauri webview is already available and keeps the frontend in HTML/CSS.
- **OS notification on every press:** simple, but noisy, slow, and not an animation. Rejected.
- **Tauri HUD window + rodio tone (chosen):** reuses existing stack, keeps styling in CSS, and stays inside the project rules (no new crate). Cost: one more window to create, position, and clean up, and transparency on Windows needs careful flags.

## Consequences

- A second window is created at startup and hidden/shown via events; it must be destroyed or hidden on quit so no window stays behind.
- The HUD must never take focus or block the hotkey/capture flow; emits are fire-and-forget and must not block `handle_hotkey_pressed`.
- Positioning depends on monitor geometry; multi-monitor and DPI changes are not handled in v1 (primary monitor only).
- The sound on press is separate from the read-aloud beep: a press that results in "No text selected" or "Clipboard busy" still plays the press sound, because the press itself happened.
- No new config field in v1; the HUD is always on. A toggle can be added later if needed.
- This is a UI feature and does not change speech, clipboard, or hotkey registration logic.
- Windows-specific positioning code should stay behind the platform boundary where reasonable; window creation in `app.rs` is acceptable because Tauri window APIs are cross-platform.
- Open questions to settle before implementation: exact animation (fade/slide), display duration, whether to show while speaking or only on press, and whether the press sound differs from the read beep.