-- Migration 004 : marques de moto (Yamaha, Honda…), distinctes des marques de pièces.
-- Elles servent au classement des pièces et à la référence automatique
-- (1re lettre de la catégorie + 1re lettre de la marque + 1re lettre de la marque de moto).
CREATE TABLE moto_brands (id INTEGER PRIMARY KEY, name TEXT NOT NULL UNIQUE);
ALTER TABLE parts ADD COLUMN moto_brand_id INTEGER REFERENCES moto_brands(id);
