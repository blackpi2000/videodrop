//! Logique d'un telechargement. N'utilise que la bibliotheque standard.
use std::collections::VecDeque;
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const TEMP_ROOT: &str = ".videodrop-tmp";

/// Modeles demandes a yt-dlp (valeur absente = « NA »)
pub const PROGRESS_TEMPLATE: &str = "download:PROG|%(progress.downloaded_bytes)s|%(progress.total_bytes)s|%(progress.total_bytes_estimate)s|%(progress.speed)s|%(progress.eta)s|%(progress._percent_str)s|%(info.vcodec)s";
pub const POSTPROCESS_TEMPLATE: &str = "postprocess:POST|%(progress.postprocessor)s";
pub const RESULT_TEMPLATE: &str = "after_move:FILE|%(width)s|%(height)s|%(duration)s|%(filepath)s";

// ---------- Format choisi ----------

pub struct Choice<'a> {
    /// video | mp3 | m4a
    pub kind: &'a str,
    /// Hauteur en pixels (video) ou debit en kb/s (audio)
    pub value: Option<u32>,
    /// Video : hauteur exacte (une video) ou maximale (playlist)
    pub exact: bool,
    pub format_id: Option<&'a str>,
}

pub struct Plan {
    pub args: Vec<String>,
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

pub fn plan(choice: &Choice) -> Result<Plan, String> {
    let invalid = || "Invalid quality".to_string();
    match choice.kind {
        "video" => {
            let mut args = strings(&["--merge-output-format", "mp4/mkv"]);
            match choice.value {
                None => args.extend(strings(&["-f", "bv*+ba/b"])),
                Some(h) if (1..=10000).contains(&h) => {
                    if choice.exact {
                        let format = format!(
                            "bv*[height={h}]+ba/b[height={h}]/bv*[height={h}]/bv*[height<={h}]+ba/b[height<={h}]"
                        );
                        args.extend(["-f".into(), format]);
                        args.extend(strings(&["-S", "fps,vcodec:h264,acodec:m4a"]));
                    } else {
                        args.extend(strings(&["-f", "bv*+ba/b", "-S"]));
                        args.push(format!("res:{h},fps,vcodec:h264,acodec:m4a"));
                    }
                }
                _ => return Err(invalid()),
            }
            Ok(Plan { args })
        }
        "mp3" => {
            let rate = choice
                .value
                .filter(|v| [128, 192, 256, 320].contains(v))
                .ok_or_else(invalid)?;
            let mut args = strings(&[
                "-f",
                "ba/b",
                "-x",
                "--audio-format",
                "mp3",
                "--audio-quality",
            ]);
            args.push(format!("{rate}K"));
            Ok(Plan { args })
        }
        "m4a" => {
            let format = match choice.format_id {
                Some(id) => {
                    let valid = id.len() <= 64
                        && id.starts_with(|c: char| c.is_ascii_alphanumeric())
                        && id
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c));
                    if !valid {
                        return Err(invalid());
                    }
                    format!("{id}/ba[ext=m4a]/ba/b")
                }
                None => "ba[ext=m4a]/ba/b".into(),
            };
            let mut args = vec!["-f".to_string(), format];
            args.extend(strings(&["-x", "--audio-format", "m4a"]));
            Ok(Plan { args })
        }
        _ => Err(invalid()),
    }
}

// ---------- Sous-titres ----------

/// Un code de langue de yt-dlp : « fr », « en-orig », « zh-Hans »...
fn valid_language(code: &str) -> bool {
    (1..=24).contains(&code.len())
        && code.starts_with(|c: char| c.is_ascii_alphanumeric())
        && code
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Options de yt-dlp pour les sous-titres demandes (rien si aucune langue).
/// `auto` : accepte aussi les sous-titres automatiques ; `embed` : les integre a la video
/// (uniquement pour une video : un fichier audio garde des fichiers a part).
pub fn subtitle_args(
    kind: &str,
    languages: &[String],
    auto: bool,
    embed: bool,
) -> Result<Vec<String>, String> {
    if languages.is_empty() {
        return Ok(Vec::new());
    }
    if languages.len() > 40 || !languages.iter().all(|l| valid_language(l)) {
        return Err("Invalid subtitle language".into());
    }
    let mut args = strings(&["--write-subs"]);
    if auto {
        args.push("--write-auto-subs".into());
    }
    args.push("--sub-langs".into());
    args.push(languages.join(","));
    args.extend(strings(&["--convert-subs", "srt"]));
    if embed && kind == "video" {
        args.push("--embed-subs".into());
    }
    Ok(args)
}

const SUBTITLE_EXTENSIONS: [&str; 7] = ["srt", "vtt", "ass", "lrc", "ttml", "srv3", "json3"];

pub fn is_subtitle(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map_or(false, |e| {
            SUBTITLE_EXTENSIONS
                .iter()
                .any(|s| e.eq_ignore_ascii_case(s))
        })
}

/// Sous-titres ecrits a cote du fichier `main` : (fichier, « fr.srt »).
/// yt-dlp les nomme « <titre>.<langue>.<extension> ».
pub fn subtitle_files(dir: &Path, main: &Path) -> Vec<(PathBuf, String)> {
    let Some(stem) = main.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let prefix = format!("{stem}.");
    let mut found: Vec<(PathBuf, String)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p != main && is_subtitle(p))
        .filter_map(|p| {
            let name = p.file_name()?.to_str()?.to_string();
            let suffix = name.strip_prefix(&prefix)?.to_string();
            // Il faut au moins une langue avant l'extension
            suffix.contains('.').then_some((p, suffix))
        })
        .collect();
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// Range les sous-titres a cote du fichier final : "Title-videodrop.fr.srt".
/// Renvoie les langues rangees. Un echec n'empeche pas la video d'etre livree.
pub fn move_subtitles(files: &[(PathBuf, String)], target: &Path) -> Vec<String> {
    let (Some(folder), Some(stem)) = (target.parent(), target.file_stem().and_then(|s| s.to_str()))
    else {
        return Vec::new();
    };
    let mut languages = Vec::new();
    for (source, suffix) in files {
        let destination = folder.join(format!("{stem}.{suffix}"));
        if fs::rename(source, &destination).is_ok() {
            // « fr.srt » -> « fr »
            let language = suffix.rsplit_once('.').map_or(suffix.as_str(), |(l, _)| l);
            languages.push(language.to_string());
        }
    }
    languages
}

// ---------- Longueur des noms ----------

/// Longueur maximale du titre, en octets. Un nom de fichier est limite a 255 octets,
/// et un chemin Windows a environ 260 caracteres, fichiers partiels compris.
pub fn title_limit(folder: &Path, windows: bool) -> usize {
    if !windows {
        return 180;
    }
    let used = folder.to_string_lossy().encode_utf16().count();
    // 80 : dossier temporaire et extensions des fichiers partiels
    260usize.saturating_sub(used + 80).clamp(40, 180)
}

// ---------- Fichiers temporaires (reprise apres pause) ----------

/// <destination>/.videodrop-tmp/<identifiant>
pub fn temp_dir(folder: &Path, id: &str) -> Result<PathBuf, String> {
    // Identifiant strict : ce dossier peut etre supprime
    let valid = id.len() == 16 && id.chars().all(|c| c.is_ascii_hexdigit());
    if !valid {
        return Err("Invalid identifier".into());
    }
    Ok(folder.join(TEMP_ROOT).join(id))
}

/// Supprime uniquement le dossier temporaire de ce telechargement
pub fn remove_temp(folder: &Path, id: &str) -> Result<(), String> {
    let dir = temp_dir(folder, id)?;
    let mut result = Ok(());
    // Windows peut garder un fichier verrouille un court instant
    for _ in 0..6 {
        result = match fs::remove_dir_all(&dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(format!("Temporary files not deleted: {e}")),
        };
        if result.is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    // Ne reussit que si le dossier parent est vide
    let _ = fs::remove_dir(folder.join(TEMP_ROOT));
    result
}

// ---------- Lecture de la sortie de yt-dlp ----------

#[derive(Debug, Default)]
pub struct Progress {
    pub percent: Option<f64>,
    pub downloaded: Option<f64>,
    pub total: Option<f64>,
    pub speed: Option<f64>,
    pub eta: Option<f64>,
    /// video | audio | vide si inconnu
    pub stream: &'static str,
}

#[derive(Debug)]
pub struct Done {
    pub path: String,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub duration: Option<f64>,
    /// Langues des sous-titres rangees a cote du fichier (vide si aucun)
    pub subtitles: Vec<String>,
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
}

pub fn parse_progress(line: &str) -> Option<Progress> {
    let parts: Vec<&str> = line.strip_prefix("PROG|")?.split('|').collect();
    let [downloaded, total, estimate, speed, eta, percent, vcodec] = parts[..] else {
        return None;
    };
    let downloaded = number(downloaded);
    let total = number(total).or_else(|| number(estimate));
    let percent = match (downloaded, total) {
        (Some(d), Some(t)) if t > 0.0 => Some(d / t * 100.0),
        _ => number(percent.trim().trim_end_matches('%')),
    }
    .map(|p| p.clamp(0.0, 100.0));
    let stream = match vcodec.trim() {
        "none" => "audio",
        "NA" | "" => "",
        _ => "video",
    };
    Some(Progress {
        percent,
        downloaded,
        total,
        speed: number(speed),
        eta: number(eta),
        stream,
    })
}

pub fn parse_done(line: &str) -> Option<Done> {
    // Le chemin vient en dernier : il peut contenir n'importe quel caractere
    let mut parts = line.strip_prefix("FILE|")?.splitn(4, '|');
    let width = number(parts.next()?);
    let height = number(parts.next()?);
    let duration = number(parts.next()?);
    let path = parts.next()?.to_string();
    Some(Done {
        path,
        width,
        height,
        duration,
        subtitles: Vec::new(),
    })
}

pub fn last_error(log: &str) -> String {
    log.lines()
        .rev()
        .find(|l| l.starts_with("ERROR"))
        .or_else(|| log.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("Unknown yt-dlp error")
        .to_string()
}

pub enum Event {
    Progress(Progress),
    Processing,
}

pub struct Outcome {
    pub success: bool,
    pub file: Option<Done>,
    pub log: String,
}

/// Suit yt-dlp jusqu'a sa fin. La progression peut arriver sur stdout ou stderr
/// (--print active le mode silencieux) : les deux sont donc analyses.
pub fn follow(mut child: Child, mut on_event: impl FnMut(Event)) -> Outcome {
    let (sender, receiver) = mpsc::channel::<String>();
    let streams: [Option<Box<dyn Read + Send>>; 2] = [
        child
            .stdout
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
        child
            .stderr
            .take()
            .map(|s| Box::new(s) as Box<dyn Read + Send>),
    ];
    for stream in streams.into_iter().flatten() {
        let sender = sender.clone();
        thread::spawn(move || {
            for bytes in BufReader::new(stream).split(b'\n').map_while(Result::ok) {
                let line = String::from_utf8_lossy(&bytes).trim().to_string();
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
    }
    drop(sender);

    let mut file = None;
    let mut log: VecDeque<String> = VecDeque::new();
    let mut last: Option<Instant> = None;
    let mut last_stream = "";
    for line in receiver {
        if let Some(progress) = parse_progress(&line) {
            // Au plus 4 mises a jour par seconde
            let due = last.map_or(true, |t| t.elapsed() >= Duration::from_millis(250));
            let finished = progress.percent.map_or(false, |p| p >= 100.0);
            if due || finished || progress.stream != last_stream {
                last = Some(Instant::now());
                last_stream = progress.stream;
                on_event(Event::Progress(progress));
            }
        } else if line.starts_with("POST|") {
            if !line.ends_with("MoveFiles") {
                on_event(Event::Processing);
            }
        } else if let Some(done) = parse_done(&line) {
            file = Some(done);
        } else if !line.is_empty() {
            log.push_back(line);
            if log.len() > 100 {
                log.pop_front();
            }
        }
    }
    let success = child.wait().map_or(false, |status| status.success());
    Outcome {
        success,
        file,
        log: Vec::from(log).join("\n"),
    }
}

// ---------- Commande avec delai maximal ----------

/// Attend la fin d'une commande ; None si le delai est depasse (elle est alors arretee)
pub fn output_within(child: Child, limit: Duration) -> Option<std::io::Result<Output>> {
    let pid = child.id();
    let (sender, receiver) = mpsc::channel();
    // wait_with_output lit les deux sorties : aucun blocage si elles sont volumineuses
    thread::spawn(move || {
        let _ = sender.send(child.wait_with_output());
    });
    match receiver.recv_timeout(limit) {
        Ok(result) => Some(result),
        Err(_) => {
            kill_tree(pid);
            None
        }
    }
}

// ---------- Reparation automatique ----------

const MAX_ATTEMPTS: u32 = 4;

#[derive(Debug, PartialEq)]
pub enum Next {
    /// Reprend les fichiers partiels
    Resume,
    /// Les fichiers partiels sont casses : repart de zero
    Restart,
    GiveUp,
}

/// Retire « ERROR: [site] identifiant: » : un identifiant ou un titre ne doit pas
/// etre pris pour la cause de l'erreur (ex. identifiant contenant « drm »)
fn reason(error: &str) -> &str {
    error
        .strip_prefix("ERROR: [")
        .and_then(|rest| rest.split_once("] "))
        .map(|(_, rest)| rest.split_once(": ").map_or(rest, |(_, cause)| cause))
        .unwrap_or(error)
}

pub fn next_step(error: &str, attempt: u32) -> Next {
    let text = reason(error).to_lowercase();
    let has = |markers: &[&str]| markers.iter().any(|m| text.contains(m));
    // Inutile d'insister : reessayer ne changerait rien
    let permanent = has(&[
        "private video",
        "video unavailable",
        "unsupported url",
        "sign in",
        "members-only",
        "drm",
        "copyright",
        "http error 404",
        "requested format is not available",
        "no space left",
        "not enough space",
        "errno 28",
        "permission denied",
    ]);
    if permanent || attempt >= MAX_ATTEMPTS {
        return Next::GiveUp;
    }
    if has(&[
        "invalid data",
        "postprocessing",
        "conversion failed",
        "http error 416",
        "file is empty",
        "moov atom",
        "incomplete file",
    ]) {
        return Next::Restart;
    }
    // Une coupure du reseau ne doit jamais effacer ce qui est deja telecharge
    Next::Resume
}

pub enum Final {
    Done(Done),
    /// Pause ou annulation demandee
    Stopped,
    Failed(String),
}

/// Ce que l'application fournit a la boucle de telechargement
pub trait Host {
    fn command(&mut self) -> Result<Command, String>;
    /// Appele juste apres le lancement, pour pouvoir arreter le processus
    fn started(&mut self, pid: u32);
    fn finished(&mut self);
    fn stopped(&self) -> bool;
    fn event(&mut self, event: Event);
    fn complete(&self, done: &Done) -> bool;
}

fn single_file(dir: &Path) -> Option<Done> {
    let mut files = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && !is_subtitle(p));
    let first = files.next()?;
    files.next().is_none().then(|| Done {
        path: first.to_string_lossy().into_owned(),
        width: None,
        height: None,
        duration: None,
        subtitles: Vec::new(),
    })
}

/// Lance yt-dlp et repare seul les echecs : reprise, ou nouveau depart si c'est casse.
/// `temp` contient « out » (fichier final) et « parts » (fichiers partiels).
pub fn download_with_repair(host: &mut impl Host, temp: &Path, pause: Duration) -> Final {
    let mut attempt = 0;
    loop {
        attempt += 1;
        if host.stopped() {
            return Final::Stopped;
        }
        let child = match host.command().and_then(|mut command| {
            command
                .spawn()
                .map_err(|e| format!("Could not start yt-dlp: {e}"))
        }) {
            Ok(child) => child,
            Err(error) => return Final::Failed(error),
        };
        host.started(child.id());
        let outcome = follow(child, |event| host.event(event));
        host.finished();

        let error = if outcome.success {
            match outcome.file.or_else(|| single_file(&temp.join("out"))) {
                Some(done) => {
                    host.event(Event::Processing);
                    if host.complete(&done) {
                        return Final::Done(done);
                    }
                    "ERROR: incomplete file".to_string()
                }
                None => "ERROR: file is empty".to_string(),
            }
        } else {
            last_error(&outcome.log)
        };
        if host.stopped() {
            return Final::Stopped;
        }
        match next_step(&error, attempt) {
            Next::GiveUp => return Final::Failed(error),
            Next::Restart => {
                if let Err(e) = fs::remove_dir_all(temp) {
                    if e.kind() != std::io::ErrorKind::NotFound {
                        return Final::Failed(format!("Repair failed: {e}"));
                    }
                }
            }
            Next::Resume => {}
        }
        // Courte attente, interrompue par une pause ou une annulation
        let waiting = Instant::now();
        while waiting.elapsed() < pause * attempt && !host.stopped() {
            thread::sleep(Duration::from_millis(50));
        }
    }
}

// ---------- Priorite ----------

/// yt-dlp et FFmpeg cedent le processeur a l'interface et aux autres programmes :
/// un PC peu puissant reste fluide pendant les conversions
pub fn lower_priority(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Sans fenetre + priorite « inferieure a la normale », heritee par FFmpeg
        command.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        extern "C" {
            fn setpriority(which: i32, who: u32, priority: i32) -> i32;
        }
        const PRIO_PROCESS: i32 = 0;
        // SAFETY : un seul appel systeme, sans memoire ni verrou, autorise apres fork
        unsafe {
            command.pre_exec(|| {
                setpriority(PRIO_PROCESS, 0, 10);
                Ok(())
            });
        }
    }
}

// ---------- Arret ----------

/// Arrete yt-dlp ainsi que ses processus enfants (FFmpeg...)
pub fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Chemin complet : un « taskkill » pose ailleurs ne doit pas etre lance
        let _ = Command::new(crate::tools::windows_system("taskkill.exe"))
            .args(["/T", "/F", "/PID", &pid.to_string()])
            .creation_flags(0x0800_0000)
            .status();
    }
    #[cfg(unix)]
    {
        extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        const SIGTERM: i32 = 15;
        if let Ok(id) = i32::try_from(pid) {
            if id > 1 {
                // SAFETY : appel systeme sans pointeur
                unsafe {
                    // Negative PID: the whole process group (yt-dlp and its FFmpeg)
                    kill(-id, SIGTERM);
                    // A command started without its own group (version checks, desktop
                    // queries) is not a group leader: stop the process itself too
                    kill(id, SIGTERM);
                }
            }
        }
    }
}
