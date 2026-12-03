//! Verification, installation et mise a jour de yt-dlp, FFmpeg et Deno.
//! N'utilise que la bibliotheque standard.
use crate::checksum;
use crate::job;
use crate::memo;
use crate::progress::{self, Meter, Report, Step};
use crate::tools::{self, older};
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const NAMES: [&str; 3] = ["yt-dlp", "ffmpeg", "deno"];
/// Premiere version de yt-dlp acceptant un moteur JavaScript externe
const YTDLP_MIN: &str = "2025.11.12";
/// Version minimale de Deno acceptee par les yt-dlp recents
const DENO_MIN: &str = "2.3.0";
const YTDLP_RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
const DENO_RELEASES: &str = "https://github.com/denoland/deno/releases";
const FFMPEG_BASE: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest";
/// macOS : builds statiques signes de Martin Riedl, avec empreinte publiee
const MAC_FFMPEG: &str = "https://ffmpeg.martin-riedl.de";
const STAMP: &str = "ffmpeg-build.txt";
/// Un outil inchange n'est pas relance a chaque demarrage
const VERSION_AGE: Duration = Duration::from_secs(7 * 86400);
/// Les mises a jour ne sont pas recherchees plus souvent
const ONLINE_AGE: Duration = Duration::from_secs(6 * 3600);
/// Premier lancement sur un PC lent, antivirus compris : large, mais jamais infini
const COMMAND_LIMIT: Duration = Duration::from_secs(90);
const ATTEMPTS: u32 = 4;

/// Telechargement en cours, arrete si l'application se ferme
static CURL: AtomicU32 = AtomicU32::new(0);

pub fn stop_downloads() {
    let pid = CURL.swap(0, Ordering::SeqCst);
    if pid != 0 {
        job::kill_tree(pid);
    }
}

pub struct Status {
    pub name: &'static str,
    /// ok | missing | required (trop ancien) | update | unknown
    pub state: &'static str,
    pub version: String,
    pub path: String,
    pub message: String,
}

// ---------- Processus ----------

use crate::tools::command;

/// Sortie d'une commande, ou None si elle echoue ou ne repond pas
fn output(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Option<String> {
    let child = command(program)
        .args(args)
        .env("LC_ALL", "C")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .ok()?;
    let out = job::output_within(child, COMMAND_LIMIT)?.ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Dernieres lignes d'un journal d'erreurs
fn tail(text: &str) -> String {
    let mut last: Vec<&str> = text.lines().rev().take(3).collect();
    last.reverse();
    last.join(" ")
}

/// Execute une commande et renvoie la fin des erreurs en cas d'echec
fn run(program: impl AsRef<std::ffi::OsStr>, args: &[&str]) -> Result<(), String> {
    let out = command(program)
        .args(args)
        .output()
        .map_err(|e| format!("Could not run the command: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(format!("Failed ({}): {}", out.status, tail(&text)))
}

/// Lit toute la sortie d'erreur a part : un tube plein bloquerait le programme
fn collect(stream: Option<impl Read + Send + 'static>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut stream) = stream {
            let _ = stream.read_to_end(&mut bytes);
        }
        String::from_utf8_lossy(&bytes).into_owned()
    })
}

/// Execute une commande longue et transmet chaque ligne de sa sortie
fn run_lines(mut cmd: Command, mut on_line: impl FnMut(&str)) -> Result<(), (Option<i32>, String)> {
    let mut child = cmd
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| (None, format!("Could not run the command: {e}")))?;
    let errors = collect(child.stderr.take());
    if let Some(stdout) = child.stdout.take() {
        for bytes in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
            on_line(String::from_utf8_lossy(&bytes).trim());
        }
    }
    let status = child.wait().map_err(|e| (None, e.to_string()))?;
    let errors = errors.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        Err((
            status.code(),
            format!("Failed ({status}): {}", tail(&errors)),
        ))
    }
}

fn system_tool(name: &str) -> Option<PathBuf> {
    tools::find_system(name)
}

/// Programme du systeme indispensable, designe par son chemin complet
fn required_tool(name: &str) -> Result<PathBuf, String> {
    system_tool(name).ok_or_else(|| format!("The program {name} was not found"))
}

// ---------- Versions ----------

fn memo_file() -> Option<PathBuf> {
    tools::tools_dir().and_then(|d| d.parent().map(|p| p.join("memo.tsv")))
}

/// `force` : ignore la memoire (bouton « Reverifier » et controle apres installation)
fn remembered(
    key: &str,
    stamp: &str,
    age: Duration,
    force: bool,
    compute: impl FnOnce() -> Option<String>,
) -> Option<String> {
    let file = memo_file();
    if let Some(file) = file.as_ref().filter(|_| !force) {
        if let Some(value) = memo::get(file, key, stamp, age) {
            return Some(value);
        }
    }
    let value = compute()?;
    if let Some(file) = file {
        memo::put(&file, key, stamp, &value);
    }
    Some(value)
}

fn cached_version(name: &str, path: &Path, force: bool) -> Option<String> {
    let Some(stamp) = memo::stamp(path) else {
        return version_of(name, path);
    };
    let key = format!("version:{}", path.display());
    remembered(&key, &stamp, VERSION_AGE, force, || version_of(name, path))
}

fn file_name(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn parse_version(name: &str, text: &str) -> Option<String> {
    let first = text.lines().next()?.trim();
    let word = if name == "yt-dlp" {
        first.split_whitespace().next()
    } else if name == "deno" {
        first.strip_prefix("deno ")?.split_whitespace().next()
    } else {
        first
            .strip_prefix(&format!("{name} version "))?
            .split_whitespace()
            .next()
    };
    word.map(str::to_string)
}

fn version_of(name: &str, path: &Path) -> Option<String> {
    let flag = if name.starts_with("ff") {
        "-version"
    } else {
        "--version"
    };
    parse_version(name, &output(path, &[flag])?)
}

/// Derniere version publiee, lue dans la redirection de GitHub
fn latest_version(releases: &str, force: bool) -> Option<String> {
    let key = format!("latest:{releases}");
    remembered(&key, "-", ONLINE_AGE, force, || fetch_latest(releases))
}

fn fetch_latest(releases: &str) -> Option<String> {
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let url = format!("{releases}/latest");
    let location = output(
        curl(),
        &[
            "-s",
            "--connect-timeout",
            "10",
            "--max-time",
            "20",
            "-o",
            null,
            "-w",
            "%{redirect_url}",
            &url,
        ],
    )?;
    let tag = location.split_once("/tag/")?.1.trim_start_matches('v');
    let valid = !tag.is_empty() && tag.chars().all(|c| c.is_ascii_digit() || c == '.');
    valid.then(|| tag.to_string())
}

// ---------- Fichiers a telecharger ----------

/// Archive « depliee » : yt-dlp demarre plusieurs fois plus vite qu'en un seul fichier
fn ytdlp_asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("yt-dlp_win.zip"),
        ("windows", "aarch64") => Ok("yt-dlp_win_arm64.zip"),
        ("linux", "x86_64") => Ok("yt-dlp_linux.zip"),
        ("linux", "aarch64") => Ok("yt-dlp_linux_aarch64.zip"),
        ("macos", _) => Ok("yt-dlp_macos.zip"),
        _ => Err("Unsupported system".into()),
    }
}

fn deno_target() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("x86_64-pc-windows-msvc"),
        ("windows", "aarch64") => Ok("aarch64-pc-windows-msvc"),
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        _ => Err("Unsupported system".into()),
    }
}

fn ffmpeg_asset() -> Result<&'static str, String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Ok("ffmpeg-master-latest-win64-gpl.zip"),
        ("windows", "aarch64") => Ok("ffmpeg-master-latest-winarm64-gpl.zip"),
        ("linux", "x86_64") => Ok("ffmpeg-master-latest-linux64-gpl.tar.xz"),
        ("linux", "aarch64") => Ok("ffmpeg-master-latest-linuxarm64-gpl.tar.xz"),
        _ => Err("No downloadable FFmpeg for this system".into()),
    }
}

/// Adresse reelle du dernier FFmpeg pour Mac : elle contient son numero de version
fn mac_ffmpeg_url(name: &str) -> Option<String> {
    let arch = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "amd64",
        _ => return None,
    };
    let url = format!("{MAC_FFMPEG}/redirect/latest/macos/{arch}/release/{name}.zip");
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    let mut args = vec!["-sIL", "--connect-timeout", "10", "--max-time", "20"];
    args.extend(["--proto", "=https", "--proto-redir", "=https"]);
    args.extend(["-o", null, "-w", "%{url_effective}", &url]);
    let target = output(curl(), &args)?;
    mac_url_is_valid(&target).then_some(target)
}

/// Seul le serveur prevu est accepte
fn mac_url_is_valid(url: &str) -> bool {
    url.starts_with(&format!("{MAC_FFMPEG}/download/macos/")) && url.ends_with(".zip")
}

/// En-tetes de la reponse du serveur, redirections comprises
fn headers(url: &str) -> Option<String> {
    let mut args = vec!["-sfIL", "--connect-timeout", "10", "--max-time", "20"];
    args.extend(["--proto", "=https", "--proto-redir", "=https", url]);
    output(curl(), &args)
}

/// Identifie le FFmpeg publie : change quand un nouveau build est disponible
fn ffmpeg_remote_id() -> Option<String> {
    if cfg!(target_os = "macos") {
        return mac_ffmpeg_url("ffmpeg");
    }
    let url = format!("{FFMPEG_BASE}/{}", ffmpeg_asset().ok()?);
    headers(&url)?
        .lines()
        .rev()
        .filter_map(|l| l.split_once(':'))
        .find(|(key, _)| key.eq_ignore_ascii_case("last-modified"))
        .map(|(_, value)| value.trim().to_string())
}

/// Le curl de Windows est pris dans le dossier systeme, jamais ailleurs
fn curl() -> PathBuf {
    if cfg!(windows) {
        tools::windows_system("curl.exe")
    } else {
        // Never a bare name: a PATH lookup could pick a planted file
        system_tool("curl").unwrap_or_else(|| "/usr/bin/curl".into())
    }
}

fn size_of(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |m| m.len())
}

/// Lance curl et appelle `tick` quatre fois par seconde jusqu'a sa fin
fn watch(mut cmd: Command, mut tick: impl FnMut()) -> Result<(), String> {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not run the command: {e}"))?;
    CURL.store(child.id(), Ordering::SeqCst);
    let errors = collect(child.stderr.take());
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {
                tick();
                thread::sleep(Duration::from_millis(250));
            }
            Err(e) => break Err(e.to_string()),
        }
    };
    CURL.store(0, Ordering::SeqCst);
    let status = status?;
    if status.success() {
        tick();
        return Ok(());
    }
    let errors = errors.join().unwrap_or_default();
    Err(format!("Failed ({status}): {}", tail(&errors)))
}

/// `report` : affiche le pourcentage, la vitesse et le temps restant
fn download(url: &str, file: &Path, label: &str, report: Option<Report>) -> Result<(), String> {
    let target = file.to_str().ok_or("Invalid temporary path")?;
    let _ = fs::remove_file(file);
    let total = report.and_then(|report| {
        report(Step::new("download", label));
        progress::content_length(&headers(url)?)
    });
    let mut meter = Meter::default();
    let mut error = String::new();
    for attempt in 1..=ATTEMPTS {
        let before = size_of(file);
        let mut cmd = command(curl());
        // HTTPS uniquement, redirections comprises ; abandonne un transfert bloque
        cmd.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https"])
            .args(["--connect-timeout", "30"])
            .args(["--speed-limit", "1", "--speed-time", "60"]);
        if before > 0 {
            cmd.args(["--continue-at", "-"]);
        }
        cmd.args(["-o", target, url]);
        let result = watch(cmd, || {
            if let Some(report) = report {
                let received = size_of(file);
                let speed = meter.speed(Instant::now(), received);
                report(progress::download_step(label, received, total, speed));
            }
        });
        match result {
            Ok(()) => return Ok(()),
            Err(e) => error = e,
        }
        // Une reprise qui n'apporte rien : le prochain essai repart de zero
        if before > 0 && size_of(file) <= before {
            let _ = fs::remove_file(file);
        }
        if attempt < ATTEMPTS {
            if let Some(report) = report {
                report(Step::new(
                    "wait",
                    format!("{label}: new attempt ({}/{ATTEMPTS})…", attempt + 1),
                ));
            }
            thread::sleep(Duration::from_secs(2 * u64::from(attempt)));
        }
    }
    Err(format!(
        "Download failed (curl is required). {error}"
    ))
}

enum Sums {
    /// Liste de plusieurs fichiers
    List(String),
    /// Fiche d'un seul fichier
    Single(String),
}

/// Telecharge un fichier et refuse tout contenu different de l'empreinte publiee
fn download_checked(
    url: &str,
    file: &Path,
    sums: Sums,
    name: &str,
    label: &str,
    report: Report,
) -> Result<(), String> {
    let list = file.with_file_name("empreintes.txt");
    let mut error = String::new();
    // Deux essais : la publication peut changer entre les deux telechargements
    for _ in 0..2 {
        let sums_url = match &sums {
            Sums::List(url) | Sums::Single(url) => url,
        };
        download(sums_url, &list, label, None)?;
        let text = fs::read_to_string(&list).map_err(|e| e.to_string())?;
        let expected = match &sums {
            Sums::List(_) => checksum::from_list(&text, name),
            Sums::Single(_) => checksum::single(&text),
        }
        .ok_or_else(|| format!("Checksum of {name} not found: installation cancelled"))?;
        download(url, file, label, Some(report))?;
        report(Step::new("verify", format!("{label}: verifying…")));
        let actual = checksum::sha256_file(file).map_err(|e| e.to_string())?;
        if actual == expected {
            return Ok(());
        }
        let _ = fs::remove_file(file);
        error = format!("Checksum of {name} is wrong: file refused");
    }
    Err(error)
}

fn extract(archive: &Path, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let archive_text = archive.to_str().ok_or("Invalid path")?;
    let dir_text = dir.to_str().ok_or("Invalid path")?;
    if cfg!(windows) {
        // Le tar de Windows lit aussi les .zip
        run(
            tools::windows_system("tar.exe"),
            &["-xf", archive_text, "-C", dir_text],
        )
    } else if archive_text.ends_with(".zip") {
        run(
            required_tool("unzip")?,
            &["-q", "-o", archive_text, "-d", dir_text],
        )
    } else {
        run(
            required_tool("tar")?,
            &["-xf", archive_text, "-C", dir_text],
        )
    }
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for entry in fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        // file_type ne suit pas les liens symboliques
        if entry.file_type().map_or(false, |t| t.is_dir()) {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if entry.file_name().to_str() == Some(name) {
            return Some(path);
        }
    }
    None
}

fn tools_dir() -> Result<PathBuf, String> {
    tools::tools_dir().ok_or_else(|| "User folder not found".into())
}

#[cfg(unix)]
fn executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn executable(_: &Path) -> Result<(), String> {
    Ok(())
}

/// Ne remplace les anciens fichiers que si tous les nouveaux fonctionnent
fn place_all(files: &[(PathBuf, &str)]) -> Result<(), String> {
    let dir = tools_dir()?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let candidate = |name: &str| dir.join(file_name(&format!("{name}.new")));
    let result = (|| {
        for (source, name) in files {
            let new = candidate(name);
            fs::copy(source, &new).map_err(|e| e.to_string())?;
            executable(&new)?;
            if version_of(name, &new).is_none() {
                return Err(format!("The new {name} does not start"));
            }
        }
        for (_, name) in files {
            fs::rename(candidate(name), dir.join(file_name(name))).map_err(|e| {
                format!("Replacement failed (tool in use?): {e}")
            })?;
        }
        Ok(())
    })();
    for (_, name) in files {
        let _ = fs::remove_file(candidate(name));
    }
    result
}

/// Dossier et programme de yt-dlp dans l'archive extraite
fn ytdlp_root(out: &Path) -> Option<(PathBuf, PathBuf)> {
    let entries: Vec<PathBuf> = fs::read_dir(out)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    let program = entries.iter().find(|path| {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        path.is_file() && name.starts_with("yt-dlp") && name.ends_with(std::env::consts::EXE_SUFFIX)
    });
    match program {
        Some(program) => Some((out.to_path_buf(), program.clone())),
        // Archive contenant un seul dossier
        None if entries.len() == 1 && entries[0].is_dir() => ytdlp_root(&entries[0]),
        None => None,
    }
}

/// Met le nouveau dossier a la place de l'ancien, qui revient si cela echoue
fn swap_dir(new: &Path, target: &Path) -> Result<(), String> {
    let in_use = |e: std::io::Error| {
        format!("Replacement failed (yt-dlp in use?): {e}")
    };
    let old = target.with_extension("old");
    let _ = fs::remove_dir_all(&old);
    let existed = target.exists();
    if existed {
        fs::rename(target, &old).map_err(in_use)?;
    }
    if let Err(e) = fs::rename(new, target) {
        if existed {
            let _ = fs::rename(&old, target);
        }
        return Err(in_use(e));
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

/// « tools/yt-dlp » reste utilisable dans un terminal ; sous Windows, l'ancienne
/// version en un seul fichier est retiree pour ne pas masquer la nouvelle
fn link_ytdlp(dir: &Path) -> Result<(), String> {
    let visible = dir.join(file_name("yt-dlp"));
    #[cfg(unix)]
    {
        let temporary = dir.join("yt-dlp.link");
        let _ = fs::remove_file(&temporary);
        std::os::unix::fs::symlink(Path::new(tools::YTDLP_APP).join("yt-dlp"), &temporary)
            .map_err(|e| e.to_string())?;
        fs::rename(&temporary, &visible).map_err(|e| e.to_string())
    }
    #[cfg(not(unix))]
    {
        let _ = fs::remove_file(visible);
        Ok(())
    }
}

/// Dossier de travail prive, a cote de « tools ». Pas dans /tmp : il est souvent
/// en memoire vive, trop petit pour les archives de FFmpeg.
fn with_temp(action: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let root = tools_dir()?
        .parent()
        .map(Path::to_path_buf)
        .ok_or("Invalid user folder")?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    // Les installations sont faites une a une : un ancien dossier est un reste d'arret brutal
    for entry in fs::read_dir(&root).map_err(|e| e.to_string())?.flatten() {
        if entry.file_name().to_string_lossy().starts_with("work-") {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = root.join(format!("work-{}-{stamp}", std::process::id()));
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    // create echoue si le dossier existe deja
    builder.create(&dir).map_err(|e| e.to_string())?;
    let result = action(&dir);
    let _ = fs::remove_dir_all(&dir);
    result
}

fn install_ytdlp(report: Report) -> Result<(), String> {
    with_temp(|temp| {
        let asset = ytdlp_asset()?;
        let archive = temp.join("yt-dlp.zip");
        download_checked(
            &format!("{YTDLP_RELEASES}/latest/download/{asset}"),
            &archive,
            Sums::List(format!("{YTDLP_RELEASES}/latest/download/SHA2-256SUMS")),
            asset,
            "yt-dlp",
            report,
        )?;
        report(Step::new("extract", "yt-dlp: extracting…"));
        let out = temp.join("out");
        extract(&archive, &out)?;
        let (folder, program) = ytdlp_root(&out).ok_or("yt-dlp not found in the archive")?;
        let renamed = folder.join(file_name("yt-dlp"));
        fs::rename(program, &renamed).map_err(|e| e.to_string())?;
        executable(&renamed)?;
        report(Step::new("install", "yt-dlp: installing…"));
        let version = version_of("yt-dlp", &renamed).ok_or("The new yt-dlp does not start")?;
        fs::write(folder.join(tools::VERSION_FILE), version).map_err(|e| e.to_string())?;
        let dir = tools_dir()?;
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        swap_dir(&folder, &dir.join(tools::YTDLP_APP))?;
        link_ytdlp(&dir)
    })
}

fn install_deno(report: Report) -> Result<(), String> {
    with_temp(|temp| {
        let archive = temp.join("deno.zip");
        let asset = format!("deno-{}.zip", deno_target()?);
        let url = format!("{DENO_RELEASES}/latest/download/{asset}");
        download_checked(
            &url,
            &archive,
            Sums::Single(format!("{url}.sha256sum")),
            &asset,
            "Deno",
            report,
        )?;
        report(Step::new("extract", "Deno: extracting…"));
        extract(&archive, &temp.join("out"))?;
        let file =
            find_file(&temp.join("out"), &file_name("deno")).ok_or("deno not found in the archive")?;
        report(Step::new("install", "Deno: installing…"));
        place_all(&[(file, "deno")])
    })
}

/// Fiche : identifiant du build, puis date d'installation
fn write_stamp(id: &str) -> Result<(), String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    fs::write(tools_dir()?.join(STAMP), format!("{id}\n{}", now.as_secs()))
        .map_err(|e| e.to_string())
}

/// macOS : une archive pour ffmpeg et une pour ffprobe ; Homebrew n'est pas necessaire
fn install_ffmpeg_mac(report: Report) -> Result<(), String> {
    with_temp(|temp| {
        let mut files = Vec::new();
        let mut id = String::new();
        for (position, name) in ["ffmpeg", "ffprobe"].into_iter().enumerate() {
            let label = format!("{name} (file {}/2)", position + 1);
            report(Step::new("wait", format!("{label}: searching…")));
            let url = mac_ffmpeg_url(name).ok_or("FFmpeg address not found (network?)")?;
            let folder = temp.join(name);
            fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let archive = folder.join(format!("{name}.zip"));
            download_checked(
                &url,
                &archive,
                Sums::Single(format!("{url}.sha256")),
                name,
                &label,
                report,
            )?;
            report(Step::new("extract", format!("{label}: extracting…")));
            extract(&archive, &folder.join("out"))?;
            let file = find_file(&folder.join("out"), name)
                .ok_or_else(|| format!("{name} not found in the archive"))?;
            files.push((file, name));
            if position == 0 {
                id = url;
            }
        }
        report(Step::new("install", "FFmpeg: installing…"));
        place_all(&files)?;
        write_stamp(&id)
    })
}

fn install_ffmpeg_build(report: Report) -> Result<(), String> {
    if cfg!(target_os = "macos") {
        return install_ffmpeg_mac(report);
    }
    let asset = ffmpeg_asset()?;
    let id = ffmpeg_remote_id().unwrap_or_default();
    with_temp(|temp| {
        let archive = temp.join(asset);
        download_checked(
            &format!("{FFMPEG_BASE}/{asset}"),
            &archive,
            Sums::List(format!("{FFMPEG_BASE}/checksums.sha256")),
            asset,
            "FFmpeg",
            report,
        )?;
        report(Step::new("extract", "FFmpeg: extracting…"));
        extract(&archive, &temp.join("out"))?;
        let mut files = Vec::new();
        for name in ["ffmpeg", "ffprobe"] {
            let file = find_file(&temp.join("out"), &file_name(name))
                .ok_or_else(|| format!("{name} not found in the archive"))?;
            files.push((file, name));
        }
        report(Step::new("install", "FFmpeg: installing…"));
        place_all(&files)?;
        write_stamp(&id)
    })
}

/// Suit la sortie du gestionnaire de paquets et en tire l'avancement
struct PackageProgress {
    apt: bool,
    phase: &'static str,
    since: Instant,
}

impl PackageProgress {
    fn line(&mut self, line: &str) -> Option<Step> {
        match line {
            "VD:start" => Some(Step::new(
                "install",
                if self.apt {
                    "Updating the package list…"
                } else {
                    "Installing with the package manager…"
                },
            )),
            "VD:install" => Some(Step::new("install", "Preparing the installation…")),
            _ => {
                let (phase, percent) = progress::apt_status(line)?;
                if phase != self.phase {
                    self.phase = phase;
                    self.since = Instant::now();
                }
                let label = if phase == "download" {
                    "Downloading packages"
                } else {
                    "Installing packages"
                };
                let mut step = Step::new(phase, label);
                step.percent = Some(percent);
                step.eta = progress::eta_from_percent(percent, self.since.elapsed());
                Some(step)
            }
        }
    }
}

/// Linux : le gestionnaire de paquets, avec la fenetre de mot de passe du systeme
fn linux_ffmpeg(upgrade: bool, report: Report) -> Result<(), String> {
    let apt = system_tool("apt-get").is_some();
    // Commandes fixes : aucune donnee exterieure n'est inseree
    let script = if apt {
        // --no-remove : APT s'arrete s'il devait supprimer un paquet.
        // « ; » apres update : un depot casse ailleurs ne doit pas tout bloquer
        if upgrade {
            "export DEBIAN_FRONTEND=noninteractive; echo VD:start; apt-get update; echo VD:install; apt-get -o APT::Status-Fd=1 install -y --no-remove --only-upgrade ffmpeg"
        } else {
            "export DEBIAN_FRONTEND=noninteractive; echo VD:start; apt-get update; echo VD:install; apt-get -o APT::Status-Fd=1 install -y --no-remove ffmpeg"
        }
    } else if system_tool("dnf").is_some() {
        if upgrade {
            "echo VD:start; dnf upgrade -y ffmpeg-free"
        } else {
            "echo VD:start; dnf install -y ffmpeg-free"
        }
    } else if system_tool("pacman").is_some() && !upgrade {
        "echo VD:start; pacman -S --needed --noconfirm ffmpeg"
    } else {
        return install_ffmpeg_build(report);
    };
    let pkexec = system_tool("pkexec").ok_or_else(|| {
        format!("pkexec was not found. In a terminal, as administrator: {script}")
    })?;
    report(Step::new(
        "wait",
        "Waiting for the administrator password…",
    ));
    let mut state = PackageProgress {
        apt,
        phase: "",
        since: Instant::now(),
    };
    let mut cmd = command(pkexec);
    cmd.args(["/bin/sh", "-c", script]);
    run_lines(cmd, |line| {
        if let Some(step) = state.line(line) {
            report(step);
        }
    })
    .map_err(|(code, error)| match code {
        Some(126 | 127) => "Authorization refused: FFmpeg was not installed".to_string(),
        _ => error,
    })
}

/// Uniquement pour un FFmpeg deja installe par Homebrew
fn brew_upgrade(report: Report) -> Result<(), String> {
    let brew = required_tool("brew")?;
    report(Step::new("install", "Homebrew is updating FFmpeg…"));
    let mut cmd = command(brew);
    cmd.args(["upgrade", "ffmpeg"]);
    run_lines(cmd, |_| {}).map_err(|(_, error)| error)
}

// ---------- Verification ----------

fn in_tools(path: &Path) -> bool {
    path.parent() == tools::tools_dir().as_deref()
}

/// (etat, message) de la mise a jour de FFmpeg
fn ffmpeg_update(path: &Path) -> (&'static str, String) {
    let unknown = |text: &str| ("unknown", text.to_string());
    if in_tools(path) {
        let stamp = tools_dir()
            .ok()
            .and_then(|d| fs::read_to_string(d.join(STAMP)).ok())
            .unwrap_or_default();
        let mut lines = stamp.lines();
        let published = lines.next().unwrap_or("");
        let installed: u64 = lines.next().and_then(|v| v.parse().ok()).unwrap_or(0);
        let age = SystemTime::now()
            .duration_since(UNIX_EPOCH + Duration::from_secs(installed))
            .unwrap_or_default();
        // Hors Mac, les builds changent chaque jour : rien n'est propose avant 30 jours
        if !cfg!(target_os = "macos") && age < Duration::from_secs(30 * 86400) {
            return ("ok", "Installed less than 30 days ago".into());
        }
        return match ffmpeg_remote_id() {
            Some(id) if id != published => ("update", "Another build is available".into()),
            Some(_) => ("ok", "Up to date".into()),
            None => unknown("Update could not be checked (network)"),
        };
    }
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let real_text = real.to_string_lossy();
    if cfg!(target_os = "linux") {
        if let Some(dpkg) = system_tool("dpkg-query") {
            if output(dpkg, &["-S", &real_text]).is_some() {
                let policy = system_tool("apt-cache")
                    .and_then(|p| output(p, &["policy", "ffmpeg"]))
                    .unwrap_or_default();
                let field = |key: &str| {
                    policy
                        .lines()
                        .find_map(|l| l.trim().strip_prefix(key))
                        .map(str::trim)
                };
                return match (field("Installed:"), field("Candidate:")) {
                    (Some(a), Some(b)) if a == b => {
                        ("ok", "Up to date according to the local APT list".into())
                    }
                    (Some(a), Some(b)) if a != "(none)" => {
                        ("update", format!("APT version available: {b}"))
                    }
                    _ => unknown("APT update could not be checked"),
                };
            }
        }
    }
    if is_homebrew(&real) {
        if let Some(list) =
            system_tool("brew").and_then(|b| output(b, &["outdated", "--quiet", "--formula"]))
        {
            return if list.lines().any(|l| l == "ffmpeg") {
                ("update", "Homebrew update available".into())
            } else {
                ("ok", "Up to date according to Homebrew".into())
            };
        }
    }
    unknown("Already installed on this PC: kept")
}

fn is_homebrew(path: &Path) -> bool {
    let real = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    cfg!(target_os = "macos") && real.to_string_lossy().contains("/Cellar/ffmpeg")
}

/// La reponse est gardee quelques heures, sauf si elle n'a pas pu etre obtenue
fn cached_ffmpeg_update(path: &Path, force: bool) -> (&'static str, String) {
    let Some(stamp) = memo::stamp(path) else {
        return ffmpeg_update(path);
    };
    let mut fresh = None;
    let value = remembered("ffmpeg-update", &stamp, ONLINE_AGE, force, || {
        let (state, message) = ffmpeg_update(path);
        let value = format!("{state}|{message}");
        let keep = state != "unknown";
        fresh = Some((state, message));
        keep.then_some(value)
    });
    if let Some(result) = fresh {
        return result;
    }
    match value.as_deref().and_then(|v| v.split_once('|')) {
        Some(("update", message)) => ("update", message.to_string()),
        Some((_, message)) => ("ok", message.to_string()),
        None => ("unknown", "Update could not be checked".into()),
    }
}

/// Ancienne installation en un seul fichier : lente a chaque demarrage
fn single_file_ytdlp(path: &Path) -> bool {
    in_tools(path) && fs::symlink_metadata(path).map_or(false, |m| m.is_file())
}

/// `online` : faux = verification locale rapide ; vrai = cherche aussi les mises a jour.
/// `force` : ignore les reponses gardees en memoire.
pub fn check(name: &'static str, online: bool, force: bool) -> Status {
    let mut status = Status {
        name,
        state: "missing",
        version: String::new(),
        path: String::new(),
        message: "Not installed".into(),
    };
    let Ok(path) = tools::find(name) else {
        return status;
    };
    let Some(version) = cached_version(name, &path, force) else {
        status.message = "Present but unusable".into();
        return status;
    };
    if name == "ffmpeg" {
        // ffprobe doit accompagner ffmpeg
        let probe = path.with_file_name(file_name("ffprobe"));
        if cached_version("ffprobe", &probe, force).is_none() {
            status.message = "ffprobe is missing".into();
            return status;
        }
    }
    status.path = path.display().to_string();
    status.version = version.clone();
    let minimum = match name {
        "yt-dlp" => Some(YTDLP_MIN),
        "deno" => Some(DENO_MIN),
        _ => None,
    };
    let required = minimum.filter(|m| older(&version, m));
    (status.state, status.message) = if let Some(minimum) = required {
        (
            "required",
            format!("Too old: version {minimum} minimum"),
        )
    } else if !online {
        ("ok", "Installed".into())
    } else if name == "ffmpeg" {
        cached_ffmpeg_update(&path, force)
    } else {
        let releases = if name == "deno" {
            DENO_RELEASES
        } else {
            YTDLP_RELEASES
        };
        match latest_version(releases, force) {
            Some(latest) if older(&version, &latest) => {
                ("update", format!("Version {latest} available"))
            }
            _ if name == "yt-dlp" && single_file_ytdlp(&path) => (
                "update",
                "A version that starts faster is available".into(),
            ),
            Some(_) => ("ok", "Up to date".into()),
            None => ("unknown", "Update could not be checked (network)".into()),
        }
    };
    status
}

/// Installe un outil absent ou le met a jour
pub fn install(name: &str, report: Report) -> Result<(), String> {
    let name = *NAMES.iter().find(|n| **n == name).ok_or("Unknown tool")?;
    report(Step::new("wait", "Preparing…"));
    let status = check(name, false, false);
    let upgrade = status.state != "missing";
    match name {
        "yt-dlp" => install_ytdlp(report)?,
        "deno" => install_deno(report)?,
        _ => {
            let path = Path::new(&status.path);
            let managed_here = upgrade && in_tools(path);
            // Windows et macOS : un FFmpeg absent est installe dans « tools »
            if cfg!(windows) || managed_here {
                install_ffmpeg_build(report)?
            } else if cfg!(target_os = "macos") {
                if upgrade && is_homebrew(path) {
                    brew_upgrade(report)?
                } else {
                    install_ffmpeg_build(report)?
                }
            } else {
                linux_ffmpeg(upgrade, report)?
            }
        }
    }
    // Controle final, sans la memoire
    report(Step::new("install", "Final check…"));
    let after = check(name, false, true);
    if after.state != "ok" {
        return Err(format!("{name} : {}", after.message));
    }
    if tools_dir()?.is_dir() {
        // L'application trouve tools meme si l'ajout au PATH echoue
        add_to_path()
            .map_err(|e| format!("{name} is installed, but the PATH was not modified: {e}"))?;
    }
    Ok(())
}

// ---------- PATH ----------

const WINDOWS_PATH_SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true)
$old = [string]$key.GetValue('Path', '', 'DoNotExpandEnvironmentNames')
$present = $old -split ';'
$add = @($env:VD_TOOLS -split ';' | Where-Object { $_ -and ($present -notcontains $_) })
if ($add.Count -gt 0) {
  $kind = if ($key.GetValueNames() -contains 'Path') { $key.GetValueKind('Path') } else { 'ExpandString' }
  $new = (@($old.TrimEnd(';')) + $add | Where-Object { $_ }) -join ';'
  $key.SetValue('Path', $new, $kind)
  [Environment]::SetEnvironmentVariable('VD_REFRESH', '1', 'User')
  [Environment]::SetEnvironmentVariable('VD_REFRESH', $null, 'User')
}
$key.Close()
"#;

fn add_to_path() -> Result<(), String> {
    let dir = tools_dir()?;
    if cfg!(windows) {
        let mut wanted = dir.display().to_string();
        let ytdlp = dir.join(tools::YTDLP_APP);
        if ytdlp.is_dir() {
            wanted.push_str(&format!(";{}", ytdlp.display()));
        }
        // Modifie uniquement le PATH de l'utilisateur
        let status = command(tools::windows_system(
            r"WindowsPowerShell\v1.0\powershell.exe",
        ))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            WINDOWS_PATH_SCRIPT,
        ])
        .env("VD_TOOLS", &wanted)
        .status()
        .map_err(|e| e.to_string())?;
        return status
            .success()
            .then_some(())
            .ok_or_else(|| "PowerShell error".into());
    }
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("HOME is not set")?);
    let (always, files): (&str, [&str; 3]) = if cfg!(target_os = "macos") {
        (".zprofile", [".zprofile", ".zshrc", ".bash_profile"])
    } else {
        (".profile", [".profile", ".bashrc", ".zshrc"])
    };
    const MARKER: &str = "# VideoDrop tools";
    // Protege les caracteres speciaux entre guillemets
    let mut quoted = String::new();
    for c in dir.to_string_lossy().chars() {
        if matches!(c, '\\' | '"' | '$' | '`') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    for name in files {
        let file = home.join(name);
        if name != always && !file.exists() {
            continue;
        }
        let content = match fs::read(&file) {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e.to_string()),
        };
        if !content.contains(MARKER) {
            let mut handle = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&file)
                .map_err(|e| e.to_string())?;
            // A la fin : les programmes du systeme gardent la priorite
            write!(handle, "\n{MARKER}\nexport PATH=\"$PATH:{quoted}\"\n")
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}
