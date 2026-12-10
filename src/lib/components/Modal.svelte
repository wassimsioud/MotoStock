<script lang="ts">
  import type { Snippet } from 'svelte';

  let {
    title,
    onclose,
    children
  }: { title: string; onclose: () => void; children: Snippet } = $props();
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onclose()} />

<div
  class="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/50 p-4"
  role="dialog"
  aria-modal="true"
  aria-label={title}
>
  <div class="max-h-[90vh] w-full max-w-2xl overflow-y-auto rounded-2xl bg-white p-6 shadow-2xl">
    <h2 class="text-lg font-semibold">{title}</h2>
    <div class="mt-4">
      {@render children()}
    </div>
  </div>
</div>
