// Lecture des reponses de yt-dlp et mise en forme (sans acces a la page)
const VD = (() => {
  const isHttp = (u) => typeof u === "string" && /^https?:\/\//i.test(u);
  // Les images en http sont refusees par la politique de securite de l'application
  const secure = (u) => u.replace(/^http:/i, "https:");

  /** Miniature de taille moyenne (environ 320 px de large) */
  function thumbnail(item) {
    return secure(findThumbnail(item));
  }

  function findThumbnail(item) {
    const site = item.ie_key || item.extractor_key || "";
    if (/^youtube$/i.test(site) && /^[\w-]{11}$/.test(item.id || "")) {
      return `https://i.ytimg.com/vi/${item.id}/mqdefault.jpg`;
    }
    const list = (item.thumbnails || []).filter((t) => isHttp(t.url));
    const sized = list.filter((t) => t.width);
    if (sized.length) {
      return sized.sort((a, b) => Math.abs(a.width - 320) - Math.abs(b.width - 320))[0].url;
    }
    if (isHttp(item.thumbnail)) return item.thumbnail;
    return list.length ? list[list.length - 1].url : "";
  }

  function flatten(entries, result = []) {
    for (const entry of entries || []) {
      if (!entry) continue;
      if (Array.isArray(entry.entries)) flatten(entry.entries, result);
      else result.push(entry);
    }
    return result;
  }

  function parseAnalysis(json, url) {
    if (json._type === "playlist" || Array.isArray(json.entries)) {
      const seen = new Set();
      const entries = [];
      const raw = flatten(json.entries);
      const linkOf = (e) => (isHttp(e.webpage_url) ? e.webpage_url : e.url);
      // Plusieurs videos integrees a une meme page : on les distingue par leur position
      const page = isHttp(json.webpage_url) ? json.webpage_url : url;
      const direct = raw.length === (json.entries || []).length;
      const samePage = raw.reduce((count, e) => count + (linkOf(e) === page ? 1 : 0), 0);
      raw.forEach((e, index) => {
        let link = linkOf(e);
        const embedded = direct && link === page && samePage > 1;
        const item = embedded ? index + 1 : null;
        const id = item ? `${link}#${item}` : link;
        // YoutubeTab : lien vers une autre liste, pas vers une video
        if (!isHttp(link) || e.ie_key === "YoutubeTab" || seen.has(id)) return;
        seen.add(id);
        const title = e.title || e.id || link;
        entries.push({
          url: link,
          item,
          title,
          uploader: e.uploader || e.channel || "",
          duration: e.duration || 0,
          thumbnail: thumbnail(e),
          available: !/^\[(private|deleted) video\]$/i.test(title),
        });
      });
      return {
        type: "playlist",
        title: json.title || "",
        uploader: json.uploader || json.channel || "",
        entries,
        truncated: raw.length >= 500,
      };
    }
    return {
      type: "video",
      // Adresse normalisee : un meme lien colle sous une autre forme est reconnu
      url: isHttp(json.webpage_url) ? json.webpage_url : url,
      title: json.title || url,
      uploader: json.uploader || json.channel || "",
      duration: json.duration || 0,
      thumbnail: isHttp(json.thumbnail) ? secure(json.thumbnail) : thumbnail(json),
      site: json.extractor_key || "",
      groups: videoGroups(json),
      subtitles: subtitleList(json),
    };
  }

  const sizeOf = (f) => f?.filesize || f?.filesize_approx || 0;
  const bitrate = (f) => f.abr || f.tbr || 0;
  // « detail » est un texte ou une fonction (evaluee a l'ouverture : langue, unites)
  const option = (label, detail, choice) => ({ label, detail, choice });
  const video = (value, exact) => ({ kind: "video", value, exact, format_id: null });
  const audio = (kind, value, format_id = null) => ({ kind, value, exact: false, format_id });

  function mp3Options() {
    return [320, 256, 192, 128].map((k) => option(`MP3 ${k} kb/s`, () => t("opt.conversion"), audio("mp3", k)));
  }

  /** Toutes les qualites reellement proposees pour une video */
  function videoGroups(info) {
    const formats = info.formats?.length ? info.formats : [info];
    const videos = formats.filter((f) => f.vcodec !== "none" && f.ext !== "mhtml" && f.height > 0);
    const sounds = formats.filter((f) => f.vcodec === "none" && f.acodec !== "none");
    const bestSound = [...sounds].sort((a, b) => bitrate(b) - bitrate(a))[0];

    const heights = new Map();
    for (const f of videos) {
      if (!heights.has(f.height)) heights.set(f.height, []);
      heights.get(f.height).push(f);
    }
    const videoOptions = [...heights.entries()]
      .map(([height, list]) => {
        // Meme preference que le telechargement : images/s, puis H.264
        const h264 = (f) => (/^(avc|h264)/i.test(f.vcodec || "") ? 1 : 0);
        const best = [...list].sort(
          (a, b) => (b.fps || 0) - (a.fps || 0) || h264(b) - h264(a) || (b.tbr || 0) - (a.tbr || 0),
        )[0];
        const width = best.width || 0;
        // Pour une video verticale, la « resolution » est le plus petit cote
        const short = width ? Math.min(width, height) : height;
        const fps = best.fps > 30 ? Math.round(best.fps) : "";
        let size = sizeOf(best);
        if (size && best.acodec === "none" && bestSound) {
          size = sizeOf(bestSound) ? size + sizeOf(bestSound) : 0;
        }
        const detail = () =>
          [width ? `${width}×${height}` : "", size ? `≈ ${bytes(size)}` : ""].filter(Boolean).join(" · ");
        return { ...option(`${short}p${fps}`, detail, video(height, true)), short, height };
      })
      .sort((a, b) => b.short - a.short || b.height - a.height);

    // Site uniquement audio : pas de section video
    const audioOnly = formats.every((f) => f.vcodec === "none");
    const groups = audioOnly ? [] : [
      {
        id: "video",
        options: videoOptions.length
          ? videoOptions
          : [option("@opt.bestAvailable", "", video(null, false))],
      },
    ];

    // Aucune piste audio : pas de choix MP3 ni M4A
    if (formats.every((f) => f.acodec === "none")) return groups;

    let m4a = sounds.filter(
      (f) => (f.ext === "m4a" || /^mp4a/i.test(f.acodec || "")) && !/drc/i.test(f.format_id),
    );
    // Garde la langue d'origine quand il existe des doublages
    const language = Math.max(...m4a.map((f) => f.language_preference ?? -1));
    m4a = m4a.filter((f) => (f.language_preference ?? -1) === language);
    const rates = new Map();
    for (const f of m4a) {
      const rate = Math.round(bitrate(f));
      if (!rates.has(rate)) rates.set(rate, f);
    }
    const m4aOptions = [...rates.entries()]
      .sort((a, b) => b[0] - a[0])
      .map(([rate, f]) =>
        option(
          rate ? `M4A ≈ ${rate} kb/s` : `M4A (${f.format_id})`,
          () => (sizeOf(f) ? `≈ ${bytes(sizeOf(f))}` : ""),
          audio("m4a", rate || null, /^[a-z0-9][\w.-]{0,63}$/i.test(f.format_id) ? f.format_id : null),
        ),
      );
    groups.push({
      id: "m4a",
      options: m4aOptions.length
        ? m4aOptions
        : [option("@opt.m4aBestAvailable", () => t("opt.conversion"), audio("m4a", null))],
    });

    const source = bestSound ? Math.round(bitrate(bestSound)) : 0;
    groups.push({
      id: "mp3",
      note: source ? ["note.mp3src", { k: source }] : ["note.mp3"],
      options: mp3Options(),
    });
    return groups;
  }

  /** Playlist : un seul choix, applique a toutes les videos */
  function playlistGroups() {
    return [
      {
        id: "video",
        note: ["note.playlist"],
        options: [
          option("@opt.best", "", video(null, false)),
          ...[2160, 1440, 1080, 720, 480, 360, 240, 144].map((h) =>
            option(`@opt.max:${h}`, "", video(h, false)),
          ),
        ],
      },
      { id: "m4a", options: [option("@opt.m4aBest", "", audio("m4a", null))] },
      {
        id: "mp3",
        note: ["note.mp3"],
        options: mp3Options(),
      },
    ];
  }

  // ---------- Sous-titres ----------

  // Langues proposees pour une playlist : les codes les plus courants
  const PLAYLIST_LANGUAGES = ["en", "fr", "es", "pt", "de", "zh-Hans", "ja", "ru", "ar", "hi"];

  /** Sous-titres d'une video : [{ code, name, auto }] (manuels d'abord) */
  function subtitleList(json) {
    const clean = (list) => Object.entries(list || {}).filter(([code]) => code && code !== "live_chat");
    const manual = clean(json.subtitles).map(([code, name]) => ({ code, name: String(name || ""), auto: false }));
    let automatic = clean(json.automatic_captions);
    // YouTube annonce des centaines de traductions automatiques : seule la langue d'origine
    // (« xx-orig ») est gardee ; sans elle, une petite liste est gardee telle quelle
    const originals = automatic.filter(([code]) => code.endsWith("-orig"));
    if (originals.length) automatic = originals;
    else if (automatic.length > 12) automatic = [];
    const known = new Set(manual.map((m) => m.code));
    return [
      ...manual,
      ...automatic
        .filter(([code]) => !known.has(code))
        .map(([code, name]) => ({ code, name: String(name || ""), auto: true })),
    ];
  }

  /** Nom d'une langue dans la langue de l'interface, a defaut celui donne par yt-dlp */
  function languageName(code, fallback = "") {
    try {
      const name = new Intl.DisplayNames([I18n.locale()], { type: "language" }).of(code.replace(/-orig$/, ""));
      if (name && name !== code) return name;
    } catch { /* code inconnu */ }
    return fallback || code;
  }

  // ---------- Mise en forme ----------

  const decimal = (n) => I18n.number(n, { maximumFractionDigits: 1 });

  function bytes(value) {
    if (!(value > 0)) return "";
    const units = t("units").split(",");
    const i = Math.min(Math.floor(Math.log(Math.max(value, 1)) / Math.log(1024)), 4);
    return `${decimal(value / 1024 ** i)} ${units[i]}`;
  }

  function duration(seconds) {
    if (!(seconds > 0)) return "";
    const s = Math.round(seconds);
    const parts = [Math.floor(s / 3600), Math.floor((s % 3600) / 60), s % 60];
    if (!parts[0]) parts.shift();
    return parts.map((n, i) => (i ? String(n).padStart(2, "0") : n)).join(":");
  }

  function remaining(seconds) {
    if (seconds === null || seconds === undefined) return "--:--";
    return duration(seconds) || "0:00";
  }

  /** Estimation arrondie : « 8 s », « 2 min 05 s » */
  function approximate(seconds) {
    const s = Math.max(1, Math.round(seconds));
    const two = (n) => String(n).padStart(2, "0");
    if (s < 60) return t("time.s", { s });
    if (s < 3600) return t("time.ms", { m: Math.floor(s / 60), s: two(s % 60) });
    return t("time.hm", { h: Math.floor(s / 3600), m: two(Math.floor((s % 3600) / 60)) });
  }

  /** Libelle d'une qualite : « @cle » ou « @cle:valeur » est traduit, le reste est garde */
  function labelText(label) {
    const text = String(label ?? "");
    if (!text.startsWith("@")) return text;
    const [key, value] = text.slice(1).split(":");
    return t(key, { h: value });
  }

  /** Qualite reellement obtenue, a defaut celle demandee */
  function obtained(choice, label, file) {
    // Un libelle « @cle » reste tel quel : il est traduit a l'affichage
    if (choice.kind !== "video") {
      return label.startsWith("@") ? label : label.replace(/^(MP3|M4A)\s*/, "").replace(/^\((.*)\)$/, "$1");
    }
    if (file?.height) return `${Math.min(file.width || file.height, file.height)}p`;
    return label;
  }

  function extension(path, kind) {
    const match = /\.([a-z0-9]{1,5})$/i.exec(path || "");
    return (match ? match[1] : kind).toUpperCase();
  }

  return {
    parseAnalysis, playlistGroups, bytes, duration, remaining, approximate, obtained, extension,
    labelText, languageName, PLAYLIST_LANGUAGES,
  };
})();
