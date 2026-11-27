<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { appStatus, errorMessage, setupOwner } from '#lib/api.ts';

  const MIN_USERNAME = 3;
  const MIN_PASSWORD = 8;

  let username = $state('');
  let password = $state('');
  let confirm = $state('');
  let error = $state('');
  let busy = $state(false);
  let dataDir = $state('');

  onMount(async () => {
    try {
      const status = await appStatus();
      if (!status.needsSetup) {
        await goto('/login', { replace: true });
        return;
      }
      dataDir = status.dataDir;
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';

    if (username.trim().length < MIN_USERNAME) {
      error = `L'identifiant doit contenir au moins ${MIN_USERNAME} caractères.`;
      return;
    }
    if (password.length < MIN_PASSWORD) {
      error = `Le mot de passe doit contenir au moins ${MIN_PASSWORD} caractères.`;
      return;
    }
    if (password !== confirm) {
      error = 'Les deux mots de passe ne sont pas identiques.';
      return;
    }

    busy = true;
    try {
      await setupOwner(username.trim(), password);
      await goto('/login?created=1', { replace: true });
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<main class="flex min-h-screen items-center justify-center p-6">
  <form class="w-full max-w-md rounded-xl bg-white p-8 shadow-lg" onsubmit={submit}>
    <h1 class="text-2xl font-bold">Bienvenue dans MotoStock</h1>
    <p class="mt-2 text-sm text-slate-600">
      Premier lancement : créez le compte <strong>Propriétaire</strong>. Ce compte a tous les
      droits et servira à créer les autres utilisateurs.
    </p>

    <label class="mt-6 block text-sm font-medium" for="username">Identifiant</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="username"
      class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 focus:border-blue-500 focus:ring-2 focus:ring-blue-200 focus:outline-none"
      type="text"
      autocomplete="off"
      autofocus
      required
      bind:value={username}
    />

    <label class="mt-4 block text-sm font-medium" for="password">Mot de passe</label>
    <input
      id="password"
      class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 focus:border-blue-500 focus:ring-2 focus:ring-blue-200 focus:outline-none"
      type="password"
      autocomplete="new-password"
      required
      bind:value={password}
    />
    <p class="mt-1 text-xs text-slate-500">Au moins {MIN_PASSWORD} caractères.</p>

    <label class="mt-4 block text-sm font-medium" for="confirm">Confirmer le mot de passe</label>
    <input
      id="confirm"
      class="mt-1 w-full rounded-md border border-slate-300 px-3 py-2 focus:border-blue-500 focus:ring-2 focus:ring-blue-200 focus:outline-none"
      type="password"
      autocomplete="new-password"
      required
      bind:value={confirm}
    />

    {#if error}
      <p class="mt-4 rounded-md border border-red-300 bg-red-50 px-3 py-2 text-sm text-red-800" role="alert">
        {error}
      </p>
    {/if}

    <button
      class="mt-6 w-full rounded-md bg-blue-600 px-4 py-2 font-semibold text-white hover:bg-blue-700 disabled:opacity-50"
      type="submit"
      disabled={busy}
    >
      {busy ? 'Création en cours…' : 'Créer le compte Propriétaire'}
    </button>

    {#if dataDir}
      <p class="mt-6 text-xs text-slate-500">
        Les données sont enregistrées dans <span class="font-mono">{dataDir}</span> et sont
        conservées même si le logiciel est désinstallé.
      </p>
    {/if}
  </form>
</main>
