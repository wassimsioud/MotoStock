// Ventes, retours, factures et informations du magasin.
import { invoke } from '@tauri-apps/api/core';

export const PAYMENT_METHODS = [
  { code: 'cash', label: 'Espèces' },
  { code: 'card', label: 'Carte' },
  { code: 'cheque', label: 'Chèque' },
  { code: 'other', label: 'Autre' }
] as const;

export function paymentLabel(code: string): string {
  return PAYMENT_METHODS.find((m) => m.code === code)?.label ?? code;
}

export interface SaleInput {
  items: { partId: number; quantity: number }[];
  discountPercent: number;
  paymentMethod: string;
  /** Texte libre facultatif « nom sur la facture ». Aucune fiche client. */
  buyerLabel: string | null;
}

export interface VatSummary {
  ratePercent: number;
  baseHt: number;
  vat: number;
}

export interface SalePreview {
  lines: {
    partId: number;
    reference: string;
    name: string;
    quantity: number;
    unitPrice: number;
    vatRatePercent: number;
    totalHt: number;
    vat: number;
    totalTtc: number;
  }[];
  totalHt: number;
  totalVat: number;
  totalTtc: number;
  vatByRate: VatSummary[];
}

export interface SaleSummary {
  id: number;
  invoiceNumber: string;
  date: string;
  totalTtc: number;
  paymentMethod: string;
  buyerLabel: string | null;
  status: 'valid' | 'cancelled';
  username: string;
}

export interface SaleItem {
  partId: number;
  reference: string;
  name: string;
  quantity: number;
  unitPriceHt: number;
  /** Prix de vente unitaire, avant remise (celui de la facture). */
  unitPriceTtc: number;
  vatRatePercent: number;
  vatAmount: number;
  totalHt: number;
  totalTtc: number;
  returnedQuantity: number;
}

export interface SaleReturn {
  id: number;
  date: string;
  reference: string;
  name: string;
  quantity: number;
  reason: string | null;
  username: string;
}

export interface SaleDetail {
  id: number;
  invoiceNumber: string;
  date: string;
  totalHt: number;
  totalVat: number;
  totalTtc: number;
  discountPercent: number;
  paymentMethod: string;
  paymentLabel: string;
  buyerLabel: string | null;
  status: 'valid' | 'cancelled';
  username: string;
  items: SaleItem[];
  /** Vide si la facture ne porte pas de TVA. */
  vatByRate: VatSummary[];
  returns: SaleReturn[];
}

export const previewSale = (input: SaleInput) => invoke<SalePreview>('preview_sale', { input });
export const createSale = (input: SaleInput) => invoke<number>('create_sale', { input });
export const listSales = (search: string | null, from: string | null, to: string | null, page: number) =>
  invoke<{ items: SaleSummary[]; total: number }>('list_sales', { search, from, to, page });
export const getSale = (id: number) => invoke<SaleDetail>('get_sale', { id });
export const returnSalePart = (saleId: number, partId: number, quantity: number, reason: string | null) =>
  invoke<number>('return_sale_part', { saleId, partId, quantity, reason });
export const cancelSale = (id: number) => invoke<void>('cancel_sale', { id });
export const exportInvoicePdf = (id: number, path: string) =>
  invoke<void>('export_invoice_pdf', { id, path });

// --- Factures ouvertes : pièces emportées, payées plus tard --------------------

export interface OpenInvoice extends SalePreview {
  id: number;
  buyerLabel: string;
  openedAt: string;
  username: string;
}

export const listOpenInvoices = () => invoke<OpenInvoice[]>('list_open_invoices');
export const getOpenInvoice = (id: number, discountPercent: number) =>
  invoke<OpenInvoice>('get_open_invoice', { id, discountPercent });
/** Crée (id null) ou remplace le contenu d'une facture ouverte ; le stock suit. */
export const saveOpenInvoice = (id: number | null, buyerLabel: string, items: SaleInput['items']) =>
  invoke<number>('save_open_invoice', { id, buyerLabel, items });
/** Encaisse : la facture devient une vente, dont l'identifiant est renvoyé. */
export const payOpenInvoice = (id: number, discountPercent: number, paymentMethod: string) =>
  invoke<number>('pay_open_invoice', { id, discountPercent, paymentMethod });
export const cancelOpenInvoice = (id: number) => invoke<void>('cancel_open_invoice', { id });

export interface StoreInfo {
  name: string;
  address: string;
  phone: string;
  /** Image « data:image/… », ou chaîne vide. */
  logo: string;
  invoicePrefix: string;
  invoiceDigits: number;
}

export const getStoreInfo = () => invoke<StoreInfo>('get_store_info');
export const updateStoreInfo = (info: StoreInfo) => invoke<StoreInfo>('update_store_info', { info });
