<script lang="ts">
  // Impression de petites étiquettes de prix : nom, marque, référence, prix.
  import { onMount, tick, untrack } from 'svelte';
  import type { Part } from '#lib/api/catalog.ts';
  import Modal from '#lib/components/Modal.svelte';
  import { formatMoney } from '#lib/money.ts';
  import { settings } from '#lib/stores/settings.ts';

  let { parts, onclose }: { parts: Part[]; onclose: () => void } = $props();

  const STORAGE_KEY = 'motostock.labels.v2';
  const MAX_COPIES = 500;
  const PRESETS = [
    { width: 30, height: 20 },
    { width: 40, height: 20 },
    { width: 40, height: 30 },
    { width: 50, height: 30 }
  ];

  let preset = $state('40x20');
  let customWidth = $state<number | null>(40);
  let customHeight = $state<number | null>(20);
  /** « sheet » : étiquettes côte à côte sur la feuille ; « roll » : une par page (imprimante à étiquettes). */
  let paper = $state<'sheet' | 'roll'>('sheet');
  let copies = $state<Record<number, number | null>>(
    untrack(() => Object.fromEntries(parts.map((p) => [p.id, 1])))
  );

  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(STORAGE_KEY) ?? 'null');
      if (!saved) return;
      if (saved.preset === 'custom' || PRESETS.some((p) => `${p.width}x${p.height}` === saved.preset)) preset = saved.preset;
      if (saved.paper === 'roll' || saved.paper === 'sheet') paper = saved.paper;
      customWidth = clamp(saved.customWidth, 20, 100, 40);
      customHeight = clamp(saved.customHeight, 12, 100, 20);
    } catch {
      // Réglage illisible : on garde les valeurs par défaut.
    }
  });

  function clamp(value: unknown, min: number, max: number, fallback: number): number {
    const n = Math.trunc(Number(value ?? NaN));
    return Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback;
  }

  /** Dimensions de l'étiquette, en millimètres. */
  const size = $derived(
    PRESETS.find((p) => `${p.width}x${p.height}` === preset) ?? {
      width: clamp(customWidth, 20, 100, 40),
      height: clamp(customHeight, 12, 100, 20)
    }
  );

  const copiesOf = (part: Part) => clamp(copies[part.id], 0, MAX_COPIES, 0);
  const labels = $derived(parts.flatMap((p) => Array<Part>(copiesOf(p)).fill(p)));
  const preview = $derived(labels[0] ?? parts[0]);
  const unpriced = $derived(parts.filter((p) => p.sellPrice === 0).length);

  const pageStyle = $derived(
    paper === 'roll'
      ? `<style>@page { size: ${size.width}mm ${size.height}mm; margin: 0; }</style>`
      : // Pas de taille imposée : A4, A5… se choisit dans la fenêtre d'impression.
        '<style>@page { margin: 8mm; }</style>'
  );

  /** Prix de vente, tel qu'il est saisi dans la fiche de la pièce. */
  function price(part: Part): string {
    if (!$settings) return '';
    return formatMoney(part.sellPrice, $settings);
  }

  /** Initiales du fournisseur : « Ali Ben Salah » donne « AB ». */
  function initials(part: Part): string {
    const words = (part.supplierName ?? '').match(/[\p{L}\p{N}]+/gu) ?? [];
    return words
      .slice(0, 2)
      .map((word) => [...word][0].toLocaleUpperCase('fr'))
      .join('');
  }

  /** Taille de police qui fait tenir le texte sur une ligne. */
  const fit = (text: string, max: number, room: number, ratio: number) =>
    Math.min(max, room / (Math.max(1, text.length) * ratio));

  function setAll(value: (part: Part) => number) {
    for (const part of parts) copies[part.id] = clamp(value(part), 0, MAX_COPIES, 0);
  }

  async function print() {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify({ preset, paper, customWidth, customHeight }));
    } catch {
      // Sans importance : le réglage ne sera pas retenu.
    }
    await tick();
    window.print();
  }
</script>

<svelte:head>
  {@html pageStyle}
</svelte:head>

{#snippet label(part: Part, zoom: number)}
  {@const w = size.width * zoom}
  <!-- Un peu moins haut que la page, pour ne jamais déborder sur une page vide. -->
  {@const h = (size.height - 0.5) * zoom}
  {@const unit = Math.min(size.height / 20, size.width / 35) * zoom}
  {@const room = w - 3 * unit}
  {@const cost = price(part)}
  {@const mark = initials(part)}
  <div class="label-box" style="width:{w}mm; height:{h}mm; padding:{1.4 * unit}mm;">
    <div class="label-name" style="font-size:{2.4 * unit}mm;">{part.name}</div>
    {#if part.brandName}
      <div class="label-line" style="font-size:{2.3 * unit}mm;">{part.brandName}</div>
    {/if}
    <div class="label-line label-ref" style="font-size:{fit(mark ? `${part.reference}   ${mark}` : part.reference, 2.3 * unit, room, 0.62)}mm;">
      <span>{part.reference}</span>{#if mark}<span class="label-mark">{mark}</span>{/if}
    </div>
    <div class="label-price" style="font-size:{fit(cost, 4.4 * unit, room, 0.6)}mm;">{cost}</div>
  </div>
{/snippet}

<div class="print:hidden">
  <Modal title="Imprimer des étiquettes de prix" {onclose}>
    <div class="grid grid-cols-2 gap-4">
      <div>
        <label class="label" for="l-size">Taille de l'étiquette</label>
        <select id="l-size" class="input" bind:value={preset}>
          {#each PRESETS as p (`${p.width}x${p.height}`)}
            <option value={`${p.width}x${p.height}`}>{p.width} × {p.height} mm</option>
          {/each}
          <option value="custom">Autre taille…</option>
        </select>
      </div>
      <div>
        <label class="label" for="l-paper">Papier</label>
        <select id="l-paper" class="input" bind:value={paper}>
          <option value="sheet">Feuille (A4 ou autre), côte à côte</option>
          <option value="roll">Imprimante à étiquettes (rouleau)</option>
        </select>
      </div>
      {#if preset === 'custom'}
        <div>
          <label class="label" for="l-width">Largeur (mm, 20 à 100)</label>
          <input id="l-width" class="input" type="number" min="20" max="100" step="1" bind:value={customWidth} />
        </div>
        <div>
          <label class="label" for="l-height">Hauteur (mm, 12 à 100)</label>
          <input id="l-height" class="input" type="number" min="12" max="100" step="1" bind:value={customHeight} />
        </div>
      {/if}
    </div>

    {#if preview}
      <div class="mt-4 flex justify-center overflow-x-auto rounded-xl bg-slate-100 p-4">
        <div class="shadow-sm">{@render label(preview, 1.5)}</div>
      </div>
    {/if}

    <div class="mt-4 flex items-center justify-between">
      <span class="text-sm font-medium text-slate-600">Nombre d'étiquettes</span>
      <div class="flex gap-2">
        <button class="btn btn-ghost" type="button" onclick={() => setAll(() => 1)}>1 par pièce</button>
        <button class="btn btn-ghost" type="button" onclick={() => setAll((p) => p.quantity)}>Selon le stock</button>
      </div>
    </div>
    <div class="mt-1 max-h-56 overflow-y-auto rounded-lg border border-slate-200">
      {#each parts as part (part.id)}
        <div class="flex items-center gap-3 border-b border-slate-100 px-3 py-2 text-sm last:border-0">
          <div class="min-w-0 flex-1">
            <div class="truncate font-medium">{part.name}</div>
            <div class="truncate text-xs text-slate-500">
              {[part.reference, part.brandName, `Stock ${part.quantity}`].filter(Boolean).join(' · ')}
            </div>
          </div>
          <span class="whitespace-nowrap">{price(part)}</span>
          <input class="input mt-0 w-20" type="number" min="0" max={MAX_COPIES} step="1" aria-label={`Nombre d'étiquettes pour ${part.name}`} bind:value={copies[part.id]} />
        </div>
      {/each}
    </div>

    {#if unpriced > 0}
      <p class="mt-2 text-xs text-amber-800">{unpriced} pièce(s) sans prix de vente (prix à 0).</p>
    {/if}

    <div class="mt-6 flex justify-end gap-2">
      <button class="btn" type="button" onclick={onclose}>Fermer</button>
      <button class="btn btn-primary" type="button" disabled={labels.length === 0 || !$settings} onclick={print}>
        Imprimer {labels.length} étiquette(s)
      </button>
    </div>
  </Modal>
</div>

<!-- Visible seulement à l'impression, à la place de l'écran. -->
<div class="label-sheet hidden print:block {paper}">
  {#each labels as part, i (i)}
    <div class="label-cell">{@render label(part, 1)}</div>
  {/each}
</div>

<style>
  .label-box {
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    overflow: hidden;
    background: white;
    color: black;
    text-align: center;
    font-family: 'Segoe UI', Arial, sans-serif;
  }

  .label-name {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    flex-shrink: 0;
    overflow: hidden;
    overflow-wrap: anywhere;
    font-weight: 600;
    line-height: 1.25;
  }

  .label-line {
    flex-shrink: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    line-height: 1.25;
  }

  .label-ref {
    font-family: Consolas, monospace;
  }

  .label-mark {
    margin-left: 1em;
    font-weight: 700;
  }

  .label-price {
    flex-shrink: 0;
    font-weight: 700;
    line-height: 1.05;
    white-space: nowrap;
  }

  .roll .label-cell:not(:last-child) {
    break-after: page;
  }

  .sheet {
    font-size: 0;
  }

  .sheet .label-cell {
    display: inline-block;
    vertical-align: top;
    break-inside: avoid;
    border: 0.2mm dashed #999;
  }
</style>
