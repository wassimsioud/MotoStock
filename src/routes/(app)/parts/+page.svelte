<script lang="ts">
  import { onMount } from 'svelte';
  import { page as route } from '$app/state';
  import { open as openFileDialog } from '@tauri-apps/plugin-dialog';
  import { errorMessage, formatPercent } from '#lib/api.ts';
  import {
    createPart,
    getPart,
    importParts,
    nextPartReference,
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
  import { listSuppliers } from '#lib/api/purchases.ts';
  import CatalogSelect from '#lib/components/CatalogSelect.svelte';
  import LabelPrinter from '#lib/components/LabelPrinter.svelte';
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
  let stockFilter = $state<StockState | null>(null);
  let includeInactive = $state(false);
  let categories = $state<CatalogEntry[]>([]);
  let brands = $state<CatalogEntry[]>([]);
  let motoBrands = $state<CatalogEntry[]>([]);
  let vatOptions = $state<VatOption[]>([]);
  let supplierNames = $state<string[]>([]);
  let error = $state('');
  let notice = $state('');

  const canEdit = $derived(can($session, 'parts.edit'));
  const canManageSuppliers = $derived(can($session, 'suppliers.manage'));
  const canSeeSuppliers = $derived(canManageSuppliers || can($session, 'purchases.manage'));
  const canDelete = $derived(can($session, 'parts.delete'));
  const canSeePurchase = $derived(can($session, 'prices.purchase.view'));
  const canEditSell = $derived(can($session, 'prices.sell.edit'));
  const decimals = $derived($settings?.currencyDecimals ?? 2);

  async function load() {
    try {
      const result = await listParts({
        search,
        categoryId,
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
      [categories, brands, motoBrands, vatOptions] = await Promise.all([
        listCatalogEntries('category'),
        listCatalogEntries('brand'),
        listCatalogEntries('moto_brand'),
        listVatOptions()
      ]);
      if (canSeeSuppliers) {
        supplierNames = [...new Set((await listSuppliers()).map((s) => s.name))];
      }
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

  function pickCategory(id: number | null) {
    categoryId = id;
    filterNow();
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
    motoBrand: '',
    supplier: '',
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
        motoBrand: '',
        supplier: '',
        compatibleModels: '',
        purchasePrice: '',
        sellPrice: '',
        vatRateId: null,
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
        motoBrand: part.motoBrandName ?? '',
        supplier: part.supplierName ?? '',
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

  /** Taux de TVA unique du magasin (réglé dans Paramètres > TVA et devise). */
  const vatRate = $derived(vatOptions.find((v) => v.isDefault) ?? null);

  /** Aperçu de la référence générée pour une nouvelle pièce. */
  let referencePreview = $state('');
  $effect(() => {
    if (editing !== 'new') return;
    const { category, brand, motoBrand } = form;
    const timer = setTimeout(async () => {
      try {
        referencePreview = await nextPartReference(category.trim() || null, brand.trim() || null, motoBrand.trim() || null);
      } catch {
        referencePreview = '';
      }
    }, 150);
    return () => clearTimeout(timer);
  });

  /** Autre valeur (HT ou TTC) du prix de vente saisi. */
  const otherPrice = $derived.by(() => {
    if (!$settings || !$settings.vatEnabled) return '';
    const amount = parseAmount(form.sellPrice, decimals);
    const rate = editing && editing !== 'new' ? { ratePercent: editing.vatRatePercent } : vatRate;
    if (amount === null || !rate) return '';
    const split = splitAmount(amount, rate.ratePercent, $settings);
    return $settings.priceMode === 'HT'
      ? `soit ${formatMoney(split.ttc, $settings)} TTC`
      : `soit ${formatMoney(split.ht, $settings)} HT`;
  });

  /** Prix d'achat TTC, montré en repère dans le prix de vente d'une nouvelle pièce. */
  const purchaseTtc = $derived.by(() => {
    if (editing !== 'new' || !$settings) return '';
    const amount = parseAmount(form.purchasePrice, decimals);
    if (!amount || ($settings.vatEnabled && !vatRate)) return '';
    // Le prix d'achat est toujours saisi HT.
    const { ttc } = splitAmount(amount, vatRate?.ratePercent ?? 0, { ...$settings, priceMode: 'HT' });
    return `${formatMoney(ttc, $settings)}${$settings.vatEnabled ? ' TTC' : ''}`;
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
        reference: editing === 'new' ? '' : form.reference,
        name: form.name,
        brand: form.brand.trim() || null,
        category: form.category.trim() || null,
        motoBrand: form.motoBrand.trim() || null,
        supplier: canSeeSuppliers ? form.supplier.trim() : null,
        compatibleModels: form.compatibleModels.trim() || null,
        purchasePrice: canSeePurchase ? optionalAmount(form.purchasePrice, "Prix d'achat") : null,
        sellPrice: canEditSell ? optionalAmount(form.sellPrice, 'Prix de vente') : null,
        vatRateId: null,
        quantity: editing === 'new' ? Math.trunc(Number(form.quantity) || 0) : null,
        minStock: Math.trunc(Number(form.minStock) || 0),
        location: form.location.trim() || null,
        barcode: form.barcode.trim() || null
      };
      if (editing === 'new') {
        const id = await createPart(input);
        const created = await getPart(id);
        notice = `La pièce « ${created.name} » a été ajoutée avec la référence ${created.reference}.`;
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

  // --- Étiquettes de prix -----------------------------------------------------

  /** Pièces cochées ; la sélection est gardée d'une page ou d'une recherche à l'autre. */
  let selected = $state<number[]>([]);
  let labelParts = $state<Part[] | null>(null);
  const pageSelected = $derived(parts.length > 0 && parts.every((p) => selected.includes(p.id)));

  function togglePage() {
    const ids = parts.map((p) => p.id);
    selected = pageSelected
      ? selected.filter((id) => !ids.includes(id))
      : [...new Set([...selected, ...ids])];
  }

  async function openLabels() {
    try {
      // Relues au moment d'imprimer, pour avoir les prix à jour.
      labelParts = await Promise.all(selected.map((id) => getPart(id)));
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

<div class="print:hidden">
<div class="flex items-end justify-between gap-4">
  <div>
    <h1 class="text-2xl font-semibold">Pièces</h1>
    <p class="mt-1 text-sm text-slate-500">{total} pièce(s){categoryId !== null ? ` dans « ${categories.find((c) => c.id === categoryId)?.name ?? ''} »` : ''}</p>
  </div>
  <div class="flex gap-2">
    {#if selected.length > 0}
      <button class="btn btn-ghost" type="button" onclick={() => (selected = [])}>Tout décocher</button>
    {/if}
    <button
      class="btn"
      type="button"
      disabled={selected.length === 0}
      title={selected.length === 0 ? 'Cochez d\'abord des pièces dans la liste' : ''}
      onclick={openLabels}
    >
      Imprimer les étiquettes{selected.length > 0 ? ` (${selected.length})` : ''}
    </button>
    {#if canEdit}
      <button class="btn" type="button" onclick={chooseImportFile} disabled={importBusy}>Importer</button>
      <button class="btn btn-primary" type="button" onclick={() => openForm('new')}>＋ Nouvelle pièce</button>
    {/if}
  </div>
</div>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="alert-success mt-4">{notice}</p>
{/if}

<div class="relative mt-6">
  <svg class="pointer-events-none absolute top-1/2 left-4 size-5 -translate-y-1/2 text-slate-400" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
    <circle cx="11" cy="11" r="7" /><path d="m20 20-3.5-3.5" />
  </svg>
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="w-full rounded-2xl border border-slate-200 bg-white py-3.5 pr-4 pl-12 text-base shadow-sm transition placeholder:text-slate-400 focus:border-indigo-400 focus:ring-4 focus:ring-indigo-100 focus:outline-none"
    type="search"
    aria-label="Rechercher une pièce"
    placeholder="Rechercher par référence, nom de pièce ou catégorie…"
    autofocus
    bind:value={search}
    oninput={searchSoon}
  />
</div>

<div class="mt-4 flex flex-wrap items-center gap-2">
  <button
    class="rounded-full px-3.5 py-1.5 text-sm font-medium transition {categoryId === null ? 'bg-indigo-600 text-white' : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-100'}"
    type="button"
    onclick={() => pickCategory(null)}
  >
    Toutes
  </button>
  {#each categories as category (category.id)}
    <button
      class="rounded-full px-3.5 py-1.5 text-sm font-medium transition {categoryId === category.id ? 'bg-indigo-600 text-white' : 'bg-white text-slate-600 ring-1 ring-slate-200 hover:bg-slate-100'}"
      type="button"
      onclick={() => pickCategory(category.id)}
    >
      {category.name}
    </button>
  {/each}
  <div class="ml-auto flex items-center gap-3">
    <select class="input mt-0 w-36 py-1.5" aria-label="État du stock" bind:value={stockFilter} onchange={filterNow}>
      <option value={null}>Tout le stock</option>
      <option value="normal">Stock normal</option>
      <option value="low">Stock faible</option>
      <option value="out">En rupture</option>
    </select>
    <label class="flex items-center gap-2 text-sm text-slate-600">
      <input type="checkbox" bind:checked={includeInactive} onchange={filterNow} /> Désactivées
    </label>
  </div>
</div>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th class="w-8">
          <input type="checkbox" aria-label="Cocher toutes les pièces de la page" checked={pageSelected} onchange={togglePage} />
        </th>
        <th>Référence</th>
        <th>Pièce</th>
        <th>Catégorie</th>
        {#if canSeePurchase}<th class="text-right">Prix d'achat</th>{/if}
        <th class="text-right">Prix de vente {$settings?.vatEnabled ? $settings.priceMode : ''}</th>
        <th class="text-right">Stock</th>
        {#if canEdit || canDelete}<th></th>{/if}
      </tr>
    </thead>
    <tbody>
      {#each parts as part (part.id)}
        <tr class={part.active ? '' : 'text-slate-400'}>
          <td><input type="checkbox" aria-label={`Cocher ${part.name}`} value={part.id} bind:group={selected} /></td>
          <td>
            <span class="rounded-md bg-slate-100 px-2 py-1 font-mono text-xs font-medium text-slate-700">{part.reference}</span>
          </td>
          <td>
            <div class="font-medium text-slate-900">{part.name}</div>
            <div class="text-xs text-slate-500">
              {[part.brandName, part.motoBrandName, part.compatibleModels, part.location ? `Emplacement ${part.location}` : null, part.supplierName ? `Fournisseur : ${part.supplierName}` : null]
                .filter(Boolean)
                .join(' · ')}
            </div>
          </td>
          <td>{part.categoryName ?? ''}</td>
          {#if canSeePurchase}
            <td class="text-right font-medium whitespace-nowrap text-slate-700">{formatMoney(part.purchasePrice ?? 0, $settings)}</td>
          {/if}
          <td class="text-right font-medium whitespace-nowrap">{formatMoney(part.sellPrice, $settings)}</td>
          <td class="text-right whitespace-nowrap">
            {#if part.active}
              <span class="mr-2 font-semibold">{part.quantity}</span><StockBadge quantity={part.quantity} minStock={part.minStock} />
            {:else}
              <span class="badge bg-slate-200 text-slate-700">Désactivée</span>
            {/if}
          </td>
          {#if canEdit || canDelete}
            <td class="text-right whitespace-nowrap">
              {#if canEdit}
                <button class="btn btn-ghost" type="button" onclick={() => openForm(part)}>Modifier</button>
              {/if}
              {#if canDelete}
                <button class="btn btn-ghost text-slate-500" type="button" onclick={() => toggleActive(part)}>
                  {part.active ? 'Désactiver' : 'Réactiver'}
                </button>
              {/if}
            </td>
          {/if}
        </tr>
      {:else}
        <tr><td colspan="8" class="py-10 text-center text-slate-500">Aucune pièce trouvée.</td></tr>
      {/each}
    </tbody>
  </table>
  <Pager {page} pageSize={PAGE_SIZE} {total} onchange={(p) => { page = p; load(); }} />
</div>

{#if editing}
  <Modal title={editing === 'new' ? 'Nouvelle pièce' : `Modifier « ${editing.reference} »`} onclose={() => (editing = null)}>
    <form onsubmit={save}>
      {#if editing === 'new'}
        <p class="text-sm text-slate-500">Choisissez la catégorie, la marque et la marque de moto : la référence est créée automatiquement.</p>
      {/if}
      <div class="mt-4 grid grid-cols-3 gap-3">
        <div>
          <CatalogSelect id="p-category" label="Catégorie" newLabel="Nouvelle catégorie" options={categories.map((c) => c.name)} required={editing === 'new'} bind:value={form.category} />
        </div>
        <div>
          <CatalogSelect id="p-brand" label="Marque" newLabel="Nouvelle marque" options={brands.map((b) => b.name)} required={editing === 'new'} bind:value={form.brand} />
        </div>
        <div>
          <CatalogSelect id="p-moto" label="Marque de moto" newLabel="Nouvelle marque de moto" options={motoBrands.map((m) => m.name)} required={editing === 'new'} bind:value={form.motoBrand} />
        </div>
      </div>

      {#if editing === 'new'}
        <div class="mt-4 flex items-center justify-between rounded-xl bg-indigo-50 px-4 py-3">
          <span class="text-sm text-indigo-900">Référence</span>
          <span class="font-mono text-lg font-semibold tracking-wider text-indigo-700">{referencePreview || '—'}</span>
        </div>
      {/if}

      <div class="mt-4 grid grid-cols-2 gap-4">
        <div class="col-span-2">
          <label class="label" for="p-name">Nom de la pièce</label>
          <input id="p-name" class="input" type="text" maxlength="200" required bind:value={form.name} />
        </div>
        {#if editing !== 'new'}
          <div>
            <label class="label" for="p-ref">Référence</label>
            <input id="p-ref" class="input font-mono" type="text" maxlength="60" required bind:value={form.reference} />
          </div>
        {/if}
        <div class={editing === 'new' ? 'col-span-2' : ''}>
          <label class="label" for="p-models">Modèles compatibles (facultatif)</label>
          <input id="p-models" class="input" type="text" placeholder="YBR 125, CG 125" bind:value={form.compatibleModels} />
        </div>
        {#if canSeeSuppliers}
          <div class="col-span-2">
            <CatalogSelect
              id="p-supplier"
              label="Fournisseur (facultatif)"
              emptyLabel="Aucun fournisseur"
              newLabel={canManageSuppliers ? 'Nouveau fournisseur' : undefined}
              options={form.supplier && editing !== 'new' && editing.supplierName === form.supplier && !supplierNames.includes(form.supplier) ? [form.supplier, ...supplierNames] : supplierNames}
              bind:value={form.supplier}
            />
          </div>
        {/if}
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
          <input id="p-sell" class="input" type="text" inputmode="decimal" disabled={!canEditSell} placeholder={purchaseTtc} bind:value={form.sellPrice} />
          <p class="mt-1 text-xs text-slate-500">
            {#if !canEditSell}
              Votre profil ne peut pas modifier les prix de vente.
            {:else if $settings?.vatEnabled}
              TVA {formatPercent(editing !== 'new' ? editing.vatRatePercent : (vatRate?.ratePercent ?? 0))} {otherPrice ? `· ${otherPrice}` : ''}
            {/if}
          </p>
          {#if $settings?.vatEnabled && !vatRate}
            <p class="mt-1 text-xs text-red-700">Fixez d'abord le taux de TVA dans Paramètres &gt; TVA et devise.</p>
          {/if}
        </div>
        <div>
          <label class="label" for="p-qty">{editing === 'new' ? 'Stock initial' : 'Quantité en stock'}</label>
          <input id="p-qty" class="input" type="number" min="0" step="1" disabled={editing !== 'new'} bind:value={form.quantity} />
          {#if editing !== 'new'}
            <p class="mt-1 text-xs text-slate-500">Se modifie par un achat, une vente ou un ajustement.</p>
          {/if}
        </div>
        <div>
          <label class="label" for="p-min">Seuil minimum</label>
          <input id="p-min" class="input" type="number" min="0" step="1" bind:value={form.minStock} />
        </div>
        <div>
          <label class="label" for="p-location">Emplacement</label>
          <input id="p-location" class="input" type="text" placeholder="Étagère, rayon" bind:value={form.location} />
        </div>
        <div>
          <label class="label" for="p-barcode">Code-barres</label>
          <input id="p-barcode" class="input" type="text" bind:value={form.barcode} />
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
</div>

{#if labelParts}
  <LabelPrinter parts={labelParts} onclose={() => (labelParts = null)} />
{/if}
