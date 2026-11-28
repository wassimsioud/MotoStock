use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;

use crate::commands;
use crate::db;
use crate::error::{AppError, AppResult};

/// État partagé de l'application : la connexion unique à la base et la session.
pub struct AppState {
    /// Connexion à la base. Si la base n'a pas pu être ouverte, c'est une base
    /// vide en mémoire qui n'est jamais utilisée : `db_error` bloque tout accès.
    db: Mutex<Connection>,
    /// Message d'erreur si la base est absente, illisible ou endommagée. Il est
    /// affiché à l'écran, avec la proposition de restaurer une sauvegarde.
    db_error: Mutex<Option<String>>,
    /// Identifiant de l'utilisateur connecté. La session vit en mémoire, côté
    /// Rust : elle disparaît à la fermeture de l'application.
    session: Mutex<Option<i64>>,
    pub data_dir: PathBuf,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl AppState {
    /// Ouvre la base, applique les migrations, vérifie l'intégrité, puis fait
    /// la sauvegarde automatique du jour si elle n'existe pas encore.
    pub fn init() -> Self {
        let data_dir = db::data_dir();
        let opened = db::open_default().and_then(|conn| {
            db::backup::check_integrity(&conn)?;
            Ok(conn)
        });
        let (conn, error) = match opened {
            Ok(conn) => {
                // Au mieux : un échec de sauvegarde n'empêche pas de travailler.
                let _ = commands::backup::run_auto_backup(&conn, &data_dir);
                (conn, None)
            }
            Err(e) => (
                Connection::open_in_memory().expect("SQLite en mémoire"),
                Some(format!(
                    "Impossible d'ouvrir la base de données dans {} : {e}",
                    data_dir.display()
                )),
            ),
        };
        Self { db: Mutex::new(conn), db_error: Mutex::new(error), session: Mutex::new(None), data_dir }
    }

    /// Connexion à la base, ou l'erreur d'ouverture si elle est inutilisable.
    pub fn conn(&self) -> AppResult<MutexGuard<'_, Connection>> {
        if let Some(message) = self.db_error() {
            return Err(AppError::Internal(message));
        }
        Ok(lock(&self.db))
    }

    /// Accès direct à la connexion, pour la remplacer lors d'une restauration.
    pub fn raw_db(&self) -> MutexGuard<'_, Connection> {
        lock(&self.db)
    }

    pub fn db_error(&self) -> Option<String> {
        lock(&self.db_error).clone()
    }

    pub fn set_db_error(&self, error: Option<String>) {
        *lock(&self.db_error) = error;
    }

    pub fn session_user(&self) -> Option<i64> {
        *lock(&self.session)
    }

    pub fn set_session(&self, user_id: Option<i64>) {
        *lock(&self.session) = user_id;
    }
}
