// Affichage et saisie des montants. En base, un montant est un entier dans la
// plus petite unité de la devise (centimes ou millimes).
import type { Settings } from '#lib/api.ts';

/** 12500 avec 3 décimales → « 12,500 ». */
export function formatAmount(amount: number, decimals: number): string {
  return (amount / 10 ** decimals).toLocaleString('fr-FR', {
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals
  });
}

export function formatMoney(amount: number, settings: Settings | null): string {
  if (!settings) return String(amount);
  return `${formatAmount(amount, settings.currencyDecimals)} ${settings.currencySymbol}`;
}

/** Valeur à placer dans un champ de saisie : « 12,5 » sans séparateur de milliers. */
export function amountToInput(amount: number, decimals: number): string {
  return (amount / 10 ** decimals).toFixed(decimals).replace('.', ',');
}

/** « 12,5 » avec 3 décimales → 12500. Renvoie null si la saisie est invalide. */
export function parseAmount(text: string, decimals: number): number | null {
  const cleaned = text.replace(/[\s  ]/g, '').replace(',', '.');
  if (!/^\d*\.?\d*$/.test(cleaned) || cleaned === '' || cleaned === '.') return null;
  const [whole, fraction = ''] = cleaned.split('.');
  if (fraction.replace(/0+$/, '').length > decimals) return null;
  const padded = (fraction + '0'.repeat(decimals)).slice(0, decimals);
  return Number(whole || '0') * 10 ** decimals + Number(padded || '0');
}

/**
 * Décompose un prix saisi en HT / TVA / TTC, pour l'affichage seulement
 * (les montants enregistrés sont toujours calculés côté Rust).
 */
export function splitAmount(
  amount: number,
  ratePercent: number,
  settings: Settings
): { ht: number; vat: number; ttc: number } {
  const rate = settings.vatEnabled ? Math.round(ratePercent * 100) : 0;
  if (settings.priceMode === 'HT') {
    const vat = Math.floor((2 * amount * rate + 10000) / 20000);
    return { ht: amount, vat, ttc: amount + vat };
  }
  const divisor = 10000 + rate;
  const ht = Math.floor((2 * amount * 10000 + divisor) / (2 * divisor));
  return { ht, vat: amount - ht, ttc: amount };
}
