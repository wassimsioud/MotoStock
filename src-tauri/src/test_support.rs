//! Outils communs aux tests : une base temporaire avec un Propriétaire.

use rusqlite::Connection;

use crate::auth::password;
use crate::{commands, db};

pub const TEST_PASSWORD: &str = "moto-secret-42";

pub struct TestDb {
    _dir: tempfile::TempDir,
    pub conn: Connection,
    /// Identifiant du compte Propriétaire « patron ».
    pub owner: i64,
}

impl TestDb {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut conn = db::open_in(dir.path()).unwrap();
        let owner = commands::setup::create_owner(&mut conn, "patron", TEST_PASSWORD).unwrap();
        Self { _dir: dir, conn, owner }
    }

    pub fn profile_id(&self, name: &str) -> i64 {
        self.conn
            .query_row("SELECT id FROM profiles WHERE name = ?1", [name], |r| r.get(0))
            .unwrap()
    }

    /// Ajoute directement un compte actif rattaché au profil nommé.
    pub fn add_user(&self, username: &str, profile: &str) -> i64 {
        let hash = password::hash_password(TEST_PASSWORD).unwrap();
        self.conn
            .execute(
                "INSERT INTO users (username, password_hash, profile_id) VALUES (?1, ?2, ?3)",
                rusqlite::params![username, hash, self.profile_id(profile)],
            )
            .unwrap();
        self.conn.last_insert_rowid()
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }
}
