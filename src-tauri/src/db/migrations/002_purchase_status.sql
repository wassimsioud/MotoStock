-- Migration 002 : état d'un achat, pour permettre son annulation tracée (section 4.3).
-- Un achat annulé reste dans l'historique avec l'état 'cancelled'.
ALTER TABLE purchases ADD COLUMN status TEXT NOT NULL DEFAULT 'valid';
