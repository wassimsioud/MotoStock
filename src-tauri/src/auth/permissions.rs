//! Catalogue des permissions (section 13.3 du cahier des charges).
//!
//! Les codes sont fixes : ils désignent ce que le logiciel sait faire. Ce que
//! chaque profil a le droit de faire est décidé par le propriétaire et stocké
//! dans la table `profile_permissions`.

#![allow(dead_code)] // certaines constantes ne servent qu'à partir des étapes suivantes

use serde::Serialize;

pub const PARTS_VIEW: &str = "parts.view";
pub const PARTS_EDIT: &str = "parts.edit";
pub const PARTS_DELETE: &str = "parts.delete";
pub const PRICES_PURCHASE_VIEW: &str = "prices.purchase.view";
pub const PRICES_SELL_EDIT: &str = "prices.sell.edit";
pub const SALES_CREATE: &str = "sales.create";
pub const SALES_DISCOUNT: &str = "sales.discount";
pub const SALES_RETURN: &str = "sales.return";
pub const SALES_CANCEL: &str = "sales.cancel";
pub const PURCHASES_MANAGE: &str = "purchases.manage";
pub const SUPPLIERS_MANAGE: &str = "suppliers.manage";
pub const STOCK_ADJUST: &str = "stock.adjust";
pub const STOCK_INVENTORY: &str = "stock.inventory";
pub const REPORTS_VIEW: &str = "reports.view";
pub const REPORTS_FINANCIAL: &str = "reports.financial";
pub const DATA_EXPORT: &str = "data.export";
pub const SETTINGS_VAT: &str = "settings.vat";
pub const SETTINGS_STORE: &str = "settings.store";
pub const BACKUP_MANAGE: &str = "backup.manage";
pub const USERS_MANAGE: &str = "users.manage";
pub const PROFILES_MANAGE: &str = "profiles.manage";

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionDef {
    pub code: &'static str,
    pub label: &'static str,
    /// Réservée au profil Propriétaire : ne peut être donnée à aucun autre profil.
    pub owner_only: bool,
}

const fn perm(code: &'static str, label: &'static str) -> PermissionDef {
    PermissionDef { code, label, owner_only: false }
}

const fn owner_perm(code: &'static str, label: &'static str) -> PermissionDef {
    PermissionDef { code, label, owner_only: true }
}

pub const ALL: &[PermissionDef] = &[
    perm(PARTS_VIEW, "Consulter le catalogue et le stock"),
    perm(PARTS_EDIT, "Ajouter et modifier des pièces"),
    perm(PARTS_DELETE, "Désactiver ou supprimer des pièces"),
    perm(PRICES_PURCHASE_VIEW, "Voir les prix d'achat et les marges"),
    perm(PRICES_SELL_EDIT, "Modifier les prix de vente"),
    perm(SALES_CREATE, "Créer des ventes et imprimer les tickets"),
    perm(SALES_DISCOUNT, "Accorder une remise (jusqu'à la limite du profil)"),
    perm(SALES_RETURN, "Enregistrer un retour de pièce"),
    perm(SALES_CANCEL, "Annuler une vente"),
    perm(PURCHASES_MANAGE, "Créer et valider des achats"),
    perm(SUPPLIERS_MANAGE, "Gérer les fournisseurs"),
    perm(STOCK_ADJUST, "Ajuster le stock manuellement"),
    perm(STOCK_INVENTORY, "Faire un inventaire"),
    perm(REPORTS_VIEW, "Voir les rapports de ventes"),
    perm(REPORTS_FINANCIAL, "Voir marges et valeur du stock"),
    perm(DATA_EXPORT, "Exporter en CSV, Excel ou PDF"),
    perm(SETTINGS_VAT, "Modifier les taux de TVA"),
    perm(SETTINGS_STORE, "Modifier les informations du magasin"),
    perm(BACKUP_MANAGE, "Sauvegarder et restaurer"),
    owner_perm(USERS_MANAGE, "Gérer les comptes utilisateurs"),
    owner_perm(PROFILES_MANAGE, "Gérer les profils et permissions"),
];

pub fn find(code: &str) -> Option<&'static PermissionDef> {
    ALL.iter().find(|p| p.code == code)
}

/// Vrai si la permission existe et peut être donnée à un profil autre que Propriétaire.
pub fn is_assignable(code: &str) -> bool {
    find(code).is_some_and(|p| !p.owner_only)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogue_matches_the_specification() {
        assert_eq!(ALL.len(), 21);
        let mut codes: Vec<_> = ALL.iter().map(|p| p.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 21, "codes en double");
    }

    #[test]
    fn only_users_and_profiles_management_are_owner_only() {
        let owner_only: Vec<_> = ALL.iter().filter(|p| p.owner_only).map(|p| p.code).collect();
        assert_eq!(owner_only, vec![USERS_MANAGE, PROFILES_MANAGE]);
        // settings.vat peut être déléguée par le propriétaire.
        assert!(is_assignable(SETTINGS_VAT));
        assert!(!is_assignable(USERS_MANAGE));
        assert!(!is_assignable("inconnue.permission"));
    }
}
