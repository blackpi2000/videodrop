// Replaces the placeholder YOUR-GITHUB-USERNAME in the documentation and templates
// with your real GitHub name:   npm run set-owner -- your-name
import { readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const owner = process.argv[2] ?? "";
if (!/^[A-Za-z0-9](?:[A-Za-z0-9-]{0,37}[A-Za-z0-9])?$/.test(owner)) {
  console.error("Usage: npm run set-owner -- <your GitHub username or organisation>");
  process.exit(1);
}
const PLACEHOLDER = "YOUR-GITHUB-USERNAME";
const SKIP = new Set(["node_modules", ".git", "target", "installers", "bundled"]);
const changed = [];
(function walk(folder) {
  for (const name of readdirSync(folder)) {
    const path = join(folder, name);
    if (statSync(path).isDirectory()) {
      if (!SKIP.has(name)) walk(path);
    } else if (/\.(md|ya?ml|json|toml|txt)$/i.test(name) && name !== "package-lock.json") {
      const text = readFileSync(path, "utf8");
      if (text.includes(PLACEHOLDER)) {
        writeFileSync(path, text.replaceAll(PLACEHOLDER, owner));
        changed.push(relative(root, path));
      }
    }
  }
})(root);
console.log(changed.length ? `✔ ${owner}: updated ${changed.join(", ")}` : "Nothing to replace (already done?).");
