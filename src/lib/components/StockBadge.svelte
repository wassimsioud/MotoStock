<script lang="ts">
  import { stockState } from '#lib/api/catalog.ts';

  let { quantity, minStock }: { quantity: number; minStock: number } = $props();
  const state = $derived(stockState({ quantity, minStock }));
</script>

{#if state === 'out'}
  <span class="badge bg-red-100 text-red-800">Rupture</span>
{:else if state === 'low'}
  <span class="badge bg-amber-100 text-amber-800">Stock faible</span>
{:else}
  <span class="badge bg-green-100 text-green-800">Normal</span>
{/if}
