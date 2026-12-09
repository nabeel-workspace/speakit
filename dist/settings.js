(() => {
  "use strict";

  const invoke = window.__TAURI__?.core?.invoke;
  const $ = (id) => document.getElementById(id);

  const els = {
    form: $("settings-form"),
    hotkeyDisplay: $("hotkey-display"),
    hotkeyHint: $("hotkey-hint"),
    recordBtn: $("record-btn"),
    speed: $("speed"),
    speedValue: $("speed-value"),
    volume: $("volume"),
    volumeValue: $("volume-value"),
    maxChars: $("max-chars"),
    beep: $("beep"),
    voiceSelect: $("voice-select"),
    voicePath: $("voice-path"),
    voicesDir: $("voices-dir"),
    catalogList: $("catalog-list"),
    voicesEmpty: $("voices-empty"),
    voicesPanel: $("voices-panel"),
    voiceSummary: $("voice-summary"),
    previewVoiceBtn: $("preview-voice"),
    refreshVoicesBtn: $("refresh-voices"),
    configPath: $("config-path"),
    status: $("status"),
    saveBtn: $("save-btn"),
    cancelBtn: $("cancel-btn"),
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
  let currentHotkey = "Ctrl+Alt+R";
  let currentVoicePath = "";
  let catalog = [];
  let downloads = new Map();
  let downloadBusy = false;
  const cancelRequested = new Set();
  let didInitialFocus = false;

  const formatSpeed = (value) => `${Number(value).toFixed(2)}×`;
  const formatVolume = (value) => `${Math.round(Number(value) * 100)}%`;

  function errorText(err) {
    if (typeof err === "string") return err;
    if (err && typeof err.message === "string") return err.message;
    return String(err);
  }

  function setStatus(message, kind = "") {
    els.status.textContent = message;
    els.status.className = kind ? `status ${kind}` : "status";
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

  function voiceLabel(path) {
    return path.split(/[\\/]/).pop() || path;
  }

  function populateVoices(voices, selected) {
    els.voiceSelect.replaceChildren();
    const seen = new Set();

    for (const voice of voices ?? []) {
      if (!voice?.path || seen.has(voice.path)) continue;
      seen.add(voice.path);
      const option = document.createElement("option");
      option.value = voice.path;
      option.textContent = voice.name || voice.fileName || voiceLabel(voice.path);
      option.title = voice.path;
      els.voiceSelect.append(option);
    }

    if (selected && !seen.has(selected)) {
      const option = document.createElement("option");
      option.value = selected;
      option.textContent = voiceLabel(selected);
      option.title = selected;
      els.voiceSelect.append(option);
    }

    if (selected) els.voiceSelect.value = selected;
    if (!els.voiceSelect.value && els.voiceSelect.options.length > 0) {
      els.voiceSelect.selectedIndex = 0;
    }

    els.voicePath.textContent = els.voiceSelect.value || "No voices found.";
  }

  function setPreviewing(value) {
    busy = value;
    els.previewVoiceBtn.disabled = value;
    els.refreshVoicesBtn.disabled = value;
    els.saveBtn.disabled = value;
    els.voiceSelect.disabled = value;
    els.previewVoiceBtn.textContent = value ? "Previewing…" : "Preview";
  }

  function renderView(view) {
    currentHotkey = view.hotkey;
    currentVoicePath = view.voiceModelPath;
    renderHotkey(view.hotkey);
    els.speed.value = String(view.speed);
    els.volume.value = String(view.volume);
    els.maxChars.value = String(view.maxChars);
    els.beep.checked = Boolean(view.beep);
    els.speedValue.textContent = formatSpeed(view.speed);
    els.volumeValue.textContent = formatVolume(view.volume);
    populateVoices(view.voices, view.voiceModelPath);
    catalog = view.catalog ?? [];
    renderCatalog();
    els.voicesDir.textContent = view.voicesDir;
    els.configPath.textContent = view.version
      ? `SpeakIt ${view.version} · Config: ${view.configPath}`
      : `Config: ${view.configPath}`;
    dirty = false;
  }

  const formatBytes = (bytes) => `${(Number(bytes || 0) / (1024 * 1024)).toFixed(1)} MB`;

  function catalogName(id) {
    const entry = catalog.find((voice) => voice.id === id);
    return entry ? entry.name : id;
  }

  function downloadState(id) {
    return downloads.get(id) || { state: "idle" };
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

  async function openLink(url) {
    if (!invoke) return;
    try {
      await invoke("open_link", { url });
    } catch (err) {
      setStatus(errorText(err), "error");
    }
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

  function renderCatalog() {
    if (!els.catalogList) return;
    els.catalogList.replaceChildren();

    const installedCount = catalog.filter((voice) => voice.installed).length;
    els.voiceSummary.textContent =
      installedCount === 0 ? "None installed" : `${installedCount} installed`;
    els.voicesEmpty.hidden = installedCount > 0;

    for (const voice of catalog) {
      const item = document.createElement("li");
      item.className = "catalog-item";

      const title = document.createElement("p");
      title.className = "catalog-title";
      const name = document.createElement("strong");
      name.textContent = voice.name;
      const meta = document.createElement("span");
      meta.className = "catalog-meta";
      meta.textContent = `${voice.language}, ${voice.quality} · ${formatBytes(voice.sizeBytes)}`;
      title.append(name, meta);

      const links = document.createElement("p");
      links.className = "catalog-links";
      links.append(document.createTextNode(voice.license ? `${voice.license} · ` : "Licence not stated · "));
      if (voice.licenseUrl) links.append(linkNode("Licence", voice.licenseUrl));
      if (voice.licenseUrl && voice.homepage) links.append(document.createTextNode(" · "));
      if (voice.homepage) links.append(linkNode("Source", voice.homepage));

      const actions = document.createElement("div");
      actions.className = "catalog-actions";
      const progress = downloadState(voice.id);
      const running = progress.state === "downloading" || progress.state === "verifying";
      const inUse = Boolean(
        voice.installedPath && voice.installedPath === currentVoicePath,
      );

      if (voice.installed) {
        actions.append(
          actionButton(inUse ? "In use" : "Use", "btn btn-small", () => useVoice(voice.installedPath), inUse),
        );
      } else if (running) {
        actions.append(actionButton("Cancel", "btn btn-small", () => cancelDownload(voice.id)));
      } else {
        actions.append(
          actionButton(
            progress.state === "failed" ? "Retry" : "Download",
            "btn btn-small btn-primary",
            () => downloadVoice(voice.id),
            downloadBusy,
          ),
        );
      }

      if (voice.sampleUrl && !running) {
        actions.append(actionButton("Sample", "btn btn-small", () => playSample(voice.id)));
      }

      item.append(title, links, actions);

      if (running) {
        const percent = progress.total
          ? Math.min(100, Math.round((progress.downloaded / progress.total) * 100))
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
            : `${formatBytes(progress.downloaded)} / ${formatBytes(progress.total)}`;
        wrap.append(track, label);
        item.append(wrap);
      } else if (progress.state === "failed" && progress.message) {
        const error = document.createElement("p");
        error.className = "catalog-error";
        error.textContent = progress.message;
        item.append(error);
      }

      els.catalogList.append(item);
    }
  }

  async function useVoice(path) {
    if (!invoke || !path) return;
    setStatus("Loading voice…");
    try {
      const view = await invoke("select_voice", { path });
      renderView(view);
      setStatus("Voice selected. Reads use it now.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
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
      await useVoice(outcome.modelPath);
      setStatus(`Downloaded ${catalogName(id)}. Reads use it now.`, "ok");
    } catch (err) {
      if (cancelRequested.has(id)) {
        cancelRequested.delete(id);
        downloads.set(id, { state: "idle" });
        setStatus("Download cancelled. No files were kept.", "");
      } else {
        downloads.set(id, { state: "failed", message: errorText(err) });
        setStatus(errorText(err), "error");
      }
    } finally {
      downloadBusy = false;
      renderCatalog();
    }
  }

  async function cancelDownload(id) {
    if (!invoke) return;
    cancelRequested.add(id);
    try {
      await invoke("cancel_download", { id });
      downloads.set(id, { state: "idle" });
      setStatus("Download cancelled. No files were kept.", "");
    } catch (err) {
      cancelRequested.delete(id);
      setStatus(errorText(err), "error");
    }
    renderCatalog();
  }

  async function playSample(id) {
    if (!invoke) return;
    setStatus(`Playing the ${catalogName(id)} sample…`);
    try {
      await invoke("preview_sample", { id });
      setStatus("Sample finished.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    }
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
      if (!didInitialFocus) {
        didInitialFocus = true;
        const installed = Array.isArray(view.voices) ? view.voices : [];
        const currentUsable =
          view.voiceModelPath && installed.some((voice) => voice.path === view.voiceModelPath);
        if (!currentUsable) {
          els.voicesPanel?.scrollIntoView({ block: "start" });
        }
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
      event.stopPropagation();

      currentHotkey = [...modifiers, key].join("+");
      dirty = true;
      renderHotkey(currentHotkey);
      stopRecording();
      setStatus("Hotkey captured. Click Save changes to apply it.", "ok");
    },
    true,
  );

  els.speed.addEventListener("input", () => {
    els.speedValue.textContent = formatSpeed(els.speed.value);
    dirty = true;
  });

  els.volume.addEventListener("input", () => {
    els.volumeValue.textContent = formatVolume(els.volume.value);
    dirty = true;
  });

  els.maxChars.addEventListener("input", () => {
    dirty = true;
  });

  els.beep.addEventListener("change", () => {
    dirty = true;
  });

  els.voiceSelect.addEventListener("change", () => {
    els.voicePath.textContent = els.voiceSelect.value || "No voices found.";
    dirty = true;
  });

  els.refreshVoicesBtn.addEventListener("click", async () => {
    if (!invoke || busy) return;
    const selected = els.voiceSelect.value || currentVoicePath;
    els.refreshVoicesBtn.disabled = true;
    els.refreshVoicesBtn.textContent = "Scanning…";
    setStatus("");

    try {
      const list = await invoke("list_voices");
      populateVoices(list.voices, selected);
      els.voicesDir.textContent = list.voicesDir;
      const count = list.voices?.length ?? 0;
      setStatus(
        count === 0
          ? "No voices found. Add a .onnx file and its .onnx.json sidecar, then Refresh."
          : `Found ${count} voice${count === 1 ? "" : "s"}.`,
        count === 0 ? "error" : "ok",
      );
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      els.refreshVoicesBtn.disabled = busy;
      els.refreshVoicesBtn.textContent = "Refresh";
    }
  });

  els.previewVoiceBtn.addEventListener("click", async () => {
    if (!invoke || busy) return;
    const path = els.voiceSelect.value;
    if (!path) {
      setStatus("Choose a voice first.", "error");
      return;
    }

    setStatus("Loading voice…");
    setPreviewing(true);

    try {
      await invoke("preview_voice", { path });
      setStatus("Preview finished.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      setPreviewing(false);
    }
  });

  els.form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (recording) stopRecording();
    setStatus("");

    const maxChars = Number(els.maxChars.value);
    if (!Number.isInteger(maxChars) || maxChars < 1) {
      setStatus("Max characters must be a whole number of 1 or more.", "error");
      els.maxChars.focus();
      return;
    }

    els.saveBtn.disabled = true;
    els.saveBtn.textContent = "Saving…";

    const voicePath = els.voiceSelect.value;
    if (!voicePath) {
      setStatus("Choose a voice before saving.", "error");
      els.saveBtn.disabled = false;
      els.saveBtn.textContent = "Save changes";
      return;
    }

    try {
      const view = await invoke("save_settings", {
        input: {
          hotkey: currentHotkey,
          speed: Number(els.speed.value),
          volume: Number(els.volume.value),
          maxChars,
          beep: els.beep.checked,
          voiceModelPath: voicePath,
        },
      });
      renderView(view);
      setStatus("Saved. Changes apply to the next read.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      els.saveBtn.disabled = false;
      els.saveBtn.textContent = "Save changes";
    }
  });

  els.cancelBtn.addEventListener("click", async () => {
    if (recording) stopRecording();
    if (!invoke) return;
    try {
      await invoke("close_settings");
    } catch (err) {
      setStatus(errorText(err), "error");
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
        const percent = Math.min(100, Math.round((update.downloaded / update.total) * 100));
        setStatus(`Downloading ${catalogName(update.id)}… ${percent}%`);
      } else if (update.state === "verifying") {
        setStatus(`Checking ${catalogName(update.id)}…`);
      }
    }).catch(() => {});
  }

  load();
})();
