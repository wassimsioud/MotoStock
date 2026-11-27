use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::db;
use crate::error::{AppError, AppResult};

/// État partagé de l'application : la connexion unique à la base et la session.
pub struct AppState {
    /// Si l'ouverture a échoué, le message est gardé pour être affiché à l'écran
    /// plutôt que de fermer l'application sans explication.
    db: Result<Mutex<Connection>, String>,
    /// Identifiant de l'utilisateur connecté. La session vit en mémoire, côté
    /// Rust : elle disparaît à la fermeture de l'application.
    session: Mutex<Option<i64>>,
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
        Self { db, session: Mutex::new(None), data_dir }
    }

    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        match &self.db {
            Ok(mutex) => Ok(mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())),
            Err(message) => Err(AppError::Internal(message.clone())),
        }
    }

    pub fn session_user(&self) -> Option<i64> {
        *self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn set_session(&self, user_id: Option<i64>) {
        *self.session.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = user_id;
    }
}
