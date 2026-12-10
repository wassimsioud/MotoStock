<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '#lib/api.ts';
  import {
    createCatalogEntry,
    deleteCatalogEntry,
    listCatalogEntries,
    renameCatalogEntry,
    type CatalogEntry,
    type CatalogKind
  } from '#lib/api/catalog.ts';

  const sections: { kind: CatalogKind; title: string; placeholder: string }[] = [
    { kind: 'category', title: 'Catégories', placeholder: 'Nouvelle catégorie' },
    { kind: 'brand', title: 'Marques', placeholder: 'Nouvelle marque' },
    { kind: 'moto_brand', title: 'Marques de moto', placeholder: 'Nouvelle marque de moto' }
  ];

  let entries = $state<Record<CatalogKind, CatalogEntry[]>>({ category: [], brand: [], moto_brand: [] });
  let newName = $state<Record<CatalogKind, string>>({ category: '', brand: '', moto_brand: '' });
  let renaming = $state<{ kind: CatalogKind; id: number; name: string } | null>(null);
  let error = $state('');

  async function load() {
    try {
      const [category, brand, moto_brand] = await Promise.all([
        listCatalogEntries('category'),
        listCatalogEntries('brand'),
        listCatalogEntries('moto_brand')
      ]);
      entries = { category, brand, moto_brand };
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  async function run(action: () => Promise<unknown>) {
    try {
      await action();
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function add(event: SubmitEvent, kind: CatalogKind) {
    event.preventDefault();
    await run(() => createCatalogEntry(kind, newName[kind]));
    newName[kind] = '';
  }

  async function saveRename(event: SubmitEvent) {
    event.preventDefault();
    if (!renaming) return;
    const { kind, id, name } = renaming;
    renaming = null;
    await run(() => renameCatalogEntry(kind, id, name));
  }
</script>

<h1 class="text-2xl font-bold">Catégories et marques</h1>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}

<p class="mt-1 text-sm text-slate-500">
  La première lettre de la catégorie, de la marque et de la marque de moto forme la référence des nouvelles pièces.
</p>

<div class="mt-6 grid grid-cols-1 gap-6 xl:grid-cols-3">
  {#each sections as section (section.kind)}
    <section class="card overflow-hidden">
      <h2 class="px-4 pt-4 text-lg font-semibold">{section.title}</h2>
      <form class="flex gap-2 p-4" onsubmit={(e) => add(e, section.kind)}>
        <input class="input mt-0" type="text" maxlength="60" placeholder={section.placeholder} required bind:value={newName[section.kind]} />
        <button class="btn btn-primary" type="submit">Ajouter</button>
      </form>
      <table class="table">
        <tbody>
          {#each entries[section.kind] as entry (entry.id)}
            <tr>
              {#if renaming && renaming.kind === section.kind && renaming.id === entry.id}
                <td colspan="3">
                  <form class="flex gap-2" onsubmit={saveRename}>
                    <!-- svelte-ignore a11y_autofocus -->
                    <input class="input mt-0" type="text" maxlength="60" autofocus required bind:value={renaming.name} />
                    <button class="btn btn-primary" type="submit">Enregistrer</button>
                    <button class="btn" type="button" onclick={() => (renaming = null)}>Annuler</button>
                  </form>
                </td>
              {:else}
                <td class="font-medium">{entry.name}</td>
                <td class="text-slate-500">{entry.partCount} pièce(s)</td>
                <td class="space-x-1 text-right whitespace-nowrap">
                  <button class="btn" type="button" onclick={() => (renaming = { kind: section.kind, id: entry.id, name: entry.name })}>
                    Renommer
                  </button>
                  {#if entry.partCount === 0}
                    <button class="btn" type="button" onclick={() => run(() => deleteCatalogEntry(section.kind, entry.id))}>
                      Supprimer
                    </button>
                  {/if}
                </td>
              {/if}
            </tr>
          {:else}
            <tr><td class="py-4 text-center text-slate-500">Aucun élément.</td></tr>
          {/each}
        </tbody>
      </table>
    </section>
  {/each}
</div>
