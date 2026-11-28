<script lang="ts">
  import { onMount } from 'svelte';
  import {
    createVatRate,
    deleteVatRate,
    errorMessage,
    formatPercent,
    getSettings,
    listVatRates,
    setDefaultVatRate,
    setVatRateActive,
    updateSettings,
    updateVatRate,
    type Settings,
    type VatRate
  } from '#lib/api.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { refreshSettings } from '#lib/stores/settings.ts';

  type Dialog =
    | { kind: 'create' }
    | { kind: 'edit'; rate: VatRate }
    | { kind: 'delete'; rate: VatRate }
    | null;

  let rates = $state<VatRate[]>([]);
  let settings = $state<Settings | null>(null);
  let savedSettings = $state<Settings | null>(null);
  let error = $state('');
  let notice = $state('');
  let settingsBusy = $state(false);

  let dialog = $state<Dialog>(null);
  let dialogError = $state('');
  let busy = $state(false);
  let formName = $state('');
  let formRate = $state(0);
  let formApplyToParts = $state(true);
  /** Vrai quand le récapitulatif a été affiché et attend la confirmation. */
  let confirming = $state(false);

  async function load() {
    try {
      const [loadedRates, loadedSettings] = await Promise.all([listVatRates(), getSettings()]);
      rates = loadedRates;
      settings = { ...loadedSettings };
      savedSettings = loadedSettings;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  const settingsChanged = $derived(JSON.stringify(settings) !== JSON.stringify(savedSettings));
  const priceModeChanged = $derived(
    !!settings && !!savedSettings && settings.priceMode !== savedSettings.priceMode
  );

  async function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    if (!settings) return;
    notice = '';
    settingsBusy = true;
    try {
      const saved = await updateSettings(settings);
      settings = { ...saved };
      savedSettings = saved;
      await refreshSettings();
      error = '';
      notice = 'Les réglages ont été enregistrés.';
    } catch (e) {
      error = errorMessage(e);
    } finally {
      settingsBusy = false;
    }
  }

  function open(next: Dialog) {
    dialog = next;
    dialogError = '';
    confirming = false;
    formApplyToParts = true;
    if (next?.kind === 'create') {
      formName = '';
      formRate = 0;
    } else if (next?.kind === 'edit') {
      formName = next.rate.name;
      formRate = next.rate.ratePercent;
    }
  }

  /** Le pourcentage change-t-il sur un taux déjà utilisé par des pièces ? */
  function needsRecap(d: Dialog): d is { kind: 'edit'; rate: VatRate } {
    return (
      d?.kind === 'edit' &&
      d.rate.partCount > 0 &&
      Math.round(Number(formRate) * 100) !== Math.round(d.rate.ratePercent * 100)
    );
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (!dialog) return;
    dialogError = '';

    // Changement de pourcentage sur un taux utilisé : récapitulatif puis confirmation.
    if (needsRecap(dialog) && !confirming) {
      confirming = true;
      return;
    }

    busy = true;
    try {
      const input = { name: formName, ratePercent: Number(formRate) };
      if (dialog.kind === 'create') {
        await createVatRate(input);
        notice = `Le taux « ${formName.trim()} » a été ajouté.`;
      } else if (dialog.kind === 'edit') {
        await updateVatRate(dialog.rate.id, input, formApplyToParts);
        notice = `Le taux « ${formName.trim()} » a été enregistré. Les factures déjà émises ne changent pas.`;
      } else {
        await deleteVatRate(dialog.rate.id);
        notice = `Le taux « ${dialog.rate.name} » a été supprimé.`;
      }
      dialog = null;
      await load();
    } catch (e) {
      dialogError = errorMessage(e);
      confirming = false;
    } finally {
      busy = false;
    }
  }

  async function run(action: () => Promise<void>, message: string) {
    notice = '';
    try {
      await action();
      await load();
      notice = message;
    } catch (e) {
      error = errorMessage(e);
    }
  }
</script>

<h1 class="text-2xl font-bold">TVA et réglages</h1>

{#if error}
  <p class="alert-error mt-4" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="alert-success mt-4">{notice}</p>
{/if}

{#if settings}
  <form class="card mt-6 max-w-3xl p-6" onsubmit={saveSettings}>
    <h2 class="text-lg font-semibold">Réglages généraux</h2>

    <label class="mt-4 flex items-start gap-2 text-sm">
      <input class="mt-1" type="checkbox" bind:checked={settings.vatEnabled} />
      <span>
        <span class="font-medium">Le magasin est assujetti à la TVA</span><br />
        <span class="text-slate-500">
          Si la case est décochée, aucune TVA n'est calculée et les factures n'affichent plus de ligne TVA.
        </span>
      </span>
    </label>

    <fieldset class="mt-4">
      <legend class="label">Les prix saisis sont</legend>
      <div class="mt-1 flex gap-6 text-sm">
        <label class="flex items-center gap-2">
          <input type="radio" value="TTC" bind:group={settings.priceMode} /> TTC (toutes taxes comprises)
        </label>
        <label class="flex items-center gap-2">
          <input type="radio" value="HT" bind:group={settings.priceMode} /> HT (hors taxes)
        </label>
      </div>
      <p class="mt-1 text-xs text-slate-500">Le logiciel calcule et affiche l'autre valeur.</p>
      {#if priceModeChanged}
        <p class="mt-2 rounded-md border border-amber-300 bg-amber-50 px-3 py-2 text-sm text-amber-900">
          Attention : les prix déjà saisis ne sont pas recalculés. Ils seront désormais lus comme des
          prix {settings.priceMode}.
        </p>
      {/if}
    </fieldset>

    <div class="mt-4 flex flex-wrap gap-6">
      <div>
        <label class="label" for="s-symbol">Devise (symbole)</label>
        <input id="s-symbol" class="input w-32" type="text" maxlength="8" required bind:value={settings.currencySymbol} />
      </div>
      <div>
        <label class="label" for="s-decimals">Décimales de la devise</label>
        <select id="s-decimals" class="input w-48" bind:value={settings.currencyDecimals}>
          <option value={2}>2 (centimes)</option>
          <option value={3}>3 (millimes)</option>
        </select>
      </div>
    </div>
    <p class="mt-1 text-xs text-slate-500">
      Le nombre de décimales ne peut plus être changé dès qu'une pièce, une vente ou un achat est enregistré.
    </p>

    <button class="btn btn-primary mt-6" type="submit" disabled={settingsBusy || !settingsChanged}>
      Enregistrer les réglages
    </button>
  </form>
{/if}

<div class="mt-8 flex max-w-3xl items-center justify-between">
  <h2 class="text-lg font-semibold">Taux de TVA</h2>
  <button class="btn btn-primary" type="button" onclick={() => open({ kind: 'create' })}>
    Ajouter un taux
  </button>
</div>

<div class="card mt-4 max-w-3xl overflow-hidden">
  <table class="table">
    <thead>
      <tr>
        <th>Nom</th>
        <th>Taux</th>
        <th>Pièces</th>
        <th>État</th>
        <th class="text-right">Actions</th>
      </tr>
    </thead>
    <tbody>
      {#each rates as rate (rate.id)}
        <tr>
          <td class="font-medium">{rate.name}</td>
          <td>{formatPercent(rate.ratePercent)}</td>
          <td>{rate.partCount}</td>
          <td class="space-x-1">
            {#if rate.isDefault}
              <span class="badge bg-blue-100 text-blue-800">Par défaut</span>
            {/if}
            {#if rate.active}
              <span class="badge bg-green-100 text-green-800">Actif</span>
            {:else}
              <span class="badge bg-slate-200 text-slate-700">Désactivé</span>
            {/if}
          </td>
          <td class="space-x-1 text-right whitespace-nowrap">
            <button class="btn" type="button" onclick={() => open({ kind: 'edit', rate })}>Modifier</button>
            {#if rate.active && !rate.isDefault}
              <button
                class="btn"
                type="button"
                onclick={() =>
                  run(() => setDefaultVatRate(rate.id), `« ${rate.name} » est maintenant le taux par défaut.`)}
              >
                Par défaut
              </button>
            {/if}
            {#if !rate.isDefault}
              <button
                class="btn"
                type="button"
                onclick={() =>
                  run(
                    () => setVatRateActive(rate.id, !rate.active),
                    `Le taux « ${rate.name} » a été ${rate.active ? 'désactivé' : 'réactivé'}.`
                  )}
              >
                {rate.active ? 'Désactiver' : 'Réactiver'}
              </button>
            {/if}
            {#if rate.partCount === 0}
              <button class="btn" type="button" onclick={() => open({ kind: 'delete', rate })}>Supprimer</button>
            {/if}
          </td>
        </tr>
      {:else}
        <tr>
          <td colspan="5" class="py-6 text-center text-slate-500">
            Aucun taux de TVA. Ajoutez vos taux (par exemple un taux normal, un taux réduit et 0 % pour
            les pièces exonérées).
          </td>
        </tr>
      {/each}
    </tbody>
  </table>
</div>
<p class="mt-2 max-w-3xl text-xs text-slate-500">
  Le taux par défaut s'applique aux nouvelles pièces. Modifier un taux ne change jamais les factures
  déjà émises.
</p>

{#if dialog}
  {@const current = dialog}
  <Modal
    title={current.kind === 'create'
      ? 'Ajouter un taux de TVA'
      : current.kind === 'edit'
        ? 'Modifier le taux de TVA'
        : 'Supprimer le taux de TVA'}
    onclose={() => (dialog = null)}
  >
    <form onsubmit={submit}>
      {#if current.kind === 'delete'}
        <p class="text-sm">
          Supprimer définitivement le taux « {current.rate.name} » ({formatPercent(current.rate.ratePercent)}) ?
        </p>
      {:else if confirming && current.kind === 'edit'}
        <div class="rounded-md border border-amber-300 bg-amber-50 p-4 text-sm text-amber-900">
          <p class="font-semibold">Récapitulatif avant validation</p>
          <p class="mt-2">
            Taux « {current.rate.name} » : {formatPercent(current.rate.ratePercent)} →
            <strong>{formatPercent(Number(formRate))}</strong>
          </p>
          {#if formApplyToParts}
            <p class="mt-2">
              <strong>{current.rate.partCount} pièce(s)</strong> utilisent l'ancien taux et passeront au
              nouveau taux.
            </p>
          {:else}
            <p class="mt-2">
              Les <strong>{current.rate.partCount} pièce(s)</strong> qui utilisent l'ancien taux le
              conservent. Un nouveau taux « {formName.trim()} » est créé à côté de l'ancien.
            </p>
          {/if}
          <p class="mt-2">Les factures déjà émises ne sont pas modifiées.</p>
        </div>
      {:else}
        <label class="label" for="v-name">Nom</label>
        <!-- svelte-ignore a11y_autofocus -->
        <input id="v-name" class="input" type="text" maxlength="50" autofocus required bind:value={formName} />

        <label class="label mt-4" for="v-rate">Taux (%)</label>
        <input id="v-rate" class="input w-32" type="number" min="0" max="100" step="0.01" required bind:value={formRate} />

        {#if needsRecap(current)}
          <label class="mt-4 flex items-start gap-2 text-sm">
            <input class="mt-1" type="checkbox" bind:checked={formApplyToParts} />
            <span>
              Appliquer ce changement aux {current.rate.partCount} pièce(s) utilisant l'ancien taux
            </span>
          </label>
        {/if}
      {/if}

      {#if dialogError}
        <p class="alert-error mt-4" role="alert">{dialogError}</p>
      {/if}

      <div class="mt-6 flex justify-end gap-2">
        {#if confirming}
          <button class="btn" type="button" onclick={() => (confirming = false)}>Retour</button>
        {:else}
          <button class="btn" type="button" onclick={() => (dialog = null)}>Annuler</button>
        {/if}
        <button class="btn {current.kind === 'delete' ? 'btn-danger' : 'btn-primary'}" type="submit" disabled={busy}>
          {current.kind === 'delete'
            ? 'Supprimer'
            : confirming
              ? 'Confirmer'
              : needsRecap(current)
                ? 'Continuer'
                : 'Enregistrer'}
        </button>
      </div>
    </form>
  </Modal>
{/if}
