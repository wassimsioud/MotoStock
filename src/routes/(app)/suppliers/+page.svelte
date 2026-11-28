<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '#lib/api.ts';
  import {
    createSupplier,
    listSuppliers,
    setSupplierActive,
    updateSupplier,
    type Supplier
  } from '#lib/api/purchases.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { can, session } from '#lib/stores/session.ts';

  let suppliers = $state<Supplier[]>([]);
  let includeInactive = $state(false);
  let error = $state('');
  let notice = $state('');

  let editing = $state<Supplier | 'new' | null>(null);
  let formError = $state('');
  let busy = $state(false);
  let form = $state({ name: '', phone: '', address: '', email: '', notes: '' });

  const canManage = $derived(can($session, 'suppliers.manage'));

  async function load() {
    try {
      suppliers = await listSuppliers(includeInactive);
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  function openForm(supplier: Supplier | 'new') {
    editing = supplier;
    formError = '';
    form =
      supplier === 'new'
        ? { name: '', phone: '', address: '', email: '', notes: '' }
        : {
            name: supplier.name,
            phone: supplier.phone ?? '',
            address: supplier.address ?? '',
            email: supplier.email ?? '',
            notes: supplier.notes ?? ''
          };
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!editing) return;
    busy = true;
    formError = '';
    try {
      const input = {
        name: form.name,
        phone: form.phone.trim() || null,
        address: form.address.trim() || null,
        email: form.email.trim() || null,
        notes: form.notes.trim() || null
      };
      if (editing === 'new') await createSupplier(input);
      else await updateSupplier(editing.id, input);
      notice = `Le fournisseur « ${form.name.trim()} » a été enregistré.`;
      editing = null;
      await load();
    } catch (e) {
      formError = errorMessage(e);
    } finally {
      busy = false;
    }
  }

  async function toggleActive(supplier: Supplier) {
    try {
      await setSupplierActive(supplier.id, !supplier.active);
      notice = `Le fournisseur « ${supplier.name} » a été ${supplier.active ? 'désactivé' : 'réactivé'}.`;
      await load();
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<div class="flex items-center justify-between">
  <h1 class="text-2xl font-bold">Fournisseurs</h1>
  {#if canManage}
    <button class="btn btn-primary" type="button" onclick={() => openForm('new')}>Nouveau fournisseur</button>
  {/if}
</div>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
{#if notice}<p class="alert-success mt-4">{notice}</p>{/if}

<label class="mt-6 flex items-center gap-2 text-sm">
  <input type="checkbox" bind:checked={includeInactive} onchange={load} /> Afficher les fournisseurs désactivés
</label>

<div class="card mt-4 overflow-x-auto">
  <table class="table">
    <thead>
      <tr>
        <th>Nom</th>
        <th>Téléphone</th>
        <th>E-mail</th>
        <th>Adresse</th>
        <th>Notes</th>
        <th>Achats</th>
        <th class="text-right">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each suppliers as supplier (supplier.id)}
        <tr class={supplier.active ? '' : 'text-slate-400'}>
          <td class="font-medium">
            {supplier.name}
            {#if !supplier.active}<span class="badge ml-1 bg-slate-200 text-slate-700">Désactivé</span>{/if}
          </td>
          <td>{supplier.phone ?? ''}</td>
          <td>{supplier.email ?? ''}</td>
          <td>{supplier.address ?? ''}</td>
          <td class="max-w-56 truncate">{supplier.notes ?? ''}</td>
          <td>{supplier.purchaseCount}</td>
          <td class="space-x-1 text-right whitespace-nowrap">
            <a class="btn" href="/purchases?supplier={supplier.id}">Historique des achats</a>
            {#if canManage}
              <button class="btn" type="button" onclick={() => openForm(supplier)}>Modifier</button>
              <button class="btn" type="button" onclick={() => toggleActive(supplier)}>
                {supplier.active ? 'Désactiver' : 'Réactiver'}
              </button>
            {/if}
          </td>
        </tr>
      {:else}
        <tr><td colspan="7" class="py-6 text-center text-slate-500">Aucun fournisseur.</td></tr>
      {/each}
    </tbody>
  </table>
</div>

{#if editing}
  <Modal title={editing === 'new' ? 'Nouveau fournisseur' : `Modifier « ${editing.name} »`} onclose={() => (editing = null)}>
    <form onsubmit={save}>
      <label class="label" for="s-name">Nom</label>
      <!-- svelte-ignore a11y_autofocus -->
      <input id="s-name" class="input" type="text" maxlength="120" autofocus required bind:value={form.name} />
      <div class="mt-4 grid grid-cols-2 gap-4">
        <div>
          <label class="label" for="s-phone">Téléphone</label>
          <input id="s-phone" class="input" type="text" bind:value={form.phone} />
        </div>
        <div>
          <label class="label" for="s-email">E-mail</label>
          <input id="s-email" class="input" type="text" bind:value={form.email} />
        </div>
      </div>
      <label class="label mt-4" for="s-address">Adresse</label>
      <input id="s-address" class="input" type="text" bind:value={form.address} />
      <label class="label mt-4" for="s-notes">Notes</label>
      <textarea id="s-notes" class="input" rows="3" bind:value={form.notes}></textarea>

      {#if formError}<p class="alert-error mt-4" role="alert">{formError}</p>{/if}
      <div class="mt-6 flex justify-end gap-2">
        <button class="btn" type="button" onclick={() => (editing = null)}>Annuler</button>
        <button class="btn btn-primary" type="submit" disabled={busy}>Enregistrer</button>
      </div>
    </form>
  </Modal>
{/if}
