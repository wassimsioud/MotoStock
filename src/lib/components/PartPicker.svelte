<script lang="ts">
  // Recherche rapide d'une pièce au clavier : taper, flèches pour choisir, Entrée pour valider.
  // Un code-barres scanné (frappe rapide suivie d'Entrée) sélectionne directement la pièce.
  import { errorMessage } from '#lib/api.ts';
  import { listParts, type Part } from '#lib/api/catalog.ts';
  import { formatMoney } from '#lib/money.ts';
  import { settings } from '#lib/stores/settings.ts';

  let {
    onpick,
    placeholder = 'Rechercher une pièce : référence, nom, catégorie ou code-barres',
    autofocus = false
  }: { onpick: (part: Part) => void; placeholder?: string; autofocus?: boolean } = $props();

  let text = $state('');
  let results = $state<Part[]>([]);
  let highlighted = $state(0);
  let open = $state(false);
  let error = $state('');
  let input: HTMLInputElement | undefined = $state();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let requestId = 0;

  async function runSearch(): Promise<Part[]> {
    const id = ++requestId;
    try {
      const page = await listParts({ search: text, pageSize: 8 });
      if (id !== requestId) return results;
      results = page.items;
      highlighted = 0;
      open = true;
      error = '';
    } catch (e) {
      error = errorMessage(e);
    }
    return results;
  }

  function oninput() {
    clearTimeout(timer);
    if (text.trim() === '') {
      results = [];
      open = false;
      return;
    }
    timer = setTimeout(runSearch, 150);
  }

  function pick(part: Part) {
    onpick(part);
    text = '';
    results = [];
    open = false;
    input?.focus();
  }

  async function onkeydown(event: KeyboardEvent) {
    if (event.key === 'ArrowDown') {
      event.preventDefault();
      highlighted = Math.min(highlighted + 1, results.length - 1);
    } else if (event.key === 'ArrowUp') {
      event.preventDefault();
      highlighted = Math.max(highlighted - 1, 0);
    } else if (event.key === 'Escape') {
      open = false;
    } else if (event.key === 'Enter') {
      event.preventDefault();
      if (text.trim() === '') return;
      // Entrée juste après la frappe (lecteur de code-barres) : on n'attend pas le délai.
      clearTimeout(timer);
      const found = open && results.length > 0 ? results : await runSearch();
      const exact = found.find((p) => p.barcode === text.trim() || p.reference === text.trim());
      const choice = exact ?? found[highlighted];
      if (choice) pick(choice);
    }
  }

  export function focus() {
    input?.focus();
  }
</script>

<div class="relative">
  <!-- svelte-ignore a11y_autofocus -->
  <input
    class="input mt-0"
    type="search"
    autocomplete="off"
    {placeholder}
    {autofocus}
    bind:this={input}
    bind:value={text}
    {oninput}
    {onkeydown}
    onblur={() => setTimeout(() => (open = false), 150)}
  />
  {#if error}
    <p class="mt-1 text-xs text-red-700">{error}</p>
  {/if}
  {#if open}
    <ul class="absolute z-20 mt-1 max-h-80 w-full overflow-y-auto rounded-md border border-slate-200 bg-white shadow-lg">
      {#each results as part, index (part.id)}
        <li>
          <button
            type="button"
            class="flex w-full items-center justify-between gap-4 px-3 py-2 text-left text-sm {index === highlighted
              ? 'bg-indigo-50'
              : 'hover:bg-slate-50'}"
            onmousedown={(e) => e.preventDefault()}
            onclick={() => pick(part)}
          >
            <span>
              <span class="font-mono text-xs text-slate-500">{part.reference}</span>
              <span class="ml-2 font-medium">{part.name}</span>
              {#if part.brandName}<span class="ml-1 text-slate-500">· {part.brandName}</span>{/if}
            </span>
            <span class="text-right whitespace-nowrap">
              {#if part.purchasePrice !== null}
                <span class="mr-3 text-slate-500">Achat : {formatMoney(part.purchasePrice, $settings)}</span>
              {/if}
              <span class="font-medium">Vente : {formatMoney(part.sellPrice, $settings)}</span>
              <span class="ml-3 {part.quantity <= 0 ? 'font-semibold text-red-700' : 'text-slate-500'}">
                Stock : {part.quantity}
              </span>
            </span>
          </button>
        </li>
      {:else}
        <li class="px-3 py-2 text-sm text-slate-500">Aucune pièce trouvée.</li>
      {/each}
    </ul>
  {/if}
</div>
