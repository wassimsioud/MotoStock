<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage, formatDate } from '#lib/api.ts';
  import {
    isoDay,
    reportDormantParts,
    reportRestockList,
    reportSalesByPart,
    reportSalesByPeriod,
    type DormantRow,
    type Grouping,
    type PartSalesRow,
    type RestockRow,
    type SalesReport
  } from '#lib/api/reports.ts';
  import ExportButtons from '#lib/components/ExportButtons.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  type Tab = 'sales' | 'parts' | 'dormant' | 'restock';
  const canSales = $derived(can($session, 'reports.view'));
  const tabs = $derived(
    (
      [
        { id: 'sales', label: 'Ventes par période', show: canSales },
        { id: 'parts', label: 'Pièces vendues et marges', show: canSales },
        { id: 'dormant', label: 'Pièces dormantes', show: canSales },
        { id: 'restock', label: 'Réapprovisionnement', show: true }
      ] as { id: Tab; label: string; show: boolean }[]
    ).filter((t) => t.show)
  );

  let tab = $state<Tab>('restock');
  let error = $state('');

  // Période commune aux deux rapports de ventes.
  const today = new Date();
  let from = $state(isoDay(new Date(today.getFullYear(), today.getMonth(), 1)));
  let to = $state(isoDay(today));
  let group = $state<Grouping>('day');
  let dormantDays = $state(90);

  let sales = $state<SalesReport | null>(null);
  let parts = $state<PartSalesRow[]>([]);
  let dormant = $state<DormantRow[]>([]);
  let restock = $state<RestockRow[]>([]);

  const showMargin = $derived(can($session, 'reports.financial'));
  const periodLabel = $derived(`Du ${frenchDay(from)} au ${frenchDay(to)}`);

  function frenchDay(day: string): string {
    const [y, m, d] = day.split('-');
    return `${d}/${m}/${y}`;
  }

  function preset(kind: 'today' | 'week' | 'month' | 'year') {
    const now = new Date();
    let start = new Date(now);
    if (kind === 'week') start.setDate(now.getDate() - ((now.getDay() + 6) % 7));
    if (kind === 'month') start = new Date(now.getFullYear(), now.getMonth(), 1);
    if (kind === 'year') start = new Date(now.getFullYear(), 0, 1);
    from = isoDay(start);
    to = isoDay(now);
    group = kind === 'year' ? 'month' : 'day';
    load();
  }

  async function load() {
    error = '';
    try {
      if (tab === 'sales') sales = await reportSalesByPeriod(from, to, group);
      else if (tab === 'parts') parts = await reportSalesByPart(from, to);
      else if (tab === 'dormant') dormant = await reportDormantParts(Math.trunc(Number(dormantDays)) || 0);
      else restock = await reportRestockList();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  function open(next: Tab) {
    tab = next;
    load();
  }

  onMount(() => open(canSales ? 'sales' : 'restock'));

  const money = (amount: number) => formatMoney(amount, $settings);
</script>

<h1 class="text-2xl font-bold">Rapports</h1>

<div class="mt-6 flex flex-wrap gap-1 border-b border-slate-300">
  {#each tabs as entry (entry.id)}
    <button
      type="button"
      class="-mb-px rounded-t-md border px-4 py-2 text-sm {tab === entry.id
        ? 'border-slate-300 border-b-white bg-white font-semibold'
        : 'border-transparent text-slate-600 hover:text-slate-900'}"
      onclick={() => open(entry.id)}
    >
      {entry.label}
    </button>
  {/each}
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

{#if tab === 'sales' || tab === 'parts'}
  <div class="mt-4 flex flex-wrap items-end gap-3">
    <div>
      <label class="label" for="r-from">Du</label>
      <input id="r-from" class="input" type="date" bind:value={from} onchange={load} />
    </div>
    <div>
      <label class="label" for="r-to">Au</label>
      <input id="r-to" class="input" type="date" bind:value={to} onchange={load} />
    </div>
    {#if tab === 'sales'}
      <div>
        <label class="label" for="r-group">Regrouper par</label>
        <select id="r-group" class="input w-36" bind:value={group} onchange={load}>
          <option value="day">Jour</option>
          <option value="week">Semaine</option>
          <option value="month">Mois</option>
        </select>
      </div>
    {/if}
    <div class="flex gap-1 pb-0.5">
      <button class="btn" type="button" onclick={() => preset('today')}>Aujourd'hui</button>
      <button class="btn" type="button" onclick={() => preset('week')}>Cette semaine</button>
      <button class="btn" type="button" onclick={() => preset('month')}>Ce mois</button>
      <button class="btn" type="button" onclick={() => preset('year')}>Cette année</button>
    </div>
  </div>
{/if}

{#if tab === 'sales' && sales}
  {@const report = sales}
  <div class="mt-4">
    <ExportButtons
      title="Ventes par période"
      subtitle={periodLabel}
      headers={['Période', 'Ventes', 'Pièces', 'Total HT', 'TVA', 'Total TTC', ...(showMargin ? ['Marge HT'] : [])]}
      rows={() =>
        [...report.rows, report.totals].map((r) => [
          r.period,
          r.saleCount,
          r.quantity,
          { money: r.totalHt },
          { money: r.totalVat },
          { money: r.totalTtc },
          ...(showMargin ? [{ money: r.margin ?? 0 }] : [])
        ])}
    />
  </div>
  <div class="card mt-4 overflow-x-auto">
    <table class="table">
      <thead>
        <tr>
          <th>Période</th>
          <th class="text-right">Ventes</th>
          <th class="text-right">Pièces</th>
          <th class="text-right">Total HT</th>
          <th class="text-right">TVA</th>
          <th class="text-right">Total TTC</th>
          {#if showMargin}<th class="text-right">Marge HT</th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each report.rows as row (row.period)}
          <tr>
            <td>{row.period}</td>
            <td class="text-right">{row.saleCount}</td>
            <td class="text-right">{row.quantity}</td>
            <td class="text-right whitespace-nowrap">{money(row.totalHt)}</td>
            <td class="text-right whitespace-nowrap">{money(row.totalVat)}</td>
            <td class="text-right whitespace-nowrap">{money(row.totalTtc)}</td>
            {#if showMargin}<td class="text-right whitespace-nowrap">{money(row.margin ?? 0)}</td>{/if}
          </tr>
        {:else}
          <tr><td colspan="7" class="py-6 text-center text-slate-500">Aucune vente sur cette période.</td></tr>
        {/each}
      </tbody>
      {#if report.rows.length > 0}
        <tfoot>
          <tr class="bg-slate-50 font-semibold">
            <td class="px-4 py-2">Total</td>
            <td class="px-4 py-2 text-right">{report.totals.saleCount}</td>
            <td class="px-4 py-2 text-right">{report.totals.quantity}</td>
            <td class="px-4 py-2 text-right whitespace-nowrap">{money(report.totals.totalHt)}</td>
            <td class="px-4 py-2 text-right whitespace-nowrap">{money(report.totals.totalVat)}</td>
            <td class="px-4 py-2 text-right whitespace-nowrap">{money(report.totals.totalTtc)}</td>
            {#if showMargin}
              <td class="px-4 py-2 text-right whitespace-nowrap">{money(report.totals.margin ?? 0)}</td>
            {/if}
          </tr>
        </tfoot>
      {/if}
    </table>
  </div>
  <p class="mt-2 text-xs text-slate-500">
    Ventes annulées exclues, retours déduits. Les marges sont calculées hors TVA avec le prix d'achat au
    moment de la vente.
  </p>
{/if}

{#if tab === 'parts'}
  <div class="mt-4">
    <ExportButtons
      title="Pièces vendues"
      subtitle={periodLabel}
      headers={['Référence', 'Désignation', 'Quantité vendue', 'Total HT', ...(showMargin ? ['Marge HT'] : [])]}
      rows={() =>
        parts.map((p) => [
          p.reference,
          p.name,
          p.quantity,
          { money: p.totalHt },
          ...(showMargin ? [{ money: p.margin ?? 0 }] : [])
        ])}
    />
  </div>
  <div class="card mt-4 overflow-x-auto">
    <table class="table">
      <thead>
        <tr>
          <th>#</th>
          <th>Référence</th>
          <th>Désignation</th>
          <th class="text-right">Quantité vendue</th>
          <th class="text-right">Total HT</th>
          {#if showMargin}<th class="text-right">Marge HT</th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each parts as part, index (part.partId)}
          <tr>
            <td class="text-slate-500">{index + 1}</td>
            <td class="font-mono text-xs">{part.reference}</td>
            <td>{part.name}</td>
            <td class="text-right font-medium">{part.quantity}</td>
            <td class="text-right whitespace-nowrap">{money(part.totalHt)}</td>
            {#if showMargin}<td class="text-right whitespace-nowrap">{money(part.margin ?? 0)}</td>{/if}
          </tr>
        {:else}
          <tr><td colspan="6" class="py-6 text-center text-slate-500">Aucune vente sur cette période.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
  <p class="mt-2 text-xs text-slate-500">Classement de la pièce la plus vendue à la moins vendue.</p>
{/if}

{#if tab === 'dormant'}
  <div class="mt-4 flex flex-wrap items-end gap-3">
    <div>
      <label class="label" for="r-days">Sans vente depuis (jours)</label>
      <input id="r-days" class="input w-32" type="number" min="1" max="3650" step="1" bind:value={dormantDays} onchange={load} />
    </div>
    <ExportButtons
      title="Pièces dormantes"
      subtitle={`Sans vente depuis ${dormantDays} jours`}
      headers={['Référence', 'Désignation', 'Stock', 'Dernière vente', ...(showMargin ? ["Valeur au prix d'achat"] : [])]}
      rows={() =>
        dormant.map((d) => [
          d.reference,
          d.name,
          d.quantity,
          d.lastSale ? formatDate(d.lastSale) : 'Jamais vendue',
          ...(showMargin ? [{ money: d.stockValue ?? 0 }] : [])
        ])}
    />
  </div>
  <div class="card mt-4 overflow-x-auto">
    <table class="table">
      <thead>
        <tr>
          <th>Référence</th>
          <th>Désignation</th>
          <th class="text-right">Stock</th>
          <th>Dernière vente</th>
          {#if showMargin}<th class="text-right">Valeur au prix d'achat</th>{/if}
        </tr>
      </thead>
      <tbody>
        {#each dormant as row (row.partId)}
          <tr>
            <td class="font-mono text-xs">{row.reference}</td>
            <td>{row.name}</td>
            <td class="text-right">{row.quantity}</td>
            <td>{row.lastSale ? formatDate(row.lastSale) : 'Jamais vendue'}</td>
            {#if showMargin}<td class="text-right whitespace-nowrap">{money(row.stockValue ?? 0)}</td>{/if}
          </tr>
        {:else}
          <tr><td colspan="5" class="py-6 text-center text-slate-500">Aucune pièce dormante.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}

{#if tab === 'restock'}
  <div class="mt-4">
    <ExportButtons
      title="Liste de réapprovisionnement"
      subtitle={`Pièces au seuil minimum ou en dessous, le ${frenchDay(isoDay(new Date()))}`}
      headers={['Référence', 'Désignation', 'Marque', 'Emplacement', 'Stock', 'Seuil minimum', 'À commander au moins']}
      rows={() =>
        restock.map((r) => [r.reference, r.name, r.brandName, r.location, r.quantity, r.minStock, r.toOrder])}
    />
  </div>
  <div class="card mt-4 overflow-x-auto">
    <table class="table">
      <thead>
        <tr>
          <th>Référence</th>
          <th>Désignation</th>
          <th>Marque</th>
          <th>Emplacement</th>
          <th class="text-right">Stock</th>
          <th class="text-right">Seuil minimum</th>
          <th class="text-right">À commander au moins</th>
        </tr>
      </thead>
      <tbody>
        {#each restock as row (row.partId)}
          <tr>
            <td class="font-mono text-xs">{row.reference}</td>
            <td>{row.name}</td>
            <td>{row.brandName ?? ''}</td>
            <td>{row.location ?? ''}</td>
            <td class="text-right font-medium {row.quantity <= 0 ? 'text-red-700' : 'text-amber-700'}">{row.quantity}</td>
            <td class="text-right">{row.minStock}</td>
            <td class="text-right">{row.toOrder}</td>
          </tr>
        {:else}
          <tr><td colspan="7" class="py-6 text-center text-slate-500">Aucune pièce à réapprovisionner.</td></tr>
        {/each}
      </tbody>
    </table>
  </div>
{/if}
