//! Commandes appelees par l'ecran de verification, et theme du systeme.
use crate::downloader::Jobs;
use crate::installer;
use crate::progress::Step;
use crate::theme;
use serde::Serialize;
use std::cell::RefCell;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Une seule installation a la fois
static INSTALLING: Mutex<()> = Mutex::new(());

#[derive(Serialize)]
pub struct ToolStatus {
    name: &'static str,
    state: &'static str,
    version: String,
    path: String,
    message: String,
}

/// `force` : « Reverifier » ignore les reponses gardees en memoire
#[tauri::command]
pub async fn check_tools(online: bool, force: bool) -> Result<Vec<ToolStatus>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // Les trois verifications en parallele : demarrage nettement plus court
        thread::scope(|scope| {
            let checks = installer::NAMES
                .map(|name| scope.spawn(move || installer::check(name, online, force)));
            checks
                .into_iter()
                .filter_map(|check| check.join().ok())
                .map(|s| ToolStatus {
                    name: s.name,
                    state: s.state,
                    version: s.version,
                    path: s.path,
                    message: s.message,
                })
                .collect()
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize, Clone)]
struct ToolProgress {
    name: String,
    phase: &'static str,
    label: String,
    percent: Option<f64>,
    received: Option<u64>,
    total: Option<u64>,
    speed: Option<f64>,
    eta: Option<f64>,
}

#[tauri::command]
pub async fn install_tool(app: AppHandle, name: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _turn = INSTALLING.lock().unwrap_or_else(|e| e.into_inner());
        let _blocked = app.state::<Jobs>().begin_install()?;
        // Derniere etape envoyee : (instant, texte)
        let sent: RefCell<Option<(Instant, String)>> = RefCell::new(None);
        installer::install(&name, &|step: Step| {
            let text = format!("{}|{}", step.phase, step.label);
            let due = sent.borrow().as_ref().map_or(true, |(time, last)| {
                *last != text
                    || time.elapsed() >= Duration::from_millis(200)
                    || step.percent.map_or(false, |p| p >= 100.0)
            });
            if !due {
                return;
            }
            *sent.borrow_mut() = Some((Instant::now(), text));
            let _ = app.emit(
                "tool-progress",
                ToolProgress {
                    name: name.clone(),
                    phase: step.phase,
                    label: step.label,
                    percent: step.percent,
                    received: step.received,
                    total: step.total,
                    speed: step.speed,
                    eta: step.eta,
                },
            );
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// "dark", "light", ou rien : la page suit alors le moteur web
#[tauri::command]
pub async fn system_theme() -> Option<&'static str> {
    tauri::async_runtime::spawn_blocking(theme::detect)
        .await
        .unwrap_or(None)
}
