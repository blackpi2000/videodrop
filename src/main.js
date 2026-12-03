const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
// Langue : choisie par l'utilisateur, sinon celle du systeme
I18n.start();

// PC peu puissant : un seul telechargement a la fois (la conversion occupe le processeur)
const MAX_PARALLEL = (navigator.hardwareConcurrency || 4) <= 2 ? 1 : 2;
// Etats qui occupent une place dans la file
const ACTIVE = ["starting", "checking", "running", "processing", "pausing", "cancelling"];

const queue = new Map(); // identifiant -> telechargement (dans l'ordre d'ajout)
let analysis = null;
const selected = new Set(); // positions cochees dans la playlist
let folder = read("folder", "");
let library = readList("history");
let unseen = 0;
let listening = false;
let analyzing = false;
let analysisCancelled = false;
let pendingAnalysis = false; // lien colle avant que les outils soient prets
let saveTimer = null;

function read(key, fallback) {
  try {
    return JSON.parse(localStorage.getItem(key)) ?? fallback;
  } catch {
    return fallback;
  }
}

/** Liste enregistree ; toute donnee abimee est ignoree au lieu de bloquer l'application */
function readList(key) {
  const value = read(key, []);
  return Array.isArray(value) ? value.filter((v) => v && typeof v === "object") : [];
}

function write(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    say(["msg.saveFail"]);
  }
}

// Message affiche : [cle, valeurs] (suit la langue) ou texte du moteur (traduit si connu)
let lastSay = null;

function say(message, info = false) {
  lastSay = message ? { message, info } : null;
  showSay();
}

function showSay() {
  const message = lastSay?.message ?? "";
  $("message").textContent = Array.isArray(message) ? t(message[0], message[1]) : Engine.text(message);
  $("message").className = lastSay?.info ? "info" : "";
}

/** Cree un element ; le texte passe par textContent (pas d'injection HTML) */
function make(tag, className = "", text = "") {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

function button(text, onClick, className = "secondary") {
  const node = make("button", className, text);
  node.type = "button";
  node.onclick = onClick;
  return node;
}

/** Texte limite a quelques lignes ; le texte complet reste consultable au survol */
function clamped(tag, text, className = "") {
  const node = make(tag, `clamp ${className}`.trim(), text);
  node.title = text;
  return node;
}

function image(url, className) {
  const frame = make("div", `thumb ${className}`);
  if (url) {
    const img = make("img");
    img.alt = "";
    img.loading = "lazy";
    img.decoding = "async";
    img.referrerPolicy = "no-referrer";
    img.onerror = () => img.remove();
    img.src = url;
    frame.append(img);
  }
  return frame;
}

/** Bouton a double clic de confirmation */
function confirmClick(node, action) {
  let timer = null;
  const restore = () => { node.textContent = t(node.dataset.i18n); };
  node.onclick = () => {
    if (!timer) {
      node.textContent = t("btn.confirm");
      timer = setTimeout(() => { restore(); timer = null; }, 4000);
      return;
    }
    clearTimeout(timer);
    timer = null;
    restore();
    action();
  };
}

function setFolder(path) {
  folder = path;
  $("folder").textContent = path;
  write("folder", path);
}

// ---------- Analyse ----------

function clearResult() {
  analysis = null;
  selected.clear();
  $("preview").hidden = true;
  $("playlist").hidden = true;
}

async function analyze() {
  const url = $("url").value.trim();
  if (!url || analyzing) return;
  if (!/^https?:\/\//i.test(url)) {
    say(["msg.badUrl"]);
    return;
  }
  if (!Tools.isReady() || !listening) {
    pendingAnalysis = Tools.isChecking();
    say([pendingAnalysis ? "msg.waitTools" : "msg.toolsNotReady"], pendingAnalysis);
    return;
  }
  pendingAnalysis = false;
  clearResult();
  analyzing = true;
  analysisCancelled = false;
  $("url").readOnly = true;
  refreshButtons();
  say(["msg.analyzing"], true);
  try {
    const response = await invoke("analyze", { url });
    // Reponse arrivee juste apres « Annuler »
    if (analysisCancelled) throw { key: "msg.cancelled" };
    const result = VD.parseAnalysis(response, url);
    if (result.type === "playlist") {
      if (!result.entries.length) throw { key: "playlist.empty" };
      analysis = result;
      showPlaylist();
      say(result.truncated ? ["playlist.truncated"] : "", true);
    } else {
      analysis = result;
      showVideo();
      say(/[?&]list=/.test(url) ? ["playlist.onlyVideo"] : "", true);
    }
  } catch (error) {
    clearResult();
    say(analysisCancelled ? ["msg.cancelled"] : error?.key ? [error.key] : String(error), analysisCancelled);
  } finally {
    analyzing = false;
    $("url").readOnly = false;
    refreshButtons();
  }
}

function showVideo() {
  $("video-thumb").replaceChildren(image(analysis.thumbnail, "large"));
  $("title").textContent = analysis.title;
  $("title").title = analysis.title;
  $("meta").textContent = [analysis.site, analysis.uploader, VD.duration(analysis.duration)]
    .filter(Boolean)
    .join(" · ");
  $("preview").hidden = false;
}

/** `keep` : la liste est redessinee (changement de langue) sans changer la selection */
function showPlaylist(keep = false) {
  const name = analysis.title || t("playlist.default");
  $("playlist-title").textContent = name;
  $("playlist-title").title = name;
  $("playlist-meta").textContent = [analysis.uploader, t("playlist.count", { n: analysis.entries.length })]
    .filter(Boolean)
    .join(" · ");
  const rows = analysis.entries.map((entry, index) => {
    const li = make("li");
    const label = make("label", "entry");
    const box = make("input");
    box.type = "checkbox";
    box.disabled = !entry.available;
    box.checked = keep ? selected.has(index) : entry.available;
    if (!keep && entry.available) selected.add(index);
    box.onchange = () => {
      if (box.checked) selected.add(index);
      else selected.delete(index);
      refreshSelection();
    };
    const text = make("div", "grow");
    text.append(clamped("strong", `${index + 1}. ${entry.title}`));
    // La duree d'abord : un long nom de chaine ne la masque pas
    text.append(clamped("small", [
      entry.available ? "" : t("playlist.unavailable"),
      VD.duration(entry.duration),
      entry.uploader,
    ].filter(Boolean).join(" · "), "single"));
    label.append(box, image(entry.thumbnail, "medium"), text);
    li.append(label);
    return li;
  });
  $("entries").replaceChildren(...rows);
  $("playlist").hidden = false;
  refreshSelection();
}

function refreshSelection() {
  const available = analysis.entries.filter((e) => e.available).length;
  $("select-all").checked = available > 0 && selected.size === available;
  $("select-all").indeterminate = selected.size > 0 && selected.size < available;
  $("selection").textContent = t("playlist.selection", { n: selected.size, total: analysis.entries.length });
  refreshButtons();
}

function refreshButtons() {
  const ready = Tools.isReady() && listening;
  const preparing = !ready && Tools.isChecking();
  $("analyze").disabled = !ready || analyzing;
  $("analyze").textContent = t(analyzing ? "btn.analyzing" : preparing ? "btn.preparing" : "btn.analyze");
  $("cancel-analysis").hidden = !analyzing;
  $("download-video").disabled = !ready;
  $("download-playlist").disabled = !ready || selected.size === 0;
}

// ---------- Fenetre des qualites ----------

/** Choix des sous-titres : renvoie le bloc a afficher et la lecture du choix (ou null) */
function subtitleSection({ languages, playlist }) {
  const section = make("fieldset", "subs");
  section.append(make("legend", "", t("sub.title")));
  if (!languages.length) {
    section.append(make("small", "", t("sub.none")));
    return { node: section, read: () => null };
  }
  section.append(make("small", "", t("sub.hint")));
  const choice = (input, ...texts) => {
    const label = make("label", "choice");
    const text = make("span");
    text.append(...texts);
    label.append(input, text);
    return label;
  };
  const checkbox = () => Object.assign(make("input"), { type: "checkbox" });
  const grid = make("div", "options");
  const boxes = languages.map((language) => {
    const box = checkbox();
    grid.append(choice(
      box,
      make("strong", "", VD.languageName(language.code, language.name)),
      make("small", "", [language.code, language.auto ? t("sub.auto") : ""].filter(Boolean).join(" · ")),
    ));
    return { box, language };
  });
  section.append(grid);
  let alsoAuto = null;
  if (playlist) {
    section.append(make("small", "", t("sub.playlistNote")));
    alsoAuto = checkbox();
    const row = make("div", "modes");
    row.append(choice(alsoAuto, make("strong", "", t("sub.autoAlso"))));
    section.append(row);
  }
  const modes = make("div", "modes");
  const radios = ["file", "embed"].map((mode) => {
    const radio = Object.assign(make("input"), { type: "radio", name: "sub-mode", checked: mode === "file" });
    modes.append(choice(radio, make("strong", "", t(`sub.${mode}`))));
    return radio;
  });
  section.append(modes, make("small", "", t("sub.embedNote")));
  return {
    node: section,
    read() {
      const chosen = boxes.filter((b) => b.box.checked);
      if (!chosen.length) return null;
      return {
        langs: chosen.map((b) => b.language.code).sort(),
        // Une langue automatique choisie, ou la case des playlists
        auto: playlist ? alsoAuto.checked : chosen.some((b) => b.language.auto),
        embed: radios[1].checked,
      };
    },
  };
}

function chooseQuality(title, groups, subtitles, onConfirm) {
  $("quality-title").textContent = title;
  $("quality-confirm").disabled = true;
  let picked = null;
  const sections = groups.map((group) => {
    const section = make("fieldset");
    section.append(make("legend", "", t(`group.${group.id}`)));
    if (group.note) section.append(make("small", "", t(group.note[0], group.note[1])));
    const grid = make("div", "options");
    for (const item of group.options) {
      const label = make("label", "choice");
      const radio = make("input");
      radio.type = "radio";
      radio.name = "quality";
      radio.onchange = () => {
        picked = item;
        $("quality-confirm").disabled = false;
      };
      const text = make("span");
      const detail = typeof item.detail === "function" ? item.detail() : item.detail;
      text.append(make("strong", "", VD.labelText(item.label)), make("small", "", detail));
      label.append(radio, text);
      grid.append(label);
    }
    section.append(grid);
    return section;
  });
  const subs = subtitleSection(subtitles);
  $("quality-options").replaceChildren(...sections, subs.node);
  $("quality-confirm").onclick = () => {
    if (!picked) return;
    $("quality").close();
    onConfirm(picked, subs.read());
  };
  $("quality").showModal();
  $("quality-options").scrollTop = 0;
}

function enqueue(videos, picked, subs = null) {
  if (!folder) return say(["msg.chooseFolder"]);
  let duplicates = 0;
  for (const video of videos) {
    const choice = { ...picked.choice, item: video.item ?? null };
    // Sans sous-titres, le champ est absent : les anciens elements restent reconnus
    if (subs) choice.subs = subs;
    const same = [...queue.values()].find((i) =>
      i.url === video.url && i.folder === folder && JSON.stringify(i.choice) === JSON.stringify(choice));
    if (same) {
      // Deja dans la file : un element en pause ou en echec est relance
      if (same.state === "paused" || same.state === "error") {
        same.error = "";
        same.state = "queued";
        render(same);
      } else {
        duplicates += 1;
      }
      continue;
    }
    addDownload({
      id: crypto.randomUUID(),
      url: video.url,
      title: video.title,
      thumbnail: video.thumbnail,
      duration: video.duration,
      folder,
      choice,
      label: picked.label,
    });
  }
  say(duplicates ? ["msg.duplicate"] : "", true);
  saveQueue();
  pump();
}

// ---------- File de telechargement ----------

const SAVED = ["id", "url", "title", "thumbnail", "duration", "folder", "choice", "label"];

function queueData() {
  return [...queue.values()]
    .filter((i) => !["cancelling", "discarding"].includes(i.state))
    .map((i) => Object.fromEntries(SAVED.map((name) => [name, i[name]])));
}

/** Enregistre la file (regroupe les changements rapproches) */
function saveQueue() {
  clearTimeout(saveTimer);
  saveTimer = setTimeout(() => write("queue", queueData()), 100);
}

/** Les telechargements interrompus par la fermeture reviennent en pause */
function restoreQueue() {
  for (const data of readList("queue")) {
    if (!data.id || !data.url || !data.folder || !data.choice) continue;
    addDownload(data, "paused");
  }
}

function addDownload(data, state = "queued") {
  const item = { ...data, state, percent: 0, launch: null, error: "", progress: null };
  const li = make("li", "card job");
  const body = make("div", "grow");
  const head = make("div", "line");
  const title = make("div", "grow");
  title.append(clamped("strong", item.title));
  item.pauseButton = button(t("job.pause"), () =>
    (["paused", "error"].includes(item.state) ? resume(item) : pause(item)));
  item.cancelButton = button(t("btn.cancel"), () => cancel(item));
  head.append(title, item.pauseButton, item.cancelButton);
  item.bar = make("progress");
  item.bar.max = 100;
  item.text = make("small");
  item.labelNode = make("small");
  body.append(head, item.labelNode, item.bar, item.text);
  li.append(image(item.thumbnail, "small"), body);
  item.li = li;
  queue.set(item.id, item);
  $("downloads").append(li);
  render(item);
}

/** Ligne de progression, recalculee a chaque affichage pour suivre la langue */
function progressText(update) {
  const stream = { video: "job.streamVideo", audio: "job.streamAudio" }[update.stream];
  const got = VD.bytes(update.downloaded) || `0 ${t("units").split(",")[0]}`;
  const size = update.total ? `${got} / ${VD.bytes(update.total)}` : VD.bytes(update.downloaded);
  return [
    stream ? t(stream) : "",
    update.percent === null ? "" : I18n.percent(update.percent),
    size,
    t("job.speed", { v: update.speed ? `${VD.bytes(update.speed)}/s` : "--" }),
    t("job.eta", { v: VD.remaining(update.eta) }),
  ].filter(Boolean).join(" · ");
}

function refreshQueueCount() {
  $("queue").hidden = queue.size === 0;
  $("queue-count").textContent = t("queue.count", { n: queue.size });
}

function render(item) {
  const { state } = item;
  const texts = {
    queued: t("job.queued"),
    starting: t("job.starting"),
    checking: t("job.checking"),
    running: item.progress ? progressText(item.progress) : t("job.starting"),
    processing: t("job.processing"),
    pausing: t("job.pausing"),
    paused: item.percent ? t("job.pausedAt", { p: I18n.percent(item.percent) }) : t("job.paused"),
    cancelling: t("job.cancelling"),
    discarding: t("job.cancelling"),
    error: t("job.error"),
  };
  item.text.textContent = texts[state];
  // Le detail reste consultable au survol
  item.text.title = state === "error" ? Engine.text(item.error) : "";
  item.labelNode.textContent = VD.labelText(item.label);
  if (state === "processing" || state === "checking") item.bar.removeAttribute("value");
  else item.bar.value = item.percent;
  item.li.dataset.state = state;
  item.pauseButton.textContent = t(state === "paused" ? "job.resume" : state === "error" ? "job.retry" : "job.pause");
  // Pas de pause pendant FFmpeg : il faudrait tout recommencer
  item.pauseButton.disabled = ["processing", "pausing", "cancelling", "discarding"].includes(state);
  item.cancelButton.textContent = t(state === "error" ? "btn.close" : "btn.cancel");
  item.cancelButton.disabled = ["cancelling", "discarding"].includes(state);
  refreshQueueCount();
}

function setState(item, state) {
  item.state = state;
  render(item);
}

function remove(item) {
  item.li.remove();
  queue.delete(item.id);
  saveQueue();
  refreshQueueCount();
}

function pump() {
  // Rien ne demarre avant que les evenements soient ecoutes
  if (!Tools.isReady() || !listening) return;
  let active = [...queue.values()].filter((i) => ACTIVE.includes(i.state)).length;
  for (const item of queue.values()) {
    if (active >= MAX_PARALLEL) break;
    if (item.state === "queued") {
      active += 1;
      start(item);
    }
  }
}

function requestOf(item) {
  return { url: item.url, folder: item.folder, ...item.choice };
}

function start(item) {
  item.progress = null;
  setState(item, "starting");
  item.launch = invoke("download", { id: item.id, request: requestOf(item) }).then(
    () => { if (item.state === "starting") setState(item, "running"); },
    (error) => {
      if (!queue.has(item.id)) return;
      if (item.state === "cancelling") discard(item);
      else fail(item, String(error));
    },
  );
}

function fail(item, error) {
  item.error = error;
  setState(item, "error");
  pump();
}

async function pause(item) {
  if (item.state === "queued") return setState(item, "paused");
  if (!["starting", "checking", "running"].includes(item.state)) return;
  setState(item, "pausing");
  try {
    await item.launch; // yt-dlp doit etre lance avant de pouvoir l'arreter
    if (item.state === "pausing") await invoke("pause", { id: item.id });
  } catch (error) {
    say(String(error));
  }
}

function resume(item) {
  if (!["paused", "error"].includes(item.state)) return;
  item.error = "";
  setState(item, "queued");
  pump();
}

/** Retire un element a l'arret et supprime ses fichiers partiels */
async function discard(item) {
  setState(item, "discarding");
  saveQueue();
  try {
    await invoke("cancel", { id: item.id, request: requestOf(item) });
  } catch (error) {
    say(String(error));
  }
  remove(item);
  pump();
}

async function cancel(item) {
  if (["cancelling", "discarding"].includes(item.state)) return;
  if (!ACTIVE.includes(item.state)) return discard(item);
  setState(item, "cancelling");
  saveQueue();
  try {
    await item.launch;
    // Si rien ne tourne plus, l'etat final est deja en route (voir onUpdate)
    if (queue.has(item.id)) await invoke("cancel", { id: item.id, request: requestOf(item) });
  } catch (error) {
    say(String(error));
  }
}

function onUpdate(update) {
  const item = queue.get(update.id);
  if (!item) return;
  const { status } = update;
  if (status === "done") {
    remove(item);
    record(item, update.file);
    pump();
    return;
  }
  if (item.state === "cancelling") {
    if (status === "cancelled") {
      if (update.detail) say(update.detail);
      remove(item);
      pump();
    } else if (status === "paused" || status === "error") {
      discard(item);
    }
    return;
  }
  if (status === "paused") {
    setState(item, "paused");
    pump();
  } else if (status === "error") {
    fail(item, update.detail);
  } else if (status === "cancelled") {
    remove(item);
    pump();
  } else if (["starting", "checking", "running", "processing"].includes(item.state)) {
    if (status === "processing" || status === "checking") return setState(item, status);
    if (status === "preparing") {
      item.progress = null;
      return setState(item, "running");
    }
    if (update.percent !== null) item.percent = update.percent;
    item.progress = update;
    setState(item, "running");
  }
}

// Les elements en attente d'abord, pour qu'aucun ne demarre entre-temps
function inOrder() {
  return [...queue.values()].sort((a, b) => ACTIVE.includes(a.state) - ACTIVE.includes(b.state));
}

$("pause-all").onclick = () => inOrder().forEach(pause);
$("resume-all").onclick = () => [...queue.values()].filter((i) => i.state === "paused").forEach(resume);
confirmClick($("cancel-all"), () => {
  const items = inOrder().filter((i) => i.state !== "discarding");
  // Bloque d'abord toute la file
  const waiting = items.filter((i) => !ACTIVE.includes(i.state));
  waiting.forEach((i) => { i.state = "paused"; });
  items.forEach(cancel);
});

// ---------- Fenetre « Telechargements » ----------

function record(item, file) {
  const subs = item.choice.subs;
  const embedded = Boolean(subs?.embed && item.choice.kind === "video");
  // Un fichier deja present n'apparait qu'une fois dans la liste
  if (file?.path) library = library.filter((other) => other.path !== file.path);
  library.unshift({
    key: item.id,
    title: item.title,
    thumbnail: item.thumbnail,
    format: VD.extension(file?.path, item.choice.kind),
    quality: VD.obtained(item.choice, item.label, file),
    duration: file?.duration || item.duration || 0,
    size: file?.size || 0,
    path: file?.path || "",
    folder: item.folder,
    subtitles: embedded ? subs.langs : file?.subtitles || [],
    subtitlesEmbedded: embedded,
    date: Date.now(),
  });
  library = library.slice(0, 1000);
  write("history", library);
  if ($("history").open) renderHistory();
  else unseen += 1;
  refreshBadge();
}

function refreshBadge() {
  $("history-badge").hidden = unseen === 0;
  $("history-badge").textContent = unseen;
}

function renderHistory() {
  const rows = library.map((entry) => {
    const li = make("li", "card job");
    const body = make("div", "grow");
    body.append(clamped("strong", String(entry.title)));
    body.append(make("small", "", [
      t("history.format", { v: entry.format }),
      t("history.quality", { v: VD.labelText(entry.quality) }),
      t("history.duration", { v: VD.duration(entry.duration) || t("history.unknown") }),
      VD.bytes(entry.size),
    ].filter(Boolean).join(" · ")));
    if (Array.isArray(entry.subtitles) && entry.subtitles.length) {
      body.append(make("small", "", t(entry.subtitlesEmbedded ? "history.subsEmbedded" : "history.subs", {
        v: entry.subtitles.join(", "),
      })));
    }
    const date = make("small", "", new Date(entry.date).toLocaleString(I18n.locale()));
    date.title = entry.path;
    body.append(date);
    const actions = make("div", "row");
    actions.append(
      button(t("history.openFolder"), () =>
        invoke("open_folder", { path: entry.folder }).catch((e) => { $("history-message").textContent = Engine.text(e); })),
      button(t("history.remove"), () => {
        library = library.filter((other) => other.key !== entry.key);
        write("history", library);
        renderHistory();
      }),
    );
    body.append(actions);
    li.append(image(entry.thumbnail, "small"), body);
    return li;
  });
  $("history-list").replaceChildren(...rows);
  $("history-empty").hidden = library.length > 0;
  $("history-clear").disabled = library.length === 0;
}

$("open-history").onclick = () => {
  unseen = 0;
  refreshBadge();
  $("history-message").textContent = "";
  renderHistory();
  $("history").showModal();
};
confirmClick($("history-clear"), () => {
  library = [];
  write("history", library);
  renderHistory();
});

// ---------- Demarrage ----------

for (const node of document.querySelectorAll("[data-close]")) {
  node.onclick = () => node.closest("dialog").close();
}
$("form").addEventListener("submit", (e) => { e.preventDefault(); analyze(); });
// Quand le bouton est desactive, le navigateur ignore Entree : on la gere ici
$("url").addEventListener("keydown", (e) => {
  if (e.key === "Enter" && !e.isComposing) {
    e.preventDefault();
    analyze();
  }
});
// Analyse automatique des qu'un lien est colle
$("url").addEventListener("paste", () => setTimeout(() => {
  if (/^https?:\/\//i.test($("url").value.trim())) analyze();
}, 0));
$("url").addEventListener("input", clearResult);
$("select-all").onchange = () => {
  const check = $("select-all").checked;
  selected.clear();
  $("entries").querySelectorAll("input").forEach((box, index) => {
    if (box.disabled) return;
    box.checked = check;
    if (check) selected.add(index);
  });
  refreshSelection();
};
$("download-video").onclick = () => {
  const video = analysis;
  chooseQuality(video.title, video.groups, { languages: video.subtitles, playlist: false },
    (picked, subs) => enqueue([video], picked, subs));
};
$("download-playlist").onclick = () => {
  const videos = analysis.entries.filter((_, index) => selected.has(index));
  const languages = VD.PLAYLIST_LANGUAGES.map((code) => ({ code, name: "", auto: false }));
  chooseQuality(t("quality.playlistTitle", { n: videos.length }), VD.playlistGroups(), { languages, playlist: true },
    (picked, subs) => enqueue(videos, picked, subs));
};
$("cancel-analysis").onclick = () => {
  analysisCancelled = true;
  invoke("cancel_analysis").catch((e) => say(String(e)));
};
$("choose").onclick = async () => {
  try {
    const path = await invoke("pick_folder");
    if (path) setFolder(path);
  } catch (error) {
    say(String(error));
  }
};
$("open").onclick = () => invoke("open_folder", { path: folder }).catch((e) => say(String(e)));

restoreQueue();
// Changement de langue : tout ce qui est deja affiche est redessine
I18n.onChange(() => {
  refreshButtons();
  if (analysis?.type === "playlist") showPlaylist(true);
  queue.forEach(render);
  refreshQueueCount();
  showSay();
  Tools.refresh();
  if ($("history").open) renderHistory();
});
// La derniere modification est enregistree meme si la fenetre se ferme aussitot
window.addEventListener("pagehide", () => write("queue", queueData()));

Tools.init(() => {
  refreshButtons();
  pump();
  if (pendingAnalysis && Tools.isReady() && listening) analyze();
});

(async () => {
  // On attend l'ecoute des evenements avant de permettre un telechargement
  await listen("download-update", (event) => onUpdate(event.payload));
  listening = true;
  refreshButtons();
  pump();
  if (pendingAnalysis && Tools.isReady()) analyze();
  setFolder(folder || (await invoke("default_folder")));
})().catch((e) => say(String(e)));
