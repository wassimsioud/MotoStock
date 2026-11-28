<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '#lib/api.ts';
  import { listCatalogEntries, listParts, type CatalogEntry, type Part } from '#lib/api/catalog.ts';
  import { validateInventory, type InventoryReport } from '#lib/api/stock.ts';
  import PartPicker from '#lib/components/PartPicker.svelte';

  interface Line {
    part: Part;
    /** Quantité comptée, vide tant qu'elle n'est pas saisie. */
    counted: string;
  }

  let lines = $state<Line[]>([]);
  let categories = $state<CatalogEntry[]>([]);
  let categoryId = $state<number | null>(null);
  let note = $state('');
  let error = $state('');
  let busy = $state(false);
  let confirming = $state(false);
  let report = $state<InventoryReport | null>(null);

  onMount(async () => {
    try {
      categories = await listCatalogEntries('category');
    } catch (e) {
      error = errorMessage(e);
    }
  });

  function addPart(part: Part) {
    if (!lines.some((line) => line.part.id === part.id)) lines.unshift({ part, counted: '' });
  }

  /** Ajoute toutes les pièces actives (ou celles d'une catégorie) à la feuille d'inventaire. */
  async function loadParts() {
    busy = true;
    error = '';
    try {
      for (let page = 1; ; page++) {
        const result = await listParts({ categoryId, page, pageSize: 200 });
        for (const part of result.items) {
          if (!lines.some((line) => line.part.id === part.id)) lines.push({ part, counted: '' });
        }
        if (page * 200 >= result.total) break;
      }
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function countedValue(line: Line): number | null {
    if (line.counted === '' || line.counted === null) return null;
    const value = Number(line.counted);
    return Number.isInteger(value) && value >= 0 ? value : null;
  }

  const counted = $derived(lines.filter((line) => countedValue(line) !== null));
  const gaps = $derived(counted.filter((line) => countedValue(line) !== line.part.quantity));

  async function validate() {
    busy = true;
    error = '';
    try {
      report = await validateInventory(
        counted.map((line) => ({ partId: line.part.id, counted: countedValue(line) ?? 0 })),
        note.trim() || null
      );
      lines = [];
      note = '';
      confirming = false;
    } catch (e) {
      error = errorMessage(e);
      confirming = false;
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Inventaire</h1>
  <a class="btn" href="/stock">Mouvements de stock</a>
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

{#if report}
  <div class="card mt-6 p-6">
    <p class="alert-success">
      Inventaire validé : {report.checked} pièce(s) comptée(s), {report.adjusted} écart(s) corrigé(s) par
      ajustement.
    </p>
    {#if report.adjusted > 0}
      <table class="table mt-4">
        <thead>
          <tr><th>Pièce</th><th class="text-right">Attendu</th><th class="text-right">Compté</th><th class="text-right">Écart</th></tr>
        </thead>
        <tbody>
          {#each report.lines.filter((l) => l.gap !== 0) as line (line.partId)}
            <tr>
              <td><span class="font-mono text-xs text-slate-500">{line.reference}</span> {line.name}</td>
              <td class="text-right">{line.expected}</td>
              <td class="text-right">{line.counted}</td>
              <td class="text-right font-medium {line.gap < 0 ? 'text-red-700' : 'text-green-700'}">
                {line.gap > 0 ? '+' : ''}{line.gap}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
    <button class="btn mt-4" type="button" onclick={() => (report = null)}>Nouvel inventaire</button>
  </div>
{:else}
  <p class="mt-4 max-w-3xl text-sm text-slate-600">
    Ajoutez les pièces à compter, saisissez la quantité réellement présente en rayon, puis validez. Chaque
    écart est corrigé par un ajustement de stock tracé dans le journal des mouvements. Les lignes sans
    quantité saisie sont ignorées.
  </p>

  <div class="mt-6 flex flex-wrap items-end gap-3">
    <div class="min-w-72 flex-1">
      <span class="label mb-1">Ajouter une pièce</span>
      <PartPicker autofocus onpick={addPart} />
    </div>
    <div>
      <label class="label" for="i-category">Ou charger une catégorie</label>
      <select id="i-category" class="input w-52" bind:value={categoryId}>
        <option value={null}>Toutes les pièces</option>
        {#each categories as category (category.id)}
          <option value={category.id}>{category.name}</option>
        {/each}
      </select>
    </div>
    <button class="btn" type="button" disabled={busy} onclick={loadParts}>Charger</button>
  </div>

  <div class="card mt-4 overflow-x-auto">
    <table class="table">
      <thead>
        <tr>
          <th>Pièce</th>
          <th>Emplacement</th>
          <th class="text-right">Stock attendu</th>
          <th class="w-32">Quantité comptée</th>
          <th class="text-right">Écart</th>
          <th></th>
        </tr>
      </thead>
      <tbody>
        {#each lines as line, index (line.part.id)}
          {@const value = countedValue(line)}
          <tr>
            <td><span class="font-mono text-xs text-slate-500">{line.part.reference}</span> {line.part.name}</td>
            <td>{line.part.location ?? ''}</td>
            <td class="text-right">{line.part.quantity}</td>
            <td><input class="input mt-0" type="number" min="0" step="1" bind:value={line.counted} /></td>
            <td class="text-right font-medium">
              {#if value !== null}
                {@const gap = value - line.part.quantity}
                <span class={gap < 0 ? 'text-red-700' : gap > 0 ? 'text-green-700' : 'text-slate-500'}>
                  {gap > 0 ? '+' : ''}{gap}
                </span>
              {/if}
            </td>
            <td class="text-right">
              <button class="btn" type="button" aria-label="Retirer la ligne" onclick={() => lines.splice(index, 1)}>✕</button>
            </td>
          </tr>
        {:else}
          <tr><td colspan="6" class="py-8 text-center text-slate-500">Aucune pièce dans la feuille d'inventaire.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="mt-4 flex flex-wrap items-end gap-4">
    <div class="min-w-64 flex-1">
      <label class="label" for="i-note">Note (facultative)</label>
      <input id="i-note" class="input" type="text" maxlength="80" placeholder="Inventaire de fin d'année" bind:value={note} />
    </div>
    <p class="pb-2 text-sm text-slate-600">
      {counted.length} pièce(s) comptée(s), <strong>{gaps.length} écart(s)</strong>
    </p>
    {#if confirming}
      <button class="btn" type="button" onclick={() => (confirming = false)}>Retour</button>
      <button class="btn btn-primary" type="button" disabled={busy} onclick={validate}>
        Confirmer : corriger {gaps.length} écart(s)
      </button>
    {:else}
      <button class="btn btn-primary" type="button" disabled={busy || counted.length === 0} onclick={() => (confirming = true)}>
        Valider l'inventaire
      </button>
    {/if}
  </div>
{/if}
