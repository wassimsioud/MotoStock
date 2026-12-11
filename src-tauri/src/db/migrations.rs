//! Migrations versionnées du schéma.
//!
//! Le numéro de version est stocké dans la table `schema_version` (section 5.1).
//! Chaque migration s'exécute dans sa propre transaction : elle est appliquée
//! entièrement ou pas du tout. Avant de migrer une base existante, une copie
//! de sécurité est écrite dans le dossier `Backups`.

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::error::{AppError, AppResult};

/// Une migration : numéro de version atteint, script SQL.
pub type Migration = (i64, &'static str);

/// Liste ordonnée des migrations. Pour faire évoluer le schéma, ajouter une
/// ligne ici et un fichier `migrations/00N_*.sql` ; ne jamais modifier une
/// migration déjà livrée.
pub const MIGRATIONS: &[Migration] = &[
    (1, include_str!("migrations/001_init.sql")),
    (2, include_str!("migrations/002_purchase_status.sql")),
    (3, include_str!("migrations/003_sale_item_total.sql")),
    (4, include_str!("migrations/004_moto_brands.sql")),
    (5, include_str!("migrations/005_open_invoices.sql")),
    (6, include_str!("migrations/006_part_supplier.sql")),
];

/// Version de schéma la plus récente connue de ce logiciel.
pub fn latest_version() -> i64 {
    MIGRATIONS.iter().map(|(version, _)| *version).max().unwrap_or(0)
}

/// Version du schéma de la base ouverte (0 si la base est vide).
pub fn current_version(conn: &Connection) -> AppResult<i64> {
    let has_table: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_version')",
        [],
        |r| r.get(0),
    )?;
    if !has_table {
        return Ok(0);
    }
    Ok(conn.query_row(
        "SELECT COALESCE(MAX(version), 0) FROM schema_version",
        [],
        |r| r.get(0),
    )?)
}

/// Applique les migrations en attente.
pub fn run(conn: &mut Connection, backup_dir: &Path) -> AppResult<()> {
    run_with(conn, backup_dir, MIGRATIONS)
}

fn run_with(conn: &mut Connection, backup_dir: &Path, migrations: &[Migration]) -> AppResult<()> {
    let current = current_version(conn)?;
    let latest = migrations.iter().map(|(v, _)| *v).max().unwrap_or(0);

    if current > latest {
        return Err(AppError::Internal(format!(
            "La base de données (version {current}) a été créée par une version plus récente \
             de MotoStock (version de schéma {latest} attendue). Installez la dernière version du logiciel."
        )));
    }
    if current == latest {
        return Ok(());
    }

    // Base existante : copie de sécurité avant toute modification du schéma.
    if current > 0 {
        backup_before_migration(conn, backup_dir, current)?;
    }

    for (version, sql) in migrations.iter().filter(|(v, _)| *v > current) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute("DELETE FROM schema_version", [])?;
        tx.execute("INSERT INTO schema_version (version) VALUES (?1)", [version])?;
        tx.commit()?;
    }
    Ok(())
}

/// Copie cohérente de la base (contenu du journal WAL inclus) dans `Backups`.
fn backup_before_migration(
    conn: &Connection,
    backup_dir: &Path,
    from_version: i64,
) -> AppResult<PathBuf> {
    std::fs::create_dir_all(backup_dir)?;
    let stamp: String =
        conn.query_row("SELECT strftime('%Y%m%d-%H%M%S', 'now', 'localtime')", [], |r| r.get(0))?;
    let target = backup_dir.join(format!("stock-avant-migration-v{from_version}-{stamp}.db"));
    let target_str = target
        .to_str()
        .ok_or_else(|| AppError::Internal("Chemin de sauvegarde invalide.".into()))?;
    conn.execute("VACUUM INTO ?1", [target_str])?;
    Ok(target)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        conn
    }

    fn latest() -> i64 {
        MIGRATIONS.last().unwrap().0
    }

    fn table_names(conn: &Connection) -> Vec<String> {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name")
            .unwrap();
        let names = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        names
    }

    #[test]
    fn migration_001_creates_the_expected_tables() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();

        assert_eq!(current_version(&conn).unwrap(), latest());
        assert_eq!(
            table_names(&conn),
            vec![
                "activity_log",
                "brands",
                "categories",
                "moto_brands",
                "open_invoice_items",
                "open_invoices",
                "parts",
                "profile_permissions",
                "profiles",
                "purchase_items",
                "purchases",
                "returns",
                "sale_items",
                "sales",
                "schema_version",
                "settings",
                "stock_movements",
                "suppliers",
                "users",
                "vat_rates",
            ]
        );
    }

    /// Règle non négociable : aucune table clients, aucune colonne référençant un client.
    #[test]
    fn there_is_no_customer_table_or_column() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();

        let forbidden = ["customer", "client"];
        for table in table_names(&conn) {
            let mut names = vec![table.clone()];
            let mut stmt = conn
                .prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
                .unwrap();
            names.extend(
                stmt.query_map([], |r| r.get::<_, String>(0))
                    .unwrap()
                    .map(Result::unwrap),
            );
            for name in names {
                let lower = name.to_lowercase();
                assert!(
                    !forbidden.iter().any(|word| lower.contains(word)),
                    "nom interdit dans le schéma : {table}.{name}"
                );
            }
        }
    }

    #[test]
    fn seed_creates_owner_profile_and_two_default_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();

        let system: Vec<String> = conn
            .prepare("SELECT name FROM profiles WHERE is_system = 1")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(system, vec!["Propriétaire"]);

        let count = |profile: &str| -> i64 {
            conn.query_row(
                "SELECT COUNT(*) FROM profile_permissions pp
                 JOIN profiles p ON p.id = pp.profile_id WHERE p.name = ?1",
                [profile],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(count("Vendeur"), 3);
        assert_eq!(count("Magasinier"), 7);

        let vendeur_discount: f64 = conn
            .query_row(
                "SELECT max_discount_percent FROM profiles WHERE name = 'Vendeur'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(vendeur_discount, 5.0);

        // Rien de codé en dur : ni compte, ni taux de TVA.
        for table in ["users", "vat_rates"] {
            let n: i64 = conn
                .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
                .unwrap();
            assert_eq!(n, 0, "{table} doit être vide après la migration");
        }
    }

    #[test]
    fn running_twice_changes_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();
        run(&mut conn, tmp.path()).unwrap();

        let profiles: i64 = conn
            .query_row("SELECT COUNT(*) FROM profiles", [], |r| r.get(0))
            .unwrap();
        assert_eq!(profiles, 3);
        assert_eq!(current_version(&conn).unwrap(), latest());
    }

    /// Test de migration (section 16.5) : une base v1 contenant des données est
    /// migrée vers une version suivante sans perte, après copie de sécurité.
    #[test]
    fn v1_database_is_migrated_without_data_loss() {
        let tmp = tempfile::tempdir().unwrap();
        let db_path = tmp.path().join("stock.db");
        let backups = tmp.path().join("Backups");

        let mut conn = Connection::open(&db_path).unwrap();
        // Une base telle que la version 1 du logiciel l'a créée, avec des données.
        run_with(&mut conn, &backups, &MIGRATIONS[..1]).unwrap();
        assert_eq!(current_version(&conn).unwrap(), 1);
        conn.execute_batch(
            "INSERT INTO brands (name) VALUES ('Yamaha');
             INSERT INTO users (username, password_hash, profile_id) VALUES ('patron', 'x', 1);
             INSERT INTO suppliers (name) VALUES ('Moto Pièces');
             INSERT INTO purchases (supplier_id, date, total, user_id) VALUES (1, '2026-11-01T00:00:00Z', 5000, 1);",
        )
        .unwrap();

        // Mise à jour du logiciel : toutes les migrations suivantes s'appliquent.
        run(&mut conn, &backups).unwrap();

        assert_eq!(current_version(&conn).unwrap(), latest());
        let (total, status): (i64, String) = conn
            .query_row("SELECT total, status FROM purchases", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        assert_eq!((total, status.as_str()), (5000, "valid"));
        let users: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0)).unwrap();
        assert_eq!(users, 1);

        // La copie de sécurité contient la base telle qu'elle était en v1.
        let copies: Vec<_> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        assert_eq!(copies.len(), 1);
        let copy = Connection::open(&copies[0]).unwrap();
        assert_eq!(current_version(&copy).unwrap(), 1);
        let saved: String = copy
            .query_row("SELECT name FROM brands", [], |r| r.get(0))
            .unwrap();
        assert_eq!(saved, "Yamaha");
    }

    #[test]
    fn failed_migration_is_rolled_back() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();

        let mut broken = MIGRATIONS.to_vec();
        broken.push((latest() + 1, "CREATE TABLE demo (id INTEGER); CREATE TABLE profiles (id INTEGER);"));
        assert!(run_with(&mut conn, tmp.path(), &broken).is_err());
        assert_eq!(current_version(&conn).unwrap(), latest());
        assert!(!table_names(&conn).contains(&"demo".to_string()));
    }

    #[test]
    fn database_newer_than_the_software_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let mut conn = memory_db();
        run(&mut conn, tmp.path()).unwrap();
        conn.execute("UPDATE schema_version SET version = 99", [])
            .unwrap();
        assert!(run(&mut conn, tmp.path()).is_err());
    }
}
