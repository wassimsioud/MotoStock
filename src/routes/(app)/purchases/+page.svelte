<script lang="ts">
  import { onMount } from 'svelte';
  import { page as route } from '$app/state';
  import { errorMessage } from '#lib/api.ts';
  import type { Part } from '#lib/api/catalog.ts';
  import {
    cancelPurchase,
    createPurchase,
    formatDay,
    getPurchase,
    listPurchases,
    listSuppliers,
    type Purchase,
    type PurchaseDetail,
    type Supplier
  } from '#lib/api/purchases.ts';
  import Modal from '#lib/components/Modal.svelte';
  import Pager from '#lib/components/Pager.svelte';
  import PartPicker from '#lib/components/PartPicker.svelte';
  import { amountToInput, formatMoney, parseAmount } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  interface Line {
    part: Part;
    quantity: number;
    price: string;
  }

  let purchases = $state<Purchase[]>([]);
  let total = $state(0);
  let page = $state(1);
  let suppliers = $state<Supplier[]>([]);
  let supplierFilter = $state<number | null>(null);
  let error = $state('');
  let notice = $state('');

  const canCreate = $derived(can($session, 'purchases.manage'));
  const decimals = $derived($settings?.currencyDecimals ?? 2);

  async function load() {
    try {
      const result = await listPurchases(supplierFilter, page);
      purchases = result.items;
      total = result.total;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    const fromUrl = Number(route.url.searchParams.get('supplier'));
    if (fromUrl > 0) supplierFilter = fromUrl;
    try {
      suppliers = await listSuppliers(true);
    } catch (e) {
      error = errorMessage(e);
    }
    await load();
  });

  // --- Nouvel achat -----------------------------------------------------------

  let creating = $state(false);
  let formError = $state('');
  let busy = $state(false);
  let formSupplier = $state<number | null>(null);
  let formDate = $state('');
  let lines = $state<Line[]>([]);
  let updatePrices = $state(true);

  function today(): string {
    const now = new Date();
    return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}-${String(now.getDate()).padStart(2, '0')}`;
  }

  function openCreate() {
    creating = true;
    formError = '';
    formSupplier = supplierFilter;
    formDate = today();
    lines = [];
    updatePrices = true;
  }

  function addPart(part: Part) {
    const existing = lines.find((l) => l.part.id === part.id);
    if (existing) {
      existing.quantity += 1;
      return;
    }
    lines.push({
      part,
      quantity: 1,
      price: part.purchasePrice === null ? '' : amountToInput(part.purchasePrice, decimals)
    });
  }

  function lineTotal(line: Line): number {
    return (parseAmount(line.price, decimals) ?? 0) * (Math.trunc(Number(line.quantity)) || 0);
  }

  const formTotal = $derived(lines.reduce((sum, line) => sum + lineTotal(line), 0));

  async function save(event: SubmitEvent) {
    event.preventDefault();
    formError = '';
    if (formSupplier === null) {
      formError = 'Choisissez un fournisseur.';
      return;
    }
    const items = [];
    for (const line of lines) {
      const price = parseAmount(line.price, decimals);
      if (price === null) {
        formError = `Prix d'achat invalide pour « ${line.part.reference} ».`;
        return;
      }
      items.push({ partId: line.part.id, quantity: Math.trunc(Number(line.quantity)), unitPurchasePrice: price });
    }
    busy = true;
    try {
      const id = await createPurchase({
        supplierId: formSupplier,
        date: formDate || null,
        items,
        updatePartPrices: updatePrices
      });
      notice = `L'achat n° ${id} a été enregistré : le stock a été augmenté.`;
      creating = false;
      page = 1;
      await load();
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  // --- Détail et annulation ---------------------------------------------------

  let detail = $state<PurchaseDetail | null>(null);
  let confirmCancel = $state(false);
  let detailError = $state('');

  async function openDetail(id: number) {
    try {
      detail = await getPurchase(id);
      confirmCancel = false;
      detailError = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function doCancel() {
    if (!detail) return;
    try {
      await cancelPurchase(detail.id);
      notice = `L'achat n° ${detail.id} a été annulé : le stock reçu a été retiré.`;
      detail = null;
      await load();
    } catch (e) {
      detailError = errorMessage(e);
      confirmCancel = false;
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Achats</h1>
  {#if canCreate}
    <button class="btn btn-primary" type="button" onclick={openCreate}>Nouvel achat</button>
  {/if}
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
{#if notice}<p class="alert-success mt-4">{notice}</p>{/if}

<div class="mt-6">
  <label class="label" for="f-supplier">Fournisseur</label>
  <select id="f-supplier" class="input w-72" bind:value={supplierFilter} onchange={() => { page = 1; load(); }}>
    <option value={null}>Tous les fournisseurs</option>
    {#each suppliers as supplier (supplier.id)}
      <option value={supplier.id}>{supplier.name}</option>
    {/each}
  </select>
</div>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>N°</th>
        <th>Date</th>
        <th>Fournisseur</th>
        <th>Lignes</th>
        <th class="text-right">Total HT</th>
        <th>Saisi par</th>
        <th>État</th>
        <th class="text-right">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each purchases as purchase (purchase.id)}
        <tr class={purchase.status === 'cancelled' ? 'text-slate-400' : ''}>
          <td>{purchase.id}</td>
          <td>{formatDay(purchase.date)}</td>
          <td class="font-medium">{purchase.supplierName}</td>
          <td>{purchase.itemCount}</td>
          <td class="text-right whitespace-nowrap">{formatMoney(purchase.total, $settings)}</td>
          <td>{purchase.username}</td>
          <td>
            {#if purchase.status === 'cancelled'}
              <span class="badge bg-red-100 text-red-800">Annulé</span>
            {:else}
              <span class="badge bg-green-100 text-green-800">Validé</span>
            {/if}
          </td>
          <td class="text-right">
            <button class="btn" type="button" onclick={() => openDetail(purchase.id)}>Détail</button>
          </td>
        </tr>
      {:else}
        <tr><td colspan="8" class="py-6 text-center text-slate-500">Aucun achat.</td></tr>
      {/each}
    </tbody>
  </table>
  <Pager {page} pageSize={50} {total} onchange={(p) => { page = p; load(); }} />
</div>

{#if creating}
  <Modal title="Nouvel achat" onclose={() => (creating = false)}>
    <form onsubmit={save}>
      <div class="grid grid-cols-2 gap-4">
        <div>
          <label class="label" for="n-supplier">Fournisseur</label>
          <select id="n-supplier" class="input" required bind:value={formSupplier}>
            <option value={null} disabled>Choisir…</option>
            {#each suppliers.filter((s) => s.active) as supplier (supplier.id)}
              <option value={supplier.id}>{supplier.name}</option>
            {/each}
          </select>
        </div>
        <div>
          <label class="label" for="n-date">Date du bon d'achat</label>
          <input id="n-date" class="input" type="date" max={today()} required bind:value={formDate} />
        </div>
      </div>

      <div class="mt-4">
        <span class="label mb-1">Ajouter une pièce</span>
        <PartPicker onpick={addPart} />
      </div>

      {#if lines.length > 0}
        <table class="table mt-4">
          <thead>
            <tr>
              <th>Pièce</th>
              <th class="w-24">Quantité</th>
              <th class="w-32">Prix d'achat HT</th>
              <th class="text-right">Total</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#each lines as line, index (line.part.id)}
              <tr>
                <td>
                  <div class="font-mono text-xs text-slate-500">{line.part.reference}</div>
                  <div>{line.part.name}</div>
                </td>
                <td><input class="input mt-0" type="number" min="1" step="1" required bind:value={line.quantity} /></td>
                <td><input class="input mt-0" type="text" inputmode="decimal" required bind:value={line.price} /></td>
                <td class="text-right whitespace-nowrap">{formatMoney(lineTotal(line), $settings)}</td>
                <td class="text-right">
                  <button class="btn" type="button" aria-label="Retirer la ligne" onclick={() => lines.splice(index, 1)}>✕</button>
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
        <p class="mt-3 text-right text-lg font-semibold">Total HT : {formatMoney(formTotal, $settings)}</p>
      {/if}

      <label class="mt-4 flex items-center gap-2 text-sm">
        <input type="checkbox" bind:checked={updatePrices} />
        Mettre à jour le prix d'achat des pièces avec les prix de cet achat
      </label>

      {#if formError}<p class="alert-error mt-4" role="alert">{formError}</p>{/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (creating = false)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy || lines.length === 0}>
          Valider l'achat
        </button>
      </div>
    </form>
  </Modal>
{/if}

{#if detail}
  {@const current = detail}
  <Modal title={`Achat n° ${current.id}`} onclose={() => (detail = null)}>
    <p class="text-sm text-slate-600">
      {current.supplierName} · {formatDay(current.date)} · saisi par {current.username}
      {#if current.status === 'cancelled'}<span class="badge ml-2 bg-red-100 text-red-800">Annulé</span>{/if}
    </p>
    <table class="table mt-4">
      <thead>
        <tr><th>Pièce</th><th class="text-right">Quantité</th><th class="text-right">Prix d'achat HT</th><th class="text-right">Total</th></tr>
      </thead>
      <tbody>
        {#each current.items as item (item.partId + '-' + item.unitPurchasePrice)}
          <tr>
            <td><span class="font-mono text-xs text-slate-500">{item.reference}</span> {item.name}</td>
            <td class="text-right">{item.quantity}</td>
            <td class="text-right whitespace-nowrap">{formatMoney(item.unitPurchasePrice, $settings)}</td>
            <td class="text-right whitespace-nowrap">{formatMoney(item.lineTotal, $settings)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="mt-3 text-right text-lg font-semibold">Total HT : {formatMoney(current.total, $settings)}</p>

    {#if detailError}<p class="alert-error mt-4" role="alert">{detailError}</p>{/if}
    {#if confirmCancel}
      <p class="mt-4 rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-900">
        Annuler cet achat retire du stock les quantités reçues. L'opération est tracée dans le journal
        d'activité et ne peut pas être défaite.
      </p>
    {/if}
    <div class="mt-6 flex justify-end gap-2">
      {#if $session?.isOwner && current.status === 'valid'}
        {#if confirmCancel}
          <button class="btn" type="button" onclick={() => (confirmCancel = false)}>Ne pas annuler</button>
          <button class="btn btn-danger" type="button" onclick={doCancel}>Confirmer l'annulation</button>
        {:else}
          <button class="btn" type="button" onclick={() => (confirmCancel = true)}>Annuler cet achat</button>
        {/if}
      {/if}
      <button class="btn" type="button" onclick={() => (detail = null)}>Fermer</button>
    </div>
  </Modal>
{/if}
