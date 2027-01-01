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
    dictationHotkeyDisplay: $("dictation-hotkey-display"),
    dictationHotkeyHint: $("dictation-hotkey-hint"),
    dictationRecordBtn: $("dictation-record-btn"),
    hotkeyPanels: $("hotkey-panels"),
    generalHotkeySlot: $("general-hotkey-slot"),
    dictationHotkeySlot: $("dictation-hotkey-slot"),
    dictationModelList: $("dictation-model-list"),
    dictationSummary: $("dictation-summary"),
    modelsPath: $("models-path"),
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
    voiceSummary: $("voice-summary"),
    refreshVoicesBtn: $("refresh-voices"),
    voicesDir: $("voices-dir"),
    status: $("status"),
    saveBtn: $("save-btn"),
    cancelBtn: $("cancel-btn"),
    dirtyIndicator: $("dirty-indicator"),
    aboutVersion: $("about-version"),
    configPath: $("config-path"),
    voicesPath: $("voices-path"),
    autostart: $("autostart"),
    resetBtn: $("reset-btn"),
    resetConfirm: $("reset-confirm"),
    resetCancelBtn: $("reset-cancel-btn"),
    resetConfirmBtn: $("reset-confirm-btn"),
    sentencePause: $("sentence-pause"),
    sentencePauseValue: $("sentence-pause-value"),
    dictationModeInputs: [...document.querySelectorAll('input[name="dictation-mode"]')],
    dictationMicrophone: $("dictation-microphone"),
    dictationSoundCue: $("dictation-sound-cue"),
    dictationTrailingSpace: $("dictation-trailing-space"),
    dictationOutputInputs: [...document.querySelectorAll('input[name="dictation-output"]')],
    dictationStepStart: $("dictation-step-start"),
    dictationStepStop: $("dictation-step-stop"),
    hudEnabled: $("hud-enabled"),
    hudPositionInputs: [...document.querySelectorAll('input[name="hud-position"]')],
    downloadedSize: $("downloaded-size"),
    unusedSize: $("unused-size"),
    removeUnusedBtn: $("remove-unused-btn"),
    removeUnusedConfirm: $("remove-unused-confirm"),
    removeUnusedText: $("remove-unused-text"),
    removeUnusedCancelBtn: $("remove-unused-cancel-btn"),
    removeUnusedConfirmBtn: $("remove-unused-confirm-btn"),
    usageModeInputs: [...document.querySelectorAll('input[name="usage-mode"]')],
    headerOffline: $("header-offline"),
    headerOfflineText: $("header-offline-text"),
    readHotkeyPanel: $("read-hotkey-panel"),
    dictationHotkeyPanel: $("dictation-hotkey-panel"),
    themeInputs: [...document.querySelectorAll('input[name="theme"]')],
    pages: [...document.querySelectorAll(".view")],
    views: document.querySelector(".views"),
    navItems: [...document.querySelectorAll(".nav-item")],
  };

  const ABOUT_LINKS = {
    source: "https://github.com/nabeel-workspace/speakit",
    issues: "https://github.com/nabeel-workspace/speakit/issues/new/choose",
    license: "https://github.com/nabeel-workspace/speakit/blob/main/LICENSE",
    notices:
      "https://github.com/nabeel-workspace/speakit/blob/main/THIRD_PARTY_NOTICES.md",
    security: "https://github.com/nabeel-workspace/speakit/blob/main/SECURITY.md",
  };

  const DEFAULT_HINT =
    "Select text, press this to hear it. Click Record, then press a combination with at least one modifier. Esc cancels.";
  const DICTATION_HINT =
    "Click Record, then press a combination with at least one modifier. Esc cancels. Hold or tap it according to the dictation mode.";
  const MAX_CHARS_MESSAGE =
    "Max characters must be a whole number of 1 or more.";
  const THEME_KEY = "speakit-theme";
  const themeQuery = window.matchMedia("(prefers-color-scheme: dark)");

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
  let activeRecorder = null;
  let dirty = false;
  let busy = false;
  let sampleBusy = false;
  let currentHotkey = "Ctrl+Alt+R";
  let currentDictationHotkey = "Ctrl+Alt+D";
  let currentDictationModel = "base.en";
  let currentDictationMode = "hold";
  let currentDictationOutput = "paste";
  let currentUsageMode = "both";
  let savedUsageMode = "both";
  let currentPage = "general";
  let currentHudPosition = "top";
  let currentMicrophone = "";
  let microphones = [];
  let storage = { downloadedBytes: 0, unusedBytes: 0, unusedFiles: 0 };
  let resetBusy = false;
  let removeBusy = false;
  let dictationModels = [];
  let dictationModelsDir = "";
  let currentVoicePath = "";
  let savedTheme = "system";
  let currentTheme = "system";
  let catalog = [];
  let installedVoices = [];
  let downloads = new Map();
  let modelDownloads = new Map();
  let downloadBusy = false;
  let previewPath = "";
  let maxCharsTouched = false;
  const cancelRequested = new Set();
  let didInitialView = false;

  const RECORDERS = {
    read: {
      button: els.recordBtn,
      display: els.hotkeyDisplay,
      hint: els.hotkeyHint,
      defaultHint: DEFAULT_HINT,
      otherHotkey: () => currentDictationHotkey,
      setHotkey: (value) => {
        currentHotkey = value;
      },
      capturedMessage: "Hotkey captured. Save changes to apply it.",
    },
    dictation: {
      button: els.dictationRecordBtn,
      display: els.dictationHotkeyDisplay,
      hint: els.dictationHotkeyHint,
      defaultHint: DICTATION_HINT,
      otherHotkey: () => currentHotkey,
      setHotkey: (value) => {
        currentDictationHotkey = value;
      },
      capturedMessage: "Dictation hotkey captured. Save changes to apply it.",
    },
  };

  const formatSpeed = (value) => `${Number(value).toFixed(2)}×`;
  const formatVolume = (value) => `${Math.round(Number(value) * 100)}%`;
  const formatBytes = (bytes) =>
    `${(Number(bytes || 0) / (1024 * 1024)).toFixed(1)} MB`;
  const formatStorageSize = (bytes) => {
    const value = Math.max(0, Number(bytes) || 0);
    if (value < 1024) return `${value} B`;
    if (value < 1024 * 1024) return `${(value / 1024).toFixed(1)} KB`;
    if (value < 1024 * 1024 * 1024) {
      return `${(value / (1024 * 1024)).toFixed(1)} MB`;
    }
    return `${(value / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  };
  const unusedFileLabel = (count) =>
    `${count} file${count === 1 ? "" : "s"}`;
  const choiceValue = (value, allowed, fallback) =>
    allowed.includes(value) ? value : fallback;
  const readingEnabled = () =>
    currentUsageMode === "both" || currentUsageMode === "reading";
  const dictationEnabled = () =>
    currentUsageMode === "both" || currentUsageMode === "dictation";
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

  function resolveTheme(theme) {
    if (theme === "light" || theme === "dark") return theme;
    return themeQuery.matches ? "dark" : "light";
  }

  function applyTheme(theme) {
    document.documentElement.dataset.theme = resolveTheme(theme);
  }

  function rememberTheme(theme) {
    // The head script reads this before the first paint, so a dark window never
    // flashes white while `get_settings` is still in flight.
    try {
      if (theme === "system") localStorage.removeItem(THEME_KEY);
      else localStorage.setItem(THEME_KEY, theme);
    } catch {
      // The window still works without the pre-paint hint.
    }
  }

  function markRadioChoice(input) {
    const option = input.closest(".theme-option");
    if (option) option.dataset.checked = input.checked ? "true" : "false";
  }

  function markRadioGroup(inputs) {
    for (const input of inputs) markRadioChoice(input);
  }

  function setRadioValue(inputs, value) {
    for (const input of inputs) {
      input.checked = input.value === value;
      markRadioChoice(input);
    }
  }

  function markThemeChoice() {
    markRadioGroup(els.themeInputs);
  }

  function closeResetConfirm() {
    els.resetConfirm.hidden = true;
    els.resetBtn.hidden = false;
  }

  function closeRemoveConfirm() {
    els.removeUnusedConfirm.hidden = true;
    els.removeUnusedBtn.hidden = false;
  }

  function populateMicrophones(selected) {
    const value = String(selected ?? "").trim();
    const names = [];
    for (const raw of Array.isArray(microphones) ? microphones : []) {
      const name = String(raw ?? "").trim();
      if (
        name &&
        !names.some((existing) => existing.toLowerCase() === name.toLowerCase())
      ) {
        names.push(name);
      }
    }

    const select = els.dictationMicrophone;
    select.replaceChildren();
    const defaultOption = document.createElement("option");
    defaultOption.value = "";
    defaultOption.textContent = "Default (system microphone)";
    select.append(defaultOption);

    for (const name of names) {
      const option = document.createElement("option");
      option.value = name;
      option.textContent = name;
      select.append(option);
    }

    let matched = "";
    if (value) {
      const found = names.find(
        (name) => name.toLowerCase() === value.toLowerCase(),
      );
      if (found) {
        matched = found;
      } else {
        const option = document.createElement("option");
        option.value = value;
        option.textContent = `${value} (not connected)`;
        select.append(option);
        matched = value;
      }
    }
    select.value = matched;
    currentMicrophone = matched;
  }

  function renderStorage() {
    els.downloadedSize.textContent = formatStorageSize(storage.downloadedBytes);
    els.unusedSize.textContent =
      storage.unusedFiles === 0
        ? "None"
        : `${formatStorageSize(storage.unusedBytes)} · ${unusedFileLabel(storage.unusedFiles)}`;
    els.removeUnusedText.textContent = `Remove ${unusedFileLabel(storage.unusedFiles)} (${formatStorageSize(storage.unusedBytes)})? The voice and model in use, and files added by hand, are kept.`;
    if (storage.unusedFiles === 0) closeRemoveConfirm();
    updateStorageActions();
  }

  function applyStorageSummary(view) {
    if (typeof view?.downloadedBytes === "number") {
      storage.downloadedBytes = view.downloadedBytes;
    }
    if (typeof view?.unusedBytes === "number") {
      storage.unusedBytes = view.unusedBytes;
    }
    if (typeof view?.unusedFiles === "number") {
      storage.unusedFiles = view.unusedFiles;
    }
    renderStorage();
  }

  function updateStorageActions() {
    const blocked = busy || resetBusy || removeBusy;
    els.resetBtn.disabled = blocked;
    els.resetConfirmBtn.disabled = blocked;
    els.resetCancelBtn.disabled = resetBusy;
    els.removeUnusedBtn.disabled =
      storage.unusedFiles === 0 || blocked || downloadBusy;
    els.removeUnusedBtn.title =
      storage.unusedFiles === 0
        ? "No unused downloaded files."
        : downloadBusy
          ? "Cancel the running download first."
          : "";
    els.removeUnusedConfirmBtn.disabled =
      storage.unusedFiles === 0 || blocked || downloadBusy;
    els.removeUnusedCancelBtn.disabled = removeBusy;
  }

  function updateDictationGuide() {
    if (!els.dictationStepStart || !els.dictationStepStop) return;
    const toggle = currentDictationMode === "toggle";
    const copyOnly = currentDictationOutput === "clipboard";
    els.dictationStepStart.textContent = toggle
      ? "Press your dictation hotkey and speak."
      : "Hold your dictation hotkey and speak.";
    const stopText = toggle ? "Press it again to stop." : "Release the hotkey.";
    els.dictationStepStop.textContent = copyOnly
      ? `${stopText} The text is copied to your clipboard and left there.`
      : `${stopText} The text is pasted at the cursor and your clipboard is put back.`;
  }

  function renderTheme(theme) {
    const choice =
      theme === "light" || theme === "dark" || theme === "system"
        ? theme
        : "system";
    savedTheme = choice;
    currentTheme = choice;
    for (const input of els.themeInputs) {
      input.checked = input.value === choice;
    }
    markThemeChoice();
    applyTheme(choice);
    rememberTheme(choice);
  }

  function applyUsageMode() {
    const reading = readingEnabled();
    const dictation = dictationEnabled();

    for (const [page, enabled] of [
      ["reading", reading],
      ["dictation", dictation],
    ]) {
      const nav = els.navItems.find((item) => item.dataset.page === page);
      if (nav) nav.hidden = !enabled;
    }
    if (els.readHotkeyPanel) els.readHotkeyPanel.hidden = !reading;
    if (els.dictationHotkeyPanel) els.dictationHotkeyPanel.hidden = !dictation;

    if (els.headerOffline) {
      const label =
        reading && dictation
          ? "Offline: Reading & dictation"
          : reading
            ? "Offline: Reading"
            : "Offline: Dictation";
      if (els.headerOfflineText) {
        els.headerOfflineText.textContent = label;
      } else {
        els.headerOffline.textContent = label;
      }
      els.headerOffline.title =
        reading && dictation
          ? "Reading and dictation run on this PC with no network after a download."
          : reading
            ? "Reading runs on this PC with no network after the voice download."
            : "Dictation runs on this PC with no network after the model download.";
    }

    if (
      (currentPage === "reading" && !reading) ||
      (currentPage === "dictation" && !dictation)
    ) {
      showPage("general");
    }
    validateMaxChars();
    syncActions();
  }

  function showPage(page) {
    if (page === "reading" && !readingEnabled()) page = "general";
    if (page === "dictation" && !dictationEnabled()) page = "general";
    if (!els.pages.some((view) => view.id === `view-${page}`)) return;
    currentPage = page;

    const hotkeySlot =
      page === "dictation"
        ? els.dictationHotkeySlot
        : page === "general"
          ? els.generalHotkeySlot
          : null;
    if (hotkeySlot && els.hotkeyPanels.parentElement !== hotkeySlot) {
      hotkeySlot.append(els.hotkeyPanels);
    }

    for (const view of els.pages) {
      view.hidden = view.id !== `view-${page}`;
    }
    for (const item of els.navItems) {
      if (item.dataset.page === page) {
        item.setAttribute("aria-current", "page");
      } else {
        item.removeAttribute("aria-current");
      }
    }

    els.views.scrollTop = 0;
  }

  function maxCharsValue() {
    const raw = els.maxChars.value.trim();
    if (!/^\d+$/.test(raw)) return null;
    const value = Number(raw);
    return Number.isInteger(value) && value >= 1 ? value : null;
  }

  function validateMaxChars(force = false) {
    const reading = readingEnabled();
    const raw = els.maxChars.value.trim();
    const valid = !reading || maxCharsValue() !== null;
    els.maxChars.setAttribute("aria-invalid", valid ? "false" : "true");

    const readingNav = els.navItems.find(
      (item) => item.dataset.page === "reading",
    );
    if (readingNav) readingNav.dataset.invalid = valid ? "false" : "true";

    const show = reading && !valid && (force || maxCharsTouched || raw.length > 0);
    els.maxCharsError.hidden = !show;
    els.maxCharsError.textContent = show
      ? "Enter a whole number of 1 or more."
      : "";

    if (show) {
      setStatus(MAX_CHARS_MESSAGE, "error");
    } else if (els.status.textContent === MAX_CHARS_MESSAGE) {
      setStatus("");
    }

    return valid;
  }

  function syncActions() {
    const reading = readingEnabled();
    const dictation = dictationEnabled();
    const valid = !reading || maxCharsValue() !== null;
    const hotkeysReady =
      (!reading || Boolean(currentHotkey)) &&
      (!dictation ||
        (Boolean(currentDictationHotkey) && Boolean(currentDictationModel))) &&
      !(reading && dictation && hotkeysConflict(currentHotkey, currentDictationHotkey));
    const voiceReady = !reading || Boolean(currentVoicePath);
    const blocked = busy || resetBusy || removeBusy;
    const canSave = dirty && !blocked && valid && hotkeysReady && voiceReady;
    els.saveBtn.disabled = !canSave;
    if (!voiceReady) {
      els.saveBtn.title = "Choose a voice first.";
    } else if (!valid) {
      els.saveBtn.title = "Fix the highlighted field first.";
    } else if (!hotkeysReady) {
      if (dictation && !currentDictationModel) {
        els.saveBtn.title = "Choose a dictation model first.";
      } else if (reading && !currentHotkey) {
        els.saveBtn.title = "Set a read hotkey first.";
      } else if (dictation && !currentDictationHotkey) {
        els.saveBtn.title = "Set a dictation hotkey first.";
      } else {
        els.saveBtn.title = "Read and dictation hotkeys must be different.";
      }
    } else {
      els.saveBtn.title = "";
    }
    els.dirtyIndicator.hidden = !dirty;
    updateStorageActions();
  }

  function setDirty(value) {
    dirty = Boolean(value);
    syncActions();
  }

  function renderHotkey(display, hotkey) {
    display.replaceChildren();
    display.setAttribute("aria-label", hotkey);
    hotkey.split("+").forEach((part, index) => {
      if (index > 0) {
        const plus = document.createElement("span");
        plus.className = "plus";
        plus.textContent = "+";
        display.append(plus);
      }
      const key = document.createElement("kbd");
      key.textContent = part;
      display.append(key);
    });
  }

  function normalizeHotkey(hotkey) {
    const tokens = String(hotkey ?? "")
      .split("+")
      .map((part) => part.trim().toLowerCase())
      .filter(Boolean);
    const modifierAliases = {
      ctrl: "ctrl",
      control: "ctrl",
      cmdorctrl: "ctrl",
      cmdorcontrol: "ctrl",
      commandorcontrol: "ctrl",
      commandorctrl: "ctrl",
      alt: "alt",
      option: "alt",
      shift: "shift",
      super: "super",
      cmd: "super",
      command: "super",
    };
    const modifiers = [];
    const keys = [];
    for (const token of tokens) {
      if (modifierAliases[token]) modifiers.push(modifierAliases[token]);
      else keys.push(token);
    }
    modifiers.sort();
    return [...new Set(modifiers), ...keys].join("+");
  }

  function hotkeysConflict(first, second) {
    return Boolean(first) && Boolean(second) && normalizeHotkey(first) === normalizeHotkey(second);
  }

  function modelDownloadState(id) {
    return modelDownloads.get(id) || { state: "idle" };
  }

  function dictationModelName(id) {
    const entry = dictationModels.find((model) => model.id === id);
    return entry ? entry.name : id;
  }

  function progressPercent(progress) {
    return progress.total
      ? Math.min(
          100,
          Math.round((progress.downloaded / progress.total) * 100),
        )
      : 0;
  }

  function installedTag() {
    const tag = document.createElement("span");
    tag.className = "tag tag-success";
    tag.textContent = "Installed";
    return tag;
  }

  function appendDownloadProgress(item, progress) {
    const running =
      progress.state === "downloading" || progress.state === "verifying";
    if (running) {
      const percent = progressPercent(progress);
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
  }

  function renderDictationModels() {
    els.dictationModelList.replaceChildren();
    const selected = dictationModels.find((model) => model.id === currentDictationModel);
    const ready = Boolean(selected && selected.installed);
    els.dictationSummary.textContent = ready
      ? "Ready"
      : dictationModels.some((model) => model.installed)
        ? "Download selected model"
        : "Download needed";
    els.dictationSummary.className = ready ? "tag tag-success" : "tag tag-muted";

    for (const model of dictationModels) {
      const item = document.createElement("li");
      item.className = "voice-card model-card";
      item.dataset.selected = model.id === currentDictationModel ? "true" : "false";

      const radio = document.createElement("input");
      radio.type = "radio";
      radio.className = "model-radio";
      radio.name = "dictation-model";
      radio.value = model.id;
      radio.id = `dictation-model-${model.id.replace(/[^a-zA-Z0-9_-]/g, "-")}`;
      radio.checked = model.id === currentDictationModel;
      radio.setAttribute("aria-label", `Use ${model.name}`);
      radio.addEventListener("change", () => {
        if (!radio.checked) return;
        currentDictationModel = model.id;
        renderDictationModels();
        syncActions();
        setDirty(true);
        setStatus(`${model.name} selected. Save changes to use it.`, "ok");
      });

      const info = document.createElement("div");
      info.className = "voice-info";

      const title = document.createElement("div");
      title.className = "voice-title";
      const label = document.createElement("label");
      label.htmlFor = radio.id;
      const name = document.createElement("strong");
      name.textContent = model.name;
      label.append(name);
      title.append(label);
      if (model.installed) title.append(installedTag());

      const description = document.createElement("p");
      description.className = "voice-meta";
      description.textContent = model.description;

      const meta = document.createElement("p");
      meta.className = "voice-meta";
      meta.textContent = [formatBytes(model.sizeBytes), "English"]
        .filter(Boolean)
        .join(" · ");

      const links = document.createElement("p");
      links.className = "voice-links";
      links.append(document.createTextNode(model.license || "Licence not stated"));
      if (model.homepage) {
        links.append(document.createTextNode(" · "));
        links.append(linkNode("Source", model.homepage));
      }

      info.append(title, description, meta, links);

      const actions = document.createElement("div");
      actions.className = "voice-actions";
      const progress = modelDownloadState(model.id);
      const running =
        progress.state === "downloading" || progress.state === "verifying";

      if (running) {
        actions.append(
          actionButton("Cancel", "btn btn-small", () =>
            cancelDownload(model.id, true),
          ),
        );
      } else if (!model.installed) {
        actions.append(
          actionButton(
            progress.state === "failed" ? "Retry" : "Download",
            "btn btn-small btn-primary",
            () => downloadModel(model.id),
            downloadBusy || busy,
          ),
        );
      }

      item.append(radio, info, actions);
      appendDownloadProgress(item, progress);

      els.dictationModelList.append(item);
    }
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
      if (voice.installed) title.append(installedTag());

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
      appendDownloadProgress(item, progress);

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
    if (!invoke || !url) return;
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

  async function runDownload({ id, store, command, label, onSuccess }) {
    if (!invoke || downloadBusy) return;
    downloadBusy = true;
    cancelRequested.delete(id);
    store.set(id, { state: "downloading", downloaded: 0, total: 0 });
    renderVoices();
    renderDictationModels();
    setStatus(`Downloading ${label(id)}…`);

    try {
      const outcome = await invoke(command, { id });
      cancelRequested.delete(id);
      store.set(id, { state: "installed" });
      downloadBusy = false;
      await onSuccess(outcome);
    } catch (err) {
      if (cancelRequested.has(id)) {
        cancelRequested.delete(id);
        store.set(id, { state: "idle" });
        setStatus("Download cancelled. No files were kept.");
      } else {
        store.set(id, { state: "failed", message: errorText(err) });
        setStatus(errorText(err), "error");
      }
    } finally {
      downloadBusy = false;
      renderVoices();
      renderDictationModels();
      syncActions();
    }
  }

  async function downloadVoice(id) {
    await runDownload({
      id,
      store: downloads,
      command: "download_voice",
      label: catalogName,
      onSuccess: (outcome) =>
        useVoice(
          outcome.modelPath,
          `Downloaded ${catalogName(id)}. Reads use it now.`,
        ),
    });
  }

  async function refreshDictation() {
    if (!invoke) return;
    try {
      const view = await invoke("get_settings");
      applyDictationState(view);
      applyStorageSummary(view);
    } catch {
      renderDictationModels();
    }
  }

  async function downloadModel(id) {
    await runDownload({
      id,
      store: modelDownloads,
      command: "download_dictation_model",
      label: dictationModelName,
      onSuccess: async (outcome) => {
        const entry = dictationModels.find((model) => model.id === id);
        if (entry) {
          entry.installed = true;
          entry.installedPath = outcome?.modelPath || entry.installedPath;
        }
        setStatus(
          `Downloaded ${dictationModelName(id)}. It is ready for dictation.`,
          "ok",
        );
        await refreshDictation();
      },
    });
  }

  async function cancelDownload(id, isModel = false) {
    if (!invoke) return;
    cancelRequested.add(id);
    try {
      await invoke("cancel_download", { id });
      if (isModel) modelDownloads.set(id, { state: "idle" });
      else downloads.set(id, { state: "idle" });
      setStatus("Download cancelled. No files were kept.");
    } catch (err) {
      cancelRequested.delete(id);
      setStatus(errorText(err), "error");
    }
    renderCatalog();
    renderDictationModels();
    syncActions();
  }

  function progressListener(store, label) {
    return (event) => {
      const update = event?.payload;
      if (!update?.id) return;
      store.set(update.id, update);
      renderVoices();
      renderDictationModels();
      if (update.state === "downloading" && update.total) {
        const percent = progressPercent(update);
        setStatus(`Downloading ${label(update.id)}… ${percent}%`);
      } else if (update.state === "verifying") {
        setStatus(`Checking ${label(update.id)}…`);
      }
    };
  }

  async function rescan() {
    if (!invoke || busy) return;
    els.refreshVoicesBtn.disabled = true;
    els.refreshVoicesBtn.textContent = "Scanning…";
    setStatus("");

    try {
      // get_settings rescans both folders and refreshes catalog install state.
      // Only the voice and model state are applied, so unsaved edits survive.
      const view = await invoke("get_settings");
      applyVoiceState(view);
      applyDictationState(view);
      const count = installedVoices.length;
      setStatus(
        count === 0
          ? "No voices found. Add a model and its sidecar, then Rescan voices."
          : `Found ${count} voice${count === 1 ? "" : "s"}.`,
        count === 0 ? "error" : "ok",
      );
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      els.refreshVoicesBtn.disabled = false;
      els.refreshVoicesBtn.textContent = "Rescan voices";
    }
  }

  function applyDictationState(view) {
    if (Array.isArray(view?.dictationModels)) {
      dictationModels = view.dictationModels;
    }
    if (typeof view?.dictationModelsDir === "string") {
      dictationModelsDir = view.dictationModelsDir;
      els.modelsPath.textContent = dictationModelsDir || "Unavailable";
      els.modelsPath.title = dictationModelsDir || "";
    }
    renderDictationModels();
  }

  function renderView(view) {
    closeResetConfirm();
    closeRemoveConfirm();
    currentHotkey = view.hotkey;
    currentDictationHotkey = view.dictationHotkey || "Ctrl+Alt+D";
    currentDictationModel = view.dictationModel || "base.en";
    currentDictationMode = choiceValue(
      view.dictationMode,
      ["hold", "toggle"],
      "hold",
    );
    currentDictationOutput = choiceValue(
      view.dictationOutput,
      ["paste", "clipboard"],
      "paste",
    );
    currentUsageMode = choiceValue(
      view.usageMode,
      ["both", "reading", "dictation"],
      "both",
    );
    savedUsageMode = currentUsageMode;
    currentHudPosition = choiceValue(
      view.hudPosition,
      ["top", "cursor", "bottom"],
      "top",
    );
    dictationModels = Array.isArray(view.dictationModels)
      ? view.dictationModels
      : [];
    dictationModelsDir = view.dictationModelsDir || "";
    currentVoicePath = view.voiceModelPath || "";
    renderHotkey(els.hotkeyDisplay, view.hotkey);
    renderHotkey(els.dictationHotkeyDisplay, currentDictationHotkey);
    els.speed.value = String(view.speed);
    els.volume.value = String(view.volume);
    els.maxChars.value = String(view.maxChars);
    els.beep.checked = Boolean(view.beep);
    els.autostart.checked = Boolean(view.autostart);
    renderTheme(view.theme);
    els.speedValue.textContent = formatSpeed(view.speed);
    els.volumeValue.textContent = formatVolume(view.volume);
    const sentencePauseMs = Number(view.sentencePauseMs) || 0;
    els.sentencePause.value = String(sentencePauseMs);
    els.sentencePauseValue.textContent = `${sentencePauseMs} ms`;
    setRadioValue(els.dictationModeInputs, currentDictationMode);
    microphones = Array.isArray(view.microphones) ? view.microphones : [];
    populateMicrophones(view.dictationMicrophone || "");
    els.dictationSoundCue.checked = Boolean(view.dictationSoundCue);
    els.dictationTrailingSpace.checked = Boolean(view.dictationTrailingSpace);
    setRadioValue(els.dictationOutputInputs, currentDictationOutput);
    setRadioValue(els.usageModeInputs, currentUsageMode);
    els.hudEnabled.checked = Boolean(view.hudEnabled);
    setRadioValue(els.hudPositionInputs, currentHudPosition);
    updateDictationGuide();
    applyStorageSummary(view);
    els.appVersion.textContent = view.version ? `v${view.version}` : "";
    els.appVersion.title = view.configPath
      ? `Config: ${view.configPath}`
      : "";
    els.aboutVersion.textContent = view.version ? `v${view.version}` : "v0.0.0";
    els.configPath.textContent = view.configPath || "Unavailable";
    els.configPath.title = view.configPath || "";
    els.voicesPath.textContent = view.voicesDir || "Unavailable";
    els.voicesPath.title = view.voicesDir || "";
    els.modelsPath.textContent = dictationModelsDir || "Unavailable";
    els.modelsPath.title = dictationModelsDir || "";
    catalog = Array.isArray(view.catalog) ? view.catalog : [];
    installedVoices = Array.isArray(view.voices) ? view.voices : [];
    els.voicesDir.textContent = view.voicesDir || "the voices folder";
    maxCharsTouched = false;
    validateMaxChars();
    renderVoices();
    renderDictationModels();
    applyUsageMode();
    setDirty(false);
  }

  function applyVoiceState(view) {
    currentVoicePath = view.voiceModelPath || "";
    catalog = Array.isArray(view.catalog) ? view.catalog : [];
    installedVoices = Array.isArray(view.voices) ? view.voices : [];
    applyStorageSummary(view);
    renderVoices();
    syncActions();
  }

  function applyCleanupState(view) {
    if (typeof view?.voiceModelPath === "string" && view.voiceModelPath) {
      currentVoicePath = view.voiceModelPath;
    }
    if (Array.isArray(view?.catalog)) catalog = view.catalog;
    if (Array.isArray(view?.voices)) installedVoices = view.voices;
    if (Array.isArray(view?.dictationModels)) {
      dictationModels = view.dictationModels;
    }
    if (typeof view?.dictationModelsDir === "string") {
      dictationModelsDir = view.dictationModelsDir;
      els.modelsPath.textContent = dictationModelsDir || "Unavailable";
      els.modelsPath.title = dictationModelsDir || "";
    }
    applyStorageSummary(view);
    renderVoices();
    renderDictationModels();
    syncActions();
  }

  function hasUsableVoice(view) {
    return (
      Boolean(view.voiceModelPath) &&
      installedVoices.some((voice) => samePath(voice.path, view.voiceModelPath))
    );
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

      if (!didInitialView) {
        didInitialView = true;
        if (currentUsageMode === "dictation") showPage("dictation");
        else if (readingEnabled() && !hasUsableVoice(view)) showPage("reading");
        else showPage("general");
      }
    } catch (err) {
      setStatus(errorText(err), "error");
    }
  }

  function startRecording(target = "read") {
    const recorder = RECORDERS[target] || RECORDERS.read;
    recording = true;
    activeRecorder = recorder;
    recorder.button.textContent = "Listening…";
    recorder.button.classList.add("recording");
    recorder.display.classList.add("recording");
    recorder.hint.textContent = "Press the new combination now. Esc cancels.";
    setStatus("");
  }

  function stopRecording(message) {
    const recorder = activeRecorder || RECORDERS.read;
    recording = false;
    activeRecorder = null;
    recorder.button.textContent = "Record";
    recorder.button.classList.remove("recording");
    recorder.display.classList.remove("recording");
    recorder.hint.textContent = recorder.defaultHint;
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
    closeResetConfirm();
    closeRemoveConfirm();
    // Drop an unsaved theme preview; the next open reads the saved value.
    if (currentTheme !== savedTheme) {
      currentTheme = savedTheme;
      for (const input of els.themeInputs) {
        input.checked = input.value === savedTheme;
      }
      markThemeChoice();
      applyTheme(savedTheme);
    }
    if (currentUsageMode !== savedUsageMode) {
      currentUsageMode = savedUsageMode;
      setRadioValue(els.usageModeInputs, savedUsageMode);
      applyUsageMode();
    }
    if (!invoke) return;
    try {
      await invoke("close_settings");
    } catch (err) {
      setStatus(errorText(err), "error");
    }
  }

  for (const item of els.navItems) {
    item.addEventListener("click", () => {
      if (recording) stopRecording();
      showPage(item.dataset.page);
    });
  }

  for (const button of document.querySelectorAll("[data-link]")) {
    button.addEventListener("click", () => openLink(ABOUT_LINKS[button.dataset.link]));
  }

  for (const [target, recorder] of Object.entries(RECORDERS)) {
    recorder.button.addEventListener("click", () => {
      if (recording) stopRecording();
      else startRecording(target);
    });
  }

  window.addEventListener(
    "keydown",
    (event) => {
      if (!recording || event.repeat) return;
      const recorder = activeRecorder || RECORDERS.read;
      const hint = recorder.hint;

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
        hint.textContent = "Add Ctrl, Alt, Shift or Super, then the key.";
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

      const candidate = [...modifiers, key].join("+");
      if (
        readingEnabled() &&
        dictationEnabled() &&
        hotkeysConflict(candidate, recorder.otherHotkey())
      ) {
        hint.textContent =
          "Read and dictation hotkeys must be different. Press another combination.";
        return;
      }

      recorder.setHotkey(candidate);
      renderHotkey(recorder.display, candidate);
      stopRecording();
      setDirty(true);
      setStatus(recorder.capturedMessage, "ok");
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

  els.autostart.addEventListener("change", () => {
    setDirty(true);
  });

  for (const input of els.usageModeInputs) {
    input.addEventListener("change", () => {
      if (!input.checked) return;
      currentUsageMode = input.value;
      markRadioGroup(els.usageModeInputs);
      setStatus("Usage mode selected. Save changes to apply it.", "ok");
      applyUsageMode();
      setDirty(true);
    });
  }

  els.sentencePause.addEventListener("input", () => {
    els.sentencePauseValue.textContent = `${Number(els.sentencePause.value)} ms`;
    setDirty(true);
  });

  for (const input of els.dictationModeInputs) {
    input.addEventListener("change", () => {
      if (!input.checked) return;
      currentDictationMode = input.value;
      markRadioGroup(els.dictationModeInputs);
      updateDictationGuide();
      setDirty(true);
    });
  }

  els.dictationMicrophone.addEventListener("change", () => {
    currentMicrophone = els.dictationMicrophone.value;
    setDirty(true);
  });

  els.dictationSoundCue.addEventListener("change", () => {
    setDirty(true);
  });

  els.dictationTrailingSpace.addEventListener("change", () => {
    setDirty(true);
  });

  for (const input of els.dictationOutputInputs) {
    input.addEventListener("change", () => {
      if (!input.checked) return;
      currentDictationOutput = input.value;
      markRadioGroup(els.dictationOutputInputs);
      updateDictationGuide();
      setDirty(true);
    });
  }

  els.hudEnabled.addEventListener("change", () => {
    setDirty(true);
  });

  for (const input of els.hudPositionInputs) {
    input.addEventListener("change", () => {
      if (!input.checked) return;
      currentHudPosition = input.value;
      markRadioGroup(els.hudPositionInputs);
      setDirty(true);
    });
  }

  els.resetBtn.addEventListener("click", () => {
    if (els.resetBtn.disabled) return;
    els.resetBtn.hidden = true;
    els.resetConfirm.hidden = false;
    els.resetCancelBtn.focus();
  });

  els.resetCancelBtn.addEventListener("click", () => {
    if (resetBusy) return;
    closeResetConfirm();
    els.resetBtn.focus();
  });

  els.resetConfirmBtn.addEventListener("click", async () => {
    if (!invoke || resetBusy) return;
    resetBusy = true;
    els.resetConfirmBtn.textContent = "Resetting…";
    syncActions();
    try {
      const view = await invoke("reset_settings");
      renderView(view);
      setStatus("Settings reset to defaults.", "ok");
    } catch (err) {
      setStatus(errorText(err), "error");
    } finally {
      resetBusy = false;
      els.resetConfirmBtn.textContent = "Reset settings";
      closeResetConfirm();
      syncActions();
    }
  });

  els.removeUnusedBtn.addEventListener("click", () => {
    if (els.removeUnusedBtn.disabled) return;
    renderStorage();
    els.removeUnusedBtn.hidden = true;
    els.removeUnusedConfirm.hidden = false;
    els.removeUnusedCancelBtn.focus();
  });

  els.removeUnusedCancelBtn.addEventListener("click", () => {
    if (removeBusy) return;
    closeRemoveConfirm();
    renderStorage();
    els.removeUnusedBtn.focus();
  });

  els.removeUnusedConfirmBtn.addEventListener("click", async () => {
    if (!invoke || removeBusy) return;
    if (downloadBusy) {
      setStatus(
        "Cancel the running download before removing unused files.",
        "error",
      );
      return;
    }
    if (storage.unusedFiles === 0) {
      closeRemoveConfirm();
      renderStorage();
      return;
    }
    const beforeFiles = storage.unusedFiles;
    const beforeBytes = storage.unusedBytes;
    removeBusy = true;
    els.removeUnusedConfirmBtn.textContent = "Removing…";
    syncActions();
    try {
      const view = await invoke("remove_unused_files", {
        keepVoicePath: currentVoicePath,
        keepDictationModel: currentDictationModel,
      });
      applyCleanupState(view);
      const removedFiles = Math.max(0, beforeFiles - storage.unusedFiles);
      const removedBytes = Math.max(0, beforeBytes - storage.unusedBytes);
      setStatus(
        removedFiles > 0
          ? `Removed ${unusedFileLabel(removedFiles)} (${formatStorageSize(removedBytes)}).`
          : "No unused files were removed.",
        "ok",
      );
    } catch (err) {
      try {
        const view = await invoke("get_settings");
        applyCleanupState(view);
      } catch {
        // Keep the error from the remove command.
      }
      setStatus(errorText(err), "error");
    } finally {
      removeBusy = false;
      els.removeUnusedConfirmBtn.textContent = "Remove files";
      closeRemoveConfirm();
      renderStorage();
      syncActions();
    }
  });

  for (const input of els.themeInputs) {
    input.addEventListener("change", () => {
      if (!input.checked) return;
      currentTheme = input.value;
      markThemeChoice();
      applyTheme(currentTheme);
      setStatus("");
      setDirty(true);
    });
  }

  themeQuery.addEventListener("change", () => {
    if (currentTheme === "system") applyTheme("system");
  });

  els.refreshVoicesBtn.addEventListener("click", rescan);

  els.form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (recording) stopRecording();
    setStatus("");

    const reading = readingEnabled();
    const dictation = dictationEnabled();
    let maxChars = 1;
    if (reading) {
      const currentMaxChars = maxCharsValue();
      if (currentMaxChars === null) {
        maxCharsTouched = true;
        showPage("reading");
        validateMaxChars(true);
        setStatus(MAX_CHARS_MESSAGE, "error");
        els.maxChars.focus();
        return;
      }
      maxChars = currentMaxChars;

      if (!currentVoicePath) {
        showPage("reading");
        setStatus("Choose a voice before saving.", "error");
        return;
      }

      const pause = Number(els.sentencePause.value);
      if (!Number.isInteger(pause) || pause < 0 || pause > 500) {
        showPage("reading");
        setStatus("Pause between sentences must be between 0 and 500 ms.", "error");
        return;
      }
    }

    if (dictation && !currentDictationModel) {
      showPage("dictation");
      setStatus("Choose a dictation model before saving.", "error");
      return;
    }

    const sentencePauseMs = reading ? Number(els.sentencePause.value) : 0;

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
          theme: currentTheme,
          voiceModelPath: currentVoicePath,
          dictationHotkey: currentDictationHotkey,
          dictationModel: currentDictationModel,
          autostart: els.autostart.checked,
          hudEnabled: els.hudEnabled.checked,
          hudPosition: currentHudPosition,
          sentencePauseMs,
          dictationMode: currentDictationMode,
          dictationMicrophone: currentMicrophone,
          dictationSoundCue: els.dictationSoundCue.checked,
          dictationTrailingSpace: els.dictationTrailingSpace.checked,
          dictationOutput: currentDictationOutput,
          usageMode: currentUsageMode,
        },
      });
      renderView(view);
      setStatus("Saved. Changes apply right away.", "ok");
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

    listen(
      "voice-download-progress",
      progressListener(downloads, catalogName),
    ).catch(() => {});

    listen(
      "dictation-model-progress",
      progressListener(modelDownloads, dictationModelName),
    ).catch(() => {});
  }

  load();
})();
