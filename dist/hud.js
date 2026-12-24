(() => {
  "use strict";

  const listen = window.__TAURI__?.event?.listen;
  const pill = document.getElementById("pill");
  const wave = document.getElementById("wave");
  const label = document.getElementById("label");
  const ctx = wave.getContext("2d");

  const FADE_OUT_MS = 200;
  const FINISH_LINGER_MS = 600;
  const DOT_COUNT = 13;
  const reduceMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  let mode = "hidden";
  let leaveTimer = null;
  let stopTimer = null;
  let rafId = 0;

  function clearTimers() {
    if (leaveTimer !== null) {
      clearTimeout(leaveTimer);
      leaveTimer = null;
    }
    if (stopTimer !== null) {
      clearTimeout(stopTimer);
      stopTimer = null;
    }
  }

  function resizeCanvas() {
    const rect = wave.getBoundingClientRect();
    const width = Math.max(1, Math.round((rect.width || 112) * (window.devicePixelRatio || 1)));
    const height = Math.max(1, Math.round((rect.height || 24) * (window.devicePixelRatio || 1)));
    if (wave.width !== width || wave.height !== height) {
      wave.width = width;
      wave.height = height;
    }
    const dpr = window.devicePixelRatio || 1;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  }

  function drawWave(seconds) {
    const rect = wave.getBoundingClientRect();
    const width = rect.width || 112;
    const height = rect.height || 24;
    ctx.clearRect(0, 0, width, height);

    const centerY = height / 2;
    const margin = 4;
    const spacing = (width - margin * 2) / (DOT_COUNT - 1);
    const amplitude =
      mode === "pending" ? 0.55 : mode === "stop" ? 0.28 : mode === "idle" ? 0.72 : 1;
    const speed = reduceMotion.matches
      ? 0
      : mode === "pending"
        ? 0.55
        : mode === "stop"
          ? 0.25
          : 1;
    const time = reduceMotion.matches ? 1.2 : seconds;
    const maxHeight = height - 6;

    ctx.strokeStyle = "rgba(255, 255, 255, 0.94)";
    ctx.lineWidth = 2.6;
    ctx.lineCap = "round";

    for (let i = 0; i < DOT_COUNT; i += 1) {
      const u = i / (DOT_COUNT - 1);
      const edge = 0.35 + 0.65 * Math.sin(Math.PI * u);
      const phase = time * speed * 5.2 + i * 1.15;
      const motion =
        0.5 +
        0.28 * Math.sin(phase) +
        0.16 * Math.sin(phase * 1.7 + 1.3) +
        0.06 * Math.sin(phase * 2.6 + 2.1);
      const barHeight = 3 + maxHeight * amplitude * edge * Math.max(0, Math.min(1, motion));
      const x = margin + i * spacing;
      const half = Math.max(0, barHeight / 2 - 1.3);

      ctx.beginPath();
      ctx.moveTo(x, centerY - half);
      ctx.lineTo(x, centerY + half);
      ctx.stroke();
    }
  }

  function frame(now) {
    if (mode === "hidden") {
      rafId = 0;
      return;
    }
    if (!wave.hidden) {
      drawWave(now / 1000);
    }
    rafId = requestAnimationFrame(frame);
  }

  function startAnimation() {
    if (rafId) {
      return;
    }
    resizeCanvas();
    rafId = requestAnimationFrame(frame);
  }

  function stopAnimation() {
    if (rafId) {
      cancelAnimationFrame(rafId);
      rafId = 0;
    }
  }

  function ensureVisible(restart = false) {
    resizeCanvas();
    // Restart the 150 ms entrance transition on a fresh press or when coming
    // back from hidden / mid-fade-out.
    if (
      restart ||
      !pill.classList.contains("visible") ||
      pill.classList.contains("leaving")
    ) {
      pill.classList.remove("visible", "leaving");
      void pill.offsetWidth;
      pill.classList.add("visible");
    }
    startAnimation();
  }

  function showPill(payload) {
    clearTimers();
    const nextMode = typeof payload?.mode === "string" ? payload.mode : "pending";
    const message = typeof payload?.message === "string" ? payload.message : "";
    let labelText = "";
    if (nextMode === "error") {
      labelText = message;
    } else if (nextMode === "transcribing") {
      labelText = "Transcribing…";
    } else if (nextMode === "inserted") {
      labelText = "Inserted";
    }
    const showsLabel = labelText.length > 0;
    const duration = Number(payload?.durationMs) > 0 ? Number(payload.durationMs) : null;

    mode = nextMode;
    wave.hidden = showsLabel;
    label.hidden = !showsLabel;
    label.textContent = labelText;
    ensureVisible(nextMode === "pending" || nextMode === "listening");

    if (duration !== null) {
      leaveTimer = setTimeout(beginLeave, Math.max(0, duration - FADE_OUT_MS));
    }
  }

  function startSpeaking() {
    clearTimers();
    mode = "speaking";
    wave.hidden = false;
    label.hidden = true;
    label.textContent = "";
    ensureVisible();
  }

  function beginLeave() {
    leaveTimer = null;
    if (!pill.classList.contains("visible")) {
      return;
    }
    pill.classList.add("leaving");
    mode = "leaving";
    stopTimer = setTimeout(() => {
      stopTimer = null;
      mode = "hidden";
      stopAnimation();
      pill.classList.remove("visible", "leaving");
    }, FADE_OUT_MS);
  }

  function finishLinger() {
    if (!pill.classList.contains("visible")) {
      return;
    }
    clearTimers();
    mode = "idle";
    leaveTimer = setTimeout(beginLeave, FINISH_LINGER_MS);
  }

  function hideNow() {
    if (!pill.classList.contains("visible")) {
      clearTimers();
      mode = "hidden";
      stopAnimation();
      return;
    }
    clearTimers();
    beginLeave();
  }

  window.addEventListener("resize", () => {
    if (mode !== "hidden") {
      resizeCanvas();
    }
  });

  if (listen) {
    listen("hud:show", (event) => showPill(event.payload));
    listen("hud:speaking", () => startSpeaking());
    listen("hud:idle", () => finishLinger());
    listen("hud:hide", () => hideNow());
  }
})();
