// Stock : mouvements, ajustements, inventaire, tableau de bord.
import { invoke } from '@tauri-apps/api/core';

export type MovementKind = 'purchase' | 'sale' | 'return' | 'adjustment';

export const MOVEMENT_LABELS: Record<MovementKind, string> = {
  purchase: 'Achat',
  sale: 'Vente',
  return: 'Retour',
  adjustment: 'Ajustement'
};

export interface Movement {
  id: number;
  date: string;
  partId: number;
  reference: string;
  name: string;
  kind: MovementKind;
  quantity: number;
  reason: string | null;
  username: string;
}

export interface MovementQuery {
  partId?: number | null;
  kind?: MovementKind | null;
  from?: string | null;
  to?: string | null;
  page?: number;
}

export const listStockMovements = (query: MovementQuery) =>
  invoke<{ items: Movement[]; total: number }>('list_stock_movements', { query });

export const adjustStock = (partId: number, delta: number, reason: string) =>
  invoke<number>('adjust_stock', { partId, delta, reason });

export interface InventoryLine {
  partId: number;
  reference: string;
  name: string;
  expected: number;
  counted: number;
  gap: number;
}

export interface InventoryReport {
  checked: number;
  adjusted: number;
  lines: InventoryLine[];
}

export const validateInventory = (counts: { partId: number; counted: number }[], note: string | null) =>
  invoke<InventoryReport>('validate_inventory', { counts, note });

/** Chaque chiffre est null si le profil n'a pas le droit de le voir. */
export interface Dashboard {
  partCount: number | null;
  lowStockCount: number | null;
  outOfStockCount: number | null;
  todaySaleCount: number | null;
  todaySalesTtc: number | null;
  stockValuePurchase: number | null;
  stockValueSell: number | null;
}

export const getDashboard = () => invoke<Dashboard>('get_dashboard');
