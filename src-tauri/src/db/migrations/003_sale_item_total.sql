-- Migration 003 : total hors taxes de chaque ligne de vente, remise déduite.
-- Avec vat_amount, il permet de réafficher une facture au centime près et de
-- détailler la TVA par taux sans refaire de calcul d'arrondi.
ALTER TABLE sale_items ADD COLUMN total_ht INTEGER NOT NULL DEFAULT 0;
UPDATE sale_items SET total_ht = unit_price_ht * quantity;
