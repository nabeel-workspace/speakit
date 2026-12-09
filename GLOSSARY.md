# SpeakIt

A tray-only Windows app that reads the user's selected text aloud in one chosen offline voice. This glossary fixes the words used for that flow.

## Language

**Read**:
One playback of a **Selection**, from capture to the last sentence or until it is **Stopped**.
_Avoid_: Playback, utterance, job

**Selection**:
The text highlighted in the foreground app when the user presses the hotkey.
_Avoid_: Highlight, copied text, clipboard text

**Interrupted read**:
The **Read** that was speaking when the hotkey was pressed to **Switch** or **Stop**.
_Avoid_: Previous read, old text

**Switch**:
Replacing the active **Read** with a new **Read** of a different **Selection**, triggered by one hotkey press.
_Avoid_: Restart, re-read, replace

**Stop**:
Ending the active **Read** without starting another one.
_Avoid_: Cancel, halt, pause

**Preview**:
A short sample spoken from Settings to audition the selected voice. A **Preview** is not a **Read** of a **Selection**.
_Avoid_: Test, audition

**Sample**:
The recorded audio clip a catalog voice publishes, played from the **Catalog** to audition that voice. A **Sample** is not synthesized by SpeakIt and is not a **Read**.
_Avoid_: Demo, clip

**Catalog**:
The list of installable voices shipped inside the app (`voices-catalog.json`). A **Catalog** entry pins the model, its sidecar, and their SHA-256 values. Adding a voice is an edit to that file, not a code change.
_Avoid_: Store, marketplace, remote catalog

**Install**:
Downloading a **Catalog** voice, verifying both files, and moving them into `%APPDATA%\SpeakIt\voices`. **Install** is the only action that downloads a model.
_Avoid_: Sync, pull, fetch
