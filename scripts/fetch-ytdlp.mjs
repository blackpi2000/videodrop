// Windows only: puts yt-dlp in "src-tauri/bundled/tools/yt-dlp" so that the installer
// contains it. No other tool is shipped with the application.
// Run automatically by "npm run build" and "npm run dev".
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, rmSync, writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

if (process.platform !== "win32") process.exit(0);

const RELEASES = "https://github.com/yt-dlp/yt-dlp/releases";
const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const parent = join(root, "src-tauri", "bundled", "tools");
const target = join(parent, "yt-dlp");
// The architecture of the app being built (set by the release workflow when it
// cross-compiles for Windows ARM64 on an x64 machine); the build machine otherwise
const arch = process.env.VD_TARGET_ARCH || process.arch;
let asset = arch === "arm64" ? "yt-dlp_win_arm64.zip" : "yt-dlp_win.zip";
// La fiche indique aussi l'architecture : un changement force un nouveau telechargement
const mark = join(parent, "..", "yt-dlp-asset.txt");
const read = (file) => (existsSync(file) ? readFileSync(file, "utf8").trim() : "");
const present = () => existsSync(join(target, "yt-dlp.exe")) && read(mark) === asset;

async function get(url, options) {
  const response = await fetch(url, { signal: AbortSignal.timeout(600_000), ...options });
  if (!response.ok && !(options?.redirect === "manual" && response.status < 400)) {
    throw new Error(`${response.status} for ${url}`);
  }
  return response;
}

async function download(url) {
  const response = await get(url);
  const total = Number(response.headers.get("content-length")) || 0;
  const chunks = [];
  let received = 0;
  let shown = 0;
  const started = Date.now();
  for await (const chunk of response.body) {
    chunks.push(chunk);
    received += chunk.length;
    if (total && Date.now() - shown > 500) {
      shown = Date.now();
      const left = ((Date.now() - started) / received) * (total - received) / 1000;
      process.stdout.write(`\r  ${Math.floor((received / total) * 100)} % · about ${Math.ceil(left)} s left   `);
    }
  }
  if (shown) process.stdout.write("\n");
  return Buffer.concat(chunks);
}

async function main() {
  // La version et les fichiers viennent de la meme publication
  const latest = await get(`${RELEASES}/latest`, { redirect: "manual" });
  const version = (latest.headers.get("location") ?? "").split("/tag/")[1] ?? "";
  if (!/^[0-9.]+$/.test(version)) throw new Error("yt-dlp version not found");
  if (present() && read(join(target, "VERSION")) === version) {
    console.log(`yt-dlp ${version} is already ready for the installer.`);
    return;
  }
  console.log(`Downloading yt-dlp ${version} for the Windows installer…`);
  const base = `${RELEASES}/download/${version}`;
  const sums = await (await get(`${base}/SHA2-256SUMS`)).text();
  const find = (name) => sums.split("\n").map((l) => l.trim().split(/\s+/)).find((w) => w[1] === name);
  let line = find(asset);
  if (!line && arch === "arm64") {
    // No native ARM64 archive in this release: the x64 program runs under Windows emulation
    console.warn(`${asset} is not published: using yt-dlp_win.zip (x64, runs under emulation).`);
    asset = "yt-dlp_win.zip";
    line = find(asset);
  }
  if (!line) throw new Error(`Checksum of ${asset} not found`);
  const bytes = await download(`${base}/${asset}`);
  const hash = createHash("sha256").update(bytes).digest("hex");
  if (hash !== line[0].toLowerCase()) throw new Error(`Checksum of ${asset} is wrong: file refused`);

  mkdirSync(parent, { recursive: true });
  const work = mkdtempSync(join(parent, "..", "work-"));
  try {
    const archive = join(work, asset);
    const out = join(work, "out");
    mkdirSync(out);
    writeFileSync(archive, bytes);
    // Le tar de Windows (pas celui de Git) sait lire les .zip
    const tar = join(process.env.SystemRoot ?? "C:\\Windows", "System32", "tar.exe");
    if (spawnSync(tar, ["-xf", archive, "-C", out], { stdio: "inherit" }).status !== 0) {
      throw new Error("Extraction failed");
    }
    const program = readdirSync(out).find((name) => /^yt-dlp.*\.exe$/i.test(name));
    if (!program) throw new Error("yt-dlp not found in the archive");
    renameSync(join(out, program), join(out, "yt-dlp.exe"));
    writeFileSync(join(out, "VERSION"), version);
    rmSync(target, { recursive: true, force: true });
    renameSync(out, target);
    writeFileSync(mark, asset);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  console.log("yt-dlp is ready.");
}

main().catch((error) => {
  // Sans reseau, une copie deja presente suffit
  if (present()) {
    console.warn(`Could not update yt-dlp (${error.message}): the copy already present is kept.`);
    return;
  }
  console.error(`yt-dlp could not be prepared: ${error.message}`);
  process.exitCode = 1;
});
