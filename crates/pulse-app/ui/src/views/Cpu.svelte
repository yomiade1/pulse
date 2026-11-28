<script lang="ts">
  import DataTable from '../components/DataTable.svelte';
  import MetricPage from '../components/MetricPage.svelte';
  import { appColumns, appKey } from '../lib/columns';
  import { count, pct } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { summarise } from '../lib/scale';
  import { spanLabel } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const s = $derived(app.snapshot);
  const data = $derived(app.series.map((p) => p.cpu));
  const sum = $derived(summarise(data.slice(-60)));
  const cores = $derived(s?.CoreCpu ?? []);
  const threads = $derived((s?.Processes ?? []).reduce((a, p) => a + (p.Threads ?? 0), 0));
</script>

<MetricPage
  title="CPU"
  sub={cores.length ? `${cores.length} logical processors` : 'Processor use across all cores'}
  color="cpu"
  big={pct(s?.Cpu.Value)}
  {data}
  max={100}
  top="100%"
  middle="50%"
  start={spanLabel(app.series)}
  label="CPU use over the last {spanLabel(app.series).replace(' ago', '') || 'moments'}: now {pct(sum.now)}, average {pct(sum.average)}, peak {pct(sum.peak)}"
  stats={[['Average', pct(sum.average)], ['Peak', pct(sum.peak)], ['Processes', count(s?.Processes.length)], ['Threads', count(threads)]]}
>
  {#if cores.length}
    <section class="panel" aria-labelledby="cores-h">
      <header><h2 id="cores-h">Logical processors</h2></header>
      <div class="pad">
        <ul class="cores">
          {#each cores as c, i (i)}
            <li class="core" aria-label="Processor {i}: {pct(c.Value)}">
              <span class="muted" aria-hidden="true">{i}</span><b class="num" aria-hidden="true">{pct(c.Value)}</b>
              <i class="bar-fill" style:transform="scaleX({(c.Value ?? 0) / 100})"></i>
            </li>
          {/each}
        </ul>
      </div>
    </section>
  {/if}
  <section class="panel" aria-labelledby="cpu-apps-h">
    <header><h2 id="cpu-apps-h">Apps using the CPU</h2></header>
    <DataTable label="Apps by CPU" columns={[appColumns.name, appColumns.cpu, appColumns.memory, appColumns.processes]} rows={s?.Apps ?? []} key={appKey}
      sort={{ key: 'cpu', dir: -1 }} onactivate={(r, el) => openInspector({ kind: 'app', identity: r.Identity }, el)} />
  </section>
</MetricPage>
