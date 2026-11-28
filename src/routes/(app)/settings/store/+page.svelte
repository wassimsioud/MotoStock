<script lang="ts">
  import { onMount } from 'svelte';
  import { errorMessage } from '#lib/api.ts';
  import { getStoreInfo, updateStoreInfo, type StoreInfo } from '#lib/api/sales.ts';

  const MAX_LOGO_BYTES = 280_000;

  let info = $state<StoreInfo | null>(null);
  let error = $state('');
  let notice = $state('');
  let busy = $state(false);

  onMount(async () => {
    try {
      info = await getStoreInfo();
    } catch (e) {
      error = errorMessage(e);
    }
  });

  const exampleNumber = $derived(
    info ? `${info.invoicePrefix}${'1'.padStart(Math.min(Math.max(Number(info.invoiceDigits) || 0, 1), 10), '0')}` : ''
  );

  function chooseLogo(event: Event) {
    const file = (event.currentTarget as HTMLInputElement).files?.[0];
    if (!file || !info) return;
    if (file.size > MAX_LOGO_BYTES) {
      error = 'Le logo est trop lourd (280 Ko au plus). Choisissez une image plus petite.';
      return;
    }
    const reader = new FileReader();
    reader.onload = () => {
      if (info && typeof reader.result === 'string') {
        info.logo = reader.result;
        error = '';
      }
    };
    reader.readAsDataURL(file);
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!info) return;
    busy = true;
    notice = '';
    try {
      info = await updateStoreInfo({ ...info, invoiceDigits: Math.trunc(Number(info.invoiceDigits)) });
      error = '';
      notice = 'Les informations du magasin ont été enregistrées.';
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1 class="text-2xl font-bold">Magasin et factures</h1>

{#if error}<p class="alert-error mt-4" role="alert">{error}</p>{/if}
{#if notice}<p class="alert-success mt-4">{notice}</p>{/if}

{#if info}
  <form class="card mt-6 max-w-3xl p-6" onsubmit={save}>
    <h2 class="text-lg font-semibold">Informations affichées sur les factures et les tickets</h2>

    <label class="label mt-4" for="s-name">Nom du magasin</label>
    <input id="s-name" class="input" type="text" maxlength="100" bind:value={info.name} />

    <label class="label mt-4" for="s-address">Adresse</label>
    <textarea id="s-address" class="input" rows="3" maxlength="300" bind:value={info.address}></textarea>

    <label class="label mt-4" for="s-phone">Téléphone</label>
    <input id="s-phone" class="input w-64" type="text" maxlength="40" bind:value={info.phone} />

    <span class="label mt-4">Logo</span>
    <div class="mt-1 flex items-center gap-4">
      {#if info.logo}
        <img src={info.logo} alt="Logo du magasin" class="max-h-20 rounded border border-slate-200 bg-white p-1" />
        <button class="btn" type="button" onclick={() => info && (info.logo = '')}>Retirer le logo</button>
      {/if}
      <input type="file" accept="image/png,image/jpeg" class="text-sm" onchange={chooseLogo} />
    </div>
    <p class="mt-1 text-xs text-slate-500">
      Image PNG ou JPEG de 280 Ko au plus. Le logo apparaît sur la facture imprimée.
    </p>

    <h2 class="mt-8 text-lg font-semibold">Numérotation des factures</h2>
    <div class="mt-4 flex flex-wrap gap-6">
      <div>
        <label class="label" for="s-prefix">Préfixe</label>
        <input id="s-prefix" class="input w-40" type="text" maxlength="12" bind:value={info.invoicePrefix} />
      </div>
      <div>
        <label class="label" for="s-digits">Nombre de chiffres</label>
        <input id="s-digits" class="input w-32" type="number" min="3" max="10" step="1" required bind:value={info.invoiceDigits} />
      </div>
    </div>
    <p class="mt-2 text-sm text-slate-600">
      Exemple : <span class="font-mono">{exampleNumber}</span>. La numérotation est automatique et continue.
    </p>

    <button class="btn btn-primary mt-6" type="submit" disabled={busy}>Enregistrer</button>
  </form>
{/if}
