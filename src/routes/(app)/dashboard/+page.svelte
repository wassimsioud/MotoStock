<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '#lib/api.ts';
  import { getDashboard, type Dashboard } from '#lib/api/stock.ts';
  import { formatMoney } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  let board = $state<Dashboard | null>(null);
  let error = $state('');

  onMount(async () => {
    try {
      board = await getDashboard();
    } catch (e) {
      error = errorMessage(e);
    }
  });
</script>

<h1 class="text-2xl font-bold">Tableau de bord</h1>
<p class="mt-1 text-sm text-slate-600">
  Bonjour <strong>{$session?.username}</strong> — profil {$session?.profileName}.
</p>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

{#if board}
  <div class="mt-6 grid grid-cols-1 gap-4 md:grid-cols-2 xl:grid-cols-4">
    {#if board.todaySalesTtc !== null}
      <a class="card block p-5 hover:ring-blue-300" href="/sales">
        <div class="text-sm text-slate-500">Ventes du jour</div>
        <div class="mt-1 text-2xl font-bold">{formatMoney(board.todaySalesTtc, $settings)}</div>
        <div class="text-sm text-slate-600">{board.todaySaleCount} vente(s)</div>
      </a>
    {/if}
    {#if board.outOfStockCount !== null}
      <a class="card block p-5 hover:ring-blue-300" href="/parts?stock=out">
        <div class="text-sm text-slate-500">Pièces en rupture</div>
        <div class="mt-1 text-2xl font-bold {board.outOfStockCount > 0 ? 'text-red-700' : ''}">
          {board.outOfStockCount}
        </div>
        <div class="text-sm text-slate-600">sur {board.partCount} pièce(s) au catalogue</div>
      </a>
      <a class="card block p-5 hover:ring-blue-300" href="/parts?stock=low">
        <div class="text-sm text-slate-500">Stock faible (seuil atteint)</div>
        <div class="mt-1 text-2xl font-bold {(board.lowStockCount ?? 0) > 0 ? 'text-amber-700' : ''}">
          {board.lowStockCount}
        </div>
        <div class="text-sm text-slate-600">à réapprovisionner</div>
      </a>
    {/if}
    {#if board.stockValuePurchase !== null && board.stockValueSell !== null}
      <div class="card p-5">
        <div class="text-sm text-slate-500">Valeur du stock</div>
        <div class="mt-1 text-2xl font-bold">{formatMoney(board.stockValuePurchase, $settings)}</div>
        <div class="text-sm text-slate-600">
          au prix d'achat — {formatMoney(board.stockValueSell, $settings)} au prix de vente
        </div>
      </div>
    {/if}
  </div>

  <div class="mt-6 flex flex-wrap gap-2">
    {#if can($session, 'sales.create')}<a class="btn btn-primary" href="/sales/new">Nouvelle vente</a>{/if}
    {#if can($session, 'parts.view')}<a class="btn" href="/parts">Catalogue</a>{/if}
    {#if can($session, 'purchases.manage')}<a class="btn" href="/purchases">Achats</a>{/if}
  </div>
{/if}
