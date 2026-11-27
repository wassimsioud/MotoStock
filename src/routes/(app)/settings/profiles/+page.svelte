<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createProfile,
    deleteProfile,
    duplicateProfile,
    errorMessage,
    listPermissionsCatalog,
    listProfiles,
    setProfileActive,
    updateProfile,
    type PermissionDef,
    type Profile
  } from '#lib/api.ts';
  import Modal from '#lib/components/Modal.svelte';

  type Dialog =
    | { kind: 'create' }
    | { kind: 'edit'; profile: Profile }
    | { kind: 'view'; profile: Profile }
    | { kind: 'duplicate'; profile: Profile }
    | { kind: 'deactivate'; profile: Profile }
    | { kind: 'delete'; profile: Profile }
    | null;

  let profiles = $state<Profile[]>([]);
  let catalog = $state<PermissionDef[]>([]);
  let error = $state('');
  let notice = $state('');

  let dialog = $state<Dialog>(null);
  let dialogError = $state('');
  let busy = $state(false);
  let formName = $state('');
  let formDescription = $state('');
  let formDiscount = $state(0);
  let formPermissions = $state<string[]>([]);
  let formReassignTo = $state<number | null>(null);

  /** Permissions qu'on peut cocher pour un profil autre que Propriétaire. */
  const assignable = $derived(catalog.filter((p) => !p.ownerOnly));

  async function load() {
    try {
      [profiles, catalog] = await Promise.all([listProfiles(), listPermissionsCatalog()]);
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  /** Profils vers lesquels on peut réaffecter les utilisateurs de `profile`. */
  function reassignTargets(profile: Profile): Profile[] {
    return profiles.filter((p) => p.active && p.id !== profile.id);
  }

  /** Nombre de comptes à réaffecter avant l'action demandée. */
  function usersToMove(d: Dialog): number {
    if (d?.kind === 'deactivate') return d.profile.activeUserCount;
    if (d?.kind === 'delete') return d.profile.userCount;
    return 0;
  }

  function open(next: Dialog) {
    dialog = next;
    dialogError = '';
    formReassignTo = null;
    if (next?.kind === 'create') {
      formName = '';
      formDescription = '';
      formDiscount = 0;
      formPermissions = [];
    } else if (next?.kind === 'edit' || next?.kind === 'view') {
      formName = next.profile.name;
      formDescription = next.profile.description ?? '';
      formDiscount = next.profile.maxDiscountPercent;
      formPermissions = [...next.profile.permissions];
    } else if (next?.kind === 'duplicate') {
      formName = `${next.profile.name} (copie)`;
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!dialog || dialog.kind === 'view') return;
    dialogError = '';
    busy = true;
    try {
      const input = {
        name: formName,
        description: formDescription.trim() || null,
        maxDiscountPercent: Number(formDiscount),
        permissions: formPermissions
      };
      if (dialog.kind === 'create') {
        await createProfile(input);
        notice = `Le profil « ${formName.trim()} » a été créé.`;
      } else if (dialog.kind === 'edit') {
        await updateProfile(dialog.profile.id, input);
        notice = `Le profil « ${formName.trim()} » a été modifié. Les changements s'appliquent immédiatement.`;
      } else if (dialog.kind === 'duplicate') {
        await duplicateProfile(dialog.profile.id, formName);
        notice = `Le profil « ${formName.trim()} » a été créé à partir de « ${dialog.profile.name} ».`;
      } else if (dialog.kind === 'deactivate') {
        await setProfileActive(dialog.profile.id, false, formReassignTo);
        notice = `Le profil « ${dialog.profile.name} » a été désactivé.`;
      } else {
        await deleteProfile(dialog.profile.id, formReassignTo);
        notice = `Le profil « ${dialog.profile.name} » a été supprimé.`;
      }
      dialog = null;
      await load();
    } catch (e) {
      dialogError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function reactivate(profile: Profile) {
    notice = '';
    try {
      await setProfileActive(profile.id, true, null);
      notice = `Le profil « ${profile.name} » a été réactivé.`;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  const titles: Record<NonNullable<Dialog>['kind'], string> = {
    create: 'Nouveau profil',
    edit: 'Modifier le profil',
    view: 'Profil Propriétaire',
    duplicate: 'Dupliquer le profil',
    deactivate: 'Désactiver le profil',
    delete: 'Supprimer le profil'
  };
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Profils et permissions</h1>
  <button class="btn btn-primary" type="button" onclick={() => open({ kind: 'create' })}>
    Nouveau profil
  </button>
</div>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="alert-success mt-4">{notice}</p>
{/if}

<div class="card mt-6 overflow-hidden">
  <table class="table">
    <thead>
      <tr>
        <th>Profil</th>
        <th>Permissions</th>
        <th>Remise max</th>
        <th>Utilisateurs</th>
        <th>État</th>
        <th class="text-right">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each profiles as profile (profile.id)}
        <tr>
          <td>
            <div class="font-medium">{profile.name}</div>
            {#if profile.description}
              <div class="text-xs text-slate-500">{profile.description}</div>
            {/if}
          </td>
          <td>{profile.isSystem ? 'Toutes' : `${profile.permissions.length} sur ${assignable.length}`}</td>
          <td>{profile.maxDiscountPercent} %</td>
          <td>{profile.activeUserCount} actif(s) sur {profile.userCount}</td>
          <td>
            {#if profile.isSystem}
              <span class="badge bg-blue-100 text-blue-800">Intégré</span>
            {:else if profile.active}
              <span class="badge bg-green-100 text-green-800">Actif</span>
            {:else}
              <span class="badge bg-slate-200 text-slate-700">Désactivé</span>
            {/if}
          </td>
          <td class="space-x-1 text-right whitespace-nowrap">
            {#if profile.isSystem}
              <button class="btn" type="button" onclick={() => open({ kind: 'view', profile })}>Voir</button>
            {:else}
              <button class="btn" type="button" onclick={() => open({ kind: 'edit', profile })}>Modifier</button>
            {/if}
            <button class="btn" type="button" onclick={() => open({ kind: 'duplicate', profile })}>
              Dupliquer
            </button>
            {#if !profile.isSystem}
              {#if profile.active}
                <button class="btn" type="button" onclick={() => open({ kind: 'deactivate', profile })}>
                  Désactiver
                </button>
              {:else}
                <button class="btn" type="button" onclick={() => reactivate(profile)}>Réactiver</button>
              {/if}
              <button class="btn" type="button" onclick={() => open({ kind: 'delete', profile })}>
                Supprimer
              </button>
            {/if}
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

{#if dialog}
  {@const current = dialog}
  <Modal title={titles[current.kind]} onclose={() => (dialog = null)}>
    <form onsubmit={submit}>
      {#if current.kind === 'create' || current.kind === 'edit' || current.kind === 'view'}
        {@const readOnly = current.kind === 'view'}
        {#if readOnly}
          <p class="mb-4 text-sm text-slate-600">
            Le profil Propriétaire est intégré : il possède toutes les permissions et ne peut être ni
            modifié, ni désactivé, ni supprimé.
          </p>
        {/if}

        <label class="label" for="p-name">Nom du profil</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="p-name" class="input" type="text" autofocus required disabled={readOnly} bind:value={formName} />

        <label class="label mt-4" for="p-desc">Description</label>
        <input id="p-desc" class="input" type="text" disabled={readOnly} bind:value={formDescription} />

        <label class="label mt-4" for="p-discount">Remise maximale autorisée (%)</label>
        <input
          id="p-discount"
          class="input w-32"
          type="number"
          min="0"
          max="100"
          step="0.01"
          required
          disabled={readOnly}
          bind:value={formDiscount}
        />

        <fieldset class="mt-4">
          <legend class="label">Permissions</legend>
          <div class="mt-2 space-y-1">
            {#each readOnly ? catalog : assignable as permission (permission.code)}
              <label class="flex items-start gap-2 text-sm">
                <input
                  class="mt-1"
                  type="checkbox"
                  value={permission.code}
                  disabled={readOnly}
                  bind:group={formPermissions}
                />
                <span>{permission.label}</span>
              </label>
            {/each}
          </div>
          {#if !readOnly}
            <p class="mt-3 text-xs text-slate-500">
              La gestion des comptes et des profils reste réservée au profil Propriétaire.
            </p>
          {/if}
        </fieldset>
      {:else if current.kind === 'duplicate'}
        <p class="mb-4 text-sm text-slate-600">
          Le nouveau profil reprend les permissions et la remise maximale de « {current.profile.name} ».
          Vous pourrez ensuite le modifier.
        </p>
        <label class="label" for="p-copy">Nom du nouveau profil</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="p-copy" class="input" type="text" autofocus required bind:value={formName} />
      {:else}
        {@const toMove = usersToMove(current)}
        <p class="text-sm">
          {current.kind === 'delete'
            ? `Supprimer définitivement le profil « ${current.profile.name} » ?`
            : `Désactiver le profil « ${current.profile.name} » ? Il ne pourra plus être affecté à un compte.`}
        </p>
        {#if toMove > 0}
          <label class="label mt-4" for="p-target">
            Ce profil a encore {toMove} utilisateur(s). Les réaffecter au profil :
          </label>
          <select id="p-target" class="input" required bind:value={formReassignTo}>
            <option value={null} disabled>Choisir un profil…</option>
            {#each reassignTargets(current.profile) as target (target.id)}
              <option value={target.id}>{target.name}</option>
            {/each}
          </select>
        {/if}
      {/if}

      {#if dialogError}
        <p class="alert-error mt-4" role="alert">{dialogError}</p>
      {/if}

      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (dialog = null)}>
          {current.kind === 'view' ? 'Fermer' : 'Annuler'}
        </button>
        {#if current.kind !== 'view'}
          <button
            class="btn {current.kind === 'delete' ? 'btn-danger' : 'btn-primary'}"
            type="submit"
            disabled={busy}
          >
            {current.kind === 'delete'
              ? 'Supprimer'
              : current.kind === 'deactivate'
                ? 'Désactiver'
                : 'Enregistrer'}
          </button>
        {/if}
      </div>
    </form>
  </Modal>
{/if}
