// Rapports et exports.
import { invoke } from '@tauri-apps/api/core';
import { save as saveFileDialog } from '@tauri-apps/plugin-dialog';

export interface PeriodRow {
  period: string;
  saleCount: number;
  quantity: number;
  totalHt: number;
  totalVat: number;
  totalTtc: number;
  /** null si le profil n'a pas le droit de voir les marges. */
  margin: number | null;
}

export interface SalesReport {
  rows: PeriodRow[];
  totals: PeriodRow;
}

export interface PartSalesRow {
  partId: number;
  reference: string;
  name: string;
  quantity: number;
  totalHt: number;
  margin: number | null;
}

export interface DormantRow {
  partId: number;
  reference: string;
  name: string;
  quantity: number;
  lastSale: string | null;
  stockValue: number | null;
}

export interface RestockRow {
  partId: number;
  reference: string;
  name: string;
  brandName: string | null;
  location: string | null;
  quantity: number;
  minStock: number;
  toOrder: number;
}

export type Grouping = 'day' | 'week' | 'month';

export const reportSalesByPeriod = (from: string, to: string, group: Grouping) =>
  invoke<SalesReport>('report_sales_by_period', { from, to, group });
export const reportSalesByPart = (from: string, to: string) =>
  invoke<PartSalesRow[]>('report_sales_by_part', { from, to, limit: 500 });
export const reportDormantParts = (days: number) => invoke<DormantRow[]>('report_dormant_parts', { days });
export const reportRestockList = () => invoke<RestockRow[]>('report_restock_list');

/** Cellule d'un tableau exporté : texte, nombre, montant en plus petite unité, ou vide. */
export type ExportCell = string | number | { money: number } | null;
export type ExportFormat = 'csv' | 'xlsx' | 'pdf';

/** Demande où enregistrer le fichier, puis exporte. Renvoie le chemin, ou null si annulé. */
export async function exportTable(
  format: ExportFormat,
  title: string,
  subtitle: string,
  headers: string[],
  rows: ExportCell[][]
): Promise<string | null> {
  const names = { csv: 'CSV', xlsx: 'Excel', pdf: 'PDF' };
  const path = await saveFileDialog({
    title: `Exporter en ${names[format]}`,
    defaultPath: `${title.replace(/[\\/:*?"<>|]/g, '-')}.${format}`,
    filters: [{ name: names[format], extensions: [format] }]
  });
  if (!path) return null;
  await invoke<void>('export_table_file', { path, format, title, subtitle, headers, rows });
  return path;
}

/** Jour local au format AAAA-MM-JJ. */
export function isoDay(date: Date): string {
  return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
}
