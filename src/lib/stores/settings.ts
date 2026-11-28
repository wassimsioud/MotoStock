import { writable } from 'svelte/store';
import { getSettings, type Settings } from '#lib/api.ts';

/** Réglages de prix (devise, décimales, HT/TTC, TVA), chargés après la connexion. */
export const settings = writable<Settings | null>(null);

export async function refreshSettings(): Promise<void> {
  settings.set(await getSettings());
}
