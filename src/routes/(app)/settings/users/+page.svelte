<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createUser,
    errorMessage,
    formatDate,
    listProfiles,
    listUsers,
    resetUserPassword,
    setUserActive,
    updateUser,
    type Profile,
    type User
  } from '#lib/api.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { session } from '#lib/stores/session.ts';

  type Dialog =
    | { kind: 'create' }
    | { kind: 'edit'; user: User }
    | { kind: 'password'; user: User }
    | null;

  let users = $state<User[]>([]);
  let profiles = $state<Profile[]>([]);
  let error = $state('');
  let notice = $state('');

  let dialog = $state<Dialog>(null);
  let dialogError = $state('');
  let busy = $state(false);
  let formUsername = $state('');
  let formPassword = $state('');
  let formConfirm = $state('');
  let formProfileId = $state(0);

  const activeProfiles = $derived(profiles.filter((p) => p.active));

  async function load() {
    try {
      [users, profiles] = await Promise.all([listUsers(), listProfiles()]);
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  function open(next: Dialog) {
    dialog = next;
    dialogError = '';
    formPassword = '';
    formConfirm = '';
    if (next?.kind === 'create') {
      formUsername = '';
      formProfileId = activeProfiles.find((p) => !p.isSystem)?.id ?? activeProfiles[0]?.id ?? 0;
    } else if (next?.kind === 'edit') {
      formUsername = next.user.username;
      formProfileId = next.user.profileId;
    }
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!dialog) return;
    dialogError = '';
    if (dialog.kind !== 'edit' && formPassword !== formConfirm) {
      dialogError = 'Les deux mots de passe ne sont pas identiques.';
      return;
    }
    busy = true;
    try {
      if (dialog.kind === 'create') {
        await createUser(formUsername, formPassword, formProfileId);
        notice = `Le compte « ${formUsername.trim()} » a été créé.`;
      } else if (dialog.kind === 'edit') {
        await updateUser(dialog.user.id, formUsername, formProfileId);
        notice = `Le compte « ${formUsername.trim()} » a été modifié.`;
      } else {
        await resetUserPassword(dialog.user.id, formPassword);
        notice = `Le mot de passe de « ${dialog.user.username} » a été réinitialisé.`;
      }
      dialog = null;
      await load();
    } catch (e) {
      dialogError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function toggleActive(user: User) {
    notice = '';
    try {
      await setUserActive(user.id, !user.active);
      notice = `Le compte « ${user.username} » a été ${user.active ? 'désactivé' : 'réactivé'}.`;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Utilisateurs</h1>
  <button class="btn btn-primary" type="button" onclick={() => open({ kind: 'create' })}>
    Nouvel utilisateur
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
        <th>Identifiant</th>
        <th>Profil</th>
        <th>État</th>
        <th>Créé le</th>
        <th class="text-right">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each users as user (user.id)}
        <tr>
          <td class="font-medium">
            {user.username}
            {#if user.id === $session?.id}<span class="text-xs text-slate-500">(vous)</span>{/if}
          </td>
          <td>{user.profileName}</td>
          <td>
            {#if !user.active}
              <span class="badge bg-slate-200 text-slate-700">Désactivé</span>
            {:else if user.locked}
              <span class="badge bg-amber-100 text-amber-800">Verrouillé</span>
            {:else}
              <span class="badge bg-green-100 text-green-800">Actif</span>
            {/if}
          </td>
          <td>{formatDate(user.createdAt)}</td>
          <td class="space-x-1 text-right whitespace-nowrap">
            <button class="btn" type="button" onclick={() => open({ kind: 'edit', user })}>Modifier</button>
            <button class="btn" type="button" onclick={() => open({ kind: 'password', user })}>
              Mot de passe
            </button>
            <button class="btn" type="button" onclick={() => toggleActive(user)}>
              {user.active ? 'Désactiver' : 'Réactiver'}
            </button>
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>

{#if dialog}
  <Modal
    title={dialog.kind === 'create'
      ? 'Nouvel utilisateur'
      : dialog.kind === 'edit'
        ? `Modifier « ${dialog.user.username} »`
        : `Réinitialiser le mot de passe de « ${dialog.user.username} »`}
    onclose={() => (dialog = null)}
  >
    <form onsubmit={submit}>
      {#if dialog.kind !== 'password'}
        <label class="label" for="u-name">Identifiant</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="u-name" class="input" type="text" autocomplete="off" autofocus required bind:value={formUsername} />

        <label class="label mt-4" for="u-profile">Profil</label>
        <select
          id="u-profile"
          class="input"
          bind:value={formProfileId}
          disabled={dialog.kind === 'edit' && dialog.user.id === $session?.id}
        >
          {#each profiles.filter((p) => p.active || p.id === formProfileId) as profile (profile.id)}
            <option value={profile.id}>{profile.name}</option>
          {/each}
        </select>
        {#if dialog.kind === 'edit' && dialog.user.id === $session?.id}
          <p class="mt-1 text-xs text-slate-500">Vous ne pouvez pas modifier votre propre profil.</p>
        {/if}
      {/if}

      {#if dialog.kind !== 'edit'}
        <label class="label {dialog.kind === 'create' ? 'mt-4' : ''}" for="u-pass">
          {dialog.kind === 'create' ? 'Mot de passe' : 'Nouveau mot de passe'}
        </label>
        <input id="u-pass" class="input" type="password" autocomplete="new-password" required bind:value={formPassword} />
        <p class="mt-1 text-xs text-slate-500">Au moins 8 caractères.</p>

        <label class="label mt-4" for="u-confirm">Confirmer le mot de passe</label>
        <input id="u-confirm" class="input" type="password" autocomplete="new-password" required bind:value={formConfirm} />
      {/if}

      {#if dialogError}
        <p class="alert-error mt-4" role="alert">{dialogError}</p>
      {/if}

      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (dialog = null)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy}>Enregistrer</button>
      </div>
    </form>
  </Modal>
{/if}
