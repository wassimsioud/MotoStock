//! Hachage des mots de passe avec Argon2id. Aucun mot de passe n'est stocké en clair.

use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;

use crate::error::{AppError, AppResult};

pub const MIN_PASSWORD_LENGTH: usize = 8;

/// Refuse les mots de passe trop courts.
pub fn validate_password(password: &str) -> AppResult<()> {
    if password.chars().count() < MIN_PASSWORD_LENGTH {
        return Err(AppError::Validation(format!(
            "Le mot de passe doit contenir au moins {MIN_PASSWORD_LENGTH} caractères."
        )));
    }
    Ok(())
}

/// Argon2id avec les paramètres recommandés par défaut (19 Mio de mémoire, 2 passes).
#[cfg(not(test))]
fn hasher() -> Argon2<'static> {
    Argon2::default()
}

/// Dans les tests seulement : même algorithme, coût minimal. Des dizaines de
/// hachages à 19 Mio lancés en parallèle saturent la mémoire de la machine et
/// faussent les tests de performance.
#[cfg(test)]
fn hasher() -> Argon2<'static> {
    let params = argon2::Params::new(8, 1, 1, None).expect("paramètres Argon2 de test valides");
    Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
}

/// Renvoie le hachage Argon2id (format PHC, sel aléatoire inclus).
pub fn hash_password(password: &str) -> AppResult<String> {
    let salt = SaltString::generate(&mut OsRng);
    hasher()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|e| AppError::Internal(format!("Impossible de hacher le mot de passe : {e}")))
}

/// Vérifie un mot de passe contre son hachage. Utilisé par la connexion (étape 2).
#[cfg_attr(not(test), allow(dead_code))]
pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash)
        .map(|parsed| {
            Argon2::default()
                .verify_password(password.as_bytes(), &parsed)
                .is_ok()
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_is_argon2id_and_never_contains_the_password() {
        let hash = hash_password("moto-secret-42").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(!hash.contains("moto-secret-42"));
    }

    #[test]
    fn same_password_gives_different_hashes() {
        let a = hash_password("moto-secret-42").unwrap();
        let b = hash_password("moto-secret-42").unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn verify_accepts_the_right_password_only() {
        let hash = hash_password("moto-secret-42").unwrap();
        assert!(verify_password("moto-secret-42", &hash));
        assert!(!verify_password("moto-secret-43", &hash));
        assert!(!verify_password("moto-secret-42", "pas-un-hachage"));
    }

    #[test]
    fn short_passwords_are_rejected() {
        assert!(validate_password("1234567").is_err());
        assert!(validate_password("12345678").is_ok());
    }
}
