// Pas de fenêtre de console en version finale sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod commands;
mod db;
mod error;
mod state;

use state::AppState;

fn main() {
    tauri::Builder::default()
        .manage(AppState::init())
        .invoke_handler(tauri::generate_handler![
            commands::setup::app_status,
            commands::setup::setup_owner,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de MotoStock");
}
