//! Authentification : mots de passe, session et permissions.

pub mod password;
pub mod permissions;
pub mod session;

use crate::error::{AppError, AppResult};

pub const MIN_USERNAME_LENGTH: usize = 3;
pub const MAX_USERNAME_LENGTH: usize = 50;

/// Nettoie et valide un identifiant de connexion.
pub fn validate_username(username: &str) -> AppResult<&str> {
    let username = username.trim();
    let length = username.chars().count();
    if !(MIN_USERNAME_LENGTH..=MAX_USERNAME_LENGTH).contains(&length) {
        return Err(AppError::Validation(format!(
            "L'identifiant doit contenir entre {MIN_USERNAME_LENGTH} et {MAX_USERNAME_LENGTH} caractères."
        )));
    }
    Ok(username)
}
