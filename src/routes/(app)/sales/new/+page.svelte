<script lang="ts">
  import { goto } from '$app/navigation';
  import { errorMessage, formatPercent } from '#lib/api.ts';
  import type { Part } from '#lib/api/catalog.ts';
  import { PAYMENT_METHODS, createSale, previewSale, saveOpenInvoice, type SaleInput, type SalePreview } from '#lib/api/sales.ts';
  import PartPicker from '#lib/components/PartPicker.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { cart, clearCart } from '#lib/stores/cart.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  let preview = $state<SalePreview | null>(null);
  let error = $state('');
  let busy = $state(false);

  const canDiscount = $derived(can($session, 'sales.discount'));
  const canSeePurchase = $derived(can($session, 'prices.purchase.view'));
  const maxDiscount = $derived($session?.maxDiscountPercent ?? 0);

  function saleInput(): SaleInput {
    return {
      items: $cart.lines.map((line) => ({ partId: line.part.id, quantity: Math.trunc(Number(line.quantity)) || 0 })),
      discountPercent: canDiscount ? Number($cart.discountPercent) || 0 : 0,
      paymentMethod: $cart.paymentMethod,
      buyerLabel: $cart.buyerLabel.trim() || null
    };
  }

  // Les montants affichés sont toujours calculés côté Rust, avec les mêmes
  // règles que la vente enregistrée.
  let requestId = 0;
  async function refresh() {
    const id = ++requestId;
    if ($cart.lines.length === 0) {
      preview = null;
      error = '';
      return;
    }
    try {
      const result = await previewSale(saleInput());
      if (id !== requestId) return;
      preview = result;
      error = '';
    } catch (e) {
      if (id !== requestId) return;
      preview = null;
      error = errorMessage(e);
    }
  }

  $effect(() => {
    // Relance le calcul à chaque changement du panier.
    JSON.stringify($cart.lines.map((l) => [l.part.id, l.quantity]));
    void $cart.discountPercent;
    refresh();
  });

  function addPart(part: Part) {
    cart.update((current) => {
      const existing = current.lines.find((line) => line.part.id === part.id);
      if (existing) existing.quantity = Number(existing.quantity) + 1;
      else current.lines.push({ part, quantity: 1 });
      return current;
    });
  }

  function removeLine(index: number) {
    cart.update((current) => {
      current.lines.splice(index, 1);
      return current;
    });
  }

  function lineTotal(partId: number): number | null {
    return preview?.lines.find((line) => line.partId === partId)?.totalTtc ?? null;
  }

  async function validate() {
    if (busy || $cart.lines.length === 0) return;
    busy = true;
    error = '';
    try {
      const id = await createSale(saleInput());
      clearCart();
      await goto(`/sales/${id}?nouvelle=1`);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  /** Le client paiera plus tard : le panier devient une facture ouverte. */
  async function keepOpen() {
    if (busy || $cart.lines.length === 0) return;
    const input = saleInput();
    if (!input.buyerLabel) {
      error = 'Indiquez le nom du client dans « Nom sur la facture » pour garder la facture ouverte.';
      return;
    }
    busy = true;
    error = '';
    try {
      const id = await saveOpenInvoice(null, input.buyerLabel, input.items);
      clearCart();
      await goto(`/sales/open/${id}`);
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.key === 'F9' || (event.key === 'Enter' && event.ctrlKey)) {
      event.preventDefault();
      validate();
    }
  }
</script>

<svelte:window {onkeydown} />

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Nouvelle vente</h1>
  <a class="btn" href="/sales">Historique des ventes</a>
</div>

<div class="mt-6 grid grid-cols-1 gap-6 xl:grid-cols-3">
  <section class="xl:col-span-2">
    <PartPicker onpick={addPart} autofocus />
    <p class="mt-1 text-xs text-slate-500">
      Tapez puis Entrée pour ajouter la pièce (ou scannez son code-barres). F9 ou Ctrl+Entrée valide la vente.
    </p>

    <div class="card mt-4 overflow-x-auto">
      <table class="table">
        <thead>
          <tr>
            <th>Pièce</th>
            {#if canSeePurchase}<th class="text-right">Prix d'achat</th>{/if}
            <th class="text-right">Prix {$settings?.vatEnabled ? $settings.priceMode : ''}</th>
            <th class="w-28">Quantité</th>
            <th class="text-right">Stock</th>
            <th class="text-right">Total {$settings?.vatEnabled ? 'TTC' : ''}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each $cart.lines as line, index (line.part.id)}
            <tr>
              <td>
                <div class="font-mono text-xs text-slate-500">{line.part.reference}</div>
                <div class="font-medium">{line.part.name}</div>
              </td>
              {#if canSeePurchase}
                <td class="text-right whitespace-nowrap text-slate-500">
                  {line.part.purchasePrice === null ? '—' : formatMoney(line.part.purchasePrice, $settings)}
                </td>
              {/if}
              <td class="text-right whitespace-nowrap">{formatMoney(line.part.sellPrice, $settings)}</td>
              <td>
                <input class="input mt-0" type="number" min="1" max={line.part.quantity} step="1" bind:value={line.quantity} />
              </td>
              <td class="text-right {Number(line.quantity) > line.part.quantity ? 'font-semibold text-red-700' : ''}">
                {line.part.quantity}
              </td>
              <td class="text-right font-medium whitespace-nowrap">
                {lineTotal(line.part.id) === null ? '—' : formatMoney(lineTotal(line.part.id) ?? 0, $settings)}
              </td>
              <td class="text-right">
                <button class="btn" type="button" aria-label="Retirer la ligne" onclick={() => removeLine(index)}>✕</button>
              </td>
            </tr>
          {:else}
            <tr><td colspan="7" class="py-8 text-center text-slate-500">Le panier est vide.</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
  </section>

  <aside class="card h-fit p-6">
    {#if canDiscount}
      <label class="label" for="discount">Remise (%) — {formatPercent(maxDiscount)} au maximum</label>
      <input id="discount" class="input w-32" type="number" min="0" max={maxDiscount} step="0.01" bind:value={$cart.discountPercent} />
    {/if}

    <label class="label {canDiscount ? 'mt-4' : ''}" for="payment">Mode de paiement</label>
    <select id="payment" class="input" bind:value={$cart.paymentMethod}>
      {#each PAYMENT_METHODS as method (method.code)}
        <option value={method.code}>{method.label}</option>
      {/each}
    </select>

    <label class="label mt-4" for="buyer">Nom sur la facture (facultatif)</label>
    <input id="buyer" class="input" type="text" maxlength="120" bind:value={$cart.buyerLabel} />

    <dl class="mt-6 space-y-1 border-t border-slate-200 pt-4 text-sm">
      {#if preview}
        {#if preview.vatByRate.length > 0}
          <div class="flex justify-between"><dt>Total HT</dt><dd>{formatMoney(preview.totalHt, $settings)}</dd></div>
          {#each preview.vatByRate as vat (vat.ratePercent)}
            <div class="flex justify-between text-slate-600">
              <dt>TVA {formatPercent(vat.ratePercent)}</dt>
              <dd>{formatMoney(vat.vat, $settings)}</dd>
            </div>
          {/each}
        {/if}
        <div class="flex justify-between pt-2 text-2xl font-bold">
          <dt>{preview.vatByRate.length > 0 ? 'Total TTC' : 'Total'}</dt>
          <dd>{formatMoney(preview.totalTtc, $settings)}</dd>
        </div>
      {:else}
        <div class="flex justify-between pt-2 text-2xl font-bold text-slate-400"><dt>Total</dt><dd>—</dd></div>
      {/if}
    </dl>

    {#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

    <button class="btn btn-primary mt-6 w-full py-3 text-base" type="button" disabled={busy || !preview} onclick={validate}>
      Valider la vente (F9)
    </button>
    <button class="btn mt-2 w-full" type="button" disabled={busy || !preview} onclick={keepOpen}>
      Garder ouverte (payer plus tard)
    </button>
    {#if $cart.lines.length > 0}
      <button class="btn mt-2 w-full" type="button" onclick={clearCart}>Vider le panier</button>
    {/if}
  </aside>
</div>
