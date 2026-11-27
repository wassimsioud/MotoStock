# Cahier des charges – MotoStock

Logiciel de bureau Windows pour la gestion d'un magasin de pièces détachées de motos

Version 2.0 (destinée à Claude Code) – 26 novembre 2026

## 1. Présentation du projet

### 1.1 Contexte

Un magasin de pièces de moto gère aujourd'hui son stock, ses achats et ses ventes de façon manuelle (cahier, tableur). Cela provoque des erreurs de quantité, des ruptures de stock imprévues et une perte de temps lors des inventaires et de la facturation.

### 1.2 Objectif

Développer un logiciel de bureau, léger et fonctionnant hors ligne, qui permet de :

- suivre le stock de pièces en temps réel ;
- enregistrer les achats auprès des fournisseurs et les ventes ;
- éditer des tickets et factures ;
- consulter des statistiques simples (ventes, marges, stock faible) ;
- conserver les données sur le PC même après la désinstallation du logiciel.

### 1.3 Périmètre

Inclus : gestion des pièces, fournisseurs, achats, ventes, stock, alertes, rapports, sauvegardes, profils et permissions, TVA configurable.

Exclus de la version 1 : gestion des clients (aucune table clients en base de données), vente en ligne, application mobile, multi-magasins, comptabilité complète.

## 2. Utilisateurs

| Profil | Droits |
|---|---|
| Administrateur (propriétaire) | Accès total : paramètres, prix d'achat, rapports, sauvegardes, gestion des comptes |
| Vendeur | Ventes, consultation du stock, impression des tickets. Pas d'accès aux prix d'achat ni aux rapports financiers |

Ces deux profils ne sont que des exemples de départ : le propriétaire peut créer, modifier et supprimer d'autres profils (section 13).

## 3. Environnement technique

### 3.1 Plateforme cible

- Système : Windows 10 et Windows 11 (64 bits).
- Fonctionnement 100 % hors ligne, sur un seul poste.
- Configuration minimale : 4 Go de RAM, 200 Mo d'espace disque pour l'application, processeur double cœur.

### 3.2 Stack technique recommandée

| Couche | Technologie |
|---|---|
| Application de bureau | Tauri (Rust), installateur léger de 5 à 10 Mo |
| Interface | Svelte (ou React) + Tailwind CSS |
| Base de données | SQLite (fichier unique), mode WAL activé |
| Export | PDF (jsPDF ou impression système), CSV/Excel |
| Installateur | NSIS ou MSI généré par Tauri |

## 4. Besoins fonctionnels

### 4.1 Gestion des pièces (catalogue)

- Ajouter, modifier, désactiver et rechercher une pièce.
- Champs : référence, désignation, marque, catégorie, modèles de moto compatibles, prix d'achat, prix de vente, taux de TVA, quantité en stock, seuil minimum, emplacement (étagère/rayon), code-barres (optionnel), date de création.
- Recherche rapide par référence, désignation, marque ou modèle compatible.
- Filtres par catégorie, marque et état du stock (normal, faible, rupture).
- Import initial du catalogue depuis un fichier CSV/Excel.

### 4.2 Gestion des fournisseurs

- Ajouter, modifier et consulter un fournisseur (nom, téléphone, adresse, e-mail, notes).
- Historique des achats par fournisseur.

### 4.3 Gestion des achats (approvisionnement)

- Création d'un bon d'achat : fournisseur, date, liste de pièces, quantités, prix d'achat unitaires.
- À la validation, le stock est augmenté automatiquement.
- Mise à jour optionnelle du prix d'achat de la pièce.
- Consultation de l'historique et annulation encadrée (réservée au propriétaire, avec trace).

### 4.4 Gestion des ventes

- Création rapide d'une vente : recherche de pièce, quantité, remise éventuelle, mode de paiement (espèces, carte, chèque, autre).
- Contrôle du stock disponible avant validation.
- À la validation, le stock est diminué automatiquement.
- Impression d'un ticket de caisse ou d'une facture PDF, avec numérotation automatique et continue.
- **Aucune fiche client n'est créée ni stockée.** Un champ texte libre facultatif « nom sur la facture » peut être saisi pour la vente, sans table clients ni lien vers un client.
- Gestion des retours : retour de pièce avec remise en stock et trace de l'opération.

### 4.5 Gestion du stock

- Vue du stock actuel avec valeur totale (au prix d'achat et au prix de vente).
- Alertes visibles pour les pièces sous le seuil minimum.
- Ajustement manuel du stock (casse, perte, inventaire) avec motif obligatoire.
- Journal complet des mouvements : achat, vente, retour, ajustement.
- Module d'inventaire : saisie des quantités comptées et calcul des écarts.

### 4.6 Rapports et statistiques

- Ventes par jour, semaine, mois et période personnalisée.
- Marge bénéficiaire par pièce et par période.
- Pièces les plus vendues et pièces dormantes.
- Liste de réapprovisionnement (pièces sous le seuil).
- Export en PDF, CSV et Excel.

### 4.7 Utilisateurs et sécurité

- Connexion par identifiant et mot de passe (mot de passe haché, jamais stocké en clair).
- Profils créés et gérés par le propriétaire, chacun avec ses permissions (section 13).
- Journal d'activité des opérations sensibles (suppression, annulation, ajustement de stock, changement de prix).

### 4.8 Paramètres

- Informations du magasin (nom, adresse, téléphone, logo) pour les factures.
- Devise, taux de TVA modifiables librement par le propriétaire (section 14), format de numérotation des factures.
- Gestion des catégories et des marques.
- Choix de l'emplacement des sauvegardes.

## 5. Base de données

### 5.1 Principes

- Moteur : SQLite, un seul fichier `stock.db`.
- **Aucune table `customers` (clients).**
- Intégrité assurée par des clés étrangères et des transactions (une vente ou un achat est enregistré entièrement ou pas du tout).
- Numéro de version du schéma stocké dans la base pour permettre les migrations lors des mises à jour.

### 5.2 Tables principales

| Table | Contenu principal |
|---|---|
| `users` | id, identifiant, mot de passe haché, profile_id, actif |
| `categories` | id, nom |
| `brands` | id, nom |
| `parts` | id, référence, désignation, brand_id, category_id, modèles compatibles, prix d'achat, prix de vente, quantité, seuil minimum, emplacement, code-barres, actif |
| `suppliers` | id, nom, téléphone, adresse, e-mail, notes |
| `purchases` | id, supplier_id, date, total, user_id |
| `purchase_items` | id, purchase_id, part_id, quantité, prix d'achat unitaire |
| `sales` | id, numéro de facture, date, total, remise, mode de paiement, nom libre facultatif, user_id |
| `sale_items` | id, sale_id, part_id, quantité, prix de vente unitaire, prix d'achat au moment de la vente |
| `stock_movements` | id, part_id, type, quantité, date, motif, référence de l'opération, user_id |
| `returns` | id, sale_id, part_id, quantité, date, motif |
| `activity_log` | id, user_id, action, date, détails |
| `settings` | clé, valeur |
| `schema_version` | version |
| `profiles` | id, nom, description, système (profil Propriétaire intégré), remise max en %, actif |
| `profile_permissions` | profile_id, code de permission |
| `vat_rates` | id, nom, taux en %, par défaut, actif |

Le prix d'achat est copié dans `sale_items` au moment de la vente afin que le calcul des marges reste exact même si le prix de la pièce change plus tard. Le schéma SQL complet est donné en section 15.

## 6. Persistance des données après désinstallation

Exigence principale : les données doivent rester sur le PC même si le logiciel est supprimé.

- La base de données est stockée hors du dossier d'installation, par exemple `C:\ProgramData\MotoStock\stock.db` (ou `Documents\MotoStock\`).
- Le dossier et le fichier sont créés au premier lancement, jamais dans le dossier du programme.
- Le désinstalleur ne supprime pas ce dossier. Il peut seulement proposer, par une case à cocher décochée par défaut, de supprimer les données.
- À la réinstallation, le logiciel détecte la base existante, la réutilise et applique si nécessaire les migrations de schéma.
- Le dossier de données doit avoir des droits d'accès en lecture et écriture pour les utilisateurs Windows du poste.

## 7. Sauvegarde et restauration

- Sauvegarde automatique quotidienne dans `...\MotoStock\Backups\`, avec conservation des 7 à 30 dernières copies.
- Bouton « Sauvegarder maintenant » avec export vers une clé USB ou un autre dossier.
- Fonction de restauration depuis une sauvegarde, avec confirmation et copie de sécurité de la base actuelle avant remplacement.
- Vérification de l'intégrité de la base au démarrage ; proposition de restauration en cas de corruption.

## 8. Besoins non fonctionnels

| Critère | Exigence |
|---|---|
| Légèreté | Installateur inférieur à 15 Mo, consommation mémoire inférieure à 150 Mo en fonctionnement |
| Performance | Démarrage en moins de 3 secondes ; recherche de pièce en moins de 300 ms sur 50 000 références |
| Fiabilité | Aucune perte de données en cas de coupure de courant (SQLite WAL, transactions) |
| Ergonomie | Interface claire, utilisable au clavier (recherche, validation de vente), lisible pour un utilisateur non technicien |
| Langue | Interface en français (extension possible à l'arabe et à l'anglais) |
| Sécurité | Mots de passe hachés, profils et permissions, journal d'activité |
| Maintenabilité | Code modulaire, migrations de base versionnées, mises à jour par nouvel installateur sans perte de données |
| Hors ligne | Aucune connexion Internet requise |

## 9. Écrans principaux

1. Connexion
2. Tableau de bord (ventes du jour, alertes de stock, valeur du stock)
3. Catalogue des pièces (liste, fiche, ajout/modification)
4. Nouvelle vente (écran de caisse rapide)
5. Historique des ventes et réimpression de facture
6. Achats et fournisseurs
7. Mouvements de stock et inventaire
8. Rapports et exports
9. Paramètres : TVA, profils, utilisateurs, sauvegardes, magasin

## 10. Livrables

- Installateur Windows (.exe ou .msi).
- Code source documenté.
- Script de création et de migration de la base de données.
- Manuel utilisateur (PDF) et guide d'installation.
- Jeu de données de test.

## 11. Planning prévisionnel

| Phase | Contenu | Durée estimée |
|---|---|---|
| 1 | Analyse, maquettes des écrans, schéma de base | 1 semaine |
| 2 | Base de données, catalogue, fournisseurs | 2 semaines |
| 3 | Achats, ventes, mouvements de stock | 3 semaines |
| 4 | Factures PDF, rapports, exports | 2 semaines |
| 5 | Utilisateurs, sauvegardes, installateur | 1 semaine |
| 6 | Tests, corrections, formation, livraison | 1 à 2 semaines |

Durée totale estimée : 10 à 11 semaines pour un développeur.

## 12. Critères d'acceptation

- Une vente et un achat mettent à jour le stock correctement et immédiatement.
- Aucune table clients n'existe dans la base de données.
- Après désinstallation puis réinstallation, toutes les données sont retrouvées intactes.
- Une coupure de courant simulée pendant une vente ne corrompt pas la base.
- Les sauvegardes automatiques et la restauration fonctionnent.
- Un profil sans la permission correspondante ne peut ni voir les prix d'achat ni accéder aux rapports financiers.
- Le propriétaire peut modifier les taux de TVA et gérer les profils sans intervention d'un développeur.
- Le logiciel fonctionne sur Windows 10 et Windows 11 sans connexion Internet.

## 13. Gestion des profils et permissions

Le propriétaire crée lui-même les profils (rôles) et les comptes utilisateurs, et décide pour chaque profil de ce qui est autorisé. Un profil est un ensemble de permissions ; un compte utilisateur est rattaché à un seul profil.

### 13.1 Ce que le propriétaire peut faire

- Créer un profil : nom unique, description, permissions cochées une par une, remise maximale autorisée en %.
- Modifier un profil : les changements s'appliquent à la prochaine action de chaque utilisateur connecté, sans redémarrage.
- Dupliquer un profil existant pour en créer un proche.
- Désactiver un profil, ou le supprimer s'il n'a plus aucun utilisateur actif ; sinon l'application demande de réaffecter ces utilisateurs à un autre profil.
- Créer, modifier, désactiver un compte utilisateur, lui affecter un profil, réinitialiser son mot de passe.
- Consulter le journal d'activité filtré par utilisateur ou par profil.

### 13.2 Règles obligatoires

- Le profil **Propriétaire** est intégré : toutes les permissions, non modifiable, non supprimable, non désactivable.
- Il reste toujours au moins un compte Propriétaire actif ; l'application refuse de désactiver ou de rétrograder le dernier.
- Un utilisateur ne peut ni modifier son propre profil ni s'attribuer de permissions.
- Les permissions sont vérifiées **côté Rust** pour chaque commande, jamais seulement en masquant des boutons dans l'interface.
- Au premier lancement, un assistant force la création du compte Propriétaire (identifiant et mot de passe choisis par l'utilisateur). Aucun mot de passe par défaut n'est codé dans le logiciel.
- Mots de passe hachés avec Argon2 ; verrouillage temporaire après 5 échecs de connexion.
- Profils créés au premier lancement, modifiables et supprimables : **Vendeur** et **Magasinier**.

### 13.3 Liste des permissions

| Code | Permission | Vendeur (défaut) | Magasinier (défaut) |
|---|---|---|---|
| parts.view | Consulter le catalogue et le stock | Oui | Oui |
| parts.edit | Ajouter et modifier des pièces | Non | Oui |
| parts.delete | Désactiver ou supprimer des pièces | Non | Non |
| prices.purchase.view | Voir les prix d'achat et les marges | Non | Non |
| prices.sell.edit | Modifier les prix de vente | Non | Non |
| sales.create | Créer des ventes et imprimer les tickets | Oui | Non |
| sales.discount | Accorder une remise (jusqu'à la limite du profil) | Oui, 5 % | Non |
| sales.return | Enregistrer un retour de pièce | Non | Non |
| sales.cancel | Annuler une vente | Non | Non |
| purchases.manage | Créer et valider des achats | Non | Oui |
| suppliers.manage | Gérer les fournisseurs | Non | Oui |
| stock.adjust | Ajuster le stock manuellement | Non | Oui |
| stock.inventory | Faire un inventaire | Non | Oui |
| reports.view | Voir les rapports de ventes | Non | Non |
| reports.financial | Voir marges et valeur du stock | Non | Non |
| data.export | Exporter en CSV, Excel ou PDF | Non | Oui |
| settings.vat | Modifier les taux de TVA | Non | Non |
| settings.store | Modifier les informations du magasin | Non | Non |
| backup.manage | Sauvegarder et restaurer | Non | Non |
| users.manage | Gérer les comptes utilisateurs | Non | Non |
| profiles.manage | Gérer les profils et permissions | Non | Non |

Seul le Propriétaire possède `users.manage`, `profiles.manage` et `settings.vat` de façon fixe ; le propriétaire peut cependant déléguer `settings.vat` à un autre profil.

## 14. Gestion de la TVA

Le propriétaire fixe lui-même les taux de TVA, sans passer par un développeur. Aucun taux n'est codé en dur dans le logiciel.

### 14.1 Fonctionnalités

- Écran **Paramètres > TVA** : liste des taux avec nom, pourcentage (0 à 100, deux décimales), taux par défaut et état actif.
- Ajouter un taux (par exemple 19 %, 7 %, 0 %), le modifier, le désactiver ; le supprimer seulement s'il n'a jamais été utilisé.
- Un seul taux est marqué « par défaut » : il s'applique aux nouvelles pièces.
- Chaque pièce est rattachée à un taux (`vat_rate_id`), modifiable dans sa fiche ; un taux 0 % permet de gérer les pièces exonérées.
- Option « Appliquer ce changement à toutes les pièces utilisant l'ancien taux », avec récapitulatif du nombre de pièces touchées et confirmation avant validation.
- Option générale « Les prix saisis sont : HT ou TTC » ; le logiciel calcule et affiche l'autre valeur.
- Option pour désactiver complètement la TVA (magasin non assujetti) : les factures n'affichent alors plus de ligne TVA.
- Réservé à la permission `settings.vat` ; chaque modification est écrite dans le journal d'activité avec l'ancien et le nouveau taux.

### 14.2 Règles de calcul

- La TVA est calculée **par ligne de vente**, avec le taux de la pièce au moment de la vente.
- Ce taux est copié dans la ligne de vente (`vat_rate_percent`) : changer un taux plus tard ne modifie jamais les factures déjà émises ni les marges déjà calculées.
- Prix saisi HT : TVA = HT × taux / 100 ; TTC = HT + TVA.
- Prix saisi TTC : HT = TTC / (1 + taux / 100) ; TVA = TTC − HT.
- La remise s'applique avant le calcul de la TVA.
- Arrondi à la précision de la devise (nombre de décimales réglable : 2 ou 3), appliqué à chaque ligne puis sommé.
- Facture et ticket : total HT, détail de la TVA par taux, total TTC.
- Les marges et statistiques sont calculées hors TVA.

### 14.3 Critères de validation

- Passer le taux de 19 % à 7 % n'altère aucune facture passée.
- Une vente mêlant deux taux affiche deux lignes de TVA exactes sur la facture.
- Un vendeur sans `settings.vat` ne voit pas l'écran TVA et la commande Rust correspondante est refusée.

## 15. Schéma SQL de référence

Schéma initial (migration 001) à implémenter tel quel, puis à faire évoluer par migrations numérotées. Il ne contient **aucune table clients**.

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE schema_version (version INTEGER NOT NULL);

CREATE TABLE profiles (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  description TEXT,
  is_system INTEGER NOT NULL DEFAULT 0,
  max_discount_percent REAL NOT NULL DEFAULT 0,
  active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE profile_permissions (
  profile_id INTEGER NOT NULL REFERENCES profiles(id) ON DELETE CASCADE,
  permission TEXT NOT NULL,
  PRIMARY KEY (profile_id, permission)
);

CREATE TABLE users (
  id INTEGER PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  password_hash TEXT NOT NULL,
  profile_id INTEGER NOT NULL REFERENCES profiles(id),
  active INTEGER NOT NULL DEFAULT 1,
  failed_attempts INTEGER NOT NULL DEFAULT 0,
  locked_until TEXT,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE vat_rates (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  rate_percent REAL NOT NULL CHECK (rate_percent >= 0 AND rate_percent <= 100),
  is_default INTEGER NOT NULL DEFAULT 0,
  active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE categories (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
CREATE TABLE brands (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);

CREATE TABLE suppliers (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  phone TEXT, address TEXT, email TEXT, notes TEXT,
  active INTEGER NOT NULL DEFAULT 1
);

CREATE TABLE parts (
  id INTEGER PRIMARY KEY,
  reference TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  brand_id INTEGER REFERENCES brands(id),
  category_id INTEGER REFERENCES categories(id),
  compatible_models TEXT,
  purchase_price REAL NOT NULL DEFAULT 0,
  sell_price REAL NOT NULL DEFAULT 0,
  vat_rate_id INTEGER NOT NULL REFERENCES vat_rates(id),
  quantity INTEGER NOT NULL DEFAULT 0,
  min_stock INTEGER NOT NULL DEFAULT 0,
  location TEXT,
  barcode TEXT,
  active INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX idx_parts_name ON parts(name);
CREATE INDEX idx_parts_barcode ON parts(barcode);

CREATE TABLE purchases (
  id INTEGER PRIMARY KEY,
  supplier_id INTEGER NOT NULL REFERENCES suppliers(id),
  date TEXT NOT NULL,
  total REAL NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE purchase_items (
  id INTEGER PRIMARY KEY,
  purchase_id INTEGER NOT NULL REFERENCES purchases(id) ON DELETE CASCADE,
  part_id INTEGER NOT NULL REFERENCES parts(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  unit_purchase_price REAL NOT NULL
);

CREATE TABLE sales (
  id INTEGER PRIMARY KEY,
  invoice_number TEXT NOT NULL UNIQUE,
  date TEXT NOT NULL,
  total_ht REAL NOT NULL,
  total_vat REAL NOT NULL,
  total_ttc REAL NOT NULL,
  discount_percent REAL NOT NULL DEFAULT 0,
  payment_method TEXT NOT NULL,
  buyer_label TEXT,            -- texte libre facultatif, pas de table clients
  status TEXT NOT NULL DEFAULT 'valid',
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE sale_items (
  id INTEGER PRIMARY KEY,
  sale_id INTEGER NOT NULL REFERENCES sales(id) ON DELETE CASCADE,
  part_id INTEGER NOT NULL REFERENCES parts(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  unit_price_ht REAL NOT NULL,
  vat_rate_percent REAL NOT NULL,   -- copie du taux au moment de la vente
  vat_amount REAL NOT NULL,
  unit_purchase_price REAL NOT NULL -- copie pour calculer la marge
);

CREATE TABLE returns (
  id INTEGER PRIMARY KEY,
  sale_id INTEGER NOT NULL REFERENCES sales(id),
  part_id INTEGER NOT NULL REFERENCES parts(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  date TEXT NOT NULL,
  reason TEXT,
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE stock_movements (
  id INTEGER PRIMARY KEY,
  part_id INTEGER NOT NULL REFERENCES parts(id),
  type TEXT NOT NULL,          -- purchase, sale, return, adjustment
  quantity INTEGER NOT NULL,   -- positive ou négatif
  date TEXT NOT NULL,
  reason TEXT,
  ref_id INTEGER,
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE activity_log (
  id INTEGER PRIMARY KEY,
  user_id INTEGER REFERENCES users(id),
  action TEXT NOT NULL,
  details TEXT,
  date TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);

CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

Les dates sont stockées en texte ISO 8601 (UTC). Les montants peuvent être stockés en nombres décimaux ou, mieux, en entiers de la plus petite unité de la devise (millimes, centimes) pour éviter les erreurs d'arrondi : Claude Code retient la seconde option si le choix reste ouvert.

## 16. Consignes pour Claude Code

Cette section s'adresse au modèle qui développera le logiciel. Les sections 1 à 15 sont la spécification ; en cas de doute, la section 13 (profils), la section 14 (TVA) et la règle « aucune table clients » priment.

### 16.1 Mission

Construire MotoStock, une application Windows de bureau hors ligne pour un magasin de pièces de moto, avec Tauri 2, Svelte + TypeScript + Tailwind, et SQLite. L'interface est en français.

### 16.2 Règles non négociables

- **Aucune table clients** ni aucun champ référençant un client. Le seul texte libre autorisé est `sales.buyer_label`.
- La base `stock.db` vit dans `C:\ProgramData\MotoStock\`, jamais dans le dossier d'installation. Le désinstalleur NSIS ne la supprime pas.
- Tout l'accès aux données passe par des commandes Rust ; l'interface Svelte ne touche jamais SQLite directement.
- Chaque commande Rust vérifie la session et la permission requise (section 13.3) avant d'agir.
- Aucun taux de TVA codé en dur : tout vient de `vat_rates` et des réglages (section 14).
- Une vente, un achat, un retour ou un ajustement s'exécute dans une transaction SQLite unique, avec une ligne dans `stock_movements`.
- Le stock ne peut jamais devenir négatif sans permission `stock.adjust` et motif.
- Migrations versionnées (`rusqlite_migration` ou équivalent), appliquées automatiquement au démarrage après une copie de sécurité de la base.
- Aucune connexion réseau, aucune télémétrie.
- Mots de passe hachés avec Argon2 ; aucun identifiant par défaut.

### 16.3 Structure de projet attendue

```text
motostock/
  src/                     # Svelte + TypeScript
    lib/components/
    lib/stores/            # session, permissions, panier de vente
    routes/                # login, dashboard, parts, sales, purchases,
                           # suppliers, stock, reports, settings (vat, users, profiles)
  src-tauri/
    src/
      main.rs
      db/                  # connexion, migrations/001_init.sql, ...
      auth/                # session, Argon2, vérification des permissions
      commands/            # parts, sales, purchases, stock, vat, users, profiles, reports, backup
      services/            # calcul TVA, facturation PDF, export CSV/Excel
    tauri.conf.json        # config NSIS, fenêtre, version
  README.md
```

### 16.4 Ordre de réalisation

| Étape | Livrable | Validation |
|---|---|---|
| 1 | Projet Tauri, base SQLite, migration 001, assistant de premier lancement (création du Propriétaire) | La base apparaît dans ProgramData ; relancer l'app ne recrée rien |
| 2 | Connexion, profils, comptes, permissions (section 13) | Un profil sans `parts.edit` ne peut pas modifier une pièce, même par appel direct de la commande |
| 3 | Taux de TVA et réglages (section 14) | Changer un taux n'altère aucune donnée passée |
| 4 | Catalogue de pièces, recherche, import CSV | Recherche en moins de 300 ms sur 50 000 pièces |
| 5 | Fournisseurs et achats | Un achat validé augmente le stock et crée un mouvement |
| 6 | Ventes, remises par profil, retours, facture PDF et ticket | Facture avec total HT, TVA par taux et TTC exacts |
| 7 | Mouvements de stock, ajustements, inventaire, alertes | Les écarts d'inventaire se corrigent par ajustement tracé |
| 8 | Rapports, exports CSV/Excel/PDF | Chiffres cohérents avec les ventes saisies |
| 9 | Sauvegarde automatique, manuelle, restauration, vérification d'intégrité | Restaurer une copie rend exactement les données sauvegardées |
| 10 | Installateur Windows, test désinstallation puis réinstallation | Les données et comptes sont retrouvés intacts |

### 16.5 Tests exigés

- Tests unitaires Rust : calcul HT/TVA/TTC (cas HT et TTC, remise, plusieurs taux, arrondi), mouvements de stock, vérification des permissions, protection du dernier Propriétaire.
- Test de migration : une base v1 est migrée sans perte de données.
- Test de coupure : tuer le processus en pleine vente ne laisse aucune vente à moitié enregistrée.
- Test manuel de désinstallation et réinstallation sur Windows 10 et 11.

### 16.6 Méthode de travail

- Travailler étape par étape dans l'ordre ci-dessus ; un commit Git par étape validée.
- Ne pas ajouter de fonctionnalité hors spécification sans la signaler. Si un point est ambigu, choisir l'option la plus simple et la noter dans le README.
- À la fin de chaque étape, lancer les tests et indiquer ce qui fonctionne et ce qui reste.
- Livrer le README (installation, build avec `npm run tauri build`, emplacement des données, restauration) et un manuel utilisateur court.
