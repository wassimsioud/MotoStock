<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { page as route } from '$app/state';
  import { save as saveFileDialog } from '@tauri-apps/plugin-dialog';
  import { errorMessage, formatDate, formatPercent } from '#lib/api.ts';
  import {
    cancelSale,
    exportInvoicePdf,
    getSale,
    getStoreInfo,
    returnSalePart,
    type SaleDetail,
    type SaleItem,
    type StoreInfo
  } from '#lib/api/sales.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { formatAmount, formatMoney } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  const saleId = $derived(Number(route.params.id));
  const justCreated = $derived(route.url.searchParams.get('nouvelle') === '1');

  let sale = $state<SaleDetail | null>(null);
  let store = $state<StoreInfo | null>(null);
  let error = $state('');
  let notice = $state('');
  /** Document en cours d'impression : il remplace l'écran le temps de l'impression. */
  let printing = $state<'invoice' | 'ticket' | null>(null);

  const decimals = $derived($settings?.currencyDecimals ?? 2);
  const withVat = $derived((sale?.vatByRate.length ?? 0) > 0);
  const money = (amount: number) => formatAmount(amount, decimals);

  async function load() {
    try {
      [sale, store] = await Promise.all([getSale(saleId), getStoreInfo()]);
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  async function print(kind: 'invoice' | 'ticket') {
    printing = kind;
    await tick();
    window.print();
    printing = null;
  }

  async function savePdf() {
    if (!sale) return;
    try {
      const path = await saveFileDialog({
        title: 'Enregistrer la facture',
        defaultPath: `Facture-${sale.invoiceNumber.replace(/[\\/:*?"<>|]/g, '-')}.pdf`,
        filters: [{ name: 'PDF', extensions: ['pdf'] }]
      });
      if (!path) return;
      await exportInvoicePdf(sale.id, path);
      notice = `Facture enregistrée : ${path}`;
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // --- Retour -----------------------------------------------------------------

  let returning = $state<SaleItem | null>(null);
  let returnQuantity = $state(1);
  let returnReason = $state('');
  let dialogError = $state('');

  function openReturn(item: SaleItem) {
    returning = item;
    returnQuantity = 1;
    returnReason = '';
    dialogError = '';
  }

  async function submitReturn(event: SubmitEvent) {
    event.preventDefault();
    if (!sale || !returning) return;
    try {
      await returnSalePart(sale.id, returning.partId, Math.trunc(Number(returnQuantity)), returnReason.trim() || null);
      notice = `Retour enregistré : ${returnQuantity} « ${returning.reference} » remis en stock.`;
      returning = null;
      await load();
    } catch (e) {
      dialogError = errorMessage(e);
    }
  }

  // --- Annulation -------------------------------------------------------------

  let confirmCancel = $state(false);

  async function doCancel() {
    if (!sale) return;
    try {
      await cancelSale(sale.id);
      notice = `La vente ${sale.invoiceNumber} a été annulée : les pièces sont revenues en stock.`;
      confirmCancel = false;
      await load();
    } catch (e) {
      error = errorMessage(e);
      confirmCancel = false;
    }
  }
</script>

<svelte:head>
  {#if printing === 'ticket'}
    {@html '<style>@page { size: 80mm auto; margin: 3mm; }</style>'}
  {:else}
    {@html '<style>@page { size: A4; margin: 14mm; }</style>'}
  {/if}
</svelte:head>

<div class="print:hidden">
  <div class="flex items-center justify-between">
    <h1 class="text-2xl font-bold">
      {sale ? `Vente ${sale.invoiceNumber}` : 'Vente'}
      {#if sale?.status === 'cancelled'}<span class="badge ml-2 bg-red-100 align-middle text-red-800">Annulée</span>{/if}
    </h1>
    <div class="flex gap-2">
      <a class="btn" href="/sales">Historique</a>
      {#if can($session, 'sales.create')}<a class="btn btn-primary" href="/sales/new">Nouvelle vente</a>{/if}
    </div>
  </div>

  {#if justCreated && !notice}<p class="alert-success mt-4">La vente est enregistrée et le stock est à jour.</p>{/if}
  {#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
  {#if notice}<p class="alert-success mt-4 break-all">{notice}</p>{/if}

  {#if sale}
    <div class="mt-6 flex flex-wrap gap-2">
      <button class="btn btn-primary" type="button" onclick={() => print('ticket')}>Imprimer le ticket</button>
      <button class="btn" type="button" onclick={() => print('invoice')}>Imprimer la facture</button>
      <button class="btn" type="button" onclick={savePdf}>Enregistrer la facture en PDF</button>
      {#if sale.status === 'valid' && can($session, 'sales.cancel')}
        <button class="btn ml-auto" type="button" onclick={() => (confirmCancel = true)}>Annuler la vente</button>
      {/if}
    </div>

    <div class="card mt-4 p-6">
      <p class="text-sm text-slate-600">
        {formatDate(sale.date)} · vendeur : {sale.username} · paiement : {sale.paymentLabel}
        {#if sale.buyerLabel} · nom sur la facture : <strong>{sale.buyerLabel}</strong>{/if}
      </p>
      <table class="table mt-4">
        <thead>
          <tr>
            <th>Pièce</th>
            <th class="text-right">Qté</th>
            <th class="text-right">P.U. {withVat ? 'HT' : ''}</th>
            {#if withVat}<th class="text-right">TVA</th>{/if}
            <th class="text-right">Total {withVat ? 'HT' : ''}</th>
            {#if withVat}<th class="text-right">Total TTC</th>{/if}
            <th class="text-right">Retourné</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each sale.items as item (item.partId)}
            <tr>
              <td><span class="font-mono text-xs text-slate-500">{item.reference}</span> {item.name}</td>
              <td class="text-right">{item.quantity}</td>
              <td class="text-right whitespace-nowrap">{money(item.unitPriceHt)}</td>
              {#if withVat}<td class="text-right whitespace-nowrap">{formatPercent(item.vatRatePercent)}</td>{/if}
              <td class="text-right whitespace-nowrap">{money(item.totalHt)}</td>
              {#if withVat}<td class="text-right whitespace-nowrap">{money(item.totalTtc)}</td>{/if}
              <td class="text-right">{item.returnedQuantity || ''}</td>
              <td class="text-right">
                {#if sale.status === 'valid' && can($session, 'sales.return') && item.returnedQuantity < item.quantity}
                  <button class="btn" type="button" onclick={() => openReturn(item)}>Retour</button>
                {/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>

      <dl class="mt-4 ml-auto w-72 space-y-1 text-sm">
        {#if sale.discountPercent > 0}
          <div class="flex justify-between"><dt>Remise appliquée</dt><dd>{formatPercent(sale.discountPercent)}</dd></div>
        {/if}
        {#if withVat}
          <div class="flex justify-between"><dt>Total HT</dt><dd>{formatMoney(sale.totalHt, $settings)}</dd></div>
          {#each sale.vatByRate as vat (vat.ratePercent)}
            <div class="flex justify-between text-slate-600">
              <dt>TVA {formatPercent(vat.ratePercent)} sur {money(vat.baseHt)}</dt>
              <dd>{formatMoney(vat.vat, $settings)}</dd>
            </div>
          {/each}
        {/if}
        <div class="flex justify-between border-t border-slate-200 pt-2 text-lg font-bold">
          <dt>{withVat ? 'Total TTC' : 'Total'}</dt>
          <dd>{formatMoney(sale.totalTtc, $settings)}</dd>
        </div>
      </dl>

      {#if sale.returns.length > 0}
        <h2 class="mt-6 font-semibold">Retours</h2>
        <ul class="mt-2 space-y-1 text-sm text-slate-700">
          {#each sale.returns as entry (entry.id)}
            <li>
              {formatDate(entry.date)} : {entry.quantity} × {entry.reference} ({entry.name}), par {entry.username}
              {#if entry.reason} — {entry.reason}{/if}
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/if}
</div>

<!-- Documents imprimés : seuls visibles à l'impression. -->
{#if sale && store && printing === 'invoice'}
  <div class="hidden text-sm text-black print:block">
    <div class="flex justify-between">
      <div>
        {#if store.logo}<img src={store.logo} alt="" class="mb-2 max-h-20" />{/if}
        <div class="text-xl font-bold">{store.name || 'MotoStock'}</div>
        <div class="whitespace-pre-line">{store.address}</div>
        {#if store.phone}<div>Tél. : {store.phone}</div>{/if}
      </div>
      <div class="text-right">
        <div class="text-2xl font-bold">FACTURE</div>
        <div>N° {sale.invoiceNumber}</div>
        <div>Date : {formatDate(sale.date)}</div>
        <div>Vendeur : {sale.username}</div>
        {#if sale.status === 'cancelled'}<div class="mt-1 text-lg font-bold">FACTURE ANNULÉE</div>{/if}
      </div>
    </div>
    {#if sale.buyerLabel}<p class="mt-6">Nom sur la facture : <strong>{sale.buyerLabel}</strong></p>{/if}

    <table class="mt-6 w-full border-collapse">
      <thead>
        <tr class="border-b-2 border-black text-left">
          <th class="py-1">Référence</th>
          <th>Désignation</th>
          <th class="text-right">Qté</th>
          <th class="text-right">P.U. {withVat ? 'HT' : ''}</th>
          {#if withVat}<th class="text-right">TVA</th>{/if}
          <th class="text-right">Total {withVat ? 'HT' : ''}</th>
        </tr>
      </thead>
      <tbody>
        {#each sale.items as item (item.partId)}
          <tr class="border-b border-gray-300">
            <td class="py-1">{item.reference}</td>
            <td>{item.name}</td>
            <td class="text-right">{item.quantity}</td>
            <td class="text-right">{money(item.unitPriceHt)}</td>
            {#if withVat}<td class="text-right">{formatPercent(item.vatRatePercent)}</td>{/if}
            <td class="text-right">{money(item.totalHt)}</td>
          </tr>
        {/each}
      </tbody>
    </table>

    <table class="mt-4 ml-auto w-80">
      <tbody>
        {#if sale.discountPercent > 0}
          <tr><td>Remise appliquée</td><td class="text-right">{formatPercent(sale.discountPercent)}</td></tr>
        {/if}
        {#if withVat}
          <tr><td>Total HT</td><td class="text-right">{money(sale.totalHt)}</td></tr>
          {#each sale.vatByRate as vat (vat.ratePercent)}
            <tr>
              <td>TVA {formatPercent(vat.ratePercent)} sur {money(vat.baseHt)}</td>
              <td class="text-right">{money(vat.vat)}</td>
            </tr>
          {/each}
        {/if}
        <tr class="border-t-2 border-black text-base font-bold">
          <td class="pt-1">{withVat ? 'Total TTC' : 'Total'}</td>
          <td class="pt-1 text-right">{formatMoney(sale.totalTtc, $settings)}</td>
        </tr>
      </tbody>
    </table>
    <p class="mt-6">Mode de paiement : {sale.paymentLabel}</p>
    {#if !withVat}<p class="text-xs">TVA non applicable.</p>{/if}
  </div>
{/if}

{#if sale && store && printing === 'ticket'}
  <div class="hidden text-[11px] leading-tight text-black print:block">
    <div class="text-center">
      <div class="text-sm font-bold">{store.name || 'MotoStock'}</div>
      <div class="whitespace-pre-line">{store.address}</div>
      {#if store.phone}<div>Tél. : {store.phone}</div>{/if}
    </div>
    <div class="mt-2 border-t border-dashed border-black pt-1">
      <div>Ticket n° {sale.invoiceNumber}</div>
      <div>{formatDate(sale.date)} · {sale.username}</div>
      {#if sale.buyerLabel}<div>Nom : {sale.buyerLabel}</div>{/if}
      {#if sale.status === 'cancelled'}<div class="font-bold">VENTE ANNULÉE</div>{/if}
    </div>
    <div class="mt-1 border-t border-dashed border-black pt-1">
      {#each sale.items as item (item.partId)}
        <div>{item.name}</div>
        <div class="flex justify-between">
          <span>{item.quantity} × {item.reference}</span>
          <span>{money(item.totalTtc)}</span>
        </div>
      {/each}
    </div>
    <div class="mt-1 border-t border-dashed border-black pt-1">
      {#if sale.discountPercent > 0}
        <div class="flex justify-between"><span>Remise</span><span>{formatPercent(sale.discountPercent)}</span></div>
      {/if}
      {#if withVat}
        <div class="flex justify-between"><span>Total HT</span><span>{money(sale.totalHt)}</span></div>
        {#each sale.vatByRate as vat (vat.ratePercent)}
          <div class="flex justify-between">
            <span>TVA {formatPercent(vat.ratePercent)}</span><span>{money(vat.vat)}</span>
          </div>
        {/each}
      {/if}
      <div class="flex justify-between text-sm font-bold">
        <span>{withVat ? 'TOTAL TTC' : 'TOTAL'}</span><span>{formatMoney(sale.totalTtc, $settings)}</span>
      </div>
      <div>Paiement : {sale.paymentLabel}</div>
    </div>
    <div class="mt-2 text-center">Merci de votre visite</div>
  </div>
{/if}

{#if returning}
  {@const item = returning}
  <Modal title={`Retour de « ${item.reference} »`} onclose={() => (returning = null)}>
    <form onsubmit={submitReturn}>
      <p class="text-sm text-slate-600">
        {item.name} — {item.quantity} vendue(s), {item.returnedQuantity} déjà retournée(s). La pièce retournée
        est remise en stock.
      </p>
      <label class="label mt-4" for="r-qty">Quantité retournée</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="r-qty" class="input w-32" type="number" min="1" max={item.quantity - item.returnedQuantity} step="1" autofocus required bind:value={returnQuantity} />
      <label class="label mt-4" for="r-reason">Motif</label>
      <input id="r-reason" class="input" type="text" maxlength="200" bind:value={returnReason} />
      {#if dialogError}<p class="alert-error mt-4" role="alert">{dialogError}</p>{/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (returning = null)}>Annuler</button>
        <button class="btn btn-primary" type="submit">Enregistrer le retour</button>
      </div>
    </form>
  </Modal>
{/if}

{#if confirmCancel && sale}
  <Modal title="Annuler la vente" onclose={() => (confirmCancel = false)}>
    <p class="text-sm">
      Annuler la vente {sale.invoiceNumber} ? Les pièces non retournées reviennent en stock. La facture
      reste dans l'historique avec la mention « annulée » et garde son numéro. L'opération est tracée
      et ne peut pas être défaite.
    </p>
    <div class="mt-6 flex justify-end gap-2">
      <button class="btn" type="button" onclick={() => (confirmCancel = false)}>Ne pas annuler</button>
      <button class="btn btn-danger" type="button" onclick={doCancel}>Confirmer l'annulation</button>
    </div>
  </Modal>
{/if}
