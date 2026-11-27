//! Journal d'activité des opérations sensibles.

use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

use crate::auth::{permissions, session};
use crate::error::AppResult;
use crate::state::AppState;

const DEFAULT_LIMIT: i64 = 200;
const MAX_LIMIT: i64 = 1000;

/// Ajoute une ligne au journal. À appeler dans la même transaction que l'opération tracée.
pub fn record(conn: &Connection, user_id: Option<i64>, action: &str, details: &str) -> AppResult<()> {
    conn.execute(
        "INSERT INTO activity_log (user_id, action, details) VALUES (?1, ?2, ?3)",
        rusqlite::params![user_id, action, details],
    )?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: i64,
    /// Date UTC, au format `AAAA-MM-JJ HH:MM:SS`.
    pub date: String,
    pub user_id: Option<i64>,
    pub username: Option<String>,
    /// Profil actuel de l'utilisateur.
    pub profile_name: Option<String>,
    pub action: String,
    pub details: Option<String>,
}

/// Journal, du plus récent au plus ancien, filtrable par utilisateur ou par profil.
pub fn list(
    conn: &Connection,
    session: Option<i64>,
    user_id: Option<i64>,
    profile_id: Option<i64>,
    limit: Option<i64>,
) -> AppResult<Vec<ActivityEntry>> {
    session::authorize(conn, session, permissions::USERS_MANAGE)?;
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);

    let mut stmt = conn.prepare(
        "SELECT a.id, a.date, a.user_id, u.username, p.name, a.action, a.details
         FROM activity_log a
         LEFT JOIN users u ON u.id = a.user_id
         LEFT JOIN profiles p ON p.id = u.profile_id
         WHERE (?1 IS NULL OR a.user_id = ?1) AND (?2 IS NULL OR u.profile_id = ?2)
         ORDER BY a.id DESC LIMIT ?3",
    )?;
    let entries = stmt
        .query_map(rusqlite::params![user_id, profile_id, limit], |r| {
            Ok(ActivityEntry {
                id: r.get(0)?,
                date: r.get(1)?,
                user_id: r.get(2)?,
                username: r.get(3)?,
                profile_name: r.get(4)?,
                action: r.get(5)?,
                details: r.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(entries)
}

#[tauri::command]
pub fn list_activity(
    state: State<'_, AppState>,
    user_id: Option<i64>,
    profile_id: Option<i64>,
    limit: Option<i64>,
) -> AppResult<Vec<ActivityEntry>> {
    let conn = state.conn()?;
    list(&conn, state.session_user(), user_id, profile_id, limit)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::AppError;
    use crate::test_support::*;

    #[test]
    fn journal_is_reserved_to_the_owner() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        assert!(matches!(
            list(&t.conn, Some(vendeur), None, None, None),
            Err(AppError::Forbidden(_))
        ));
        assert!(list(&t.conn, None, None, None, None).is_err());
        assert!(list(&t.conn, Some(t.owner), None, None, None).is_ok());
    }

    #[test]
    fn journal_can_be_filtered_by_user_and_by_profile() {
        let t = TestDb::new();
        let vendeur = t.add_user("vendeur1", "Vendeur");
        record(&t.conn, Some(vendeur), "test.action", "détail vendeur").unwrap();
        record(&t.conn, Some(t.owner), "test.action", "détail patron").unwrap();

        let all = list(&t.conn, Some(t.owner), None, None, None).unwrap();
        // Création du Propriétaire + les deux lignes ci-dessus, la plus récente d'abord.
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].details.as_deref(), Some("détail patron"));

        let by_user = list(&t.conn, Some(t.owner), Some(vendeur), None, None).unwrap();
        assert_eq!(by_user.len(), 1);
        assert_eq!(by_user[0].username.as_deref(), Some("vendeur1"));
        assert_eq!(by_user[0].profile_name.as_deref(), Some("Vendeur"));

        let by_profile =
            list(&t.conn, Some(t.owner), None, Some(t.profile_id("Propriétaire")), None).unwrap();
        assert_eq!(by_profile.len(), 2);
        assert!(by_profile.iter().all(|e| e.username.as_deref() == Some("patron")));

        let limited = list(&t.conn, Some(t.owner), None, None, Some(1)).unwrap();
        assert_eq!(limited.len(), 1);
    }
}
