// Quick checks that need no compiler: run with "npm run check" (also run by the CI).
//   - JSON files are valid, JavaScript files have no syntax error
//   - the version is the same in package.json, Cargo.toml and tauri.conf.json
//   - every language has exactly the same keys as English
//   - every script and licence file the project needs is present
//   - nothing that looks like a secret or a personal path is about to be published
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const problems = [];
const fail = (message) => problems.push(message);
const read = (file) => readFileSync(join(root, file), "utf8");

// 1. JSON
const json = {};
for (const file of [
  "package.json",
  "src-tauri/tauri.conf.json",
  "src-tauri/tauri.windows.conf.json",
]) {
  try { json[file] = JSON.parse(read(file)); } catch (error) { fail(`${file}: invalid JSON (${error.message})`); }
}
for (const file of readdirSync(join(root, "src-tauri", "capabilities"))) {
  if (!file.endsWith(".json")) continue;
  try { JSON.parse(read(join("src-tauri", "capabilities", file))); } catch (error) { fail(`capabilities/${file}: invalid JSON (${error.message})`); }
}

// 2. JavaScript syntax
const scripts = [];
for (const folder of ["src", "src/lang", "scripts"]) {
  for (const file of readdirSync(join(root, folder))) {
    if (/\.(js|mjs)$/.test(file)) scripts.push(join(folder, file));
  }
}
for (const file of scripts) {
  const result = spawnSync(process.execPath, ["--check", join(root, file)], { encoding: "utf8" });
  if (result.status !== 0) fail(`${file}: ${result.stderr.trim().split("\n").slice(0, 3).join(" | ")}`);
}

// 3. Same version everywhere
const cargo = /^version\s*=\s*"([^"]+)"/m.exec(read("src-tauri/Cargo.toml"))?.[1];
const versions = {
  "package.json": json["package.json"]?.version,
  "Cargo.toml": cargo,
  "tauri.conf.json": json["src-tauri/tauri.conf.json"]?.version,
};
if (new Set(Object.values(versions)).size !== 1) fail(`Versions differ: ${JSON.stringify(versions)}`);
const tag = process.env.GITHUB_REF_NAME;
if (/^v\d/.test(tag ?? "") && tag.slice(1) !== versions["package.json"]) {
  fail(`The tag ${tag} does not match the version ${versions["package.json"]}`);
}

// 4. Languages: the same keys as English
const keys = (file) => new Set([...read(file).matchAll(/^\s*"([^"]+)"\s*:/gm)].map((m) => m[1]));
const english = keys("src/lang/en.js");
for (const file of readdirSync(join(root, "src", "lang"))) {
  if (!file.endsWith(".js") || file === "en.js") continue;
  const other = keys(`src/lang/${file}`);
  const missing = [...english].filter((k) => !other.has(k));
  const extra = [...other].filter((k) => !english.has(k));
  if (missing.length) fail(`lang/${file}: missing keys: ${missing.slice(0, 5).join(", ")}${missing.length > 5 ? "…" : ""}`);
  if (extra.length) fail(`lang/${file}: unknown keys: ${extra.slice(0, 5).join(", ")}`);
}

// 5. The page loads only files that exist
for (const m of read("src/index.html").matchAll(/<script src="([^"]+)"/g)) {
  if (!existsSync(join(root, "src", m[1]))) fail(`index.html: ${m[1]} does not exist`);
}

// 6. Files a public project needs
for (const file of [
  "LICENSE.md", "LICENSE-MIT", "LICENSE-APACHE", "licenses/GPL-3.0.txt",
  "THIRD_PARTY_NOTICES.md", "README.md", "CHANGELOG.md", "SECURITY.md",
  "CONTRIBUTING.md", ".gitignore", "app-icon.png",
]) {
  if (!existsSync(join(root, file))) fail(`Missing file: ${file}`);
}

// 7. Secrets and personal paths (the patterns are built in pieces so this file does not match itself)
const PATTERNS = [
  ["GitHub token", new RegExp("gh" + "[pousr]_[A-Za-z0-9]{30,}")],
  ["GitHub token", new RegExp("github_" + "pat_[A-Za-z0-9_]{30,}")],
  ["private key", new RegExp("-----BEGIN [A-Z ]*PRIVATE" + " KEY-----")],
  ["AWS key", new RegExp("AK" + "IA[0-9A-Z]{16}")],
  ["Slack token", new RegExp("xox" + "[baprs]-[A-Za-z0-9-]{10,}")],
  ["personal path", new RegExp("/(?:home|Users)/[a-z0-9_.-]+/|C:\\\\Users\\\\[A-Za-z0-9_.-]+\\\\", "i")],
];
const SKIP_DIRS = new Set(["node_modules", ".git", "target", "installers", "bundled", "icons", "gen"]);
const SKIP_FILES = new Set(["master.md", "package-lock.json", "Cargo.lock"]);
function walk(folder) {
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) {
      if (!SKIP_DIRS.has(name)) walk(path);
    } else if (!SKIP_FILES.has(name) && /\.(md|json|js|mjs|rs|toml|ya?ml|html|css|txt|sh|ps1)$/i.test(name)) {
      const text = readFileSync(path, "utf8");
      for (const [label, pattern] of PATTERNS) {
        if (pattern.test(text)) fail(`${relative(root, path)}: looks like a ${label}`);
      }
    }
  }
}
walk(root);

if (problems.length) {
  console.error(`✖ ${problems.length} problem(s):`);
  for (const p of problems) console.error(`  - ${p}`);
  process.exit(1);
}
console.log(`✔ All checks passed (version ${versions["package.json"]}, ${english.size} texts in ${readdirSync(join(root, "src", "lang")).length} languages).`);
