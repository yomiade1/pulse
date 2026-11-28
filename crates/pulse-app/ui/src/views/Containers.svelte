<script lang="ts">
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Empty from '../components/Empty.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { bytes, capitalise, pct } from '../lib/format';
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
    { key: 'project', label: 'Compose project', value: (r) => r.ComposeProject ?? null, text: (r) => r.ComposeProject ? `${r.ComposeProject}${r.ComposeService ? ` / ${r.ComposeService}` : ''}` : '—' },
    { key: 'cpu', label: 'CPU', numeric: true, value: (r) => r.Cpu ?? null, text: (r) => pct(r.Cpu ?? null), bar: { value: (r) => r.Cpu ?? null, max: 50, color: 'cpu' } },
    { key: 'mem', label: 'Memory', numeric: true, value: (r) => r.Memory ?? null, text: (r) => (r.Memory != null ? `${bytes(r.Memory)}${r.MemoryLimit ? ` of ${bytes(r.MemoryLimit, 0)}` : ''}` : '—') },
    { key: 'status', label: 'Status', value: (r) => r.Status, text: (r) => r.Status },
    { key: 'ports', label: 'Ports', mono: true, cls: 'wrap', value: (r) => r.Ports, text: (r) => r.Ports || '—' },
  ];
  // Compose projects with their totals, so a stack reads as one unit.
  const projects = $derived.by(() => {
    const m = new Map<string, { name: string; running: number; total: number; cpu: number | null; memory: number | null }>();
    for (const r of inv?.Rows ?? []) {
      if (!r.ComposeProject) continue;
      const p = m.get(r.ComposeProject) ?? { name: r.ComposeProject, running: 0, total: 0, cpu: null, memory: null };
      p.total++;
      if (r.State === 'running') p.running++;
      if (r.Cpu != null) p.cpu = (p.cpu ?? 0) + r.Cpu;
      if (r.Memory != null) p.memory = (p.memory ?? 0) + r.Memory;
      m.set(r.ComposeProject, p);
    }
    return [...m.values()].sort((a, b) => a.name.localeCompare(b.name));
  });
  async function enable() {
    const e = await app.configure({ DockerEnabled: true });
    toast(e ? Object.values(e).join(' ') : 'Docker containers turned on. You can turn this off in Settings.', { tone: e ? 'error' : 'info' });
  }
</script>

<ViewHead title="Containers" sub={!on ? 'Docker Desktop containers on this PC' : !inv ? 'Reading the container list…' : inv.Status === 'available' ? `${inv.Total ?? inv.Rows.length} containers · read-only` : inv.Status} />

{#if !on}
  <section class="panel">
    <Empty icon="containers" title="See your Docker containers">
      <p>Pulse can read the container list from the local Docker engine. It reads names, images, state, ports, Compose labels and CPU and memory use, and never starts, stops or changes a container.</p>
      <button type="button" class="btn primary" onclick={enable}>Turn on Docker containers</button>
    </Empty>
  </section>
{:else}
  {#if projects.length}
    <section class="panel" aria-labelledby="compose-h">
      <header><h2 id="compose-h">Compose projects</h2></header>
      <ul class="rows">
        {#each projects as p (p.name)}
          <li class="row">
            <div class="grow"><div class="t">{p.name}</div><div class="d">{p.running} of {p.total} running</div></div>
            <span class="num">{pct(p.cpu)} CPU</span><span class="num">{bytes(p.memory)}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
  <section class="panel" aria-label="Containers">
    <DataTable label="Containers" {columns} rows={inv?.Rows ?? []} key={(r) => r.Id} sort={{ key: 'state', dir: -1 }}
      empty={inv ? 'No containers.' : 'Reading the container list…'} />
    {#if inv?.Omitted}<p class="hint">{inv.Omitted} more containers were not listed.</p>{/if}
  </section>
{/if}
