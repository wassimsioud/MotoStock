-- Migration 006 : fournisseur habituel d'une pièce. Il suit le dernier achat et
-- peut être choisi dans la fiche. Les pièces déjà achetées reprennent leur
-- dernier fournisseur.
ALTER TABLE parts ADD COLUMN supplier_id INTEGER REFERENCES suppliers(id);
UPDATE parts SET supplier_id = (
  SELECT pu.supplier_id FROM purchase_items i JOIN purchases pu ON pu.id = i.purchase_id
  WHERE i.part_id = parts.id AND pu.status = 'valid'
  ORDER BY pu.date DESC, pu.id DESC LIMIT 1
);
