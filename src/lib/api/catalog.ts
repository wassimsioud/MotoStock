// Catalogue : pièces, catégories, marques, import.
import { invoke } from '@tauri-apps/api/core';

export interface Part {
  id: number;
  reference: string;
  name: string;
  brandId: number | null;
  brandName: string | null;
  categoryId: number | null;
  categoryName: string | null;
  motoBrandId: number | null;
  motoBrandName: string | null;
  /** null aussi si le profil ne gère ni les fournisseurs ni les achats. */
  supplierName: string | null;
  compatibleModels: string | null;
  /** null si le profil n'a pas le droit de voir les prix d'achat. */
  purchasePrice: number | null;
  sellPrice: number;
  vatRateId: number;
  vatRateName: string;
  vatRatePercent: number;
  quantity: number;
  minStock: number;
  location: string | null;
  barcode: string | null;
  active: boolean;
  createdAt: string;
}

export interface PartInput {
  /** Vide : référence générée automatiquement (création seulement). */
  reference: string;
  name: string;
  brand: string | null;
  category: string | null;
  motoBrand: string | null;
  /** Nom du fournisseur ; vide : aucun ; null : ne pas y toucher. */
  supplier: string | null;
  compatibleModels: string | null;
  /** null : ne pas toucher au prix. */
  purchasePrice: number | null;
  sellPrice: number | null;
  vatRateId: number | null;
  /** Stock initial, à la création seulement. */
  quantity: number | null;
  minStock: number;
  location: string | null;
  barcode: string | null;
}

export type StockState = 'normal' | 'low' | 'out';

export interface PartQuery {
  search?: string;
  categoryId?: number | null;
  brandId?: number | null;
  stockState?: StockState | null;
  includeInactive?: boolean;
  page?: number;
  pageSize?: number;
}

export interface PartPage {
  items: Part[];
  total: number;
}

export interface VatOption {
  id: number;
  name: string;
  ratePercent: number;
  isDefault: boolean;
}

export const listParts = (query: PartQuery) => invoke<PartPage>('list_parts', { query });
export const getPart = (id: number) => invoke<Part>('get_part', { id });
export const listVatOptions = () => invoke<VatOption[]>('list_vat_options');
/** Référence qui sera générée : 1re lettre de la catégorie, de la marque et de la marque de moto + numéro. */
export const nextPartReference = (category: string | null, brand: string | null, motoBrand: string | null) =>
  invoke<string>('next_part_reference', { category, brand, motoBrand });
export const createPart = (input: PartInput) => invoke<number>('create_part', { input });
export const updatePart = (id: number, input: PartInput) => invoke<void>('update_part', { id, input });
export const setPartActive = (id: number, active: boolean) =>
  invoke<void>('set_part_active', { id, active });

export function stockState(part: { quantity: number; minStock: number }): StockState {
  if (part.quantity <= 0) return 'out';
  return part.quantity <= part.minStock ? 'low' : 'normal';
}

export type CatalogKind = 'category' | 'brand' | 'moto_brand';

export interface CatalogEntry {
  id: number;
  name: string;
  partCount: number;
}

export const listCatalogEntries = (kind: CatalogKind) =>
  invoke<CatalogEntry[]>('list_catalog_entries', { kind });
export const createCatalogEntry = (kind: CatalogKind, name: string) =>
  invoke<number>('create_catalog_entry', { kind, name });
export const renameCatalogEntry = (kind: CatalogKind, id: number, name: string) =>
  invoke<void>('rename_catalog_entry', { kind, id, name });
export const deleteCatalogEntry = (kind: CatalogKind, id: number) =>
  invoke<void>('delete_catalog_entry', { kind, id });

export interface ImportReport {
  dryRun: boolean;
  totalRows: number;
  imported: number;
  skippedExisting: number;
  errorCount: number;
  errors: { line: number; message: string }[];
  ignoredColumns: string[];
}

export const importParts = (path: string, dryRun: boolean) =>
  invoke<ImportReport>('import_parts', { path, dryRun });
