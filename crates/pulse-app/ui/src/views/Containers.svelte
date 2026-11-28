<script lang="ts">
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Empty from '../components/Empty.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { capitalise } from '../lib/format';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { ContainerRow } from '../lib/types';

  const on = $derived(!!app.settings?.DockerEnabled);
  const inv = $derived(app.containers);
  const tone: Record<string, string> = { running: 'ok', restarting: 'warn', dead: 'crit' };
  const columns: Column<ContainerRow>[] = [
    { key: 'name', label: 'Name', cls: 'name', value: (r) => r.Name, text: (r) => r.Name },
    { key: 'image', label: 'Image', mono: true, value: (r) => r.Image, text: (r) => r.Image },
    { key: 'state', label: 'State', value: (r) => r.State, text: () => '', chip: (r) => ({ label: capitalise(r.State), tone: tone[r.State] ?? '' }) },
    { key: 'status', label: 'Status', value: (r) => r.Status, text: (r) => r.Status },
    { key: 'ports', label: 'Ports', mono: true, cls: 'wrap', value: (r) => r.Ports, text: (r) => r.Ports || '—' },
  ];
  async function enable() {
    const e = await app.configure({ DockerEnabled: true });
    toast(e ? Object.values(e).join(' ') : 'Docker containers turned on. You can turn this off in Settings.', { tone: e ? 'error' : 'info' });
  }
</script>

<ViewHead title="Containers" sub={!on ? 'Docker Desktop containers on this PC' : !inv ? 'Reading the container list…' : inv.Status === 'available' ? `${inv.Total ?? inv.Rows.length} containers · read-only` : inv.Status} />

{#if !on}
  <section class="panel">
    <Empty icon="containers" title="See your Docker containers">
      <p>Pulse can read the container list from the local Docker engine. It reads names, images, state and ports, and never starts, stops or changes a container.</p>
      <button type="button" class="btn primary" onclick={enable}>Turn on Docker containers</button>
    </Empty>
  </section>
{:else}
  <section class="panel" aria-label="Containers">
    <DataTable label="Containers" {columns} rows={inv?.Rows ?? []} key={(r) => r.Id} sort={{ key: 'state', dir: -1 }}
      empty={inv ? 'No containers.' : 'Reading the container list…'} />
    {#if inv?.Omitted}<p class="hint">{inv.Omitted} more containers were not listed.</p>{/if}
  </section>
{/if}
