//! Commandes de l'interface : analyse, telechargement, pause, annulation.
use crate::job::{self, Host};
use crate::library;
use crate::tools;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::thread;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

const PLAYLIST_LIMIT: &str = "500";
/// Au-dela, l'analyse est abandonnee au lieu de bloquer l'application
const ANALYZE_LIMIT: Duration = Duration::from_secs(180);

/// Analyses en cours, arretees a la fermeture
static ANALYSES: Mutex<Vec<u32>> = Mutex::new(Vec::new());

/// Augmente a chaque annulation : les analyses lancees avant sont abandonnees
static GENERATION: AtomicU64 = AtomicU64::new(0);
const CANCELLED: &str = "Analysis cancelled";

fn cancelled(generation: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) != generation
}

/// Vrai pendant le remplacement d'un outil
static INSTALLING: AtomicBool = AtomicBool::new(false);

/// Autorise de nouveau les telechargements une fois l'installation finie
pub struct Installing;

impl Drop for Installing {
    fn drop(&mut self) {
        INSTALLING.store(false, Ordering::SeqCst);
    }
}

const BUSY: &str = "A tool is being installed: try again in a moment";

fn analyses() -> MutexGuard<'static, Vec<u32>> {
    ANALYSES.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Clone, Copy)]
enum Stop {
    Pause,
    Cancel,
}

struct Running {
    /// None entre deux tentatives
    pid: Option<u32>,
    stop: Option<Stop>,
    temp: PathBuf,
}

/// Telechargements en cours
#[derive(Default)]
pub struct Jobs(Mutex<HashMap<String, Running>>);

/// Evite que deux telechargements prennent le meme nom en meme temps
static SAVING: Mutex<()> = Mutex::new(());

impl Jobs {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Running>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Demande l'arret ; renvoie false si le travail n'est pas en cours
    fn stop(&self, id: &str, stop: Stop) -> bool {
        let pid = {
            let mut map = self.lock();
            let Some(running) = map.get_mut(id) else {
                return false;
            };
            // Une annulation reste prioritaire sur une pause
            if !matches!(running.stop, Some(Stop::Cancel)) {
                running.stop = Some(stop);
            }
            running.pid
        };
        if let Some(pid) = pid {
            job::kill_tree(pid);
        }
        true
    }

    /// Un outil ne doit pas etre remplace pendant qu'il sert : yt-dlp lit ses
    /// fichiers au fur et a mesure, et Windows refuse de remplacer un programme lance
    pub fn begin_install(&self) -> Result<Installing, String> {
        let map = self.lock();
        let running = analyses();
        if !map.is_empty() || !running.is_empty() {
            return Err(
                "Pause the downloads (or wait for them to finish) before this installation"
                    .into(),
            );
        }
        INSTALLING.store(true, Ordering::SeqCst);
        Ok(Installing)
    }

    pub fn kill_all(&self) {
        for pid in analyses().drain(..) {
            job::kill_tree(pid);
        }
        for running in self.lock().values_mut() {
            running.stop.get_or_insert(Stop::Pause);
            if let Some(pid) = running.pid {
                job::kill_tree(pid);
            }
        }
    }
}

#[derive(Deserialize)]
pub struct Request {
    url: String,
    folder: String,
    kind: String,
    value: Option<u32>,
    exact: bool,
    format_id: Option<String>,
    /// Position dans une page qui contient plusieurs videos a la meme adresse
    item: Option<u32>,
    /// Sous-titres souhaites (aucun si absent)
    subs: Option<SubRequest>,
}

#[derive(Deserialize)]
pub struct SubRequest {
    /// Codes de langue de yt-dlp (« fr », « en-orig »...)
    langs: Vec<String>,
    /// Accepte aussi les sous-titres automatiques
    auto: bool,
    /// Integre les sous-titres a la video (sans effet pour l'audio)
    embed: bool,
}

impl Request {
    /// Meme video et meme qualite = meme cle
    fn key(&self) -> String {
        let value = self.value.map_or(String::new(), |v| v.to_string());
        let item = self.item.map(|n| n.to_string());
        // Autres sous-titres = autre telechargement (le fichier obtenu n'est pas le meme)
        let subs = self.subs.as_ref().filter(|s| !s.langs.is_empty()).map(|s| {
            let mut langs = s.langs.clone();
            langs.sort();
            format!("subs:{}:{}:{}", langs.join(","), s.auto, s.embed)
        });
        let mut parts = vec![
            self.url.as_str(),
            &self.kind,
            &value,
            if self.exact { "exact" } else { "max" },
            self.format_id.as_deref().unwrap_or(""),
        ];
        parts.extend(item.as_deref());
        parts.extend(subs.as_deref());
        library::key(&parts)
    }
}

#[derive(Serialize, Clone, Default)]
struct Update {
    id: String,
    /// checking | preparing | progress | processing | done | paused | cancelled | error
    status: &'static str,
    detail: String,
    percent: Option<f64>,
    downloaded: Option<f64>,
    total: Option<f64>,
    speed: Option<f64>,
    eta: Option<f64>,
    stream: &'static str,
    file: Option<FileInfo>,
}

#[derive(Serialize, Clone)]
struct FileInfo {
    path: String,
    width: Option<f64>,
    height: Option<f64>,
    duration: Option<f64>,
    size: Option<u64>,
    /// Langues des sous-titres rangees a cote du fichier
    subtitles: Vec<String>,
}

fn send(app: &AppHandle, update: Update) {
    let _ = app.emit("download-update", update);
}

fn check_url(url: &str) -> Result<(), String> {
    // The scheme is case-insensitive (the interface accepts "HTTPS://" too)
    let lower = url.get(..8).unwrap_or(url).to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Ok(())
    } else {
        Err("The link must start with http:// or https://".into())
    }
}

/// Commande yt-dlp avec les options communes
fn ytdlp() -> Result<Command, String> {
    let ffmpeg = tools::find("ffmpeg")?;
    let ffmpeg_dir = ffmpeg.parent().ok_or("Invalid FFmpeg path")?;
    let ffprobe = format!("ffprobe{}", std::env::consts::EXE_SUFFIX);
    if !ffmpeg_dir.join(ffprobe).is_file() {
        return Err("ffprobe must be in the same folder as ffmpeg".into());
    }
    let deno = tools::find("deno")?;
    let mut cmd = tools::command(tools::find("yt-dlp")?);
    cmd.args(["--ignore-config", "--encoding", "utf-8"])
        .arg("--ffmpeg-location")
        .arg(ffmpeg_dir)
        .arg("--js-runtimes")
        .arg(format!("deno:{}", deno.display()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0); // permet d'arreter aussi ffmpeg
    }
    Ok(cmd)
}

fn dump(url: &str, playlist_option: &str, generation: u64) -> Result<serde_json::Value, String> {
    let mut command = ytdlp()?;
    command
        .arg(playlist_option)
        .args([
            "--dump-single-json",
            "--flat-playlist",
            "--playlist-end",
            PLAYLIST_LIMIT,
        ])
        .args(["--socket-timeout", "20", "--"])
        .arg(url);
    // Checked and registered under the same lock as the start of an installation
    let child = {
        let mut running = analyses();
        if INSTALLING.load(Ordering::SeqCst) {
            return Err(BUSY.into());
        }
        let child = command
            .spawn()
            .map_err(|e| format!("Could not start yt-dlp: {e}"))?;
        running.push(child.id());
        child
    };
    let pid = child.id();
    // Annulation demandee pendant le lancement
    if cancelled(generation) {
        job::kill_tree(pid);
    }
    let result = job::output_within(child, ANALYZE_LIMIT);
    analyses().retain(|running| *running != pid);
    if cancelled(generation) {
        return Err(CANCELLED.into());
    }
    let output = result
        .ok_or("The analysis took too long. Check the connection, then try again.")?
        .map_err(|e| format!("Analysis interrupted: {e}"))?;
    if !output.status.success() {
        return Err(job::last_error(&String::from_utf8_lossy(&output.stderr)));
    }
    let mut info: serde_json::Value =
        serde_json::from_slice(&output.stdout).map_err(|e| format!("Unreadable response: {e}"))?;
    prune(&mut info);
    Ok(info)
}

/// Retire les donnees volumineuses que l'interface n'utilise pas (plusieurs Mo sur YouTube)
fn prune(info: &mut serde_json::Value) {
    let Some(object) = info.as_object_mut() else {
        return;
    };
    if let Some(entries) = object.get_mut("entries").and_then(|e| e.as_array_mut()) {
        entries.iter_mut().for_each(prune);
    }
    // Seules les langues des sous-titres sont gardees : { code: nom }
    for key in ["subtitles", "automatic_captions"] {
        if let Some(languages) = object.get_mut(key).and_then(|v| v.as_object_mut()) {
            for (_, tracks) in languages.iter_mut() {
                let name = tracks
                    .get(0)
                    .and_then(|t| t.get("name"))
                    .and_then(|n| n.as_str())
                    .unwrap_or("")
                    .to_string();
                *tracks = serde_json::Value::String(name);
            }
        }
    }
    for key in [
        "heatmap",
        "description",
        "chapters",
        "tags",
        "http_headers",
        "requested_formats",
        "requested_downloads",
    ] {
        object.remove(key);
    }
    if let Some(formats) = object.get_mut("formats").and_then(|f| f.as_array_mut()) {
        for format in formats.iter_mut().filter_map(|f| f.as_object_mut()) {
            for key in [
                "fragments",
                "http_headers",
                "url",
                "manifest_url",
                "downloader_options",
                "cookies",
            ] {
                format.remove(key);
            }
        }
    }
}

/// Renvoie la description yt-dlp d'une video (avec ses formats) ou d'une playlist
#[tauri::command]
pub async fn analyze(url: String) -> Result<serde_json::Value, String> {
    check_url(&url)?;
    if INSTALLING.load(Ordering::SeqCst) {
        return Err(BUSY.into());
    }
    let generation = GENERATION.load(Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || {
        dump(&url, "--yes-playlist", generation).or_else(|error| {
            // Playlist inaccessible : essaie au moins la video du lien
            if url.contains("list=") && !cancelled(generation) {
                dump(&url, "--no-playlist", generation).map_err(|_| error)
            } else {
                Err(error)
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Abandonne l'analyse en cours : un mauvais lien ne bloque plus l'application
#[tauri::command]
pub async fn cancel_analysis() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
    let running: Vec<u32> = analyses().clone();
    for pid in running {
        job::kill_tree(pid);
    }
}

/// Relie la boucle de telechargement a l'application
struct Worker {
    app: AppHandle,
    id: String,
    url: String,
    args: Vec<String>,
    item: Option<u32>,
    title_limit: usize,
    temp: PathBuf,
    media: library::Media,
}

impl Host for Worker {
    fn command(&mut self) -> Result<Command, String> {
        let mut cmd = ytdlp()?;
        // Une seule video par telechargement : les autres seraient perdues
        match self.item {
            Some(item) => cmd.args(["--yes-playlist", "--playlist-items", &item.to_string()]),
            None => cmd.args(["--no-playlist", "--playlist-items", "1"]),
        };
        cmd.args(&self.args)
            // Plusieurs morceaux a la fois sur les sites qui decoupent les videos
            .args(["--concurrent-fragments", "4"])
            .args([
                "--continue",
                "--newline",
                "--progress",
                "--no-simulate",
                "--windows-filenames",
            ])
            // yt-dlp reessaie seul ; un morceau manquant n'est jamais ignore
            .args([
                "--retries",
                "10",
                "--fragment-retries",
                "10",
                "--retry-sleep",
                "2",
            ])
            .args(["--abort-on-unavailable-fragments", "--socket-timeout", "30"])
            .args(["--progress-template", job::PROGRESS_TEMPLATE])
            .args(["--progress-template", job::POSTPROCESS_TEMPLATE])
            .args(["--print", job::RESULT_TEMPLATE])
            .arg("-P")
            .arg(format!("home:{}", self.temp.join("out").display()))
            .arg("-P")
            .arg(format!("temp:{}", self.temp.join("parts").display()))
            .arg("-o")
            .arg(format!("%(title).{}B.%(ext)s", self.title_limit))
            .arg("--")
            .arg(&self.url);
        job::lower_priority(&mut cmd);
        Ok(cmd)
    }

    fn started(&mut self, pid: u32) {
        if let Some(running) = self.app.state::<Jobs>().lock().get_mut(&self.id) {
            running.pid = Some(pid);
            // Arret demande pendant le lancement
            if running.stop.is_some() {
                job::kill_tree(pid);
            }
        }
    }

    fn finished(&mut self) {
        if let Some(running) = self.app.state::<Jobs>().lock().get_mut(&self.id) {
            running.pid = None;
        }
    }

    fn stopped(&self) -> bool {
        self.app
            .state::<Jobs>()
            .lock()
            .get(&self.id)
            .map_or(true, |running| running.stop.is_some())
    }

    fn event(&mut self, event: job::Event) {
        let id = self.id.clone();
        let update = match event {
            job::Event::Progress(p) => Update {
                id,
                status: "progress",
                percent: p.percent,
                downloaded: p.downloaded,
                total: p.total,
                speed: p.speed,
                eta: p.eta,
                stream: p.stream,
                ..Default::default()
            },
            job::Event::Processing => Update {
                id,
                status: "processing",
                ..Default::default()
            },
        };
        send(&self.app, update);
    }

    fn complete(&self, done: &job::Done) -> bool {
        self.media.complete(Path::new(&done.path), done.duration)
    }
}

fn media_tools() -> Result<library::Media, String> {
    Ok(library::Media {
        ffmpeg: tools::find("ffmpeg")?,
        ffprobe: tools::find("ffprobe")?,
    })
}

impl Worker {
    fn status(&self, status: &'static str) {
        send(
            &self.app,
            Update {
                id: self.id.clone(),
                status,
                ..Default::default()
            },
        );
    }
}

/// Verifie ce qui existe deja, sinon telecharge, controle puis range le fichier
fn work(worker: &mut Worker, index: &Path, key: &str, folder: &Path) -> job::Final {
    if library::has_known(index, key, folder) {
        worker.status("checking");
        if let Some(record) = library::intact(index, key, folder) {
            return job::Final::Done(record.done());
        }
        worker.status("preparing");
    }
    let temp = worker.temp.clone();
    let mut done = match job::download_with_repair(worker, &temp, Duration::from_secs(3)) {
        job::Final::Done(done) => done,
        other => return other,
    };
    // Releves avant le rangement : le fichier principal change de place
    let subtitles = job::subtitle_files(&temp.join("out"), Path::new(&done.path));
    let _guard = SAVING.lock().unwrap_or_else(|e| e.into_inner());
    match library::place(&worker.media, index, key, folder, Path::new(&done.path)) {
        Ok(path) => {
            done.subtitles = job::move_subtitles(&subtitles, &path);
            done.path = path.to_string_lossy().into_owned();
            // Sans le registre, le fichier reste valide : la comparaison se fera plus tard
            let _ = library::remember(index, key, &done);
            job::Final::Done(done)
        }
        Err(error) => job::Final::Failed(error),
    }
}

/// Lance ou reprend un telechargement (meme video et qualite = reprise des fichiers partiels)
#[tauri::command]
pub async fn download(
    app: AppHandle,
    jobs: State<'_, Jobs>,
    id: String,
    request: Request,
) -> Result<(), String> {
    check_url(&request.url)?;
    if !Path::new(&request.folder).is_dir() {
        return Err("The destination folder does not exist".into());
    }
    let key = request.key();
    let folder = PathBuf::from(&request.folder);
    let temp = job::temp_dir(&folder, &key)?;
    let plan = job::plan(&job::Choice {
        kind: &request.kind,
        value: request.value,
        exact: request.exact,
        format_id: request.format_id.as_deref(),
    })?;
    if request.item.map_or(false, |n| !(1..=10000).contains(&n)) {
        return Err("Invalid position".into());
    }
    let mut args = plan.args;
    if let Some(subs) = &request.subs {
        args.extend(job::subtitle_args(
            &request.kind,
            &subs.langs,
            subs.auto,
            subs.embed,
        )?);
    }
    ytdlp()?; // signale tout de suite un outil manquant
    let index = app
        .path()
        .app_data_dir()
        .map_err(|e| e.to_string())?
        .join("fichiers.tsv");
    let mut worker = Worker {
        app: app.clone(),
        id: id.clone(),
        url: request.url,
        args,
        item: request.item,
        title_limit: job::title_limit(&folder, cfg!(windows)),
        temp: temp.clone(),
        media: media_tools()?,
    };

    let mut map = jobs.lock();
    // Verifie sous le meme verrou que le debut d'une installation
    if INSTALLING.load(Ordering::SeqCst) {
        return Err(BUSY.into());
    }
    if map.contains_key(&id) || map.values().any(|r| r.temp == temp) {
        return Err("This download is already running".into());
    }
    map.insert(
        id.clone(),
        Running {
            pid: None,
            stop: None,
            temp,
        },
    );
    drop(map);

    thread::spawn(move || {
        let result = work(&mut worker, &index, &key, &folder);
        // Retire avant d'envoyer l'etat final : une reprise est alors possible
        let stop = app
            .state::<Jobs>()
            .lock()
            .remove(&id)
            .and_then(|running| running.stop);
        let mut update = Update {
            id: id.clone(),
            ..Default::default()
        };
        let cancelled = matches!(stop, Some(Stop::Cancel));
        match result {
            job::Final::Done(done) => {
                let _ = job::remove_temp(&folder, &key);
                update.status = "done";
                update.file = Some(FileInfo {
                    size: std::fs::metadata(&done.path).ok().map(|m| m.len()),
                    path: done.path,
                    width: done.width,
                    height: done.height,
                    duration: done.duration,
                    subtitles: done.subtitles,
                });
            }
            _ if cancelled => {
                update.status = "cancelled";
                if let Err(error) = job::remove_temp(&folder, &key) {
                    update.detail = error;
                }
            }
            job::Final::Stopped => update.status = "paused",
            job::Final::Failed(error) => {
                // Les fichiers partiels restent pour une prochaine reprise
                update.status = "error";
                update.detail = error;
            }
        }
        send(&app, update);
    });
    Ok(())
}

/// Met en pause : yt-dlp s'arrete et conserve les fichiers partiels
#[tauri::command]
pub async fn pause(jobs: State<'_, Jobs>, id: String) -> Result<bool, String> {
    Ok(jobs.stop(&id, Stop::Pause))
}

/// true : un etat final suivra. false : rien ne tournait, fichiers partiels supprimes.
#[tauri::command]
pub async fn cancel(jobs: State<'_, Jobs>, id: String, request: Request) -> Result<bool, String> {
    if jobs.stop(&id, Stop::Cancel) {
        return Ok(true);
    }
    job::remove_temp(Path::new(&request.folder), &request.key())?;
    Ok(false)
}

#[tauri::command]
pub fn default_folder(app: AppHandle) -> Result<String, String> {
    let dir = app.path().download_dir().map_err(|e| e.to_string())?;
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Option<String> {
    app.dialog()
        .file()
        .blocking_pick_folder()
        .map(|p| p.to_string())
}

#[tauri::command]
pub async fn open_folder(app: AppHandle, path: String) -> Result<(), String> {
    // Sous macOS, un dossier « .app » est un programme : l'ouvrir le lancerait
    let is_app = |p: &Path| {
        p.extension()
            .map_or(false, |e| e.eq_ignore_ascii_case("app"))
    };
    // The real target counts too: a link named "x" may point to a ".app"
    let real = std::fs::canonicalize(&path).unwrap_or_else(|_| PathBuf::from(&path));
    if is_app(Path::new(&path)) || is_app(&real) || !real.is_dir() {
        return Err("Folder not found".into());
    }
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|e| e.to_string())
}
