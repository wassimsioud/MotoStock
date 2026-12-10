<script lang="ts">
  import { onMount } from 'svelte';
  import {
    errorMessage,
    formatPercent,
    getSettings,
    getVatPercent,
    setVatPercent,
    updateSettings,
    type Settings
  } from '#lib/api.ts';
  import { refreshSettings } from '#lib/stores/settings.ts';

  let settings = $state<Settings | null>(null);
  let savedSettings = $state<Settings | null>(null);
  let percent = $state<number | null>(null);
  let savedPercent = $state<number | null>(null);
  let error = $state('');
  let notice = $state('');
  let busy = $state(false);

  async function load() {
    try {
      const [loadedSettings, loadedPercent] = await Promise.all([getSettings(), getVatPercent()]);
      settings = { ...loadedSettings };
      savedSettings = loadedSettings;
      percent = loadedPercent;
      savedPercent = loadedPercent;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
  }

  onMount(load);

  const settingsChanged = $derived(JSON.stringify(settings) !== JSON.stringify(savedSettings));
  const percentChanged = $derived(
    percent !== null && (savedPercent === null || Math.round(Number(percent) * 100) !== Math.round(savedPercent * 100))
  );
  const priceModeChanged = $derived(
    !!settings && !!savedSettings && settings.priceMode !== savedSettings.priceMode
  );

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (!settings) return;
    notice = '';
    error = '';
    busy = true;
    try {
      if (percentChanged) {
        await setVatPercent(Number(percent));
        savedPercent = Number(percent);
      }
      if (settingsChanged) {
        const saved = await updateSettings(settings);
        settings = { ...saved };
        savedSettings = saved;
      }
      await refreshSettings();
      notice = 'Les réglages ont été enregistrés. Les factures déjà émises ne changent pas.';
    } catch (e) {
      error = errorMessage(e);
    } finally {
      busy = false;
    }
  }
</script>

<h1 class="text-2xl font-semibold">TVA et devise</h1>

{#if error}
  <p class="alert-error mt-4 max-w-2xl" role="alert">{error}</p>
{/if}
{#if notice}
  <p class="alert-success mt-4 max-w-2xl">{notice}</p>
{/if}

{#if settings}
  <form class="mt-6 max-w-2xl space-y-6" onsubmit={save}>
    <section class="card p-6">
      <h2 class="text-base font-semibold">TVA</h2>

      <label class="mt-4 flex items-start gap-3 text-sm">
        <input class="mt-1" type="checkbox" bind:checked={settings.vatEnabled} />
        <span>
          <span class="font-medium">Le magasin est assujetti à la TVA</span><br />
          <span class="text-slate-500">Décochée : aucune TVA n'est calculée ni affichée sur les factures.</span>
        </span>
      </label>

      <div class="mt-5">
        <label class="label" for="vat-percent">Taux de TVA</label>
        <div class="relative mt-1 w-40">
          <input
            id="vat-percent"
            class="input mt-0 pr-9 text-right text-lg font-semibold"
            type="number"
            min="0"
            max="100"
            step="0.01"
            required
            placeholder="19"
            disabled={!settings.vatEnabled}
            bind:value={percent}
          />
          <span class="pointer-events-none absolute top-1/2 right-3 -translate-y-1/2 font-semibold text-slate-400">%</span>
        </div>
        <p class="mt-2 text-xs text-slate-500">
          S'applique à toutes les pièces.
          {#if savedPercent !== null}Taux actuel : {formatPercent(savedPercent)}.{/if}
        </p>
      </div>

      <fieldset class="mt-5">
        <legend class="label">Les prix saisis sont</legend>
        <div class="mt-2 inline-flex rounded-lg bg-slate-100 p-1 text-sm">
          {#each [['TTC', 'TTC (taxes comprises)'], ['HT', 'HT (hors taxes)']] as [value, text] (value)}
            <label
              class="cursor-pointer rounded-md px-3 py-1.5 transition {settings.priceMode === value
                ? 'bg-white font-medium text-slate-900 shadow-sm'
                : 'text-slate-600'}"
            >
              <input class="sr-only" type="radio" {value} bind:group={settings.priceMode} />
              {text}
            </label>
          {/each}
        </div>
        {#if priceModeChanged}
          <p class="mt-2 rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
            Les prix déjà saisis ne sont pas recalculés : ils seront lus comme des prix {settings.priceMode}.
          </p>
        {/if}
      </fieldset>
    </section>

    <section class="card p-6">
      <h2 class="text-base font-semibold">Devise</h2>
      <div class="mt-4 flex flex-wrap gap-6">
        <div>
          <label class="label" for="s-symbol">Symbole</label>
          <input id="s-symbol" class="input w-32" type="text" maxlength="8" required bind:value={settings.currencySymbol} />
        </div>
        <div>
          <label class="label" for="s-decimals">Décimales</label>
          <select id="s-decimals" class="input w-48" bind:value={settings.currencyDecimals}>
            <option value={2}>2 (centimes)</option>
            <option value={3}>3 (millimes)</option>
          </select>
        </div>
      </div>
      <p class="mt-2 text-xs text-slate-500">
        Les décimales ne peuvent plus changer dès qu'une pièce, une vente ou un achat est enregistré.
      </p>
    </section>

    <button class="btn btn-primary" type="submit" disabled={busy || (!settingsChanged && !percentChanged)}>
      Enregistrer
    </button>
  </form>
{/if}
