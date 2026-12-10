-- Migration 005 : factures ouvertes (pièces emportées, payées plus tard).
-- Le stock diminue dès l'ajout d'une pièce. La vente et son numéro de facture
-- ne sont créés qu'à l'encaissement ; la facture ouverte est alors supprimée.
CREATE TABLE open_invoices (
  id INTEGER PRIMARY KEY,
  buyer_label TEXT NOT NULL,   -- texte libre, aucune fiche d'acheteur
  opened_at TEXT NOT NULL,
  user_id INTEGER NOT NULL REFERENCES users(id)
);

CREATE TABLE open_invoice_items (
  id INTEGER PRIMARY KEY,
  open_invoice_id INTEGER NOT NULL REFERENCES open_invoices(id) ON DELETE CASCADE,
  part_id INTEGER NOT NULL REFERENCES parts(id),
  quantity INTEGER NOT NULL CHECK (quantity > 0),
  unit_price INTEGER NOT NULL,          -- prix de vente convenu, tel que saisi dans la fiche
  unit_purchase_price INTEGER NOT NULL, -- copie pour calculer la marge
  UNIQUE (open_invoice_id, part_id)
);
