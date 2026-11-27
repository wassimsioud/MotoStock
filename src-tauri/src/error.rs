use std::fmt;

/// Erreur renvoyée par les commandes. Elle est transmise à l'interface sous
/// forme de texte en français, directement affichable.
#[derive(Debug)]
pub enum AppError {
    /// Saisie invalide.
    Validation(String),
    /// Action refusée (session ou permission manquante, règle métier).
    Forbidden(String),
    /// Erreur SQLite.
    Db(rusqlite::Error),
    /// Erreur de fichier.
    Io(std::io::Error),
    /// Autre erreur interne.
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::Validation(msg) | AppError::Forbidden(msg) | AppError::Internal(msg) => {
                write!(f, "{msg}")
            }
            AppError::Db(e) => write!(f, "Erreur de base de données : {e}"),
            AppError::Io(e) => write!(f, "Erreur de fichier : {e}"),
        }
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        AppError::Db(e)
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::Io(e)
    }
}

impl serde::Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}
