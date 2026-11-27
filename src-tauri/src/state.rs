use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::db;
use crate::error::{AppError, AppResult};

/// État partagé de l'application : la connexion unique à la base.
pub struct AppState {
    /// Si l'ouverture a échoué, le message est gardé pour être affiché à l'écran
    /// plutôt que de fermer l'application sans explication.
    db: Result<Mutex<Connection>, String>,
    pub data_dir: PathBuf,
}

impl AppState {
    pub fn init() -> Self {
        let data_dir = db::data_dir();
        let db = db::open_default().map(Mutex::new).map_err(|e| {
            format!(
                "Impossible d'ouvrir la base de données dans {} : {e}",
                data_dir.display()
            )
        });
        Self { db, data_dir }
    }

    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        match &self.db {
            Ok(mutex) => Ok(mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())),
            Err(message) => Err(AppError::Internal(message.clone())),
        }
    }
}
