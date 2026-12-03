// Pas de console supplementaire sous Windows en version finale
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod checksum;
mod downloader;
mod installer;
mod job;
mod library;
mod memo;
mod progress;
mod setup;
mod theme;
mod tools;

use tauri::{Manager, RunEvent};

fn main() {
    tauri::Builder::default()
        // En premier : deux fenetres ecriraient dans les memes fichiers partiels
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(downloader::Jobs::default())
        .setup(|app| {
            // L'installateur Windows contient yt-dlp dans les ressources
            if cfg!(windows) {
                if let Ok(dir) = app.path().resource_dir() {
                    tools::set_resources(dir);
                }
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            setup::check_tools,
            setup::install_tool,
            setup::system_theme,
            downloader::analyze,
            downloader::cancel_analysis,
            downloader::download,
            downloader::pause,
            downloader::cancel,
            downloader::default_folder,
            downloader::pick_folder,
            downloader::open_folder,
        ])
        .build(tauri::generate_context!())
        .expect("failed to start the application")
        .run(|app, event| {
            // Ne laisse aucun yt-dlp / ffmpeg tourner apres la fermeture
            if let RunEvent::Exit = event {
                app.state::<downloader::Jobs>().kill_all();
                installer::stop_downloads();
            }
        });
}
