<script lang="ts">
  import DataTable from '../components/DataTable.svelte';
  import MetricPage from '../components/MetricPage.svelte';
  import { appColumns, appKey } from '../lib/columns';
  import { bytes, pct } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { summarise } from '../lib/scale';
  import { memoryPercent, spanLabel } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const s = $derived(app.snapshot);
  const total = $derived(s?.MemoryTotal.Value ?? null);
  const used = $derived(s?.MemoryUsed.Value ?? null);
  const data = $derived(app.series.map((p) => memoryPercent(p, total)));
  const sum = $derived(summarise(data.slice(-60)));
  const inUse = $derived(used != null && total ? used / total : null);
</script>

<MetricPage
  title="Memory"
  sub={total ? `${bytes(total, 0)} physical memory` : 'Physical memory'}
  color="mem"
  big={bytes(used)}
  {data}
  max={100}
  top="100%"
  middle="50%"
  start={spanLabel(app.series)}
  label="Memory in use: now {pct(sum.now)}, average {pct(sum.average)}, peak {pct(sum.peak)} of physical memory"
  stats={[['In use', pct(inUse == null ? null : inUse * 100)], ['Available', bytes(used != null && total ? total - used : null)], ['Total', bytes(total)], ['Peak', pct(sum.peak)]]}
>
  <section class="panel" aria-labelledby="comp-h">
    <header><h2 id="comp-h">In use and available</h2></header>
    <div class="pad">
      <div class="stack" role="img" aria-label="{pct(inUse == null ? null : inUse * 100)} in use, the rest available">
        <i class="c-mem fill" style:flex-basis="{(inUse ?? 0) * 100}%"></i>
      </div>
      <div class="legend mt10" aria-hidden="true"><span class="c-mem"><i></i>In use</span><span class="c-muted"><i></i>Available</span></div>
      <p class="muted small mt8">App memory below is private memory (what each app has committed for itself), so it does not add up to the total in use.</p>
    </div>
  </section>
  <section class="panel" aria-labelledby="mem-apps-h">
    <header><h2 id="mem-apps-h">Apps using memory</h2></header>
    <DataTable label="Apps by memory" columns={[appColumns.name, appColumns.memory, appColumns.cpu, appColumns.processes]} rows={s?.Apps ?? []} key={appKey}
      sort={{ key: 'memory', dir: -1 }} onactivate={(r, el) => openInspector({ kind: 'app', identity: r.Identity }, el)} />
  </section>
</MetricPage>
