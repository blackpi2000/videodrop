//! Localise les outils externes (dossier « tools », puis PATH) et prepare leur lancement.
use std::env;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// yt-dlp « deplie » installe par l'application : il demarre bien plus vite que la
/// version en un seul fichier, qui se decompresse a chaque lancement
pub const YTDLP_APP: &str = "yt-dlp-app";
/// Fiche de version posee a cote de yt-dlp
pub const VERSION_FILE: &str = "VERSION";

/// Dossier des ressources de l'application (yt-dlp livre par l'installateur Windows)
static RESOURCES: OnceLock<PathBuf> = OnceLock::new();

pub fn set_resources(dir: PathBuf) {
    // « \\?\C:\... » est mal compris par certains programmes : forme ordinaire
    let text = dir.to_string_lossy();
    let plain = match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => dir.clone(),
    };
    let _ = RESOURCES.set(plain);
}

/// Compare des versions du type 2025.11.12 ou 2.5.1
pub fn older(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<u64> {
        let mut p: Vec<u64> = v
            .split(['.', '-'])
            .map(|n| n.parse().unwrap_or(0))
            .collect();
        p.resize(6, 0);
        p
    };
    parts(a) < parts(b)
}

/// Dossiers de yt-dlp, le prefere en premier : celui livre avec l'application
/// l'emporte s'il est plus recent que celui installe auparavant
pub fn ytdlp_dirs(managed: Option<PathBuf>, bundled: Option<PathBuf>) -> Vec<PathBuf> {
    let version = |dir: &Option<PathBuf>| {
        let text = std::fs::read_to_string(dir.as_ref()?.join(VERSION_FILE)).ok()?;
        Some(text.trim().to_string())
    };
    let newer = match (version(&bundled), version(&managed)) {
        (Some(b), Some(m)) => older(&m, &b),
        _ => false,
    };
    let mut dirs: Vec<PathBuf> = managed.into_iter().chain(bundled).collect();
    if newer {
        dirs.reverse();
    }
    dirs
}

fn var(name: &str) -> Option<PathBuf> {
    env::var_os(name)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

/// Dossier « tools » propre a l'utilisateur
pub fn tools_dir() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    base.map(|b| b.join("VideoDrop").join("tools"))
}

fn is_program(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Premier programme trouve. Les dossiers relatifs sont ignores : « . » dans le PATH
/// permettrait de lancer un fichier pose dans le dossier courant.
fn search(dirs: impl IntoIterator<Item = PathBuf>, file: &str) -> Option<PathBuf> {
    let bundle = var("APPDIR");
    dirs.into_iter()
        .filter(|d| d.is_absolute())
        .filter(|d| bundle.as_ref().map_or(true, |b| !d.starts_with(b)))
        .map(|d| d.join(file))
        .find(|p| is_program(p))
}

/// Emplacements habituels, au cas ou le PATH recu par l'application serait incomplet.
/// Uniquement des dossiers que d'autres utilisateurs ne peuvent pas modifier.
fn usual_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    // Une application lancee depuis le menu n'a pas toujours le PATH du terminal
    if let Some(home) = var("HOME") {
        dirs.push(home.join(".deno/bin"));
        dirs.push(home.join(".local/bin"));
    }
    if cfg!(windows) {
        // FFmpeg installe pour tout le PC avec WinGet ou Scoop
        if let Some(local) = var("LOCALAPPDATA") {
            dirs.push(local.join(r"Microsoft\WinGet\Links"));
        }
        if let Some(programs) = var("ProgramFiles") {
            dirs.push(programs.join(r"WinGet\Links"));
        }
        if let Some(user) = var("USERPROFILE") {
            dirs.push(user.join(r"scoop\shims"));
            dirs.push(user.join(r".deno\bin"));
        }
    }
    if cfg!(target_os = "macos") {
        // Homebrew (Apple Silicon puis Intel), puis MacPorts
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
        dirs.push("/opt/local/bin".into());
    }
    dirs
}

fn path_dirs() -> Vec<PathBuf> {
    env::var_os("PATH").map_or_else(Vec::new, |path| env::split_paths(&path).collect())
}

fn program_name(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

/// Programme du systeme (apt, gsettings...), jamais pris dans le dossier de l'application
pub fn find_system(name: &str) -> Option<PathBuf> {
    search(
        path_dirs().into_iter().chain(usual_dirs()),
        &program_name(name),
    )
}

pub fn find(name: &str) -> Result<PathBuf, String> {
    let own = tools_dir();
    let mut dirs: Vec<PathBuf> = Vec::new();
    if name == "yt-dlp" {
        dirs.extend(ytdlp_dirs(
            own.as_ref().map(|d| d.join(YTDLP_APP)),
            RESOURCES.get().map(|r| r.join("tools").join("yt-dlp")),
        ));
    }
    dirs.extend(own);
    dirs.extend(path_dirs());
    dirs.extend(usual_dirs());
    search(dirs, &program_name(name))
        .ok_or_else(|| format!("Missing tool: {name}. Run the tools check again."))
}

/// Programme fourni par Windows, pris dans son dossier systeme
pub fn windows_system(relative: &str) -> PathBuf {
    var("SystemRoot")
        .unwrap_or_else(|| r"C:\Windows".into())
        .join("System32")
        .join(relative)
}

/// Variables que l'AppImage detourne vers ses propres bibliotheques
const APPIMAGE_VARS: [&str; 9] = [
    "PATH",
    "LD_LIBRARY_PATH",
    "PYTHONHOME",
    "PYTHONPATH",
    "PERLLIB",
    "XDG_DATA_DIRS",
    "GSETTINGS_SCHEMA_DIR",
    "QT_PLUGIN_PATH",
    "GTK_PATH",
];

/// Valeur sans les chemins internes a l'AppImage ; None s'il ne reste rien
fn outside(value: &OsStr, bundle: &Path) -> Option<std::ffi::OsString> {
    let kept: Vec<PathBuf> = env::split_paths(value)
        .filter(|p| !p.as_os_str().is_empty() && !p.starts_with(bundle))
        .collect();
    if kept.is_empty() {
        return None;
    }
    env::join_paths(kept).ok()
}

/// Commande pour un outil externe : sans fenetre, sans saisie, et avec
/// l'environnement normal du systeme meme depuis une AppImage
pub fn command(program: impl AsRef<OsStr>) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    if let Some(bundle) = var("APPDIR").filter(|_| cfg!(target_os = "linux")) {
        for name in APPIMAGE_VARS {
            let Some(value) = env::var_os(name) else {
                continue;
            };
            match outside(&value, &bundle) {
                Some(clean) => command.env(name, clean),
                None => command.env_remove(name),
            };
        }
    }
    command
}
