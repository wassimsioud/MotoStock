-- Migration 001 : schéma initial de MotoStock (SPEC.md, section 15).
--
-- Notes :
--  * PRAGMA journal_mode = WAL et PRAGMA foreign_keys = ON sont appliqués à
--    l'ouverture de la connexion (db/mod.rs) : SQLite refuse de changer de mode
--    de journal à l'intérieur d'une transaction, et chaque migration s'exécute
--    dans une transaction.
--  * Les montants sont des INTEGER exprimés dans la plus petite unité de la
--    devise (centimes ou millimes), comme le recommande la fin de la section 15.
--    Les pourcentages restent des REAL.
--  * Il n'existe AUCUNE table clients. Le seul texte libre est sales.buyer_label.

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
  purchase_price INTEGER NOT NULL DEFAULT 0,
  sell_price INTEGER NOT NULL DEFAULT 0,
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
  total INTEGER NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE purchase_items (
  id INTEGER PRIMARY KEY,
  purchase_id INTEGER NOT NULL REFERENCES purchases(id) ON DELETE CASCADE,
  part_id INTEGER NOT NULL REFERENCES parts(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  unit_purchase_price INTEGER NOT NULL
);

CREATE TABLE sales (
  id INTEGER PRIMARY KEY,
  invoice_number TEXT NOT NULL UNIQUE,
  date TEXT NOT NULL,
  total_ht INTEGER NOT NULL,
  total_vat INTEGER NOT NULL,
  total_ttc INTEGER NOT NULL,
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
  unit_price_ht INTEGER NOT NULL,
  vat_rate_percent REAL NOT NULL,      -- copie du taux au moment de la vente
  vat_amount INTEGER NOT NULL,
  unit_purchase_price INTEGER NOT NULL -- copie pour calculer la marge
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

-- ---------------------------------------------------------------------------
-- Données initiales (section 13.2). Insérées une seule fois, avec la migration :
-- le propriétaire peut ensuite modifier ou supprimer Vendeur et Magasinier
-- sans qu'ils soient recréés. Aucun taux de TVA et aucun compte ne sont créés ici.
-- ---------------------------------------------------------------------------

-- Le profil intégré (is_system = 1) possède toutes les permissions par
-- définition : il n'a donc aucune ligne dans profile_permissions.
INSERT INTO profiles (id, name, description, is_system, max_discount_percent) VALUES
  (1, 'Propriétaire', 'Accès total. Profil intégré, non modifiable.', 1, 100),
  (2, 'Vendeur', 'Ventes, consultation du stock et impression des tickets.', 0, 5),
  (3, 'Magasinier', 'Catalogue, achats, fournisseurs, stock et inventaire.', 0, 0);

INSERT INTO profile_permissions (profile_id, permission) VALUES
  (2, 'parts.view'),
  (2, 'sales.create'),
  (2, 'sales.discount'),
  (3, 'parts.view'),
  (3, 'parts.edit'),
  (3, 'purchases.manage'),
  (3, 'suppliers.manage'),
  (3, 'stock.adjust'),
  (3, 'stock.inventory'),
  (3, 'data.export');
