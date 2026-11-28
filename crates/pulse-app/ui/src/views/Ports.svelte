<script lang="ts">
  // Listening ports with how far each one reaches: its binding, and Windows Firewall's verdict for it. Enter or a
  // click selects a port; its actions (copy the address, open a local web page, inspect the owner) appear below.
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { clock } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { exposure, portAddress } from '../lib/ports';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { PortRow } from '../lib/types';

  type Filter = 'all' | 'exposed' | 'local';
  let show = $state<Filter>('all');
  let filter = $state('');
  let selectedKey = $state<string | null>(null);
  const inv = $derived(app.ports);
  const all = $derived(inv?.Rows ?? []);
  const open = $derived(all.filter((r) => exposure(r).open));
  const rows = $derived(all.filter((r) => show === 'all' || (show === 'exposed' ? r.Binding !== 'loopback' : r.Binding === 'loopback')));
  const reach: Record<string, { label: string; tone: string }> = {
    loopback: { label: 'This PC only', tone: 'ok' },
    wildcard: { label: 'All interfaces', tone: 'warn' },
    interface: { label: 'Network address', tone: 'warn' },
  };
  const key = (r: PortRow) => `${r.Protocol}|${r.Address}|${r.Port}|${r.Pid}`;
  const selected = $derived(selectedKey ? all.find((r) => key(r) === selectedKey) ?? null : null);
  const columns: Column<PortRow>[] = [
    { key: 'port', label: 'Port', numeric: true, mono: true, value: (r) => r.Port, text: (r) => String(r.Port) },
    { key: 'proto', label: 'Protocol', value: (r) => r.Protocol, text: (r) => r.Protocol },
    { key: 'reach', label: 'Reachable from', value: (r) => r.Binding, text: () => '', chip: (r) => reach[r.Binding] ?? { label: r.Binding, tone: '' } },
    { key: 'fw', label: 'Firewall', value: (r) => exposure(r).label, text: (r) => exposure(r).label, chip: (r) => r.Binding === 'loopback' ? null : { label: exposure(r).label, tone: exposure(r).tone } },
    { key: 'addr', label: 'Address', mono: true, value: (r) => r.Address, text: (r) => r.Address },
    { key: 'proc', label: 'Process', cls: 'name', value: (r) => r.Process, text: (r) => r.Process ?? 'Unknown' },
    { key: 'pid', label: 'PID', numeric: true, value: (r) => r.Pid, text: (r) => String(r.Pid) },
  ];

  async function copy(r: PortRow) {
    const text = portAddress(r);
    try {
      await navigator.clipboard.writeText(text);
      toast(`Copied ${text}.`);
    } catch {
      toast('The address could not be copied.', { tone: 'error' });
    }
  }
  async function browse(r: PortRow) {
    try {
      await api.openLocalPort(r.Port);
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }
  function inspect(r: PortRow, el: HTMLElement | null) {
    if (r.Created && app.process(r.Pid, r.Created)) openInspector({ kind: 'process', pid: r.Pid, created: r.Created }, el);
    else toast(`The process that owns port ${r.Port} could not be identified (${r.IdentityStatus}).`);
  }
</script>

<ViewHead
  title="Ports"
  sub={inv ? `${all.length} listening sockets · ${open.length} open to the network · checked ${clock(inv.At)}` : 'Reading listening ports…'}
>
  {#snippet tools()}
    <Segmented label="Show ports" value={show} onchange={(v) => (show = v)} options={[{ value: 'all', label: 'All' }, { value: 'exposed', label: 'Exposed' }, { value: 'local', label: 'This PC only' }]} />
    <label class="field"><Icon name="search" /><input type="search" bind:value={filter} placeholder="Filter by port or app" aria-label="Filter by port or app" /></label>
  {/snippet}
</ViewHead>

<section class="panel" aria-label="Listening ports">
  <DataTable label="Listening ports" {columns} {rows} {key} sort={{ key: 'port', dir: 1 }} {filter}
    selected={selectedKey} onactivate={(r) => (selectedKey = key(r))} hint="Press Enter on a port for its actions."
    empty={inv ? 'No ports match.' : 'The first port inventory is still being read.'} />
  {#if selected}
    {@const x = exposure(selected)}
    <div class="port-actions" role="region" aria-label="Port {selected.Port} actions">
      <div class="grow">
        <b class="mono">{portAddress(selected)}</b> · {selected.Process ?? `PID ${selected.Pid}`}
        <div class="d">{x.detail}</div>
      </div>
      <button type="button" class="btn small" onclick={() => copy(selected)}>Copy address</button>
      {#if selected.Protocol === 'TCP listen'}
        <button type="button" class="btn small" onclick={() => browse(selected)}>Open http://localhost:{selected.Port}</button>
      {/if}
      <button type="button" class="btn small" onclick={(e) => inspect(selected, e.currentTarget)}>Inspect process</button>
    </div>
  {/if}
  <p class="hint">“This PC only” ports are bound to loopback. “All interfaces” and “Network address” ports can be reached by other devices unless Windows Firewall blocks them; the Firewall column shows its verdict from the inbound rules this account can read.</p>
  {#if inv?.Issues.length}<p class="hint">Not complete: {inv.Issues.join('; ')}</p>{/if}
</section>
