<script lang="ts">
  import { exposure } from '../lib/ports';
  import DataTable from '../components/DataTable.svelte';
  import Icon from '../components/Icon.svelte';
  import Meter from '../components/Meter.svelte';
  import Tile from '../components/Tile.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { appColumns, appKey } from '../lib/columns';
  import { bytes, count, pct, rate } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { hasBattery, hasGpu, router } from '../lib/nav.svelte';
  import { StableScale } from '../lib/scale';
  import { memoryPercent } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const s = $derived(app.snapshot);
  const pts = $derived(app.series);
  const netScale = new StableScale();
  const diskScale = new StableScale();
  const down = $derived(pts.map((p) => p.download));
  const diskRead = $derived(pts.map((p) => (p.diskRead == null && p.diskWrite == null ? null : (p.diskRead ?? 0) + (p.diskWrite ?? 0))));
  const netMax = $derived(netScale.update(down.slice(-60)));
  const diskMax = $derived(diskScale.update(diskRead.slice(-60)));
  const memTotal = $derived(s?.MemoryTotal.Value ?? null);
  const memPct = $derived(s?.MemoryUsed.Value != null && memTotal ? (s.MemoryUsed.Value / memTotal) * 100 : null);
  const top = $derived((s?.Apps ?? []).toSorted((a, b) => (b.Cpu ?? -1) - (a.Cpu ?? -1)).slice(0, 7));
  const exposed = $derived((app.ports?.Rows ?? []).filter((r) => exposure(r).open));
  const firewallKnown = $derived((app.ports?.Rows ?? []).some((r) => r.Firewall && r.Firewall.State !== 'unknown'));
  const exposedNames = $derived([...new Set(exposed.map((r) => `${r.Process ?? `PID ${r.Pid}`} :${r.Port}`))].slice(0, 3));
  const attention = $derived(app.insights.length > 0 || exposed.length > 0 || !!app.health);
</script>

<ViewHead title="Overview" sub={s ? `${count(s.Processes.length)} processes in ${count(s.Apps.length)} apps` : 'Waiting for the first reading…'} />

<div class="tiles">
  <Tile view="cpu" color="cpu" label="CPU" value={pct(s?.Cpu.Value)} sub={s?.CoreCpu ? `${s.CoreCpu.length} logical processors` : 'Processor use'} data={pts.map((p) => p.cpu)} max={100} />
  <Tile view="memory" color="mem" label="Memory" value={bytes(s?.MemoryUsed.Value)} sub={memPct != null && memTotal ? `${pct(memPct)} of ${bytes(memTotal, 0)} in use` : 'In use'} data={pts.map((p) => memoryPercent(p, memTotal))} max={100} />
  {#if hasGpu(s)}
    <Tile view="gpu" color="gpu" label="GPU" value={pct(s?.Gpu?.Value)} sub="Busiest engine" data={pts.map((p) => p.gpu)} max={100} />
  {/if}
  <Tile view="network" color="net" label="Network" value={rate(s?.Download.Value)} sub="↑ {rate(s?.Upload.Value)}" data={down} max={netMax} />
  <Tile view="storage" color="disk" label="Storage" value={bytes(s?.DiskFree.Value)} unit="free" sub={s?.DiskTotal.Value != null ? `of ${bytes(s.DiskTotal.Value, 0)} · ${s.DiskFree.Source}` : 'System volume'} data={diskRead} max={diskMax} />
</div>

<div class="cols">
  <section class="panel" aria-labelledby="busiest-h">
    <header><h2 id="busiest-h">Busiest apps</h2><div class="tools"><button type="button" class="btn ghost" onclick={() => router.go('processes')}>View all</button></div></header>
    <DataTable
      label="Busiest apps"
      columns={[appColumns.name, appColumns.cpu, appColumns.memory]}
      rows={top}
      key={appKey}
      sort={{ key: 'cpu', dir: -1 }}
      selected={app.target?.kind === 'app' ? app.target.identity : null}
      onactivate={(r, el) => openInspector({ kind: 'app', identity: r.Identity }, el)}
      empty="No apps have been measured yet."
    />
  </section>

  <div class="stackcol">
    <section class="panel" aria-labelledby="attention-h">
      <header><h2 id="attention-h">Needs attention</h2></header>
      {#if exposed.length}
        <div class="insight">
          <span class="chip warn"><Icon name="warn" />Exposed</span>
          <p><b>{exposed.length === 1 ? '1 port accepts' : `${exposed.length} ports accept`} connections from your network{firewallKnown ? ' (Windows Firewall lets them through)' : ''}.</b>
            <span class="muted">{exposedNames.join(', ')}{exposed.length > 3 ? ' and others' : ''}.</span>
            <button type="button" class="btn ghost small" onclick={() => router.go('ports')}>Review ports</button></p>
        </div>
      {/if}
      {#each app.insights as i (i)}
        <div class="insight"><span class="chip warn"><Icon name="warn" />Alert</span><p>{i}</p></div>
      {/each}
      {#if app.health}
        <div class="insight"><span class="chip warn"><Icon name="warn" />Readings</span><p>Some readings are unavailable. <button type="button" class="btn ghost small" onclick={() => router.go('about')}>See details</button></p></div>
      {/if}
      {#if !attention}
        <div class="insight"><span class="chip ok"><Icon name="check" />Healthy</span><p class="muted">No sustained high CPU or memory, and every volume has more than 10 GB free.</p></div>
      {/if}
    </section>

    {#if hasBattery(s) && s}
      <section class="panel c-batt" aria-labelledby="battery-h">
        <header><h2 id="battery-h">Battery</h2><div class="tools muted">{s.PowerState}</div></header>
        <div class="pad">
          <div class="big"><b class="num">{pct(s.Battery.Value)}</b></div>
          <div class="mt10"><Meter value={(s.Battery.Value ?? 0) / 100} color="batt" label="Battery charge" /></div>
        </div>
      </section>
    {/if}
  </div>
</div>
