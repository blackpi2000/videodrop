// Theme clair ou sombre, comme le reglage de l'utilisateur.
// Windows et macOS : le moteur web suit deja le systeme (media query).
// Linux : le moteur web se trompe parfois, l'application lit donc le reglage du bureau.
(() => {
  const root = document.documentElement;
  const apply = (theme) => {
    if (theme === "dark" || theme === "light") root.dataset.theme = theme;
    else delete root.dataset.theme;
  };
  let last = 0;
  let running = false;

  // Dernier theme connu applique tout de suite : pas d'eclair blanc au demarrage
  try { apply(localStorage.getItem("theme")); } catch { /* stockage indisponible */ }

  async function refresh() {
    if (running || Date.now() - last < 1000) return;
    running = true;
    try {
      const theme = await window.__TAURI__.core.invoke("system_theme");
      apply(theme);
      try {
        if (theme) localStorage.setItem("theme", theme);
        else localStorage.removeItem("theme");
      } catch { /* stockage indisponible */ }
    } catch {
      apply(null);
    } finally {
      last = Date.now();
      running = false;
    }
  }

  refresh();
  // L'utilisateur change son theme dans les reglages, puis revient sur l'application
  window.addEventListener("focus", refresh);
  document.addEventListener("visibilitychange", () => { if (!document.hidden) refresh(); });
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", refresh);
})();
