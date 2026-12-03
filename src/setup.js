// Fenetre « Outils » : verification au lancement, installation, mises a jour
const Tools = (() => {
  const call = (...args) => window.__TAURI__.core.invoke(...args);
  const el = (id) => document.getElementById(id);
  const tools = new Map();
  const errors = new Map();
  let busy = false;
  let ready = false;
  let waiting = false;
  let onChange = () => {};
  // Installation en cours : { name, step, started, phaseStarted, view }
  let current = null;
  let clock = null;
  // Titre affiche (fonction : le texte suit la langue) ; null = titre habituel
  let titleSpec = null;

  const usable = (t) => ["ok", "update", "unknown"].includes(t.state);
  const pending = (t) => ["update", "required", "missing"].includes(t.state);
  const needsAttention = () => errors.size > 0 || [...tools.values()].some(pending);

  /** Ouvre la fenetre, apres la fermeture d'une autre si necessaire */
  function open() {
    const dialog = el("tools-dialog");
    if (dialog.open) return;
    const other = document.querySelector("dialog[open]");
    if (!other) return dialog.showModal();
    // Une seule attente, meme si l'ouverture est demandee plusieurs fois
    if (waiting) return;
    waiting = true;
    other.addEventListener("close", () => {
      waiting = false;
      setTimeout(open);
    }, { once: true });
  }

  function render(title) {
    titleSpec = title || null;
    const list = [...tools.values()];
    if (current) current.view = null;
    el("tools").replaceChildren(...list.map(row));
    el("recheck").disabled = busy;
    el("setup-title").textContent =
      titleSpec ? titleSpec() : t(needsAttention() ? "tools.attention" : "tools.ready");
    el("tools-badge").hidden = !needsAttention();
    onChange();
  }

  function setReady() {
    ready = tools.size > 0 && [...tools.values()].every(usable);
  }

  function row(tool) {
    const li = document.createElement("li");
    li.className = "card";
    const line = document.createElement("div");
    line.className = "line";
    const label = document.createElement("span");
    label.textContent = `${tool.name === "ffmpeg" ? "FFmpeg + ffprobe" : tool.name} ${tool.version}`;
    line.append(label);

    let action = null;
    if (tool.state === "update" || tool.state === "required") action = t("tools.update");
    if (tool.state === "missing") action = t("tools.install");
    if (action && !busy) {
      line.append(button(action, () => installFromButton(tool.name)));
      if (tool.state === "update") {
        // « Plus tard » : la proposition reviendra au prochain lancement
        line.append(button(t("tools.later"), () => {
          tool.state = "ok";
          tool.message = "Update postponed"; // traduit par Engine
          render();
          if (!needsAttention()) el("tools-dialog").close();
        }));
      }
    }
    const info = document.createElement("small");
    info.textContent = Engine.text(errors.get(tool.name) || tool.message);
    info.title = tool.path;
    if (errors.has(tool.name)) info.className = "danger";
    li.append(line, info);
    if (current?.name === tool.name) {
      const bar = document.createElement("progress");
      bar.max = 100;
      const detail = document.createElement("small");
      detail.className = "numbers";
      current.view = { bar, info, detail };
      li.append(bar, detail);
      showProgress();
    }
    return li;
  }

  const seconds = (from) => (Date.now() - from) / 1000;

  /** Met a jour la barre sans reconstruire la liste */
  function showProgress() {
    if (!current?.view) return;
    const { bar, info, detail } = current.view;
    const { step } = current;
    const label = step.label || "Preparing…";
    // Un nom d'outil seul, pendant un telechargement : « Telechargement : yt-dlp »
    info.textContent = Engine.match(label)
      ?? (step.phase === "download" ? t("tools.download", { x: Engine.label(label) }) : label);
    const known = typeof step.percent === "number";
    // Sans valeur, la barre indique une duree inconnue
    if (known) bar.value = Math.min(100, step.percent);
    else bar.removeAttribute("value");
    const amount = step.received ? VD.bytes(step.received) : "";
    detail.textContent = [
      known ? `${Math.floor(Math.min(100, step.percent))} %` : "",
      amount && step.total ? `${amount} / ${VD.bytes(step.total)}` : amount,
      step.speed ? `${VD.bytes(step.speed)}/s` : "",
      typeof step.eta === "number" ? t("tools.eta", { v: VD.approximate(step.eta) }) : "",
      // Duree inconnue : le temps ecoule montre que tout avance
      typeof step.eta === "number" ? "" : t("tools.elapsed", { v: VD.remaining(seconds(current.phaseStarted)) }),
    ].filter(Boolean).join(" · ");
  }

  function onProgress(step) {
    if (!current || step.name !== current.name) return;
    if (step.phase !== current.step.phase || step.label !== current.step.label) {
      current.phaseStarted = Date.now();
    }
    current.step = step;
    showProgress();
    const percent = typeof step.percent === "number" ? ` ${Math.floor(Math.min(100, step.percent))} %` : "";
    // Visible meme quand la fenetre « Outils » est fermee
    el("tools-badge").textContent = percent.trim() || "…";
    el("tools-badge").hidden = false;
  }

  function button(text, onClick) {
    const b = document.createElement("button");
    b.type = "button";
    b.className = "secondary";
    b.textContent = text;
    b.onclick = onClick;
    return b;
  }

  async function install(names) {
    for (const [index, name] of names.entries()) {
      errors.delete(name);
      const tool = tools.get(name);
      const previous = { state: tool.state, message: tool.message, version: tool.version };
      // Aucun nouveau telechargement pendant le remplacement d'un outil
      ready = false;
      const now = Date.now();
      current = { name, step: { phase: "wait", label: "Preparing…" }, started: now, phaseStarted: now };
      clock = setInterval(showProgress, 1000);
      render(() => names.length > 1
        ? t("tools.installingMany", { i: index + 1, n: names.length })
        : t("tools.installingOne"));
      let failure = "";
      try {
        await call("install_tool", { name });
      } catch (error) {
        failure = String(error);
        errors.set(name, failure);
      }
      clearInterval(clock);
      current = null;
      el("tools-badge").textContent = "!";
      try {
        // Relit uniquement l'etat local pour conserver les autres propositions
        const fresh = (await call("check_tools", { online: false, force: false }))
          .find((t) => t.name === name);
        if (!fresh) throw new Error(`No status received for ${name}`);
        // Echec ou refus : la proposition de mise a jour reste disponible
        if (failure && previous.state === "update" && fresh.state === "ok" && fresh.version === previous.version) {
          Object.assign(fresh, previous);
        }
        tools.set(name, fresh);
      } catch (error) {
        errors.set(name, String(error));
      }
    }
  }

  async function installFromButton(name) {
    if (busy) return;
    busy = true;
    await install([name]);
    busy = false;
    setReady();
    render();
  }

  async function load(online, force) {
    for (const tool of await call("check_tools", { online, force })) tools.set(tool.name, tool);
  }

  /** `force` : verification demandee par l'utilisateur, sans les reponses en memoire */
  async function check(force = false) {
    if (busy) return;
    busy = true;
    errors.clear();
    try {
      render(() => t("tools.checking"));
      await load(false, force);

      // 1. Installe automatiquement ce qui manque
      const missing = [...tools.values()].filter((t) => t.state === "missing").map((t) => t.name);
      if (missing.length) {
        open();
        await install(missing);
      }
      setReady();
      if ([...tools.values()].some((t) => !usable(t))) open();

      // 2. Cherche les mises a jour ; l'application reste utilisable pendant ce temps
      render(() => t("tools.searching"));
      await load(true, force);
      busy = false;
      setReady();
      render();
      if (needsAttention()) open();
    } catch (error) {
      busy = false;
      render(() => t("tools.failed", { e: Engine.text(error) }));
      open();
    }
  }

  function init(callback) {
    onChange = callback;
    el("recheck").onclick = () => check(true);
    el("open-tools").onclick = open;
    // L'ecoute de l'avancement est prete avant toute installation
    window.__TAURI__.event
      .listen("tool-progress", (event) => onProgress(event.payload))
      .catch(() => {})
      .then(() => check());
  }

  return {
    init,
    isReady: () => ready,
    isChecking: () => busy,
    // Langue changee : les lignes sont reconstruites dans la nouvelle langue
    refresh: () => render(titleSpec),
  };
})();
