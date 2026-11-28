<script lang="ts">
  // The explanation comes from the metric's own status (B7): a reading is never shown next to "no provider".
  import Empty from '../components/Empty.svelte';
  import MetricPage from '../components/MetricPage.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { pct } from '../lib/format';
  import { hasGpu } from '../lib/nav.svelte';
  import { summarise } from '../lib/scale';
  import { spanLabel } from '../lib/series';
  import { app } from '../lib/state.svelte';

  const s = $derived(app.snapshot);
  const g = $derived(s?.Gpu ?? null);
  const data = $derived(app.series.map((p) => p.gpu));
  const sum = $derived(summarise(data.slice(-60)));
</script>

{#if s && !hasGpu(s)}
  <ViewHead title="GPU" />
  <section class="panel">
    <Empty icon="gpu" title="No GPU reading on this PC">
      <p>Windows did not provide GPU engine counters{g ? `: ${g.Status}` : ''}. Pulse shows nothing rather than a made-up value. This section is hidden from the navigation while there is no reading.</p>
    </Empty>
  </section>
{:else}
  <MetricPage
    title="GPU"
    sub="Busiest GPU engine, from Windows performance counters"
    color="gpu"
    big={pct(g?.Value)}
    {data}
    max={100}
    top="100%"
    middle="50%"
    start={spanLabel(app.series)}
    label="GPU busiest engine: now {pct(sum.now)}, average {pct(sum.average)}, peak {pct(sum.peak)}"
    stats={[['Average', pct(sum.average)], ['Peak', pct(sum.peak)], ['Status', g?.Status ?? '—'], ['Source', g?.Source ?? '—']]}
  >
    <p class="muted small">Pulse reads overall GPU engine use only. It does not attribute GPU use to apps, and it does not read GPU memory or temperature.</p>
  </MetricPage>
{/if}
