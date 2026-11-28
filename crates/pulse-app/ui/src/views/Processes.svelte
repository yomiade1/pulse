<script lang="ts">
  import DataTable from '../components/DataTable.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { appColumns, appKey, processColumns, processRowKey } from '../lib/columns';
  import { count } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { app } from '../lib/state.svelte';

  let mode = $state<'apps' | 'processes'>('apps');
  let filter = $state('');
  const s = $derived(app.snapshot);
  const selected = $derived(
    app.target?.kind === 'app' ? app.target.identity : app.target?.kind === 'process' ? `${app.target.pid}:${app.target.created}` : null,
  );
</script>

<ViewHead title="Apps & processes" sub={s ? `${count(s.Processes.length)} processes in ${count(s.Apps.length)} apps` : ''}>
  {#snippet tools()}
    <Segmented label="Show" value={mode} onchange={(v) => (mode = v)} options={[{ value: 'apps', label: 'Apps' }, { value: 'processes', label: 'Processes' }]} />
    <label class="field"><Icon name="search" /><input type="search" bind:value={filter} placeholder="Filter by name" aria-label="Filter by name" /></label>
  {/snippet}
</ViewHead>

<section class="panel" aria-label={mode === 'apps' ? 'Apps' : 'Processes'}>
  {#if mode === 'apps'}
    <DataTable
      label="Apps"
      columns={[appColumns.name, appColumns.cpu, appColumns.memory, appColumns.processes]}
      rows={s?.Apps ?? []}
      key={appKey}
      sort={{ key: 'cpu', dir: -1 }}
      {filter}
      {selected}
      onactivate={(r, el) => openInspector({ kind: 'app', identity: r.Identity }, el)}
    />
  {:else}
    <DataTable
      label="Processes"
      columns={processColumns}
      rows={s?.Processes ?? []}
      key={processRowKey}
      sort={{ key: 'cpu', dir: -1 }}
      {filter}
      {selected}
      onactivate={(r, el) => openInspector({ kind: 'process', pid: r.Pid, created: r.Created }, el)}
    />
  {/if}
  <p class="hint">Press Enter or click a row to inspect it. Rows stay in place while you point at or move through the list, so nothing jumps under you. CPU shown as “≥” is a lower bound while some of an app’s processes are new.</p>
</section>
