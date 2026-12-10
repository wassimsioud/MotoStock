//! Commandes Tauri appelées par l'interface. Tout l'accès aux données passe ici.
//!
//! Règle : chaque commande vérifie la session et la permission requise avant
//! d'agir (`auth::session::authorize`). Les seules exceptions sont celles qui
//! précèdent forcément la connexion : `app_status`, `setup_owner`, `login`,
//! `logout` et `current_session`.

pub mod activity;
pub mod auth;
pub mod backup;
pub mod catalog;
pub mod import;
pub mod open_invoices;
pub mod parts;
pub mod profiles;
pub mod purchases;
pub mod reports;
pub mod sales;
pub mod settings;
pub mod setup;
pub mod stock;
pub mod store;
pub mod suppliers;
pub mod users;
pub mod vat;
