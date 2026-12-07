# Hotkey switches to a new selection instead of always stopping

When SpeakIt is speaking and the user presses the hotkey, the app must decide whether the user wants to stop or to read a newly selected passage. We decided to stop the active read immediately, then run the existing Ctrl+C selection capture; if the captured selection differs from the **Interrupted read**, the app starts a new **Read**, otherwise it stays stopped. Stopping first keeps the 300 ms stop target from `GOAL.md`; capturing first would delay a stop by up to the key-release wait plus the clipboard poll. The cost is that every press while speaking that is not a **Preview** now sends Ctrl+C and touches the clipboard, which can interrupt a command in a terminal and briefly replaces the clipboard.

## Considered Options

- **Capture first, then decide:** no gap when switching, but pressing to stop with nothing selected waits for the full capture (up to ~0.8 s), breaking the 300 ms stop target.
- **Windows UI Automation:** avoids Ctrl+C and clipboard churn, but needs a new dependency, is not universal across apps, and is a much larger change.
- **A separate "read new selection" hotkey or gesture:** keeps stop unchanged, but is not the single-hotkey behavior the user asked for.

## Consequences

- "Same text" is an exact string match against the **Interrupted read**. After a stop, the same text reads again normally.
- A press that ends a read because nothing or the same text was selected stays silent. A busy clipboard shows the existing "Clipboard busy" tooltip; other capture errors are logged.
- A **Switch** is treated as a normal new **Read** for the beep: opening beep yes, no closing beep for the **Interrupted read**.
- A **Preview** is not a **Read**; the hotkey only stops it.
- The behavior is always on and adds no config field.
- The pre-audio gap is handled: a press in the short window after a switch capture finishes and before the new read sets `Speaking` (while the worker finishes any in-flight synthesis) is ignored so the selection is not read twice, and an extra press during the switch capture is ignored.
- The new read starts after any in-flight sentence synthesis finishes because the speech worker is single-threaded; the audio stop itself is still within 300 ms.
