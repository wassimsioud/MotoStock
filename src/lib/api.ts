// Seul point de contact entre l'interface et les données :
// tout passe par des commandes Rust, jamais par SQLite directement.
import { invoke } from '@tauri-apps/api/core';

export interface AppStatus {
  /** Vrai tant qu'aucun compte Propriétaire n'a été créé. */
  needsSetup: boolean;
  dataDir: string;
  schemaVersion: number;
}

export function appStatus(): Promise<AppStatus> {
  return invoke<AppStatus>('app_status');
}

export function setupOwner(username: string, password: string): Promise<void> {
  return invoke<void>('setup_owner', { username, password });
}

/** Les commandes Rust renvoient leurs erreurs sous forme de texte en français. */
export function errorMessage(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : 'Erreur inattendue.';
}
