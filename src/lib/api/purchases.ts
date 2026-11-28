// Fournisseurs et achats.
import { invoke } from '@tauri-apps/api/core';

export interface Supplier {
  id: number;
  name: string;
  phone: string | null;
  address: string | null;
  email: string | null;
  notes: string | null;
  active: boolean;
  purchaseCount: number;
}

export interface SupplierInput {
  name: string;
  phone: string | null;
  address: string | null;
  email: string | null;
  notes: string | null;
}

export const listSuppliers = (includeInactive = false) =>
  invoke<Supplier[]>('list_suppliers', { includeInactive });
export const createSupplier = (input: SupplierInput) => invoke<number>('create_supplier', { input });
export const updateSupplier = (id: number, input: SupplierInput) =>
  invoke<void>('update_supplier', { id, input });
export const setSupplierActive = (id: number, active: boolean) =>
  invoke<void>('set_supplier_active', { id, active });

export interface Purchase {
  id: number;
  supplierId: number;
  supplierName: string;
  date: string;
  total: number;
  status: 'valid' | 'cancelled';
  username: string;
  itemCount: number;
}

export interface PurchaseItem {
  partId: number;
  reference: string;
  name: string;
  quantity: number;
  unitPurchasePrice: number;
  lineTotal: number;
}

export interface PurchaseDetail extends Purchase {
  items: PurchaseItem[];
}

export interface PurchaseInput {
  supplierId: number;
  /** AAAA-MM-JJ, ou null pour aujourd'hui. */
  date: string | null;
  items: { partId: number; quantity: number; unitPurchasePrice: number }[];
  updatePartPrices: boolean;
}

export const createPurchase = (input: PurchaseInput) => invoke<number>('create_purchase', { input });
export const listPurchases = (supplierId: number | null, page: number) =>
  invoke<{ items: Purchase[]; total: number }>('list_purchases', { supplierId, page });
export const getPurchase = (id: number) => invoke<PurchaseDetail>('get_purchase', { id });
export const cancelPurchase = (id: number) => invoke<void>('cancel_purchase', { id });

/** Date seule, à la française, à partir d'une date ISO. */
export function formatDay(iso: string): string {
  const [year, month, day] = iso.slice(0, 10).split('-');
  return `${day}/${month}/${year}`;
}
