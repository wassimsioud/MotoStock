<script lang="ts">
  // Liste déroulante d'une catégorie, d'une marque ou d'une marque de moto.
  // La dernière option permet de saisir un nouveau nom, créé à l'enregistrement.
  let {
    id,
    label,
    options,
    newLabel,
    value = $bindable(''),
    emptyLabel,
    required = false
  }: {
    id: string;
    label: string;
    options: string[];
    /** Absent : pas de création de nouveau nom. */
    newLabel?: string;
    value?: string;
    /** Présent : le choix est facultatif et la liste peut rester vide. */
    emptyLabel?: string;
    required?: boolean;
  } = $props();

  const NEW = '__new__';
  let adding = $state(false);

  function choose(event: Event) {
    const chosen = (event.currentTarget as HTMLSelectElement).value;
    if (chosen === NEW) {
      adding = true;
      value = '';
    } else {
      value = chosen;
    }
  }

  function cancel() {
    adding = false;
    value = '';
  }
</script>

<label class="label" for={id}>{label}</label>
{#if adding}
  <div class="flex gap-2">
    <!-- svelte-ignore a11y_autofocus -->
    <input {id} class="input" type="text" maxlength="60" placeholder={newLabel} autofocus {required} bind:value />
    <button class="btn btn-ghost mt-1 px-2.5" type="button" title="Revenir à la liste" onclick={cancel}>✕</button>
  </div>
{:else}
  <select {id} class="input" {required} {value} onchange={choose}>
    <option value="" disabled={emptyLabel === undefined}>{emptyLabel ?? 'Choisir…'}</option>
    {#each options as option (option)}
      <option value={option}>{option}</option>
    {/each}
    {#if newLabel}<option value={NEW}>＋ {newLabel}…</option>{/if}
  </select>
{/if}
