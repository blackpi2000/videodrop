//! Petite memoire sur disque : evite de lancer les outils et d'interroger le reseau a
//! chaque demarrage, ce qui pese lourd sur un ordinateur peu puissant.
//! N'utilise que la bibliotheque standard.
use std::fs;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Les verifications tournent en parallele
static LOCK: Mutex<()> = Mutex::new(());

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// Empreinte d'un fichier : change des qu'il est remplace ou mis a jour
pub fn stamp(path: &Path) -> Option<String> {
    // Suit les liens : une mise a jour Homebrew change la cible
    let real = fs::canonicalize(path).ok()?;
    let meta = fs::metadata(&real).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let text = format!("{}|{}|{}", real.display(), meta.len(), modified.as_nanos());
    Some(text.replace(['\t', '\n', '\r'], " "))
}

/// Valeur enregistree, si elle concerne le meme fichier et n'est pas trop ancienne
pub fn get(file: &Path, key: &str, stamp: &str, age: Duration) -> Option<String> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let text = fs::read_to_string(file).ok()?;
    text.lines().find_map(|line| {
        let mut parts = line.splitn(4, '\t');
        let (k, s, time, value) = (parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let time: u64 = time.parse().ok()?;
        // Une date dans le futur (horloge reculee) est ignoree
        let fresh = time <= now() && now() - time < age.as_secs();
        (k == key && s == stamp && fresh).then(|| value.to_string())
    })
}

/// Un echec d'ecriture est sans consequence : la verification sera simplement refaite
pub fn put(file: &Path, key: &str, stamp: &str, value: &str) {
    if [key, stamp, value]
        .iter()
        .any(|v| v.contains(['\t', '\n', '\r']))
    {
        return;
    }
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prefix = format!("{key}\t");
    let mut text: String = fs::read_to_string(file)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.starts_with(&prefix))
        .map(|line| format!("{line}\n"))
        .collect();
    text.push_str(&format!("{key}\t{stamp}\t{}\t{value}\n", now()));
    if let Some(parent) = file.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let temporary = file.with_extension("tmp");
    if fs::write(&temporary, text).is_ok() {
        let _ = fs::rename(temporary, file);
    }
}
