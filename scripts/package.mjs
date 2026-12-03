// Construit les installateurs du systeme courant et les rassemble dans « installers/ ».
//   npm run package                 tous les formats du systeme
//   npm run package -- deb          un seul format
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, rmSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const FORMATS = { linux: ["deb", "appimage", "rpm"], win32: ["nsis"], darwin: ["dmg"] };
const EXTENSIONS = { deb: ".deb", appimage: ".AppImage", rpm: ".rpm", nsis: ".exe", dmg: ".dmg" };

const available = FORMATS[process.platform] ?? [];
const args = process.argv.slice(2);
let target = "";
const at = args.indexOf("--target");
if (at !== -1) {
  target = args[at + 1] ?? "";
  args.splice(at, 2);
  // Valeur transmise a un interpreteur de commandes sous Windows
  if (!/^[a-z0-9_-]+$/.test(target)) stop("Invalid value after --target.");
}
const wanted = args.length ? args : available;
const refused = wanted.filter((f) => !available.includes(f));
if (!available.length || refused.length) {
  stop(`Format not possible on this system: ${refused.join(", ") || process.platform}.
Possible here: ${available.join(", ") || "none"}. For the others, use GitHub Actions (see README).`);
}

function stop(message) {
  console.error(message);
  process.exit(1);
}

function npm(npmArgs, env = {}) {
  const result = spawnSync("npm", npmArgs, {
    cwd: root,
    stdio: "inherit",
    env: { ...process.env, ...env },
    shell: process.platform === "win32",
  });
  return result.status === 0;
}

if (!existsSync(join(root, "src-tauri", "icons", "icon.ico")) && !npm(["run", "icons"])) {
  stop("Could not create the icons. Did you run \"npm install\"?");
}

const bundle = join(root, "src-tauri", "target", target, "release", "bundle");
const output = join(root, "installers");
mkdirSync(output, { recursive: true });

const made = [];
const failed = [];
// Un format a la fois : l'echec de l'AppImage ne prive pas du .deb
for (const format of wanted) {
  const folder = join(bundle, format);
  // Une ancienne version ne doit pas etre prise pour la nouvelle
  rmSync(folder, { recursive: true, force: true });
  for (const name of readdirSync(output)) {
    if (name.endsWith(EXTENSIONS[format])) rmSync(join(output, name));
  }
  const buildArgs = ["run", "build", "--", "--bundles", format];
  if (target) buildArgs.push("--target", target);
  // NO_STRIP : l'outil de l'AppImage echoue sinon sur les systemes recents (Debian 13)
  const ok = npm(buildArgs, format === "appimage" ? { NO_STRIP: "true" } : {});
  const files = ok && existsSync(folder)
    ? readdirSync(folder).filter((name) => name.endsWith(EXTENSIONS[format]))
    : [];
  if (!files.length) {
    failed.push(format);
    continue;
  }
  for (const name of files) {
    copyFileSync(join(folder, name), join(output, name));
    made.push(name);
  }
}

console.log("");
for (const name of made) {
  const size = statSync(join(output, name)).size / 1024 / 1024;
  console.log(`✔ installers/${name} (${size.toFixed(1)} MB)`);
}
if (made.length) console.log("To free disk space: npm run clean");
if (failed.length) stop(`✖ Format not created: ${failed.join(", ")} (see the messages above).`);
