<script lang="ts">
  import DataTable from '../components/DataTable.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { appColumns, appKey, processColumns, processRowKey } from '../lib/columns';
  import { count } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { app } from '../lib/state.svelte';
  import { api } from '../lib/bridge';
  import { flatten, type TreeRow } from '../lib/tree';
  import type { TreeLink } from '../lib/types';
  import type { Column } from '../components/DataTable.svelte';

  let mode = $state<'apps' | 'processes' | 'tree'>('apps');
  const s = $derived(app.snapshot);
  let links = $state.raw<TreeLink[]>([]);
  // The tree is read while it is shown, every few seconds (parent links change only when processes start or end).
  $effect(() => {
    if (mode !== 'tree') return;
    const load = () => api.processTree().then((l) => (links = l), () => {});
    void load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  });
  const treeRows = $derived(mode === 'tree' && s ? flatten(s.Processes, links) : []);
  const treeColumns: Column<TreeRow>[] = [
    { key: 'tree', label: 'Process', cls: 'name', value: (t: TreeRow) => t.order, text: (t: TreeRow) => `${'\u2003'.repeat(t.depth)}${t.depth ? '↳ ' : ''}${t.row.Name}` },
    { key: 'kids', label: 'Started', numeric: true, value: (t: TreeRow) => t.children, text: (t: TreeRow) => (t.children ? String(t.children) : '') },
    ...processColumns.slice(1).map((c): Column<TreeRow> => ({ ...c, value: (t: TreeRow) => c.value(t.row), text: (t: TreeRow) => c.text(t.row), bar: c.bar ? { ...c.bar, value: (t: TreeRow) => c.bar!.value(t.row) } : undefined, chip: c.chip ? (t: TreeRow) => c.chip!(t.row) : undefined })),
  ];
  let filter = $state('');
  const selected = $derived(
    app.target?.kind === 'app' ? app.target.identity : app.target?.kind === 'process' ? `${app.target.pid}:${app.target.created}` : null,
  );
</script>

<ViewHead title="Apps & processes" sub={s ? `${count(s.Processes.length)} processes in ${count(s.Apps.length)} apps` : ''}>
  {#snippet tools()}
    <Segmented label="Show" value={mode} onchange={(v) => (mode = v)} options={[{ value: 'apps', label: 'Apps' }, { value: 'processes', label: 'Processes' }, { value: 'tree', label: 'Tree' }]} />
    <label class="field"><Icon name="search" /><input type="search" bind:value={filter} placeholder="Filter by name" aria-label="Filter by name" /></label>
  {/snippet}
</ViewHead>

<section class="panel" aria-label={mode === 'apps' ? 'Apps' : mode === 'tree' ? 'Process tree' : 'Processes'}>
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
  {:else if mode === 'tree'}
    <DataTable
      label="Process tree"
      columns={treeColumns}
      rows={treeRows}
      key={(t) => processRowKey(t.row)}
      sort={{ key: 'tree', dir: 1 }}
      {filter}
      {selected}
      onactivate={(t, el) => openInspector({ kind: 'process', pid: t.row.Pid, created: t.row.Created }, el)}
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
