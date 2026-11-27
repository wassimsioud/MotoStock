import { writable } from 'svelte/store';
import type { SessionInfo } from '#lib/api.ts';

/**
 * Utilisateur connecté et ses permissions du moment.
 * Sert uniquement à l'affichage (menus, boutons) : la vraie vérification
 * est faite côté Rust à chaque commande.
 */
export const session = writable<SessionInfo | null>(null);

export function can(current: SessionInfo | null, permission: string): boolean {
  return !!current && current.permissions.includes(permission);
}
