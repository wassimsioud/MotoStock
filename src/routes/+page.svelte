<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { appStatus, currentSession, errorMessage } from '#lib/api.ts';

  let error = $state('');

  // Aiguillage au démarrage : assistant, connexion ou application.
  onMount(async () => {
    try {
      const status = await appStatus();
      if (status.dbError) {
        await goto('/recovery', { replace: true });
        return;
      }
      if (status.needsSetup) {
        await goto('/setup', { replace: true });
        return;
      }
      const user = await currentSession();
      await goto(user ? '/dashboard' : '/login', { replace: true });
    } catch (e) {
      error = errorMessage(e);
    }
  });
</script>

<main class="flex h-screen items-center justify-center p-6">
  {#if error}
    <div class="max-w-lg rounded-lg border border-red-300 bg-red-50 p-6 text-red-800" role="alert">
      <h1 class="mb-2 text-lg font-semibold">MotoStock ne peut pas démarrer</h1>
      <p>{error}</p>
    </div>
  {:else}
    <p class="text-slate-500">Chargement…</p>
  {/if}
</main>
