<script lang="ts">
  import { onMount } from 'svelte';
  import {
    errorMessage,
    formatDate,
    listActivity,
    listProfiles,
    listUsers,
    type ActivityEntry,
    type Profile,
    type User
  } from '#lib/api.ts';

  let entries = $state<ActivityEntry[]>([]);
  let users = $state<User[]>([]);
  let profiles = $state<Profile[]>([]);
  let userId = $state<number | null>(null);
  let profileId = $state<number | null>(null);
  let error = $state('');

  async function loadEntries() {
    try {
      entries = await listActivity(userId, profileId);
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    try {
      [users, profiles] = await Promise.all([listUsers(), listProfiles()]);
    } catch (e) {
      error = errorMessage(e);
    }
    await loadEntries();
  });
</script>

<h1 class="text-2xl font-bold">Journal d'activité</h1>

<div class="mt-6 flex flex-wrap items-end gap-4">
  <div>
    <label class="label" for="f-user">Utilisateur</label>
    <select id="f-user" class="input w-56" bind:value={userId} onchange={loadEntries}>
      <option value={null}>Tous</option>
      {#each users as user (user.id)}
        <option value={user.id}>{user.username}</option>
      {/each}
    </select>
  </div>
  <div>
    <label class="label" for="f-profile">Profil</label>
    <select id="f-profile" class="input w-56" bind:value={profileId} onchange={loadEntries}>
      <option value={null}>Tous</option>
      {#each profiles as profile (profile.id)}
        <option value={profile.id}>{profile.name}</option>
      {/each}
    </select>
  </div>
  <button class="btn" type="button" onclick={loadEntries}>Actualiser</button>
</div>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}

<div class="card mt-6 overflow-hidden">
  <table class="table">
    <thead>
      <tr>
        <th>Date</th>
        <th>Utilisateur</th>
        <th>Profil</th>
        <th>Action</th>
        <th>Détails</th>
      </tr>
    </thead>
    <tbody>
      {#each entries as entry (entry.id)}
        <tr>
          <td class="whitespace-nowrap">{formatDate(entry.date)}</td>
          <td>{entry.username ?? '—'}</td>
          <td>{entry.profileName ?? '—'}</td>
          <td class="font-mono text-xs">{entry.action}</td>
          <td>{entry.details ?? ''}</td>
        </tr>
      {:else}
        <tr>
          <td colspan="5" class="py-6 text-center text-slate-500">Aucune opération enregistrée.</td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
