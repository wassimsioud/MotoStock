<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { appStatus, errorMessage } from '#lib/api.ts';
  import {
    backupKind,
    formatModified,
    formatSize,
    listRecoveryBackups,
    restoreBackup,
    type BackupFile
  } from '#lib/api/backup.ts';

  // Écran affiché quand la base ne peut pas être ouverte au démarrage (fichier
  // endommagé) : il propose de restaurer une sauvegarde, sans connexion possible.
  let problem = $state('');
  let dataDir = $state('');
  let backups = $state<BackupFile[]>([]);
  let error = $state('');
  let busy = $state(false);
  let chosen = $state<string | null>(null);

  onMount(async () => {
    try {
      const status = await appStatus();
      if (!status.dbError) {
        await goto('/', { replace: true });
        return;
      }
      problem = status.dbError;
      dataDir = status.dataDir;
      backups = await listRecoveryBackups();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function chooseFile() {
    const file = await openDialog({
      multiple: false,
      title: 'Choisir une sauvegarde',
      filters: [{ name: 'Sauvegarde MotoStock', extensions: ['db'] }]
    });
    if (typeof file === 'string') chosen = file;
  }

  async function restore() {
    if (!chosen) return;
    busy = true;
    error = '';
    try {
      await restoreBackup(chosen);
      await goto('/', { replace: true });
    } catch (e) {
      error = errorMessage(e);
      chosen = null;
    } finally {
      busy = false;
    }
  }
</script>

<main class="mx-auto max-w-3xl p-8">
  <h1 class="text-2xl font-bold text-red-800">La base de données ne peut pas être ouverte</h1>
  <p class="alert-error mt-4" role="alert">{problem}</p>
  <p class="mt-4 text-sm text-slate-700">
    Vous pouvez restaurer une sauvegarde. Les fichiers actuels ne sont pas supprimés : ils sont d'abord
    mis de côté dans <span class="font-mono text-xs">{dataDir}\Backups</span>.
  </p>

  {#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

  <div class="card mt-6 overflow-x-auto">
    <table class="table">
      <thead>
        <tr><th>Date</th><th>Type</th><th>Fichier</th><th class="text-right">Taille</th><th></th></tr>
      </thead>
      <tbody>
        {#each backups as file (file.path)}
          <tr class={chosen === file.path ? 'bg-blue-50' : ''}>
            <td class="whitespace-nowrap">{formatModified(file.modified)}</td>
            <td>{backupKind(file.name)}</td>
            <td class="font-mono text-xs">{file.name}</td>
            <td class="text-right whitespace-nowrap">{formatSize(file.size)}</td>
            <td class="text-right">
              <button class="btn" type="button" disabled={busy} onclick={() => (chosen = file.path)}>Choisir</button>
            </td>
          </tr>
        {:else}
          <tr><td colspan="5" class="py-6 text-center text-slate-500">Aucune sauvegarde trouvée dans ce dossier.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="mt-4 flex flex-wrap items-center gap-2">
    <button class="btn" type="button" disabled={busy} onclick={chooseFile}>Choisir un autre fichier (clé USB…)</button>
    {#if chosen}
      <button class="btn btn-danger ml-auto" type="button" disabled={busy} onclick={restore}>
        Restaurer la sauvegarde choisie
      </button>
    {/if}
  </div>
  {#if chosen}
    <p class="mt-2 text-xs break-all text-slate-600">Sauvegarde choisie : {chosen}</p>
  {/if}
</main>
