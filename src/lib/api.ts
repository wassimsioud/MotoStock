// Seul point de contact entre l'interface et les données :
// tout passe par des commandes Rust, jamais par SQLite directement.
// Chaque commande revérifie la session et la permission côté Rust.
import { invoke } from '@tauri-apps/api/core';

/** Les commandes Rust renvoient leurs erreurs sous forme de texte en français. */
export function errorMessage(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : 'Erreur inattendue.';
}

// --- Premier lancement ------------------------------------------------------

export interface AppStatus {
  /** Vrai tant qu'aucun compte Propriétaire n'a été créé. */
  needsSetup: boolean;
  dataDir: string;
  schemaVersion: number;
  /** Présent si la base est illisible ou endommagée. */
  dbError: string | null;
}

export const appStatus = () => invoke<AppStatus>('app_status');

export const setupOwner = (username: string, password: string) =>
  invoke<void>('setup_owner', { username, password });

// --- Session ----------------------------------------------------------------

export interface SessionInfo {
  id: number;
  username: string;
  profileId: number;
  profileName: string;
  isOwner: boolean;
  maxDiscountPercent: number;
  permissions: string[];
}

export const login = (username: string, password: string) =>
  invoke<SessionInfo>('login', { username, password });

export const logout = () => invoke<void>('logout');

export const currentSession = () => invoke<SessionInfo | null>('current_session');

// --- Profils ----------------------------------------------------------------

export interface PermissionDef {
  code: string;
  label: string;
  ownerOnly: boolean;
}

export interface Profile {
  id: number;
  name: string;
  description: string | null;
  isSystem: boolean;
  maxDiscountPercent: number;
  active: boolean;
  permissions: string[];
  userCount: number;
  activeUserCount: number;
}

export interface ProfileInput {
  name: string;
  description: string | null;
  maxDiscountPercent: number;
  permissions: string[];
}

export const listPermissionsCatalog = () => invoke<PermissionDef[]>('list_permissions_catalog');

export const listProfiles = () => invoke<Profile[]>('list_profiles');

export const createProfile = (input: ProfileInput) => invoke<number>('create_profile', { input });

export const updateProfile = (id: number, input: ProfileInput) =>
  invoke<void>('update_profile', { id, input });

export const duplicateProfile = (id: number, newName: string) =>
  invoke<number>('duplicate_profile', { id, newName });

export const setProfileActive = (id: number, active: boolean, reassignTo: number | null) =>
  invoke<void>('set_profile_active', { id, active, reassignTo });

export const deleteProfile = (id: number, reassignTo: number | null) =>
  invoke<void>('delete_profile', { id, reassignTo });

// --- Utilisateurs -----------------------------------------------------------

export interface User {
  id: number;
  username: string;
  profileId: number;
  profileName: string;
  isOwner: boolean;
  active: boolean;
  locked: boolean;
  createdAt: string;
}

export const listUsers = () => invoke<User[]>('list_users');

export const createUser = (username: string, password: string, profileId: number) =>
  invoke<number>('create_user', { username, password, profileId });

export const updateUser = (id: number, username: string, profileId: number) =>
  invoke<void>('update_user', { id, username, profileId });

export const setUserActive = (id: number, active: boolean) =>
  invoke<void>('set_user_active', { id, active });

export const resetUserPassword = (id: number, newPassword: string) =>
  invoke<void>('reset_user_password', { id, newPassword });

// --- Journal d'activité -----------------------------------------------------

export interface ActivityEntry {
  id: number;
  /** Date UTC « AAAA-MM-JJ HH:MM:SS ». */
  date: string;
  userId: number | null;
  username: string | null;
  profileName: string | null;
  action: string;
  details: string | null;
}

export const listActivity = (userId: number | null, profileId: number | null) =>
  invoke<ActivityEntry[]>('list_activity', { userId, profileId, limit: 300 });

/** Convertit une date UTC de la base en date locale lisible. */
export function formatDate(utc: string): string {
  const iso = utc.includes('T') ? utc : utc.replace(' ', 'T') + 'Z';
  const date = new Date(iso);
  return Number.isNaN(date.getTime())
    ? utc
    : date.toLocaleString('fr-FR', { dateStyle: 'short', timeStyle: 'short' });
}

// --- Réglages et TVA --------------------------------------------------------

export interface Settings {
  /** Faux pour un magasin non assujetti : aucune TVA sur les factures. */
  vatEnabled: boolean;
  /** Les prix saisis sont HT ou TTC. */
  priceMode: 'HT' | 'TTC';
  currencySymbol: string;
  /** Décimales de la devise : 2 ou 3. */
  currencyDecimals: number;
}

export const getSettings = () => invoke<Settings>('get_settings');

export const updateSettings = (settings: Settings) =>
  invoke<Settings>('update_settings', { settings });

export interface VatRate {
  id: number;
  name: string;
  ratePercent: number;
  isDefault: boolean;
  active: boolean;
  /** Nombre de pièces rattachées à ce taux. */
  partCount: number;
}

export interface VatRateInput {
  name: string;
  ratePercent: number;
}

/** Taux de TVA unique du magasin, en pourcentage (null s'il n'est pas encore fixé). */
export const getVatPercent = () => invoke<number | null>('get_vat_percent');
/** Fixe le taux unique ; il s'applique à toutes les pièces. */
export const setVatPercent = (percent: number) => invoke<void>('set_vat_percent', { percent });

export const listVatRates = () => invoke<VatRate[]>('list_vat_rates');

export const createVatRate = (input: VatRateInput) => invoke<number>('create_vat_rate', { input });

export const updateVatRate = (id: number, input: VatRateInput, applyToParts: boolean) =>
  invoke<number>('update_vat_rate', { id, input, applyToParts });

export const setDefaultVatRate = (id: number) => invoke<void>('set_default_vat_rate', { id });

export const setVatRateActive = (id: number, active: boolean) =>
  invoke<void>('set_vat_rate_active', { id, active });

export const deleteVatRate = (id: number) => invoke<void>('delete_vat_rate', { id });

/** Affiche un pourcentage à la française : 19 %, 5,5 %. */
export function formatPercent(value: number): string {
  return `${value.toLocaleString('fr-FR', { maximumFractionDigits: 2 })} %`;
}
