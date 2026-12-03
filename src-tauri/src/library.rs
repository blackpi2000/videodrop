//! Noms des fichiers, verification et registre des telechargements.
//! N'utilise que la bibliotheque standard.
use crate::job::{self, Done};
use crate::tools;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::Stdio;

const SUFFIX: &str = "-videodrop";

/// Empreinte FNV-1a : detecte un fichier modifie ou abime (non cryptographique)
fn fnv(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

const FNV_START: u64 = 0xcbf2_9ce4_8422_2325;

/// Identifie « cette video dans cette qualite » : toujours le meme resultat,
/// ce qui permet de reprendre les fichiers partiels apres un redemarrage
pub fn key(parts: &[&str]) -> String {
    let mut hash = FNV_START;
    for part in parts {
        hash = fnv(fnv(hash, part.as_bytes()), &[0]);
    }
    format!("{hash:016x}")
}

fn hash_file(path: &Path) -> io::Result<u64> {
    let mut file = fs::File::open(path)?;
    let mut buffer = vec![0u8; 1 << 16];
    let mut hash = FNV_START;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok(hash);
        }
        hash = fnv(hash, &buffer[..read]);
    }
}

/// true si les `length` premiers octets des deux fichiers sont identiques
fn same_start(a: &Path, b: &Path, length: u64) -> io::Result<bool> {
    let mut first = fs::File::open(a)?.take(length);
    let mut second = fs::File::open(b)?.take(length);
    let mut x = vec![0u8; 1 << 16];
    let mut y = vec![0u8; 1 << 16];
    let mut left = length;
    while left > 0 {
        let size = left.min(x.len() as u64) as usize;
        first.read_exact(&mut x[..size])?;
        second.read_exact(&mut y[..size])?;
        if x[..size] != y[..size] {
            return Ok(false);
        }
        left -= size as u64;
    }
    Ok(true)
}

// ---------- Verification avec FFmpeg ----------

pub struct Media {
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
}

impl Media {
    /// None : ffprobe n'a pas pu etre lance. Some(None) : fichier illisible.
    fn probe(&self, path: &Path) -> Option<Option<f64>> {
        let out = tools::command(&self.ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "csv=p=0",
            ])
            .arg(path)
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        Some(
            out.status
                .success()
                .then(|| text.trim().parse().unwrap_or(0.0)),
        )
    }

    fn reads(&self, path: &Path, options: &[&str]) -> bool {
        tools::command(&self.ffmpeg)
            .args(["-v", "error", "-xerror", "-i"])
            .arg(path)
            .args(options)
            .args(["-f", "null", "-"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map_or(true, |status| status.success())
    }

    /// Controle rapide d'un nouveau telechargement
    pub fn complete(&self, path: &Path, expected: Option<f64>) -> bool {
        if fs::metadata(path).map_or(true, |m| m.len() == 0) {
            return false;
        }
        let duration = match self.probe(path) {
            Some(Some(duration)) => duration,
            Some(None) => return false,
            None => return true,
        };
        // Un fichier nettement trop court est incomplet
        if let Some(expected) = expected {
            if duration > 0.0 && duration < expected * 0.95 - 2.0 {
                return false;
            }
        }
        self.reads(path, &["-map", "0:v?", "-map", "0:a?", "-c", "copy"])
    }

    fn unopenable(&self, path: &Path) -> bool {
        matches!(self.probe(path), Some(None))
    }

    /// Decodage entier : lent, reserve a un fichier connu qui a change.
    /// FFmpeg peut reussir malgre des donnees abimees : ses messages comptent aussi.
    fn damaged(&self, path: &Path) -> bool {
        let mut command = tools::command(&self.ffmpeg);
        job::lower_priority(&mut command);
        command
            .args(["-v", "error", "-xerror", "-i"])
            .arg(path)
            .args(["-map", "0:v?", "-map", "0:a?", "-f", "null", "-"])
            .stdout(Stdio::null())
            .output()
            .map_or(false, |out| !out.status.success() || !out.stderr.is_empty())
    }
}

// ---------- Registre ----------

#[derive(Clone)]
pub struct Record {
    key: String,
    size: u64,
    hash: u64,
    width: Option<f64>,
    height: Option<f64>,
    duration: Option<f64>,
    pub path: String,
}

impl Record {
    fn line(&self) -> String {
        let text = |v: Option<f64>| v.map_or("NA".to_string(), |v| v.to_string());
        format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}",
            self.key,
            self.size,
            self.hash,
            text(self.width),
            text(self.height),
            text(self.duration),
            self.path
        )
    }

    fn parse(line: &str) -> Option<Record> {
        let mut parts = line.splitn(7, '\t');
        Some(Record {
            key: parts.next()?.to_string(),
            size: parts.next()?.parse().ok()?,
            hash: parts.next()?.parse().ok()?,
            width: parts.next()?.parse().ok(),
            height: parts.next()?.parse().ok(),
            duration: parts.next()?.parse().ok(),
            path: parts.next()?.to_string(),
        })
    }

    pub fn done(&self) -> Done {
        Done {
            path: self.path.clone(),
            width: self.width,
            height: self.height,
            duration: self.duration,
            subtitles: Vec::new(),
        }
    }
}

fn records(index: &Path) -> Vec<Record> {
    fs::read_to_string(index)
        .unwrap_or_default()
        .lines()
        .filter_map(Record::parse)
        .collect()
}

fn known(index: &Path, key: &str, folder: &Path) -> Vec<Record> {
    records(index)
        .into_iter()
        .filter(|r| r.key == key && Path::new(&r.path).parent() == Some(folder))
        .collect()
}

/// Ce telechargement a-t-il deja ete fait dans ce dossier ?
pub fn has_known(index: &Path, key: &str, folder: &Path) -> bool {
    known(index, key, folder)
        .iter()
        .any(|r| Path::new(&r.path).is_file())
}

/// Le meme telechargement, deja present et strictement intact
pub fn intact(index: &Path, key: &str, folder: &Path) -> Option<Record> {
    known(index, key, folder).into_iter().find(|r| {
        let path = Path::new(&r.path);
        fs::metadata(path).map_or(false, |m| m.is_file() && m.len() == r.size)
            && hash_file(path).map_or(false, |h| h == r.hash)
    })
}

pub fn remember(index: &Path, key: &str, done: &Done) -> io::Result<()> {
    let path = Path::new(&done.path);
    let record = Record {
        key: key.to_string(),
        size: fs::metadata(path)?.len(),
        hash: hash_file(path)?,
        width: done.width,
        height: done.height,
        duration: done.duration,
        path: done.path.clone(),
    };
    // Une seule ligne par fichier
    let mut list = records(index);
    list.retain(|r| r.path != record.path);
    list.push(record);
    if let Some(parent) = index.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = index.with_extension("tmp");
    let text: String = list.iter().map(|r| r.line() + "\n").collect();
    fs::write(&temporary, text)?;
    fs::rename(temporary, index)
}

// ---------- Rangement ----------

/// "Title-videodrop.ext", then "Title (2)-videodrop.ext"
fn named(folder: &Path, source: &Path, number: u32) -> PathBuf {
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    let mut name = stem.into_owned();
    if number > 1 {
        name.push_str(&format!(" ({number})"));
    }
    name.push_str(SUFFIX);
    if let Some(extension) = source.extension() {
        name.push('.');
        name.push_str(&extension.to_string_lossy());
    }
    folder.join(name)
}

enum Verdict {
    /// Meme contenu : on garde le fichier present
    Same,
    /// Copie incomplete ou cassee : on la remplace
    Broken,
    /// Autre fichier valide : on n'y touche pas
    Other,
}

fn compare(media: &Media, existing: &Path, fresh: &Path, ours: bool) -> io::Result<Verdict> {
    let old = fs::metadata(existing)?;
    if !old.is_file() {
        return Ok(Verdict::Other);
    }
    let new_size = fs::metadata(fresh)?.len();
    if old.len() <= new_size && same_start(existing, fresh, old.len())? {
        return Ok(if old.len() == new_size {
            Verdict::Same
        } else {
            Verdict::Broken // le debut est identique, il manque la fin
        });
    }
    if media.unopenable(existing) || (ours && media.damaged(existing)) {
        return Ok(Verdict::Broken);
    }
    Ok(Verdict::Other)
}

/// Deplace le fichier telecharge dans la destination, sans ecraser un fichier valide
pub fn place(
    media: &Media,
    index: &Path,
    key: &str,
    folder: &Path,
    fresh: &Path,
) -> Result<PathBuf, String> {
    let error = |e: io::Error| format!("Could not save the file: {e}");
    let mine: Vec<PathBuf> = known(index, key, folder)
        .iter()
        .map(|r| PathBuf::from(&r.path))
        .collect();
    // Les chemins deja connus d'abord, sans les examiner une seconde fois ensuite
    let numbered = (1..1000)
        .map(|n| named(folder, fresh, n))
        .filter(|path| !mine.contains(path));
    let candidates = mine.iter().cloned().chain(numbered);
    for target in candidates {
        // Un chemin deja connu mais disparu n'est pas recree sous un ancien nom
        if !target.exists() {
            if mine.contains(&target) {
                continue;
            }
            fs::rename(fresh, &target).map_err(error)?;
            return Ok(target);
        }
        match compare(media, &target, fresh, mine.contains(&target)).map_err(error)? {
            Verdict::Same => {
                let _ = fs::remove_file(fresh);
                return Ok(target);
            }
            Verdict::Broken => {
                fs::rename(fresh, &target).map_err(error)?;
                return Ok(target);
            }
            Verdict::Other => {}
        }
    }
    Err("Too many files have this name".into())
}
