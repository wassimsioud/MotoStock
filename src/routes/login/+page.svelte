<script lang="ts">
  import { page } from '$app/state';

  const justCreated = $derived(page.url.searchParams.get('created') === '1');
</script>

<!-- Étape 1 : simple écran d'attente. La connexion est réalisée à l'étape 2. -->
<main class="flex min-h-screen items-center justify-center p-6">
  <div class="w-full max-w-md rounded-xl bg-white p-8 text-center shadow-lg">
    <h1 class="text-2xl font-bold">MotoStock</h1>
    {#if justCreated}
      <p class="mt-4 rounded-md border border-green-300 bg-green-50 px-3 py-2 text-sm text-green-800">
        Le compte Propriétaire a été créé.
      </p>
    {/if}
    <p class="mt-4 text-sm text-slate-600">
      Un compte Propriétaire existe déjà. L'écran de connexion sera disponible à l'étape 2.
    </p>
  </div>
</main>
