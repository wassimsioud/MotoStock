<script lang="ts">
  // Facture ouverte : chaque changement est enregistré tout de suite.
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page as route } from '$app/state';
  import { errorMessage, formatDate, formatPercent } from '#lib/api.ts';
  import {
    PAYMENT_METHODS,
    cancelOpenInvoice,
    getOpenInvoice,
    payOpenInvoice,
    saveOpenInvoice,
    type OpenInvoice,
    type SaleInput
  } from '#lib/api/sales.ts';
  import Modal from '#lib/components/Modal.svelte';
  import PartPicker from '#lib/components/PartPicker.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { can, session } from '#lib/stores/session.ts';
  import { settings } from '#lib/stores/settings.ts';

  type Items = SaleInput['items'];

  const id = $derived(Number(route.params.id));
  let invoice = $state<OpenInvoice | null>(null);
  let error = $state('');
  let discount = $state<number | null>(0);
  let payment = $state('cash');
  let busy = $state(false);
  let confirmCancel = $state(false);

  const canDiscount = $derived(can($session, 'sales.discount'));
  const maxDiscount = $derived($session?.maxDiscountPercent ?? 0);
  const canCancel = $derived(can($session, 'sales.cancel') || invoice?.lines.length === 0);

  const currentDiscount = () => (canDiscount ? Number(discount) || 0 : 0);

  // Les opérations passent l'une après l'autre : des scans rapides ne se perdent pas.
  let queue: Promise<unknown> = Promise.resolve();
  function enqueue(action: () => Promise<void>): Promise<void> {
    const next = queue.then(async () => {
      try {
        error = '';
        await action();
      } catch (e) {
        error = errorMessage(e);
      }
    });
    queue = next;
    return next;
  }

  async function load() {
    invoice = await getOpenInvoice(id, currentDiscount());
  }

  onMount(() => {
    enqueue(load);
  });

  function change(edit: (items: Items) => Items): Promise<void> {
    return enqueue(async () => {
      if (!invoice) return;
      const items = edit(invoice.lines.map((l) => ({ partId: l.partId, quantity: l.quantity })));
      await saveOpenInvoice(id, invoice.buyerLabel, items);
      await load();
    });
  }

  function addPart(part: { id: number }) {
    change((items) =>
      items.some((i) => i.partId === part.id)
        ? items.map((i) => (i.partId === part.id ? { ...i, quantity: i.quantity + 1 } : i))
        : [...items, { partId: part.id, quantity: 1 }]
    );
  }

  async function setQuantity(partId: number, input: HTMLInputElement) {
    const quantity = Math.trunc(Number(input.value)) || 0;
    await change((items) => items.map((i) => (i.partId === partId ? { ...i, quantity } : i)));
    // En cas de refus, la case reprend la quantité enregistrée.
    const line = invoice?.lines.find((l) => l.partId === partId);
    if (line) input.value = String(line.quantity);
  }

  async function finish(action: () => Promise<string>) {
    if (busy) return;
    busy = true;
    await enqueue(async () => {
      await goto(await action());
    });
    confirmCancel = false;
    busy = false;
  }

  const pay = (print: boolean) =>
    finish(async () => {
      const saleId = await payOpenInvoice(id, currentDiscount(), payment);
      return `/sales/${saleId}?${print ? 'imprimer' : 'nouvelle'}=1`;
    });

  const cancel = () =>
    finish(async () => {
      await cancelOpenInvoice(id);
      return '/sales/open';
    });
</script>

<div class="flex items-center justify-between">
  <div>
    <h1 class="text-2xl font-bold">{invoice ? `Facture ouverte — ${invoice.buyerLabel}` : 'Facture ouverte'}</h1>
    {#if invoice}
      <p class="mt-1 text-sm text-slate-500">Ouverte le {formatDate(invoice.openedAt)} par {invoice.username}</p>
    {/if}
  </div>
  <a class="btn" href="/sales/open">Factures ouvertes</a>
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

{#if invoice}
  <div class="mt-6 grid grid-cols-1 gap-6 xl:grid-cols-3">
    <section class="xl:col-span-2">
      <PartPicker onpick={addPart} autofocus />
      <p class="mt-1 text-xs text-slate-500">
        Chaque pièce ajoutée sort du stock et la facture est enregistrée aussitôt : vous pouvez quitter cette page.
      </p>
      <div class="card mt-4 overflow-x-auto">
        <table class="table">
          <thead>
            <tr>
              <th>Pièce</th>
              <th class="text-right">Prix {$settings?.vatEnabled ? $settings.priceMode : ''}</th>
              <th class="w-28">Quantité</th>
              <th class="text-right">Total {$settings?.vatEnabled ? 'TTC' : ''}</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            {#each invoice.lines as line (line.partId)}
              <tr>
                <td>
                  <div class="font-mono text-xs text-slate-500">{line.reference}</div>
                  <div class="font-medium">{line.name}</div>
                </td>
                <td class="text-right whitespace-nowrap">{formatMoney(line.unitPrice, $settings)}</td>
                <td>
                  <input class="input mt-0" type="number" min="1" step="1" aria-label={`Quantité de ${line.name}`} value={line.quantity} onchange={(e) => setQuantity(line.partId, e.currentTarget)} />
                </td>
                <td class="text-right font-medium whitespace-nowrap">{formatMoney(line.totalTtc, $settings)}</td>
                <td class="text-right">
                  <button class="btn" type="button" aria-label="Retirer la ligne" onclick={() => change((items) => items.filter((i) => i.partId !== line.partId))}>✕</button>
                </td>
              </tr>
            {:else}
              <tr><td colspan="5" class="py-8 text-center text-slate-500">Aucune pièce pour l'instant.</td></tr>
            {/each}
          </tbody>
        </table>
      </div>
    </section>

    <aside class="card h-fit p-6">
      {#if canDiscount}
        <label class="label" for="discount">Remise (%) — {formatPercent(maxDiscount)} au maximum</label>
        <input id="discount" class="input w-32" type="number" min="0" max={maxDiscount} step="0.01" bind:value={discount} onchange={() => enqueue(load)} />
      {/if}
      <label class="label {canDiscount ? 'mt-4' : ''}" for="payment">Mode de paiement</label>
      <select id="payment" class="input" bind:value={payment}>
        {#each PAYMENT_METHODS as method (method.code)}
          <option value={method.code}>{method.label}</option>
        {/each}
      </select>

      <dl class="mt-6 space-y-1 border-t border-slate-200 pt-4 text-sm">
        {#if invoice.vatByRate.length > 0}
          <div class="flex justify-between"><dt>Total HT</dt><dd>{formatMoney(invoice.totalHt, $settings)}</dd></div>
          {#each invoice.vatByRate as vat (vat.ratePercent)}
            <div class="flex justify-between text-slate-600">
              <dt>TVA {formatPercent(vat.ratePercent)}</dt>
              <dd>{formatMoney(vat.vat, $settings)}</dd>
            </div>
          {/each}
        {/if}
        <div class="flex justify-between pt-2 text-2xl font-bold">
          <dt>{invoice.vatByRate.length > 0 ? 'Total TTC' : 'Total'}</dt>
          <dd>{formatMoney(invoice.totalTtc, $settings)}</dd>
        </div>
      </dl>

      <button class="btn btn-primary mt-6 w-full py-3 text-base" type="button" disabled={busy || invoice.lines.length === 0} onclick={() => pay(true)}>
        Encaisser et imprimer
      </button>
      <button class="btn mt-2 w-full" type="button" disabled={busy || invoice.lines.length === 0} onclick={() => pay(false)}>
        Encaisser sans imprimer
      </button>
      {#if canCancel}
        <button class="btn btn-ghost mt-2 w-full text-slate-500" type="button" disabled={busy} onclick={() => (confirmCancel = true)}>
          Annuler la facture ouverte
        </button>
      {/if}
    </aside>
  </div>
{/if}

{#if confirmCancel && invoice}
  <Modal title="Annuler la facture ouverte" onclose={() => (confirmCancel = false)}>
    <p class="text-sm">
      Annuler la facture ouverte de « {invoice.buyerLabel} » ? Toutes ses pièces reviennent en stock.
    </p>
    <div class="mt-6 flex justify-end gap-2">
      <button class="btn" type="button" onclick={() => (confirmCancel = false)}>Garder ouverte</button>
      <button class="btn btn-danger" type="button" disabled={busy} onclick={cancel}>Annuler la facture</button>
    </div>
  </Modal>
{/if}
