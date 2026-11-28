<script lang="ts">
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { clock } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { PortRow } from '../lib/types';

  type Filter = 'all' | 'exposed' | 'local';
  let show = $state<Filter>('all');
  let filter = $state('');
  const inv = $derived(app.ports);
  const all = $derived(inv?.Rows ?? []);
  const exposed = $derived(all.filter((r) => r.Binding !== 'loopback').length);
  const rows = $derived(all.filter((r) => show === 'all' || (show === 'exposed' ? r.Binding !== 'loopback' : r.Binding === 'loopback')));
  const reach: Record<string, { label: string; tone: string }> = {
    loopback: { label: 'This PC only', tone: 'ok' },
    wildcard: { label: 'All interfaces', tone: 'warn' },
    interface: { label: 'Network address', tone: 'warn' },
  };
  const key = (r: PortRow) => `${r.Protocol}|${r.Address}|${r.Port}|${r.Pid}`;
  const columns: Column<PortRow>[] = [
    { key: 'port', label: 'Port', numeric: true, mono: true, value: (r) => r.Port, text: (r) => String(r.Port) },
    { key: 'proto', label: 'Protocol', value: (r) => r.Protocol, text: (r) => r.Protocol },
    { key: 'reach', label: 'Reachable from', value: (r) => r.Binding, text: () => '', chip: (r) => reach[r.Binding] ?? { label: r.Binding, tone: '' } },
    { key: 'addr', label: 'Address', mono: true, value: (r) => r.Address, text: (r) => r.Address },
    { key: 'proc', label: 'Process', cls: 'name', value: (r) => r.Process, text: (r) => r.Process ?? 'Unknown' },
    { key: 'pid', label: 'PID', numeric: true, value: (r) => r.Pid, text: (r) => String(r.Pid) },
  ];

  function activate(r: PortRow, el: HTMLElement) {
    if (r.Created && app.process(r.Pid, r.Created)) openInspector({ kind: 'process', pid: r.Pid, created: r.Created }, el);
    else toast(`The process that owns port ${r.Port} could not be identified (${r.IdentityStatus}).`);
  }
</script>

<ViewHead
  title="Ports"
  sub={inv ? `${all.length} listening sockets · ${exposed} reachable from the network · checked ${clock(inv.At)}` : 'Reading listening ports…'}
>
  {#snippet tools()}
    <Segmented label="Show ports" value={show} onchange={(v) => (show = v)} options={[{ value: 'all', label: 'All' }, { value: 'exposed', label: 'Exposed' }, { value: 'local', label: 'This PC only' }]} />
    <label class="field"><Icon name="search" /><input type="search" bind:value={filter} placeholder="Filter by port or app" aria-label="Filter by port or app" /></label>
  {/snippet}
</ViewHead>

<section class="panel" aria-label="Listening ports">
  <DataTable label="Listening ports" {columns} {rows} {key} sort={{ key: 'port', dir: 1 }} {filter} onactivate={activate}
    empty={inv ? 'No ports match.' : 'The first port inventory is still being read.'} />
  <p class="hint">“This PC only” ports are bound to loopback. “All interfaces” and “Network address” ports can be reached by other devices unless Windows Firewall blocks them.</p>
  {#if inv?.Issues.length}<p class="hint">Not complete: {inv.Issues.join('; ')}</p>{/if}
</section>
