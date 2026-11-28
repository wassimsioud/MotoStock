<script lang="ts">
  import { onMount } from 'svelte';
  import { page as route } from '$app/state';
  import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
  import { errorMessage, formatPercent } from '#lib/api.ts';
  import {
    createPart,
    importParts,
    listCatalogEntries,
    listParts,
    listVatOptions,
    setPartActive,
    updatePart,
    type CatalogEntry,
    type ImportReport,
    type Part,
    type StockState,
    type VatOption
  } from '#lib/api/catalog.ts';
  import Modal from '#lib/components/Modal.svelte';
  import Pager from '#lib/components/Pager.svelte';
  import StockBadge from '#lib/components/StockBadge.svelte';
  import { amountToInput, formatMoney, parseAmount, splitAmount } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  const PAGE_SIZE = 50;

  let parts = $state<Part[]>([]);
  let total = $state(0);
  let page = $state(1);
  let search = $state('');
  let categoryId = $state<number | null>(null);
  let brandId = $state<number | null>(null);
  let stockFilter = $state<StockState | null>(null);
  let includeInactive = $state(false);
  let categories = $state<CatalogEntry[]>([]);
  let brands = $state<CatalogEntry[]>([]);
  let vatOptions = $state<VatOption[]>([]);
  let error = $state('');
  let notice = $state('');

  const canEdit = $derived(can($session, 'parts.edit'));
  const canDelete = $derived(can($session, 'parts.delete'));
  const canSeePurchase = $derived(can($session, 'prices.purchase.view'));
  const canEditSell = $derived(can($session, 'prices.sell.edit'));
  const decimals = $derived($settings?.currencyDecimals ?? 2);

  async function load() {
    try {
      const result = await listParts({
        search,
        categoryId,
        brandId,
        stockState: stockFilter,
        includeInactive,
        page,
        pageSize: PAGE_SIZE
      });
      parts = result.items;
      total = result.total;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  async function loadLists() {
    try {
      [categories, brands, vatOptions] = await Promise.all([
        listCatalogEntries('category'),
        listCatalogEntries('brand'),
        listVatOptions()
      ]);
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(async () => {
    const wanted = route.url.searchParams.get('stock');
    if (wanted === 'low' || wanted === 'out' || wanted === 'normal') stockFilter = wanted;
    await loadLists();
    await load();
  });

  // Recherche au fil de la frappe, avec un court délai.
  let timer: ReturnType<typeof setTimeout> | undefined;
  function searchSoon() {
    clearTimeout(timer);
    timer = setTimeout(() => {
      page = 1;
      load();
    }, 200);
  }

  function filterNow() {
    page = 1;
    load();
  }

  // --- Fiche -----------------------------------------------------------------

  let editing = $state<Part | 'new' | null>(null);
  let formError = $state('');
  let busy = $state(false);
  let form = $state({
    reference: '',
    name: '',
    brand: '',
    category: '',
    compatibleModels: '',
    purchasePrice: '',
    sellPrice: '',
    vatRateId: null as number | null,
    quantity: '0',
    minStock: '0',
    location: '',
    barcode: ''
  });

  function openForm(part: Part | 'new') {
    editing = part;
    formError = '';
    if (part === 'new') {
      form = {
        reference: '',
        name: '',
        brand: '',
        category: '',
        compatibleModels: '',
        purchasePrice: '',
        sellPrice: '',
        vatRateId: vatOptions.find((v) => v.isDefault)?.id ?? vatOptions[0]?.id ?? null,
        quantity: '0',
        minStock: '0',
        location: '',
        barcode: ''
      };
    } else {
      form = {
        reference: part.reference,
        name: part.name,
        brand: part.brandName ?? '',
        category: part.categoryName ?? '',
        compatibleModels: part.compatibleModels ?? '',
        purchasePrice: part.purchasePrice === null ? '' : amountToInput(part.purchasePrice, decimals),
        sellPrice: amountToInput(part.sellPrice, decimals),
        vatRateId: part.vatRateId,
        quantity: String(part.quantity),
        minStock: String(part.minStock),
        location: part.location ?? '',
        barcode: part.barcode ?? ''
      };
    }
  }

  /** Taux proposés : les taux actifs, plus le taux actuel de la pièce s'il a été désactivé. */
  const rateChoices = $derived.by(() => {
    const choices = [...vatOptions];
    if (editing && editing !== 'new' && !choices.some((v) => v.id === (editing as Part).vatRateId)) {
      const part = editing as Part;
      choices.push({ id: part.vatRateId, name: `${part.vatRateName} (désactivé)`, ratePercent: part.vatRatePercent, isDefault: false });
    }
    return choices;
  });

  /** Autre valeur (HT ou TTC) du prix de vente saisi. */
  const otherPrice = $derived.by(() => {
    if (!$settings || !$settings.vatEnabled) return '';
    const amount = parseAmount(form.sellPrice, decimals);
    const rate = rateChoices.find((v) => v.id === form.vatRateId);
    if (amount === null || !rate) return '';
    const split = splitAmount(amount, rate.ratePercent, $settings);
    return $settings.priceMode === 'HT'
      ? `soit ${formatMoney(split.ttc, $settings)} TTC`
      : `soit ${formatMoney(split.ht, $settings)} HT`;
  });

  function optionalAmount(text: string, label: string): number | null {
    if (text.trim() === '') return null;
    const amount = parseAmount(text, decimals);
    if (amount === null) throw new Error(`${label} invalide (${decimals} décimales au plus).`);
    return amount;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!editing) return;
    formError = '';
    busy = true;
    try {
      const input = {
        reference: form.reference,
        name: form.name,
        brand: form.brand.trim() || null,
        category: form.category.trim() || null,
        compatibleModels: form.compatibleModels.trim() || null,
        purchasePrice: canSeePurchase ? optionalAmount(form.purchasePrice, "Prix d'achat") : null,
        sellPrice: canEditSell ? optionalAmount(form.sellPrice, 'Prix de vente') : null,
        vatRateId: form.vatRateId,
        quantity: editing === 'new' ? Math.trunc(Number(form.quantity) || 0) : null,
        minStock: Math.trunc(Number(form.minStock) || 0),
        location: form.location.trim() || null,
        barcode: form.barcode.trim() || null
      };
      if (editing === 'new') {
        await createPart(input);
        notice = `La pièce « ${form.reference.trim()} » a été ajoutée.`;
      } else {
        await updatePart(editing.id, input);
        notice = `La pièce « ${form.reference.trim()} » a été modifiée.`;
      }
      editing = null;
      await loadLists();
      await load();
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function toggleActive(part: Part) {
    notice = '';
    try {
      await setPartActive(part.id, !part.active);
      notice = `La pièce « ${part.reference} » a été ${part.active ? 'désactivée' : 'réactivée'}.`;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }

  // --- Import ----------------------------------------------------------------

  let importPath = $state('');
  let importReport = $state<ImportReport | null>(null);
  let importBusy = $state(false);

  async function chooseImportFile() {
    notice = '';
    try {
      const chosen = await openFileDialog({
        title: 'Importer le catalogue',
        multiple: false,
        filters: [{ name: 'CSV ou Excel', extensions: ['csv', 'txt', 'xlsx', 'xls'] }]
      });
      if (typeof chosen !== 'string') return;
      importPath = chosen;
      importBusy = true;
      // D'abord une vérification, sans rien enregistrer.
      importReport = await importParts(chosen, true);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      importBusy = false;
    }
  }

  async function confirmImport() {
    importBusy = true;
    try {
      const report = await importParts(importPath, false);
      notice = `${report.imported} pièce(s) importée(s), ${report.skippedExisting} déjà présente(s), ${report.errorCount} ligne(s) en erreur.`;
      importReport = null;
      page = 1;
      await loadLists();
      await load();
    } catch (e) {
      error = errorMessage(e);
      importReport = null;
    } finally {
      importBusy = false;
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Catalogue des pièces</h1>
  {#if canEdit}
    <div class="flex gap-2">
      <button class="btn" type="button" onclick={chooseImportFile} disabled={importBusy}>
        Importer un fichier CSV ou Excel
      </button>
      <button class="btn btn-primary" type="button" onclick={() => openForm('new')}>Nouvelle pièce</button>
    </div>
  {/if}
</div>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="alert-success mt-4">{notice}</p>
{/if}

<div class="mt-6 flex flex-wrap items-end gap-3">
  <div class="min-w-64 flex-1">
    <label class="label" for="search">Recherche</label>
    <!-- svelte-ignore a11y_autofocus -->
    <input
      id="search"
      class="input"
      type="search"
      placeholder="Référence, désignation, marque, modèle ou code-barres"
      autofocus
      bind:value={search}
      oninput={searchSoon}
    />
  </div>
  <div>
    <label class="label" for="f-category">Catégorie</label>
    <select id="f-category" class="input w-44" bind:value={categoryId} onchange={filterNow}>
      <option value={null}>Toutes</option>
      {#each categories as category (category.id)}
        <option value={category.id}>{category.name}</option>
      {/each}
    </select>
  </div>
  <div>
    <label class="label" for="f-brand">Marque</label>
    <select id="f-brand" class="input w-44" bind:value={brandId} onchange={filterNow}>
      <option value={null}>Toutes</option>
      {#each brands as brand (brand.id)}
        <option value={brand.id}>{brand.name}</option>
      {/each}
    </select>
  </div>
  <div>
    <label class="label" for="f-stock">Stock</label>
    <select id="f-stock" class="input w-40" bind:value={stockFilter} onchange={filterNow}>
      <option value={null}>Tous</option>
      <option value="normal">Normal</option>
      <option value="low">Faible</option>
      <option value="out">Rupture</option>
    </select>
  </div>
  <label class="flex items-center gap-2 pb-2 text-sm">
    <input type="checkbox" bind:checked={includeInactive} onchange={filterNow} /> Pièces désactivées
  </label>
</div>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>Référence</th>
        <th>Désignation</th>
        <th>Marque</th>
        <th>Catégorie</th>
        {#if canSeePurchase}<th class="text-right">Prix d'achat</th>{/if}
        <th class="text-right">Prix de vente {$settings?.vatEnabled ? $settings.priceMode : ''}</th>
        <th class="text-right">Stock</th>
        <th>État</th>
        <th>Emplacement</th>
        {#if canEdit || canDelete}<th class="text-right">Actions</th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each parts as part (part.id)}
        <tr class={part.active ? '' : 'text-slate-400'}>
          <td class="font-mono text-xs">{part.reference}</td>
          <td>
            <div class="font-medium">{part.name}</div>
            {#if part.compatibleModels}
              <div class="text-xs text-slate-500">{part.compatibleModels}</div>
            {/if}
          </td>
          <td>{part.brandName ?? ''}</td>
          <td>{part.categoryName ?? ''}</td>
          {#if canSeePurchase}
            <td class="text-right whitespace-nowrap">{formatMoney(part.purchasePrice ?? 0, $settings)}</td>
          {/if}
          <td class="text-right whitespace-nowrap">{formatMoney(part.sellPrice, $settings)}</td>
          <td class="text-right">{part.quantity}</td>
          <td>
            {#if part.active}
              <StockBadge quantity={part.quantity} minStock={part.minStock} />
            {:else}
              <span class="badge bg-slate-200 text-slate-700">Désactivée</span>
            {/if}
          </td>
          <td>{part.location ?? ''}</td>
          {#if canEdit || canDelete}
            <td class="space-x-1 text-right whitespace-nowrap">
              {#if canEdit}
                <button class="btn" type="button" onclick={() => openForm(part)}>Modifier</button>
              {/if}
              {#if canDelete}
                <button class="btn" type="button" onclick={() => toggleActive(part)}>
                  {part.active ? 'Désactiver' : 'Réactiver'}
                </button>
              {/if}
            </td>
          {/if}
        </tr>
      {:else}
        <tr><td colspan="10" class="py-6 text-center text-slate-500">Aucune pièce trouvée.</td></tr>
      {/each}
    </tbody>
  </table>
  <Pager {page} pageSize={PAGE_SIZE} {total} onchange={(p) => { page = p; load(); }} />
</div>

{#if editing}
  <Modal title={editing === 'new' ? 'Nouvelle pièce' : `Modifier « ${editing.reference} »`} onclose={() => (editing = null)}>
    <form onsubmit={save}>
      <div class="grid grid-cols-2 gap-4">
        <div>
          <label class="label" for="p-ref">Référence</label>
          <!-- svelte-ignore a11y_autofocus -->
          <input id="p-ref" class="input" type="text" maxlength="60" autofocus required bind:value={form.reference} />
        </div>
        <div>
          <label class="label" for="p-barcode">Code-barres (facultatif)</label>
          <input id="p-barcode" class="input" type="text" bind:value={form.barcode} />
        </div>
        <div class="col-span-2">
          <label class="label" for="p-name">Désignation</label>
          <input id="p-name" class="input" type="text" maxlength="200" required bind:value={form.name} />
        </div>
        <div>
          <label class="label" for="p-brand">Marque</label>
          <input id="p-brand" class="input" type="text" list="brand-list" bind:value={form.brand} />
          <datalist id="brand-list">
            {#each brands as brand (brand.id)}<option value={brand.name}></option>{/each}
          </datalist>
        </div>
        <div>
          <label class="label" for="p-category">Catégorie</label>
          <input id="p-category" class="input" type="text" list="category-list" bind:value={form.category} />
          <datalist id="category-list">
            {#each categories as category (category.id)}<option value={category.name}></option>{/each}
          </datalist>
        </div>
        <div class="col-span-2">
          <label class="label" for="p-models">Modèles de moto compatibles</label>
          <input id="p-models" class="input" type="text" placeholder="Yamaha YBR 125, Honda CG 125" bind:value={form.compatibleModels} />
        </div>
        {#if canSeePurchase}
          <div>
            <label class="label" for="p-purchase">Prix d'achat HT ({$settings?.currencySymbol})</label>
            <input id="p-purchase" class="input" type="text" inputmode="decimal" bind:value={form.purchasePrice} />
          </div>
        {/if}
        <div>
          <label class="label" for="p-sell">
            Prix de vente {$settings?.vatEnabled ? $settings.priceMode : ''} ({$settings?.currencySymbol})
          </label>
          <input id="p-sell" class="input" type="text" inputmode="decimal" disabled={!canEditSell} bind:value={form.sellPrice} />
          <p class="mt-1 text-xs text-slate-500">
            {canEditSell ? otherPrice : 'Votre profil ne peut pas modifier les prix de vente.'}
          </p>
        </div>
        <div>
          <label class="label" for="p-vat">Taux de TVA</label>
          <select id="p-vat" class="input" required bind:value={form.vatRateId}>
            {#each rateChoices as rate (rate.id)}
              <option value={rate.id}>{rate.name} ({formatPercent(rate.ratePercent)})</option>
            {/each}
          </select>
          {#if rateChoices.length === 0}
            <p class="mt-1 text-xs text-red-700">Créez d'abord un taux dans Paramètres &gt; TVA et réglages.</p>
          {/if}
        </div>
        <div>
          <label class="label" for="p-qty">{editing === 'new' ? 'Stock initial' : 'Quantité en stock'}</label>
          <input id="p-qty" class="input" type="number" min="0" step="1" disabled={editing !== 'new'} bind:value={form.quantity} />
          {#if editing !== 'new'}
            <p class="mt-1 text-xs text-slate-500">Le stock se modifie par un achat, une vente ou un ajustement.</p>
          {/if}
        </div>
        <div>
          <label class="label" for="p-min">Seuil minimum</label>
          <input id="p-min" class="input" type="number" min="0" step="1" bind:value={form.minStock} />
        </div>
        <div>
          <label class="label" for="p-location">Emplacement (étagère, rayon)</label>
          <input id="p-location" class="input" type="text" bind:value={form.location} />
        </div>
      </div>

      {#if formError}
        <p class="alert-error mt-4" role="alert">{formError}</p>
      {/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (editing = null)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy}>Enregistrer</button>
      </div>
    </form>
  </Modal>
{/if}

{#if importReport}
  {@const report = importReport}
  <Modal title="Importer le catalogue" onclose={() => (importReport = null)}>
    <p class="text-sm break-all text-slate-600">{importPath}</p>
    <ul class="mt-4 space-y-1 text-sm">
      <li><strong>{report.totalRows}</strong> ligne(s) lue(s)</li>
      <li><strong>{report.imported}</strong> pièce(s) prête(s) à être importée(s)</li>
      <li><strong>{report.skippedExisting}</strong> référence(s) déjà au catalogue (ignorées)</li>
      <li><strong>{report.errorCount}</strong> ligne(s) en erreur (ignorées)</li>
    </ul>
    {#if report.ignoredColumns.length > 0}
      <p class="mt-3 text-sm text-amber-800">Colonnes non reconnues : {report.ignoredColumns.join(', ')}</p>
    {/if}
    {#if report.errors.length > 0}
      <div class="mt-3 max-h-48 overflow-y-auto rounded-md border border-slate-200 p-2 text-xs">
        {#each report.errors as problem (problem.line)}
          <div>Ligne {problem.line} : {problem.message}</div>
        {/each}
      </div>
    {/if}
    <div class="mt-6 flex justify-end gap-2">
      <button class="btn" type="button" onclick={() => (importReport = null)}>Annuler</button>
      <button class="btn btn-primary" type="button" disabled={importBusy || report.imported === 0} onclick={confirmImport}>
        Importer {report.imported} pièce(s)
      </button>
    </div>
  </Modal>
{/if}
