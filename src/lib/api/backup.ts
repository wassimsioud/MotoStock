// Sauvegardes et restauration.
import { invoke } from '@tauri-apps/api/core';

export interface BackupSettings {
  dir: string;
  /** Nombre de sauvegardes automatiques conservées (7 à 30). */
  keep: number;
  defaultDir: string;
}

export interface BackupFile {
  name: string;
  path: string;
  size: number;
  /** Secondes depuis 1970. */
  modified: number;
}

export const getBackupSettings = () => invoke<BackupSettings>('get_backup_settings');
export const updateBackupSettings = (dir: string, keep: number) =>
  invoke<BackupSettings>('update_backup_settings', { dir, keep });
export const listBackups = () => invoke<BackupFile[]>('list_backups');
export const createBackupNow = (targetDir: string | null) =>
  invoke<string>('create_backup_now', { targetDir });
/** Disponible seulement quand la base ne peut pas être ouverte. */
export const listRecoveryBackups = () => invoke<BackupFile[]>('list_recovery_backups');
export const restoreBackup = (path: string) => invoke<void>('restore_backup', { path });

export function backupKind(name: string): string {
  if (name.startsWith('stock-auto-')) return 'Automatique';
  if (name.startsWith('stock-manuelle-')) return 'Manuelle';
  if (name.startsWith('stock-avant-restauration-')) return 'Avant restauration';
  if (name.startsWith('stock-avant-migration-')) return 'Avant mise à jour';
  if (name.startsWith('stock-endommagee-')) return 'Base endommagée mise de côté';
  return 'Autre';
}

export function formatSize(bytes: number): string {
  if (bytes < 1024 * 1024) return `${Math.max(1, Math.round(bytes / 1024))} Ko`;
  return `${(bytes / 1024 / 1024).toLocaleString('fr-FR', { maximumFractionDigits: 1 })} Mo`;
}

export function formatModified(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString('fr-FR', { dateStyle: 'short', timeStyle: 'short' });
}
