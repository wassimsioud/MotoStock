<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { errorMessage } from '#lib/api.ts';
  import {
    backupKind,
    createBackupNow,
    formatModified,
    formatSize,
    getBackupSettings,
    listBackups,
    restoreBackup,
    updateBackupSettings,
    type BackupFile,
    type BackupSettings
  } from '#lib/api/backup.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { session } from '#lib/stores/session.ts';

  let settings = $state<BackupSettings | null>(null);
  let backups = $state<BackupFile[]>([]);
  let dir = $state('');
  let keep = $state(14);
  let error = $state('');
  let notice = $state('');
  let busy = $state(false);
  /** Chemin de la sauvegarde à restaurer, en attente de confirmation. */
  let restoring = $state<string | null>(null);

  async function load() {
    try {
      settings = await getBackupSettings();
      dir = settings.dir;
      keep = settings.keep;
      backups = await listBackups();
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  async function run(action: () => Promise<string | void>, message: (result: string | void) => string) {
    busy = true;
    notice = '';
    try {
      const result = await action();
      await load();
      notice = message(result);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function chooseFolder(): Promise<string | null> {
    const chosen = await openDialog({ directory: true, multiple: false, title: 'Choisir un dossier' });
    return typeof chosen === 'string' ? chosen : null;
  }

  async function pickBackupFolder() {
    const chosen = await chooseFolder();
    if (chosen) dir = chosen;
  }

  function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    run(
      async () => {
        await updateBackupSettings(dir, Math.trunc(Number(keep)));
      },
      () => 'Les réglages de sauvegarde ont été enregistrés.'
    );
  }

  async function backupElsewhere() {
    const chosen = await chooseFolder();
    if (chosen) run(() => createBackupNow(chosen), (path) => `Sauvegarde enregistrée : ${path}`);
  }

  async function restoreFromFile() {
    const chosen = await openDialog({
      multiple: false,
      title: 'Choisir une sauvegarde',
      filters: [{ name: 'Sauvegarde MotoStock', extensions: ['db'] }]
    });
    if (typeof chosen === 'string') restoring = chosen;
  }

  async function confirmRestore() {
    if (!restoring) return;
    busy = true;
    try {
      await restoreBackup(restoring);
      // Les comptes peuvent avoir changé : il faut se reconnecter.
      session.set(null);
      await goto('/login?restored=1', { replace: true });
    } catch (e) {
      error = errorMessage(e);
      restoring = null;
    } finally {
      busy = false;
    }
  }
</script>

<h1 class="text-2xl font-bold">Sauvegardes</h1>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
{#if notice}<p class="alert-success mt-4 break-all">{notice}</p>{/if}

{#if settings}
  <div class="mt-6 flex flex-wrap gap-2">
    <button
      class="btn btn-primary"
      type="button"
      disabled={busy}
      onclick={() => run(() => createBackupNow(null), (path) => `Sauvegarde enregistrée : ${path}`)}
    >
      Sauvegarder maintenant
    </button>
    <button class="btn" type="button" disabled={busy} onclick={backupElsewhere}>
      Sauvegarder vers une clé USB ou un autre dossier…
    </button>
    <button class="btn ml-auto" type="button" disabled={busy} onclick={restoreFromFile}>
      Restaurer depuis un fichier…
    </button>
  </div>

  <form class="card mt-6 max-w-3xl p-6" onsubmit={saveSettings}>
    <h2 class="text-lg font-semibold">Sauvegarde automatique quotidienne</h2>
    <p class="mt-1 text-sm text-slate-600">
      Une copie de la base est faite chaque jour, au premier lancement ou à la première connexion.
    </p>
    <label class="label mt-4" for="b-dir">Dossier des sauvegardes</label>
    <div class="flex gap-2">
      <input id="b-dir" class="input" type="text" bind:value={dir} />
      <button class="btn mt-1" type="button" onclick={pickBackupFolder}>Choisir…</button>
      <button class="btn mt-1" type="button" onclick={() => settings && (dir = settings.defaultDir)}>Par défaut</button>
    </div>
    <label class="label mt-4" for="b-keep">Nombre de copies automatiques conservées (7 à 30)</label>
    <input id="b-keep" class="input w-28" type="number" min="7" max="30" step="1" required bind:value={keep} />
    <div><button class="btn btn-primary mt-6" type="submit" disabled={busy}>Enregistrer</button></div>
  </form>

  <h2 class="mt-8 text-lg font-semibold">Sauvegardes disponibles</h2>
  <div class="card mt-4 max-w-4xl overflow-x-auto">
    <table class="table">
      <thead>
        <tr><th>Date</th><th>Type</th><th>Fichier</th><th class="text-right">Taille</th><th></th></tr>
      </thead>
      <tbody>
        {#each backups as file (file.path)}
          <tr>
            <td class="whitespace-nowrap">{formatModified(file.modified)}</td>
            <td>{backupKind(file.name)}</td>
            <td class="font-mono text-xs">{file.name}</td>
            <td class="text-right whitespace-nowrap">{formatSize(file.size)}</td>
            <td class="text-right">
              <button class="btn" type="button" disabled={busy} onclick={() => (restoring = file.path)}>Restaurer</button>
            </td>
          </tr>
        {:else}
          <tr><td colspan="5" class="py-6 text-center text-slate-500">Aucune sauvegarde dans ce dossier.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

{#if restoring}
  <Modal title="Restaurer une sauvegarde" onclose={() => (restoring = null)}>
    <p class="text-sm break-all">Sauvegarde choisie : <span class="font-mono text-xs">{restoring}</span></p>
    <div class="mt-4 rounded-md border border-amber-300 bg-amber-50 p-4 text-sm text-amber-900">
      <p class="font-semibold">Toutes les données actuelles seront remplacées par celles de cette sauvegarde.</p>
      <p class="mt-2">
        Les ventes, achats et modifications enregistrés depuis cette sauvegarde ne seront plus visibles. Une
        copie de sécurité de la base actuelle est d'abord enregistrée dans le dossier des sauvegardes
        (« Avant restauration »). Vous devrez ensuite vous reconnecter.
      </p>
    </div>
    <div class="mt-6 flex justify-end gap-2">
      <button class="btn" type="button" onclick={() => (restoring = null)}>Annuler</button>
      <button class="btn btn-danger" type="button" disabled={busy} onclick={confirmRestore}>
        Restaurer cette sauvegarde
      </button>
    </div>
  </Modal>
{/if}
