<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { errorMessage, formatDate } from '#lib/api.ts';
  import { listOpenInvoices, saveOpenInvoice, type OpenInvoice } from '#lib/api/sales.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { settings } from '#lib/stores/settings.ts';

  let invoices = $state<OpenInvoice[]>([]);
  let error = $state('');
  let creating = $state(false);
  let name = $state('');
  let formError = $state('');
  let busy = $state(false);

  const total = $derived(invoices.reduce((sum, i) => sum + i.totalTtc, 0));
  const count = (invoice: OpenInvoice) => invoice.lines.reduce((sum, l) => sum + l.quantity, 0);

  onMount(async () => {
    try {
      invoices = await listOpenInvoices();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  function openForm() {
    name = '';
    formError = '';
    creating = true;
  }

  async function create(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    try {
      const id = await saveOpenInvoice(null, name, []);
      await goto(`/sales/open/${id}`);
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex items-end justify-between gap-4">
  <div>
    <h1 class="text-2xl font-semibold">Factures ouvertes</h1>
    <p class="mt-1 text-sm text-slate-500">
      {invoices.length} facture(s) en attente de paiement{invoices.length > 0 ? ` · ${formatMoney(total, $settings)} à encaisser` : ''}
    </p>
  </div>
  <button class="btn btn-primary" type="button" onclick={openForm}>＋ Ouvrir une facture</button>
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}

<div class="card mt-6 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>Client</th>
        <th>Ouverte le</th>
        <th>Par</th>
        <th class="text-right">Pièces</th>
        <th class="text-right">Total</th>
        <th></th>
      </tr>
    </thead>
    <tbody>
      {#each invoices as invoice (invoice.id)}
        <tr>
          <td class="font-medium text-slate-900">{invoice.buyerLabel}</td>
          <td class="whitespace-nowrap">{formatDate(invoice.openedAt)}</td>
          <td>{invoice.username}</td>
          <td class="text-right">{count(invoice)}</td>
          <td class="text-right font-medium whitespace-nowrap">{formatMoney(invoice.totalTtc, $settings)}</td>
          <td class="text-right"><a class="btn" href="/sales/open/{invoice.id}">Ouvrir</a></td>
        </tr>
      {:else}
        <tr><td colspan="6" class="py-10 text-center text-slate-500">Aucune facture ouverte.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

{#if creating}
  <Modal title="Ouvrir une facture" onclose={() => (creating = false)}>
    <form onsubmit={create}>
      <label class="label" for="o-name">Nom du client</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="o-name" class="input" type="text" maxlength="120" autofocus required bind:value={name} />
      {#if formError}<p class="alert-error mt-4" role="alert">{formError}</p>{/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (creating = false)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy}>Ouvrir</button>
      </div>
    </form>
  </Modal>
{/if}
