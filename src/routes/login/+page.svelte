<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { appStatus, errorMessage, login } from '#lib/api.ts';
  import { session } from '#lib/stores/session.ts';

  const justCreated = $derived(page.url.searchParams.get('created') === '1');
  const justRestored = $derived(page.url.searchParams.get('restored') === '1');

  let username = $state('');
  let password = $state('');
  let error = $state('');
  let busy = $state(false);

  onMount(async () => {
    try {
      const status = await appStatus();
      if (status.dbError) await goto('/recovery', { replace: true });
      else if (status.needsSetup) await goto('/setup', { replace: true });
    } catch (e) {
      error = errorMessage(e);
    }
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    error = '';
    busy = true;
    try {
      session.set(await login(username, password));
      await goto('/dashboard', { replace: true });
    } catch (e) {
      error = errorMessage(e);
      password = '';
    } finally {
      busy = false;
    }
  }
</script>

<main class="flex min-h-screen items-center justify-center p-6">
  <form class="w-full max-w-sm rounded-xl bg-white p-8 shadow-lg" onsubmit={submit}>
    <h1 class="text-center text-2xl font-bold">MotoStock</h1>
    <p class="mt-1 text-center text-sm text-slate-500">Connexion</p>

    {#if justCreated}
      <p class="alert-success mt-4">
        Le compte Propriétaire a été créé. Connectez-vous pour commencer.
      </p>
    {/if}

    {#if justRestored}
      <p class="alert-success mt-4">La sauvegarde a été restaurée. Reconnectez-vous.</p>
    {/if}

    <label class="label mt-6" for="username">Identifiant</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input id="username" class="input" type="text" autocomplete="off" autofocus required bind:value={username} />

    <label class="label mt-4" for="password">Mot de passe</label>
    <input id="password" class="input" type="password" autocomplete="off" required bind:value={password} />

    {#if error}
      <p class="alert-error mt-4" role="alert">{error}</p>
    {/if}

    <button class="btn btn-primary mt-6 w-full py-2" type="submit" disabled={busy}>
      {busy ? 'Connexion…' : 'Se connecter'}
    </button>
  </form>
</main>
