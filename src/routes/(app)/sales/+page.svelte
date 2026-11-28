<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, formatDate } from '#lib/api.ts';
  import { listSales, paymentLabel, type SaleSummary } from '#lib/api/sales.ts';
  import Pager from '#lib/components/Pager.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  let sales = $state<SaleSummary[]>([]);
  let total = $state(0);
  let page = $state(1);
  let search = $state('');
  let from = $state('');
  let to = $state('');
  let error = $state('');

  async function load() {
    try {
      const result = await listSales(search || null, from || null, to || null, page);
      sales = result.items;
      total = result.total;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  let timer: ReturnType<typeof setTimeout> | undefined;
  function filterSoon() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      page = 1;
      load();
    }, 200);
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Historique des ventes</h1>
  {#if can($session, 'sales.create')}
    <a class="btn btn-primary" href="/sales/new">Nouvelle vente</a>
  {/if}
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

<div class="mt-6 flex flex-wrap items-end gap-3">
  <div class="min-w-64 flex-1">
    <label class="label" for="search">Recherche</label>
    <input id="search" class="input" type="search" placeholder="N° de facture ou nom sur la facture" bind:value={search} oninput={filterSoon} />
  </div>
  <div>
    <label class="label" for="from">Du</label>
    <input id="from" class="input" type="date" bind:value={from} onchange={filterSoon} />
  </div>
  <div>
    <label class="label" for="to">Au</label>
    <input id="to" class="input" type="date" bind:value={to} onchange={filterSoon} />
  </div>
</div>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>N° de facture</th>
        <th>Date</th>
        <th>Nom sur la facture</th>
        <th>Paiement</th>
        <th>Vendeur</th>
        <th class="text-right">Total</th>
        <th>État</th>
        <th></th>
      </tr>
    </thead>
    <tbody>
      {#each sales as sale (sale.id)}
        <tr class={sale.status === 'cancelled' ? 'text-slate-400' : ''}>
          <td class="font-mono text-xs">{sale.invoiceNumber}</td>
          <td class="whitespace-nowrap">{formatDate(sale.date)}</td>
          <td>{sale.buyerLabel ?? ''}</td>
          <td>{paymentLabel(sale.paymentMethod)}</td>
          <td>{sale.username}</td>
          <td class="text-right font-medium whitespace-nowrap">{formatMoney(sale.totalTtc, $settings)}</td>
          <td>
            {#if sale.status === 'cancelled'}
              <span class="badge bg-red-100 text-red-800">Annulée</span>
            {:else}
              <span class="badge bg-green-100 text-green-800">Validée</span>
            {/if}
          </td>
          <td class="text-right"><a class="btn" href="/sales/{sale.id}">Ouvrir</a></td>
        </tr>
      {:else}
        <tr><td colspan="8" class="py-6 text-center text-slate-500">Aucune vente.</td></tr>
      {/each}
    </tbody>
  </table>
  <Pager {page} pageSize={50} {total} onchange={(p) => { page = p; load(); }} />
</div>
