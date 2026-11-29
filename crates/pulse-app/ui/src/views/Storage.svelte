<script lang="ts">
  import Meter from '../components/Meter.svelte';
  import MetricPage from '../components/MetricPage.svelte';
  import { bytes, rate } from '../lib/format';
  import { StableScale, summarise } from '../lib/scale';
  import { spanLabel } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const LOW = 10 * 1024 ** 3;
  const s = $derived(app.snapshot);
  const read = $derived(app.series.map((p) => p.diskRead));
  const write = $derived(app.series.map((p) => p.diskWrite));
  const scale = new StableScale();
  const max = $derived(scale.update([...read.slice(-60), ...write.slice(-60)]));
  const r = $derived(summarise(read.slice(-60)));
  const w = $derived(summarise(write.slice(-60)));
  const volumes = $derived((s?.Volumes ?? []).toSorted((a, b) => Number(b.System) - Number(a.System) || a.Root.localeCompare(b.Root)));
</script>

<MetricPage
  title="Storage"
  sub="Read and write activity across physical disks"
  color="disk"
  big={rate(s?.DiskRead?.Value)}
  legend={['Read', 'Write']}
  data={read}
  data2={write}
  {max}
  top={rate(max)}
  middle={rate(max / 2)}
  start={spanLabel(app.series)}
  label="Disk activity: read now {rate(r.now)}, peak {rate(r.peak)}; write now {rate(w.now)}, peak {rate(w.peak)}"
  stats={[['Read', rate(s?.DiskRead?.Value)], ['Write', rate(s?.DiskWrite?.Value)], ['Peak read', rate(r.peak)], ['Peak write', rate(w.peak)]]}
>
  <section class="panel" aria-labelledby="vol-h">
    <header><h2 id="vol-h">Volumes</h2></header>
    {#if volumes.length}
      <ul class="rows">
        {#each volumes as v (v.Root)}
          {@const used = v.Free != null && v.Total ? 1 - v.Free / v.Total : null}
          {@const low = v.Free != null && v.Free < LOW}
          <li class="row">
            <div class="grow">
              <div class="t">{v.Label ? `${v.Label} (${v.Root.replace(/\\$/, '')})` : v.Root}</div>
              <div class="d">{v.FileSystem ?? 'Unknown file system'}{v.System ? ' · Windows' : ''} · {v.Free != null ? `${bytes(v.Free)} free of ${bytes(v.Total)}` : v.Status}</div>
              <div class="mt6"><Meter value={used} color={low ? 'crit' : 'disk'} label="{v.Root} space used" /></div>
            </div>
            {#if low}<span class="chip crit">{Math.round((used ?? 0) * 100)}% · low</span>{:else if used != null}<b class="num">{Math.round(used * 100)}%</b>{/if}
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">No fixed volumes were reported.</p>
    {/if}
  </section>
</MetricPage>
