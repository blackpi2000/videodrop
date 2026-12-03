// Langues de l'interface. Les textes sont dans lang/<code>.js ; les messages venant du
// moteur Rust (ecrits en francais) sont traduits par engine.js.
const I18n = (() => {
  // Les dix langues proposees ; « locale » sert aux nombres et aux dates
  const LANGS = [
    { code: "en", name: "English", locale: "en-US" },
    { code: "zh", name: "中文", locale: "zh-CN" },
    { code: "hi", name: "हिन्दी", locale: "hi-IN" },
    { code: "es", name: "Español", locale: "es-ES" },
    { code: "fr", name: "Français", locale: "fr-FR" },
    { code: "ar", name: "العربية", locale: "ar-u-nu-latn", dir: "rtl" },
    { code: "pt", name: "Português", locale: "pt-BR" },
    { code: "ru", name: "Русский", locale: "ru-RU" },
    { code: "ja", name: "日本語", locale: "ja-JP" },
    { code: "de", name: "Deutsch", locale: "de-DE" },
  ];
  const dicts = {};
  const listeners = [];
  let current = "en";

  const add = (code, dict) => { dicts[code] = dict; };
  const info = () => LANGS.find((l) => l.code === current) || LANGS[0];

  /** Texte d'une cle, avec ses valeurs : t("playlist.count", { n: 3 }) */
  function translate(key, params = {}) {
    const text = dicts[current]?.[key] ?? dicts.en?.[key] ?? key;
    return text.replace(/\{(\w+)\}/g, (_, name) => String(params[name] ?? ""));
  }

  /** Langue choisie par l'utilisateur, sinon celle du systeme, sinon l'anglais */
  function initial() {
    try {
      const saved = localStorage.getItem("language");
      if (saved && dicts[saved]) return saved;
    } catch { /* stockage indisponible */ }
    const wished = navigator.languages?.length ? navigator.languages : [navigator.language];
    for (const tag of wished) {
      const base = String(tag || "").toLowerCase().split(/[-_]/)[0];
      if (LANGS.some((l) => l.code === base) && dicts[base]) return base;
    }
    return "en";
  }

  const number = (value, options) => value.toLocaleString(info().locale, options);
  /** « 12,5 % » */
  const percent = (value) => `${number(value, { maximumFractionDigits: 1, minimumFractionDigits: 1 })} %`;

  function apply() {
    const language = info();
    const root = document.documentElement;
    root.lang = language.code;
    root.dir = language.dir || "ltr";
    for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = translate(node.dataset.i18n);
    for (const node of document.querySelectorAll("[data-i18n-label]")) {
      node.setAttribute("aria-label", translate(node.dataset.i18nLabel));
    }
    const button = document.getElementById("lang-button");
    if (button) {
      button.textContent = language.code;
      button.title = `${translate("lang.label")} : ${language.name}`;
      button.setAttribute("aria-label", button.title);
    }
    for (const item of document.querySelectorAll("#lang-menu button")) {
      item.setAttribute("aria-checked", String(item.dataset.code === current));
    }
  }

  function set(code, remember = true) {
    if (!dicts[code]) return;
    current = code;
    if (remember) {
      try { localStorage.setItem("language", code); } catch { /* stockage indisponible */ }
    }
    apply();
    listeners.forEach((listener) => listener());
  }

  // ---------- Menu en bas a droite, qui s'ouvre vers le haut ----------

  function mount() {
    const button = document.getElementById("lang-button");
    const menu = document.getElementById("lang-menu");
    if (!button || !menu) return;
    const items = LANGS.map((language) => {
      const li = document.createElement("li");
      li.setAttribute("role", "none");
      const item = document.createElement("button");
      item.type = "button";
      item.setAttribute("role", "menuitemradio");
      item.dataset.code = language.code;
      item.lang = language.code;
      const name = document.createElement("span");
      name.textContent = language.name;
      const code = document.createElement("small");
      code.textContent = language.code;
      item.append(name, code);
      item.onclick = () => { close(); set(language.code); button.focus(); };
      li.append(item);
      menu.append(li);
      return item;
    });
    function close() {
      menu.hidden = true;
      button.setAttribute("aria-expanded", "false");
    }
    function open() {
      menu.hidden = false;
      button.setAttribute("aria-expanded", "true");
      (items.find((i) => i.dataset.code === current) || items[0]).focus();
    }
    button.onclick = () => (menu.hidden ? open() : close());
    document.addEventListener("click", (event) => {
      if (!menu.hidden && !event.target.closest("#lang")) close();
    });
    document.addEventListener("keydown", (event) => {
      if (menu.hidden) return;
      if (event.key === "Escape") { close(); button.focus(); }
      const at = items.indexOf(document.activeElement);
      if (event.key === "ArrowUp") { event.preventDefault(); items[(at <= 0 ? items.length : at) - 1].focus(); }
      if (event.key === "ArrowDown") { event.preventDefault(); items[(at + 1) % items.length].focus(); }
    });
    menu.addEventListener("focusout", (event) => {
      if (!menu.hidden && !event.relatedTarget?.closest?.("#lang")) close();
    });
  }

  /** A appeler une fois les fichiers de langue charges */
  function start() {
    current = initial();
    mount();
    apply();
  }

  return {
    add, start, set, t: translate, number, percent,
    locale: () => info().locale,
    code: () => current,
    onChange: (listener) => listeners.push(listener),
  };
})();

const t = I18n.t;
