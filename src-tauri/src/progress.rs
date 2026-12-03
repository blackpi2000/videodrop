//! Avancement d'une installation : pourcentage, vitesse et temps restant.
//! N'utilise que la bibliotheque standard.
use std::collections::VecDeque;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Default)]
pub struct Step {
    /// wait | download | verify | extract | install
    pub phase: &'static str,
    pub label: String,
    /// None : duree inconnue
    pub percent: Option<f64>,
    pub received: Option<u64>,
    pub total: Option<u64>,
    /// Octets par seconde
    pub speed: Option<f64>,
    /// Secondes restantes (estimation)
    pub eta: Option<f64>,
}

impl Step {
    pub fn new(phase: &'static str, label: impl Into<String>) -> Step {
        Step {
            phase,
            label: label.into(),
            ..Default::default()
        }
    }
}

pub type Report<'a> = &'a dyn Fn(Step);

/// Vitesse mesuree sur les dernieres secondes : plus stable qu'une valeur instantanee
#[derive(Default)]
pub struct Meter {
    samples: VecDeque<(Instant, u64)>,
}

const WINDOW: Duration = Duration::from_secs(6);

impl Meter {
    pub fn speed(&mut self, now: Instant, received: u64) -> Option<f64> {
        // Un nouvel essai peut repartir de zero
        if self.samples.back().map_or(false, |s| received < s.1) {
            self.samples.clear();
        }
        self.samples.push_back((now, received));
        while self.samples.len() > 2 && now.duration_since(self.samples[0].0) > WINDOW {
            self.samples.pop_front();
        }
        let (start, first) = *self.samples.front()?;
        let seconds = now.duration_since(start).as_secs_f64();
        (seconds >= 1.0).then(|| (received - first) as f64 / seconds)
    }
}

/// Etat d'un telechargement dont la taille totale est parfois connue
pub fn download_step(label: &str, received: u64, total: Option<u64>, speed: Option<f64>) -> Step {
    // Une taille annoncee depassee est fausse : on ne l'affiche plus
    let total = total.filter(|t| *t > 0 && received <= *t);
    Step {
        phase: "download",
        label: label.to_string(),
        percent: total.map(|t| received as f64 / t as f64 * 100.0),
        received: Some(received),
        total,
        speed,
        eta: match (total, speed) {
            (Some(t), Some(s)) if s > 1.0 => Some((t - received) as f64 / s),
            _ => None,
        },
    }
}

/// Temps restant estime d'apres le pourcentage deja fait
pub fn eta_from_percent(percent: f64, elapsed: Duration) -> Option<f64> {
    let seconds = elapsed.as_secs_f64();
    (percent >= 5.0 && percent < 100.0 && seconds >= 2.0)
        .then(|| seconds * (100.0 - percent) / percent)
}

/// Ligne « dlstatus » ou « pmstatus » d'APT : (phase, pourcentage)
pub fn apt_status(line: &str) -> Option<(&'static str, f64)> {
    let mut parts = line.split(':');
    let (phase, skip) = match parts.next()? {
        // dlstatus:nombre:pourcentage:texte
        "dlstatus" => ("download", 1),
        // pmstatus:paquet[:architecture]:pourcentage:texte
        "pmstatus" => ("install", 1),
        _ => return None,
    };
    let percent = parts
        .skip(skip)
        .find_map(|p| p.trim().parse::<f64>().ok())?;
    (0.0..=100.0).contains(&percent).then_some((phase, percent))
}

/// Taille annoncee par la derniere reponse (apres les redirections)
pub fn content_length(headers: &str) -> Option<u64> {
    let mut length = None;
    for line in headers.lines() {
        if line.starts_with("HTTP/") {
            length = None;
        } else if let Some((key, value)) = line.split_once(':') {
            if key.trim().eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().ok();
            }
        }
    }
    length.filter(|n| *n > 0)
}
