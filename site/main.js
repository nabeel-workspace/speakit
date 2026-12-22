(() => {
  "use strict";

  const THEME_KEY = "speakit-theme";
  const THEMES = ["system", "light", "dark"];
  const themeQuery = window.matchMedia("(prefers-color-scheme: dark)");
  const themeButtons = [...document.querySelectorAll("[data-theme-choice]")];

  let savedTheme = "system";

  try {
    const stored = localStorage.getItem(THEME_KEY);
    if (THEMES.includes(stored)) savedTheme = stored;
  } catch {
    savedTheme = "system";
  }

  function resolveTheme(theme) {
    if (theme === "light" || theme === "dark") return theme;
    return themeQuery.matches ? "dark" : "light";
  }

  function applyTheme(theme) {
    const resolved = resolveTheme(theme);
    document.documentElement.dataset.theme = resolved;
    document.documentElement.style.colorScheme = resolved;

    for (const button of themeButtons) {
      const active = button.dataset.themeChoice === savedTheme;
      button.setAttribute("aria-pressed", active ? "true" : "false");
    }
  }

  function chooseTheme(theme) {
    if (!THEMES.includes(theme)) return;
    savedTheme = theme;

    try {
      if (theme === "system") {
        localStorage.removeItem(THEME_KEY);
      } else {
        localStorage.setItem(THEME_KEY, theme);
      }
    } catch {
      // Storage can be unavailable in private windows; the choice still applies.
    }

    applyTheme(theme);
  }

  for (const button of themeButtons) {
    button.addEventListener("click", () => chooseTheme(button.dataset.themeChoice));
  }

  const handleSystemTheme = () => {
    if (savedTheme === "system") applyTheme("system");
  };

  if (typeof themeQuery.addEventListener === "function") {
    themeQuery.addEventListener("change", handleSystemTheme);
  } else if (typeof themeQuery.addListener === "function") {
    themeQuery.addListener(handleSystemTheme);
  }

  window.addEventListener("storage", (event) => {
    if (event.key !== THEME_KEY) return;
    const stored = event.newValue;
    savedTheme = THEMES.includes(stored) ? stored : "system";
    applyTheme(savedTheme);
  });

  applyTheme(savedTheme);

  const sampleButton = document.getElementById("sample-btn");
  const sampleHint = document.getElementById("sample-hint");
  const sampleAudio = document.getElementById("sample-audio");

  if (sampleButton && sampleHint && sampleAudio) {
    const idleHint = "Click to play a sample";
    const stopHint = "Playing in Amy · click to stop";

    function setPlaying(playing) {
      sampleButton.classList.toggle("is-playing", playing);
      sampleButton.setAttribute("aria-pressed", playing ? "true" : "false");
      sampleButton.setAttribute(
        "aria-label",
        playing ? "Stop the Amy voice sample" : "Play a sample in the Amy voice",
      );
      sampleHint.textContent = playing ? stopHint : idleHint;
    }

    function stopSample() {
      sampleAudio.pause();
      try {
        sampleAudio.currentTime = 0;
      } catch {
        // Seeking is not available until metadata has loaded.
      }
      setPlaying(false);
    }

    sampleButton.addEventListener("click", () => {
      if (!sampleAudio.paused) {
        stopSample();
        return;
      }

      const started = sampleAudio.play();
      if (started && typeof started.then === "function") {
        started.catch(() => {
          setPlaying(false);
          sampleHint.textContent = "Could not play the sample";
        });
      }
    });

    sampleAudio.addEventListener("play", () => setPlaying(true));
    sampleAudio.addEventListener("pause", () => {
      if (!sampleAudio.ended) setPlaying(false);
    });
    sampleAudio.addEventListener("ended", () => {
      setPlaying(false);
      sampleHint.textContent = "Click to play again";
    });
    sampleAudio.addEventListener("error", () => {
      setPlaying(false);
      sampleHint.textContent = "Could not play the sample";
    });

    document.addEventListener("keydown", (event) => {
      if (event.key === "Escape" && !sampleAudio.paused) stopSample();
    });

    setPlaying(false);
  }
})();
