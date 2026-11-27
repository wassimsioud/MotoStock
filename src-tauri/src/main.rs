// Pas de fenêtre de console en version finale sous Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod auth;
mod commands;
mod db;
mod error;
mod state;
#[cfg(test)]
mod test_support;

use state::AppState;

fn main() {
    tauri::Builder::default()
        .manage(AppState::init())
        .invoke_handler(tauri::generate_handler![
            commands::setup::app_status,
            commands::setup::setup_owner,
            commands::auth::login,
            commands::auth::logout,
            commands::auth::current_session,
            commands::profiles::list_permissions_catalog,
            commands::profiles::list_profiles,
            commands::profiles::create_profile,
            commands::profiles::update_profile,
            commands::profiles::duplicate_profile,
            commands::profiles::set_profile_active,
            commands::profiles::delete_profile,
            commands::users::list_users,
            commands::users::create_user,
            commands::users::update_user,
            commands::users::set_user_active,
            commands::users::reset_user_password,
            commands::activity::list_activity,
        ])
        .run(tauri::generate_context!())
        .expect("erreur au lancement de MotoStock");
}
