<script lang="ts">
  import { errorMessage } from '#lib/api.ts';
  import { exportTable, type ExportCell, type ExportFormat } from '#lib/api/reports.ts';
  import { can, session } from '#lib/stores/session.ts';

  let {
    title,
    subtitle = '',
    headers,
    rows
  }: {
    title: string;
    subtitle?: string;
    headers: string[];
    /** Appelée au moment de l'export, pour exporter exactement ce qui est affiché. */
    rows: () => ExportCell[][];
  } = $props();

  let message = $state('');
  let failed = $state(false);

  async function run(format: ExportFormat) {
    message = '';
    try {
      const path = await exportTable(format, title, subtitle, headers, rows());
      failed = false;
      if (path) message = `Fichier enregistré : ${path}`;
    } catch (e) {
      failed = true;
      message = errorMessage(e);
    }
  }
</script>

{#if can($session, 'data.export')}
  <div class="flex flex-wrap items-center gap-2">
    <span class="text-sm text-slate-600">Exporter :</span>
    <button class="btn" type="button" onclick={() => run('csv')}>CSV</button>
    <button class="btn" type="button" onclick={() => run('xlsx')}>Excel</button>
    <button class="btn" type="button" onclick={() => run('pdf')}>PDF</button>
  </div>
  {#if message}
    <p class="{failed ? 'alert-error' : 'alert-success'} mt-2 break-all">{message}</p>
  {/if}
{/if}
