<script lang="ts">
  let {
    page,
    pageSize,
    total,
    onchange
  }: { page: number; pageSize: number; total: number; onchange: (page: number) => void } = $props();

  const pages = $derived(Math.max(1, Math.ceil(total / pageSize)));
</script>

<div class="flex items-center justify-between px-4 py-3 text-sm text-slate-600">
  <span>{total.toLocaleString('fr-FR')} résultat(s)</span>
  <div class="flex items-center gap-2">
    <button class="btn" type="button" disabled={page <= 1} onclick={() => onchange(page - 1)}>Précédent</button>
    <span>Page {page} sur {pages}</span>
    <button class="btn" type="button" disabled={page >= pages} onclick={() => onchange(page + 1)}>Suivant</button>
  </div>
</div>
