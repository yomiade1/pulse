<script lang="ts">
  import MetricPage from '../components/MetricPage.svelte';
  import { rate } from '../lib/format';
  import { StableScale, summarise } from '../lib/scale';
  import { spanLabel } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const s = $derived(app.snapshot);
  const down = $derived(app.series.map((p) => p.download));
  const up = $derived(app.series.map((p) => p.upload));
  const scale = new StableScale();
  const max = $derived(scale.update([...down.slice(-60), ...up.slice(-60)]));
  const d = $derived(summarise(down.slice(-60)));
  const u = $derived(summarise(up.slice(-60)));
  const adapters = $derived((s?.Adapters ?? []).toSorted((a, b) => Number(b.Included) - Number(a.Included) || a.Name.localeCompare(b.Name)));
</script>

<MetricPage
  title="Network"
  sub={s?.Download.Source ?? 'All adapters that are up'}
  color="net"
  color2="cpu"
  big={rate(s?.Download.Value)}
  legend={['Download', 'Upload']}
  data={down}
  data2={up}
  {max}
  top={rate(max)}
  middle={rate(max / 2)}
  start={spanLabel(app.series)}
  label="Network: download now {rate(d.now)}, peak {rate(d.peak)}; upload now {rate(u.now)}, peak {rate(u.peak)}"
  stats={[['Download', rate(s?.Download.Value)], ['Upload', rate(s?.Upload.Value)], ['Peak download', rate(d.peak)], ['Peak upload', rate(u.peak)]]}
>
  <section class="panel" aria-labelledby="ad-h">
    <header><h2 id="ad-h">Adapters</h2><div class="tools muted small hide-s">Virtual adapters carry traffic already counted on a physical one, so they are left out of the totals</div></header>
    {#if adapters.length}
      <ul class="rows">
        {#each adapters as a (a.Name)}
          <li class="row">
            <span class="chip {a.Kind === 'physical' ? 'ok' : ''}">{a.Kind === 'physical' ? 'Physical' : 'Virtual'}</span>
            <div class="grow">
              <div class="t">{a.Name}</div>
              <div class="d">{a.Description} · {a.Included ? 'counted in totals' : 'not counted in totals'}</div>
            </div>
            <span class="num muted">↓ {rate(a.Download)} · ↑ {rate(a.Upload)}</span>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">No network adapter is up.</p>
    {/if}
  </section>
</MetricPage>
