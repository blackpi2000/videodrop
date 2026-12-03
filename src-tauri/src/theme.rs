//! Theme du bureau sous Linux. WebKitGTK ne suit pas toujours le reglage du bureau
//! (XFCE, AppImage...) : on le lit directement. Windows et macOS n'en ont pas besoin.
//! N'utilise que la bibliotheque standard.
use crate::{job, tools};
use std::env;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

/// Un service de bureau absent ne doit jamais bloquer
const LIMIT: Duration = Duration::from_millis(1500);

fn ask(program: &str, args: &[&str]) -> Option<String> {
    let child = tools::command(tools::find_system(program)?)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let out = job::output_within(child, LIMIT)?.ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .trim()
            .trim_matches('\'')
            .to_string()
    })
}

/// « Greybird-dark », « BreezeDark », « Adwaita:dark »... mais pas « Arc-Darker »,
/// dont seule la barre de titre est sombre
pub fn dark_name(name: &str) -> bool {
    name.to_ascii_lowercase()
        .split(['-', '_', ' ', ':', '.'])
        .any(|word| word.ends_with("dark"))
}

/// Reponse du portail : 1 = sombre, 2 = clair, 0 = sans avis
pub fn portal_scheme(answer: &str) -> Option<bool> {
    if answer.contains("uint32 1") {
        Some(true)
    } else if answer.contains("uint32 2") {
        Some(false)
    } else {
        None
    }
}

/// ~/.config/gtk-3.0/settings.ini : Some(true) = sombre, Some(false) = theme clair nomme
pub fn gtk_settings(text: &str) -> Option<bool> {
    let value = |key: &str| {
        text.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name.trim() == key).then(|| value.trim().trim_matches('"'))
        })
    };
    if matches!(
        value("gtk-application-prefer-dark-theme"),
        Some("1" | "true")
    ) {
        return Some(true);
    }
    value("gtk-theme-name").map(dark_name)
}

fn settings_file() -> Option<bool> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    gtk_settings(&std::fs::read_to_string(config.join("gtk-3.0/settings.ini")).ok()?)
}

fn portal() -> Option<bool> {
    portal_scheme(&ask(
        "gdbus",
        &[
            "call",
            "--session",
            "--timeout",
            "1",
            "--dest",
            "org.freedesktop.portal.Desktop",
            "--object-path",
            "/org/freedesktop/portal/desktop",
            "--method",
            "org.freedesktop.portal.Settings.Read",
            "org.freedesktop.appearance",
            "color-scheme",
        ],
    )?)
}

fn gsettings(schema: &str, key: &str) -> Option<String> {
    ask("gsettings", &["get", schema, key])
}

fn color_scheme() -> Option<bool> {
    match gsettings("org.gnome.desktop.interface", "color-scheme")?.as_str() {
        "prefer-dark" => Some(true),
        "prefer-light" => Some(false),
        _ => None,
    }
}

/// Some(true) = sombre, Some(false) = clair, None = inconnu
fn linux_dark() -> Option<bool> {
    // Dans une AppImage, GTK_THEME est impose par le lanceur : il ne dit rien du bureau
    if env::var_os("APPDIR").is_none() {
        if let Ok(theme) = env::var("GTK_THEME") {
            if !theme.is_empty() {
                return Some(dark_name(&theme));
            }
        }
    }
    let desktop = env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_default()
        .to_ascii_lowercase();
    if desktop.contains("xfce") {
        // Sous XFCE, le nom du theme fait foi ; les reglages GNOME restent souvent par defaut
        if let Some(name) = ask("xfconf-query", &["-c", "xsettings", "-p", "/Net/ThemeName"]) {
            let preferred = || portal() == Some(true) || color_scheme() == Some(true);
            return Some(dark_name(&name) || settings_file() == Some(true) || preferred());
        }
    }
    if let Some(dark) = portal().or_else(color_scheme) {
        return Some(dark);
    }
    let schema = if desktop.contains("cinnamon") {
        "org.cinnamon.desktop.interface"
    } else if desktop.contains("mate") {
        "org.mate.interface"
    } else {
        "org.gnome.desktop.interface"
    };
    let named = gsettings(schema, "gtk-theme").map(|name| dark_name(&name));
    match (named, settings_file()) {
        (Some(true), _) | (_, Some(true)) => Some(true),
        (named, file) => named.or(file),
    }
}

/// "dark", "light", ou None : la page suit alors le reglage vu par le moteur web
pub fn detect() -> Option<&'static str> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    linux_dark().map(|dark| if dark { "dark" } else { "light" })
}
