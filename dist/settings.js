(() => {
  "use strict";

  const invoke = window.__TAURI__?.core?.invoke;
  const $ = (id) => document.getElementById(id);

  const els = {
    form: $("settings-form"),
    appVersion: $("app-version"),
    hotkeyDisplay: $("hotkey-display"),
    hotkeyHint: $("hotkey-hint"),
    recordBtn: $("record-btn"),
    speed: $("speed"),
    speedValue: $("speed-value"),
    volume: $("volume"),
    volumeValue: $("volume-value"),
    maxChars: $("max-chars"),
    maxCharsError: $("max-chars-error"),
    beep: $("beep"),
    catalogList: $("catalog-list"),
    otherVoices: $("other-voices"),
    otherVoicesList: $("other-voices-list"),
    voicesEmpty: $("voices-empty"),
    voicesPanel: $("voices-panel"),
    voiceSummary: $("voice-summary"),
    refreshVoicesBtn: $("refresh-voices"),
    voicesDir: $("voices-dir"),
    status: $("status"),
    saveBtn: $("save-btn"),
    cancelBtn: $("cancel-btn"),
    dirtyIndicator: $("dirty-indicator"),
  };

  const DEFAULT_HINT =
    "Click Record, then press a combination with at least one modifier. Esc cancels.";

  const NAMED_KEYS = {
    Space: "Space",
    Tab: "Tab",
    Enter: "Enter",
    Backspace: "Backspace",
    Delete: "Delete",
    Insert: "Insert",
    Home: "Home",
    End: "End",
    PageUp: "PageUp",
    PageDown: "PageDown",
    ArrowUp: "Up",
    ArrowDown: "Down",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    Backquote: "Backquote",
    Minus: "Minus",
    Equal: "Equal",
    BracketLeft: "BracketLeft",
    BracketRight: "BracketRight",
    Backslash: "Backslash",
    Semicolon: "Semicolon",
    Quote: "Quote",
    Comma: "Comma",
    Period: "Period",
    Slash: "Slash",
    CapsLock: "CapsLock",
    NumLock: "NumLock",
    ScrollLock: "ScrollLock",
    PrintScreen: "PrintScreen",
    Pause: "Pause",
    NumpadAdd: "NumpadAdd",
    NumpadSubtract: "NumpadSubtract",
    NumpadMultiply: "NumpadMultiply",
    NumpadDivide: "NumpadDivide",
    NumpadDecimal: "NumpadDecimal",
    NumpadEnter: "NumpadEnter",
    NumpadEqual: "NumpadEqual",
    AudioVolumeUp: "VolumeUp",
    AudioVolumeDown: "VolumeDown",
    AudioVolumeMute: "VolumeMute",
    MediaPlayPause: "MediaPlayPause",
    MediaStop: "MediaStop",
    MediaTrackNext: "MediaTrackNext",
    MediaTrackPrevious: "MediaTrackPrevious",
  };

  let recording = false;
  let dirty = false;
  let busy = false;
  let sampleBusy = false;
  let currentHotkey = "Ctrl+Alt+R";
  let currentVoicePath = "";
  let catalog = [];
  let installedVoices = [];
  let downloads = new Map();
  let downloadBusy = false;
  let previewPath = "";
  let maxCharsTouched = false;
  const cancelRequested = new Set();
  let didInitialFocus = false;

  const formatSpeed = (value) => `${Number(value).toFixed(2)}×`;
  const formatVolume = (value) => `${Math.round(Number(value) * 100)}%`;
  const formatBytes = (bytes) =>
    `${(Number(bytes || 0) / (1024 * 1024)).toFixed(1)} MB`;
  const normalizePath = (path) =>
    String(path ?? "")
      .replace(/\//g, "\\")
      .toLowerCase();
  const samePath = (a, b) =>
    Boolean(a) && Boolean(b) && normalizePath(a) === normalizePath(b);
  const voiceLabel = (path) => String(path ?? "").split(/[\\/]/).pop() || path;
  const capitalize = (value) =>
    value ? value.charAt(0).toUpperCase() + value.slice(1) : "";

  function voiceDisplayName(path) {
    const voice = installedVoices.find((entry) => samePath(entry.path, path));
    return voice?.name || voice?.fileName || voiceLabel(path);
  }

  function errorText(err) {
    if (typeof err === "string") return err;
    if (err && typeof err.message === "string") return err.message;
    return String(err);
  }

  function setStatus(message, kind = "") {
    els.status.textContent = message;
    els.status.className = kind ? `status ${kind}` : "status";
  }

  function maxCharsValue() {
    const raw = els.maxChars.value.trim();
    if (!/^\d+$/.test(raw)) return null;
    const value = Number(raw);
    return Number.isInteger(value) && value >= 1 ? value : null;
  }

  function validateMaxChars(force = false) {
    const raw = els.maxChars.value.trim();
    const valid = maxCharsValue() !== null;
    els.maxChars.setAttribute("aria-invalid", valid ? "false" : "true");
    const show = !valid && (force || maxCharsTouched || raw.length > 0);
    els.maxCharsError.hidden = !show;
    els.maxCharsError.textContent = show
      ? "Enter a whole number of 1 or more."
      : "";
    return valid;
  }

  function syncActions() {
    const valid = maxCharsValue() !== null;
    const canSave = dirty && !busy && valid && Boolean(currentVoicePath);
    els.saveBtn.disabled = !canSave;
    if (!currentVoicePath) {
      els.saveBtn.title = "Choose a voice first.";
    } else if (!valid) {
      els.saveBtn.title = "Fix the highlighted field first.";
    } else {
      els.saveBtn.title = "";
    }
    els.dirtyIndicator.hidden = !dirty;
  }

  function setDirty(value) {
    dirty = Boolean(value);
    syncActions();
  }

  function renderHotkey(hotkey) {
    els.hotkeyDisplay.replaceChildren();
    els.hotkeyDisplay.setAttribute("aria-label", hotkey);
    hotkey.split("+").forEach((part, index) => {
      if (index > 0) {
        const plus = document.createElement("span");
        plus.className = "plus";
        plus.textContent = "+";
        els.hotkeyDisplay.append(plus);
      }
      const key = document.createElement("kbd");
      key.textContent = part;
      els.hotkeyDisplay.append(key);
    });
  }

  function catalogName(id) {
    const entry = catalog.find((voice) => voice.id === id);
    return entry ? entry.name : id;
  }

  function downloadState(id) {
    return downloads.get(id) || { state: "idle" };
  }

  function otherVoices() {
    const known = new Set(
      catalog
        .filter((voice) => voice.installedPath)
        .map((voice) => normalizePath(voice.installedPath)),
    );
    return installedVoices.filter(
      (voice) => voice.path && !known.has(normalizePath(voice.path)),
    );
  }

  function renderVoices() {
    const count = installedVoices.length;
    els.voiceSummary.textContent =
      count === 0 ? "None installed" : `${count} installed`;
    els.voicesEmpty.hidden = count > 0;
    renderCatalog();
    renderOtherVoices();
  }

  function renderCatalog() {
    els.catalogList.replaceChildren();

    for (const voice of catalog) {
      const item = document.createElement("li");
      item.className = "voice-card";

      const info = document.createElement("div");
      info.className = "voice-info";

      const title = document.createElement("div");
      title.className = "voice-title";
      const name = document.createElement("strong");
      name.textContent = voice.name;
      title.append(name);
      if (voice.installed) {
        const installed = document.createElement("span");
        installed.className = "tag tag-success";
        installed.textContent = "Installed";
        title.append(installed);
      }

      const meta = document.createElement("p");
      meta.className = "voice-meta";
      meta.textContent = [
        voice.language,
        capitalize(voice.quality),
        formatBytes(voice.sizeBytes),
      ]
        .filter(Boolean)
        .join(" · ");

      const links = document.createElement("p");
      links.className = "voice-links";
      links.append(
        document.createTextNode(voice.license || "Licence not stated"),
      );
      if (voice.licenseUrl) {
        links.append(document.createTextNode(" · "));
        links.append(linkNode("Licence", voice.licenseUrl));
      }
      if (voice.homepage) {
        links.append(document.createTextNode(" · "));
        links.append(linkNode("Source", voice.homepage));
      }

      info.append(title, meta, links);

      const actions = document.createElement("div");
      actions.className = "voice-actions";
      const progress = downloadState(voice.id);
      const running =
        progress.state === "downloading" || progress.state === "verifying";
      const inUse = samePath(voice.installedPath, currentVoicePath);

      if (voice.installed) {
        const previewing = samePath(previewPath, voice.installedPath);
        actions.append(
          actionButton(
            previewing ? "Previewing…" : "Preview",
            "btn btn-small",
            () => previewInstalled(voice.installedPath),
            busy || sampleBusy,
          ),
        );
        actions.append(
          actionButton(
            inUse ? "In use" : "Use",
            inUse ? "btn btn-small btn-current" : "btn btn-small btn-primary",
            () => useVoice(voice.installedPath),
            inUse || busy || sampleBusy,
          ),
        );
      } else if (running) {
        actions.append(
          actionButton("Cancel", "btn btn-small", () => cancelDownload(voice.id)),
        );
      } else {
        actions.append(
          actionButton(
            progress.state === "failed" ? "Retry" : "Download",
            "btn btn-small btn-primary",
            () => downloadVoice(voice.id),
            downloadBusy,
          ),
        );
        if (voice.sampleUrl) {
          actions.append(
            actionButton(
              sampleBusy ? "Playing…" : "Sample",
              "btn btn-small",
              () => playSample(voice.id),
              busy || sampleBusy || downloadBusy,
            ),
          );
        }
      }

      item.append(info, actions);

      if (running) {
        const percent = progress.total
          ? Math.min(
              100,
              Math.round((progress.downloaded / progress.total) * 100),
            )
          : 0;
        const wrap = document.createElement("div");
        wrap.className = "progress";
        const track = document.createElement("div");
        track.className = "progress-track";
        const bar = document.createElement("div");
        bar.className = "progress-bar";
        bar.style.width = `${percent}%`;
        track.append(bar);
        const label = document.createElement("span");
        label.textContent =
          progress.state === "verifying"
            ? "Checking…"
            : `${percent}% · ${formatBytes(progress.downloaded)} / ${formatBytes(progress.total)}`;
        wrap.append(track, label);
        item.append(wrap);
      } else if (progress.state === "failed" && progress.message) {
        const error = document.createElement("p");
        error.className = "voice-error";
        error.textContent = progress.message;
        item.append(error);
      }

      els.catalogList.append(item);
    }
  }

  function renderOtherVoices() {
    const others = otherVoices();
    els.otherVoices.hidden = others.length === 0;
    els.otherVoicesList.replaceChildren();

    for (const voice of others) {
      const item = document.createElement("li");
      item.className = "voice-card";

      const info = document.createElement("div");
      info.className = "voice-info";

      const title = document.createElement("div");
      title.className = "voice-title";
      const name = document.createElement("strong");
      name.textContent = voice.name || voice.fileName || voiceLabel(voice.path);
      title.append(name);

      const meta = document.createElement("p");
      meta.className = "voice-meta";
      meta.textContent = [voice.language, capitalize(voice.quality)]
        .filter(Boolean)
        .join(" · ");

      const path = document.createElement("p");
      path.className = "voice-path";
      path.textContent = voice.fileName || voiceLabel(voice.path);
      path.title = voice.path;

      info.append(title, meta, path);

      const inUse = samePath(voice.path, currentVoicePath);
      const actions = document.createElement("div");
      actions.className = "voice-actions";
      const previewing = samePath(previewPath, voice.path);
      actions.append(
        actionButton(
          previewing ? "Previewing…" : "Preview",
          "btn btn-small",
          () => previewInstalled(voice.path),
          busy || sampleBusy,
        ),
      );
      actions.append(
        actionButton(
          inUse ? "In use" : "Use",
          inUse ? "btn btn-small btn-current" : "btn btn-small btn-primary",
          () => useVoice(voice.path),
          inUse || busy || sampleBusy,
        ),
      );

      item.append(info, actions);
      els.otherVoicesList.append(item);
    }
  }

  function linkNode(text, url) {
    const link = document.createElement("a");
    link.textContent = text;
    link.href = "#";
    link.addEventListener("click", (event) => {
      event.preventDefault();
      openLink(url);
    });
    return link;
  }

  function actionButton(label, className, onClick, disabled = false) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = className;
    button.textContent = label;
    button.disabled = disabled;
    button.addEventListener("click", onClick);
    return button;
  }

  async function openLink(url) {
    if (!invoke) return;
    try {
      await invoke("open_link", { url });
    } catch (err) {
      setStatus(errorText(err), "error");
    }
  }

  function setPreviewing(value) {
    busy = value;
    syncActions();
    renderVoices();
  }

  async function previewInstalled(path) {
    if (!invoke || busy) return;
    previewPath = path;
    setPreviewing(true);
    setStatus(`Previewing ${voiceDisplayName(path)}…`);

    try {
      await invoke("preview_voice", { path });
      setStatus("Preview finished.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      previewPath = "";
      setPreviewing(false);
    }
  }

  async function playSample(id) {
    if (!invoke || sampleBusy) return;
    sampleBusy = true;
    renderCatalog();
    setStatus(`Playing the ${catalogName(id)} sample…`);

    try {
      await invoke("preview_sample", { id });
      setStatus("Sample finished.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      sampleBusy = false;
      renderCatalog();
    }
  }

  async function useVoice(path, successMessage) {
    if (!invoke) return;
    busy = true;
    syncActions();
    renderVoices();
    setStatus("Switching voice…");

    try {
      const view = await invoke("select_voice", { path });
      applyVoiceState(view);
      setStatus(
        successMessage || `${voiceDisplayName(path)} is now your voice.`,
        "ok",
      );
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      busy = false;
      syncActions();
      renderVoices();
    }
  }

  async function downloadVoice(id) {
    if (!invoke || downloadBusy) return;
    downloadBusy = true;
    cancelRequested.delete(id);
    downloads.set(id, { state: "downloading", downloaded: 0, total: 0 });
    renderCatalog();
    setStatus(`Downloading ${catalogName(id)}…`);

    try {
      const outcome = await invoke("download_voice", { id });
      cancelRequested.delete(id);
      downloads.set(id, { state: "installed" });
      downloadBusy = false;
      await useVoice(
        outcome.modelPath,
        `Downloaded ${catalogName(id)}. Reads use it now.`,
      );
    } catch (err) {
      if (cancelRequested.has(id)) {
        cancelRequested.delete(id);
        downloads.set(id, { state: "idle" });
        setStatus("Download cancelled. No files were kept.");
      } else {
        downloads.set(id, { state: "failed", message: errorText(err) });
        setStatus(errorText(err), "error");
      }
    } finally {
      downloadBusy = false;
      renderVoices();
    }
  }

  async function cancelDownload(id) {
    if (!invoke) return;
    cancelRequested.add(id);
    try {
      await invoke("cancel_download", { id });
      downloads.set(id, { state: "idle" });
      setStatus("Download cancelled. No files were kept.");
    } catch (err) {
      cancelRequested.delete(id);
      setStatus(errorText(err), "error");
    }
    renderCatalog();
  }

  async function rescan() {
    if (!invoke || busy) return;
    els.refreshVoicesBtn.disabled = true;
    els.refreshVoicesBtn.textContent = "Scanning…";
    setStatus("");

    try {
      // get_settings rescans both folders and refreshes the catalog install
      // state. Only the voice fields are applied, so unsaved edits survive.
      const view = await invoke("get_settings");
      applyVoiceState(view);
      const count = installedVoices.length;
      setStatus(
        count === 0
          ? "No voices found. Add a model and its sidecar, then Rescan."
          : `Found ${count} voice${count === 1 ? "" : "s"}.`,
        count === 0 ? "error" : "ok",
      );
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      els.refreshVoicesBtn.disabled = false;
      els.refreshVoicesBtn.textContent = "Rescan";
    }
  }

  function renderView(view) {
    currentHotkey = view.hotkey;
    currentVoicePath = view.voiceModelPath || "";
    renderHotkey(view.hotkey);
    els.speed.value = String(view.speed);
    els.volume.value = String(view.volume);
    els.maxChars.value = String(view.maxChars);
    els.beep.checked = Boolean(view.beep);
    els.speedValue.textContent = formatSpeed(view.speed);
    els.volumeValue.textContent = formatVolume(view.volume);
    els.appVersion.textContent = view.version ? `v${view.version}` : "";
    els.appVersion.title = view.configPath
      ? `Config: ${view.configPath}`
      : "";
    catalog = Array.isArray(view.catalog) ? view.catalog : [];
    installedVoices = Array.isArray(view.voices) ? view.voices : [];
    els.voicesDir.textContent = view.voicesDir || "the voices folder";
    maxCharsTouched = false;
    validateMaxChars();
    renderVoices();
    setDirty(false);
  }

  function applyVoiceState(view) {
    currentVoicePath = view.voiceModelPath || "";
    catalog = Array.isArray(view.catalog) ? view.catalog : [];
    installedVoices = Array.isArray(view.voices) ? view.voices : [];
    renderVoices();
    syncActions();
  }

  async function load() {
    if (!invoke) {
      setStatus("This window must be opened from the SpeakIt tray icon.", "error");
      els.saveBtn.disabled = true;
      return;
    }

    try {
      const view = await invoke("get_settings");
      renderView(view);

      const usable =
        view.voiceModelPath &&
        installedVoices.some((voice) =>
          samePath(voice.path, view.voiceModelPath),
        );
      const scroll = els.form.querySelector(".scroll");

      if (!usable) {
        // First run: make the voice choice the first thing in the window.
        if (scroll.firstElementChild !== els.voicesPanel) {
          scroll.prepend(els.voicesPanel);
        }
      } else if (scroll.lastElementChild !== els.voicesPanel) {
        scroll.append(els.voicesPanel);
      }

      if (!didInitialFocus) {
        didInitialFocus = true;
        scroll.scrollTop = 0;
      }
    } catch (err) {
      setStatus(errorText(err), "error");
    }
  }

  function startRecording() {
    recording = true;
    els.recordBtn.textContent = "Listening…";
    els.recordBtn.classList.add("recording");
    els.hotkeyDisplay.classList.add("recording");
    els.hotkeyHint.textContent = "Press the new combination now. Esc cancels.";
    setStatus("");
  }

  function stopRecording(message) {
    recording = false;
    els.recordBtn.textContent = "Record";
    els.recordBtn.classList.remove("recording");
    els.hotkeyDisplay.classList.remove("recording");
    els.hotkeyHint.textContent = DEFAULT_HINT;
    if (message) setStatus(message, "error");
  }

  function keyName(event) {
    const code = event.code || "";
    if (/^Key[A-Z]$/.test(code)) return code.slice(3);
    if (/^Digit[0-9]$/.test(code)) return code.slice(5);
    if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) return code;
    if (/^Numpad[0-9]$/.test(code)) return code;
    if (NAMED_KEYS[code]) return NAMED_KEYS[code];

    // Some synthetic events (and a few layouts) omit `code`; fall back to `key`.
    const key = event.key;
    if (key && key.length === 1) {
      if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase();
      if (/^[0-9]$/.test(key)) return key;
      const symbols = {
        "`": "Backquote",
        "-": "Minus",
        "=": "Equal",
        "[": "BracketLeft",
        "]": "BracketRight",
        "\\": "Backslash",
        ";": "Semicolon",
        "'": "Quote",
        ",": "Comma",
        ".": "Period",
        "/": "Slash",
        " ": "Space",
      };
      return symbols[key] ?? null;
    }

    const named = {
      Escape: "Escape",
      Tab: "Tab",
      Enter: "Enter",
      Backspace: "Backspace",
      Delete: "Delete",
      Insert: "Insert",
      Home: "Home",
      End: "End",
      PageUp: "PageUp",
      PageDown: "PageDown",
      ArrowUp: "Up",
      ArrowDown: "Down",
      ArrowLeft: "Left",
      ArrowRight: "Right",
    };
    return named[key] ?? null;
  }

  async function closeWindow() {
    if (recording) stopRecording();
    if (!invoke) return;
    try {
      await invoke("close_settings");
    } catch (err) {
      setStatus(errorText(err), "error");
    }
  }

  els.recordBtn.addEventListener("click", () => {
    if (recording) stopRecording();
    else startRecording();
  });

  window.addEventListener(
    "keydown",
    (event) => {
      if (!recording || event.repeat) return;

      if (event.key === "Escape") {
        event.preventDefault();
        event.stopImmediatePropagation();
        stopRecording();
        return;
      }

      if (["Control", "Alt", "Shift", "Meta"].includes(event.key)) {
        event.preventDefault();
        return;
      }

      const modifiers = [];
      if (event.ctrlKey) modifiers.push("Ctrl");
      if (event.altKey) modifiers.push("Alt");
      if (event.shiftKey) modifiers.push("Shift");
      if (event.metaKey) modifiers.push("Super");

      if (modifiers.length === 0) {
        event.preventDefault();
        els.hotkeyHint.textContent = "Add Ctrl, Alt, Shift or Super, then the key.";
        return;
      }

      const key = keyName(event);
      if (!key) {
        event.preventDefault();
        setStatus("That key cannot be used as a hotkey. Try another.", "error");
        return;
      }

      event.preventDefault();
      event.stopImmediatePropagation();

      currentHotkey = [...modifiers, key].join("+");
      renderHotkey(currentHotkey);
      stopRecording();
      setDirty(true);
      setStatus("Hotkey captured. Save changes to apply it.", "ok");
    },
    true,
  );

  els.speed.addEventListener("input", () => {
    els.speedValue.textContent = formatSpeed(els.speed.value);
    setDirty(true);
  });

  els.volume.addEventListener("input", () => {
    els.volumeValue.textContent = formatVolume(els.volume.value);
    setDirty(true);
  });

  els.maxChars.addEventListener("input", () => {
    maxCharsTouched = true;
    validateMaxChars();
    setDirty(true);
  });

  els.maxChars.addEventListener("blur", () => {
    maxCharsTouched = true;
    validateMaxChars();
  });

  els.beep.addEventListener("change", () => {
    setDirty(true);
  });

  els.refreshVoicesBtn.addEventListener("click", rescan);

  els.form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (recording) stopRecording();
    setStatus("");

    const maxChars = maxCharsValue();
    if (maxChars === null) {
      maxCharsTouched = true;
      validateMaxChars(true);
      setStatus("Max characters must be a whole number of 1 or more.", "error");
      els.maxChars.focus();
      return;
    }

    if (!currentVoicePath) {
      setStatus("Choose a voice before saving.", "error");
      return;
    }

    busy = true;
    els.saveBtn.textContent = "Saving…";
    syncActions();

    try {
      const view = await invoke("save_settings", {
        input: {
          hotkey: currentHotkey,
          speed: Number(els.speed.value),
          volume: Number(els.volume.value),
          maxChars,
          beep: els.beep.checked,
          voiceModelPath: currentVoicePath,
        },
      });
      renderView(view);
      setStatus("Saved. Changes apply to the next read.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      busy = false;
      els.saveBtn.textContent = "Save changes";
      syncActions();
      renderVoices();
    }
  });

  els.cancelBtn.addEventListener("click", closeWindow);

  window.addEventListener("keydown", (event) => {
    if (event.defaultPrevented) return;

    if (event.key === "Escape" && !recording) {
      event.preventDefault();
      closeWindow();
      return;
    }

    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      if (!els.saveBtn.disabled) els.form.requestSubmit();
    }
  });

  window.addEventListener("focus", () => {
    if (!recording && !dirty) load();
  });

  const listen = window.__TAURI__?.event?.listen;
  if (listen) {
    listen("settings-hidden", () => {
      if (recording) stopRecording();
      load();
    }).catch(() => {});

    listen("voice-download-progress", (event) => {
      const update = event?.payload;
      if (!update?.id) return;
      downloads.set(update.id, update);
      renderCatalog();
      if (update.state === "downloading" && update.total) {
        const percent = Math.min(
          100,
          Math.round((update.downloaded / update.total) * 100),
        );
        setStatus(`Downloading ${catalogName(update.id)}… ${percent}%`);
      } else if (update.state === "verifying") {
        setStatus(`Checking ${catalogName(update.id)}…`);
      }
    }).catch(() => {});
  }

  load();
})();
