<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, formatDate } from '#lib/api.ts';
  import type { Part } from '#lib/api/catalog.ts';
  import {
    MOVEMENT_LABELS,
    adjustStock,
    listStockMovements,
    type Movement,
    type MovementKind
  } from '#lib/api/stock.ts';
  import Modal from '#lib/components/Modal.svelte';
  import Pager from '#lib/components/Pager.svelte';
  import PartPicker from '#lib/components/PartPicker.svelte';
  import { can, session } from '#lib/stores/session.ts';

  let movements = $state<Movement[]>([]);
  let total = $state(0);
  let page = $state(1);
  let kind = $state<MovementKind | null>(null);
  let from = $state('');
  let to = $state('');
  let partFilter = $state<Part | null>(null);
  let error = $state('');
  let notice = $state('');

  async function load() {
    try {
      const result = await listStockMovements({
        partId: partFilter?.id ?? null,
        kind,
        from: from || null,
        to: to || null,
        page
      });
      movements = result.items;
      total = result.total;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  function filter() {
    page = 1;
    load();
  }

  // --- Ajustement manuel ------------------------------------------------------

  let adjusting = $state(false);
  let adjustPart = $state<Part | null>(null);
  let direction = $state<'remove' | 'add'>('remove');
  let quantity = $state(1);
  let reason = $state('');
  let dialogError = $state('');
  let busy = $state(false);

  function openAdjust() {
    adjusting = true;
    adjustPart = partFilter;
    direction = 'remove';
    quantity = 1;
    reason = '';
    dialogError = '';
  }

  const newQuantity = $derived(
    adjustPart ? adjustPart.quantity + (direction === 'add' ? 1 : -1) * (Math.trunc(Number(quantity)) || 0) : 0
  );

  async function submitAdjust(event: SubmitEvent) {
    event.preventDefault();
    if (!adjustPart) {
      dialogError = 'Choisissez une pièce.';
      return;
    }
    busy = true;
    dialogError = '';
    try {
      const delta = (direction === 'add' ? 1 : -1) * Math.trunc(Number(quantity));
      const after = await adjustStock(adjustPart.id, delta, reason);
      notice = `Stock de « ${adjustPart.reference} » ajusté : ${after} en stock.`;
      adjusting = false;
      await load();
    } catch (e) {
      dialogError = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Mouvements de stock</h1>
  <div class="flex gap-2">
    {#if can($session, 'stock.inventory')}<a class="btn" href="/stock/inventory">Inventaire</a>{/if}
    {#if can($session, 'stock.adjust')}
      <button class="btn btn-primary" type="button" onclick={openAdjust}>Ajuster le stock</button>
    {/if}
  </div>
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
{#if notice}<p class="alert-success mt-4">{notice}</p>{/if}

<div class="mt-6 flex flex-wrap items-end gap-3">
  <div class="min-w-72 flex-1">
    <span class="label mb-1">Pièce</span>
    {#if partFilter}
      <div class="flex items-center gap-2">
        <span class="input mt-0 bg-slate-50">
          <span class="font-mono text-xs text-slate-500">{partFilter.reference}</span> {partFilter.name}
        </span>
        <button class="btn" type="button" onclick={() => { partFilter = null; filter(); }}>Toutes</button>
      </div>
    {:else}
      <PartPicker placeholder="Toutes les pièces — rechercher pour filtrer" onpick={(part) => { partFilter = part; filter(); }} />
    {/if}
  </div>
  <div>
    <label class="label" for="f-kind">Type</label>
    <select id="f-kind" class="input w-40" bind:value={kind} onchange={filter}>
      <option value={null}>Tous</option>
      <option value="purchase">Achat</option>
      <option value="sale">Vente</option>
      <option value="return">Retour</option>
      <option value="adjustment">Ajustement</option>
    </select>
  </div>
  <div>
    <label class="label" for="f-from">Du</label>
    <input id="f-from" class="input" type="date" bind:value={from} onchange={filter} />
  </div>
  <div>
    <label class="label" for="f-to">Au</label>
    <input id="f-to" class="input" type="date" bind:value={to} onchange={filter} />
  </div>
</div>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>Date</th>
        <th>Pièce</th>
        <th>Type</th>
        <th class="text-right">Quantité</th>
        <th>Motif</th>
        <th>Utilisateur</th>
      </tr>
    </thead>
    <tbody>
      {#each movements as movement (movement.id)}
        <tr>
          <td class="whitespace-nowrap">{formatDate(movement.date)}</td>
          <td><span class="font-mono text-xs text-slate-500">{movement.reference}</span> {movement.name}</td>
          <td>{MOVEMENT_LABELS[movement.kind] ?? movement.kind}</td>
          <td class="text-right font-medium {movement.quantity < 0 ? 'text-red-700' : 'text-green-700'}">
            {movement.quantity > 0 ? '+' : ''}{movement.quantity}
          </td>
          <td>{movement.reason ?? ''}</td>
          <td>{movement.username}</td>
        </tr>
      {:else}
        <tr><td colspan="6" class="py-6 text-center text-slate-500">Aucun mouvement.</td></tr>
      {/each}
    </tbody>
  </table>
  <Pager {page} pageSize={100} {total} onchange={(p) => { page = p; load(); }} />
</div>

{#if adjusting}
  <Modal title="Ajuster le stock" onclose={() => (adjusting = false)}>
    <form onsubmit={submitAdjust}>
      <span class="label mb-1">Pièce</span>
      {#if adjustPart}
        <div class="flex items-center gap-2">
          <span class="input mt-0 bg-slate-50">
            <span class="font-mono text-xs text-slate-500">{adjustPart.reference}</span> {adjustPart.name}
            — {adjustPart.quantity} en stock
          </span>
          <button class="btn" type="button" onclick={() => (adjustPart = null)}>Changer</button>
        </div>
      {:else}
        <PartPicker autofocus onpick={(part) => (adjustPart = part)} />
      {/if}

      <div class="mt-4 flex items-end gap-4">
        <div>
          <label class="label" for="a-direction">Opération</label>
          <select id="a-direction" class="input w-44" bind:value={direction}>
            <option value="remove">Retirer du stock</option>
            <option value="add">Ajouter au stock</option>
          </select>
        </div>
        <div>
          <label class="label" for="a-qty">Quantité</label>
          <input id="a-qty" class="input w-28" type="number" min="1" step="1" required bind:value={quantity} />
        </div>
        {#if adjustPart}
          <p class="pb-2 text-sm {newQuantity < 0 ? 'font-semibold text-red-700' : 'text-slate-600'}">
            Nouveau stock : {newQuantity}
          </p>
        {/if}
      </div>

      <label class="label mt-4" for="a-reason">Motif (obligatoire)</label>
      <input id="a-reason" class="input" type="text" maxlength="200" placeholder="Casse, perte, erreur de saisie…" required bind:value={reason} />

      {#if dialogError}<p class="alert-error mt-4" role="alert">{dialogError}</p>{/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (adjusting = false)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy}>Enregistrer l'ajustement</button>
      </div>
    </form>
  </Modal>
{/if}
