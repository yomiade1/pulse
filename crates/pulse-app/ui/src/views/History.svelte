<script lang="ts">
  import Chart from '../components/Chart.svelte';
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { bytes, dateTime, duration, pct, rate } from '../lib/format';
  import { niceCeil, summarise } from '../lib/scale';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { AppHistory, HistoryReport } from '../lib/types';

  type Range = '24' | '168' | '720';
  type Metric = 'cpu' | 'memory' | 'network';
  let range = $state<Range>('24');
  let metric = $state<Metric>('cpu');
  let report = $state.raw<HistoryReport | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  const hours = $derived(Number(range));
  const retention = $derived(app.settings?.RetentionDays ?? null);
  const label: Record<Range, string> = { '24': '24 hours', '168': '7 days', '720': '30 days' };

  $effect(() => {
    const h = hours;
    loading = true;
    api.history(h).then(
      (r) => { if (hours === h) { report = r; error = null; } },
      (e) => { error = message(e); },
    ).finally(() => (loading = false));
  });

  const memTotal = $derived(app.snapshot?.MemoryTotal.Value ?? null);
  const points = $derived(report?.system ?? []);
  const data = $derived(
    points.map((p) => metric === 'cpu' ? p.Cpu : metric === 'memory' ? (p.Memory != null && memTotal ? (p.Memory / memTotal) * 100 : null) : p.Download),
  );
  const data2 = $derived(metric === 'network' ? points.map((p) => p.Upload) : null);
  const sum = $derived(summarise(data));
  const isRate = $derived(metric === 'network');
  const max = $derived(isRate ? niceCeil(Math.max(0, ...data.filter((v): v is number => v != null), ...(data2 ?? []).filter((v): v is number => v != null))) : 100);
  const fmt = (v: number | null) => (isRate ? rate(v) : pct(v));
  const observed = $derived(points.reduce((a, p) => a + p.ObservedSeconds, 0));
  const coverage = $derived(hours > 0 ? Math.min(100, (observed / (hours * 3600)) * 100) : 0);
  const names: Record<Metric, string> = { cpu: 'CPU', memory: 'Memory in use', network: 'Download' };

  const columns: Column<AppHistory>[] = [
    { key: 'name', label: 'App', cls: 'name', value: (a) => a.Name, text: (a) => a.Name },
    { key: 'cpu', label: 'Average CPU', numeric: true, value: (a) => a.AverageCpu, text: (a) => (a.CpuPartialSeconds > 0 && a.AverageCpu != null ? `≥ ${pct(a.AverageCpu)}` : pct(a.AverageCpu)), bar: { value: (a) => a.AverageCpu, max: 25, color: 'cpu' } },
    { key: 'mem', label: 'Average memory', numeric: true, value: (a) => a.AveragePrivateBytes, text: (a) => bytes(a.AveragePrivateBytes) },
    { key: 'seen', label: 'Running for', numeric: true, value: (a) => a.CpuObservedSeconds, text: (a) => duration(a.CpuObservedSeconds) },
  ];

  async function exportCsv() {
    try {
      const path = await api.exportHistory(hours);
      toast(`Saved ${path.split(/[\\/]/).pop()} to Downloads.`, { action: { label: 'Show in folder', run: () => void api.revealPath(path) } });
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }
</script>

<ViewHead title="History" sub="Stored on this PC only{retention ? ` · kept for ${retention} days` : ''}">
  {#snippet tools()}
    <Segmented label="Reading" value={metric} onchange={(v) => (metric = v)} options={[{ value: 'cpu', label: 'CPU' }, { value: 'memory', label: 'Memory' }, { value: 'network', label: 'Network' }]} />
    <Segmented label="Period" value={range} onchange={(v) => (range = v)} options={[{ value: '24', label: '24 hours' }, { value: '168', label: '7 days' }, { value: '720', label: '30 days' }]} />
    <button type="button" class="btn" onclick={exportCsv}>Export CSV</button>
  {/snippet}
</ViewHead>

<section class="panel c-{metric === 'cpu' ? 'cpu' : metric === 'memory' ? 'mem' : 'net'}" aria-label="{names[metric]} history" aria-busy={loading}>
  {#if error}
    <p class="hint">{error}</p>
  {:else if report && points.length === 0}
    <p class="hint">No readings are stored for the last {label[range]} yet.</p>
  {:else}
    <Chart
      {data}
      {data2}
      {max}
      top={fmt(max)}
      middle={fmt(max / 2)}
      start={points.length ? dateTime(points[0].At) : `${label[range]} ago`}
      label="{names[metric]} over the last {label[range]}: average {fmt(sum.average)}, peak {fmt(sum.peak)}, lowest {fmt(sum.low)}"
    />
    <dl class="stats">
      <div><dt>Average</dt><dd class="num">{fmt(sum.average)}</dd></div>
      <div><dt>Peak</dt><dd class="num">{fmt(sum.peak)}</dd></div>
      <div><dt>Lowest</dt><dd class="num">{fmt(sum.low)}</dd></div>
      <div><dt>Observed</dt><dd class="num">{pct(coverage)} of the period</dd></div>
    </dl>
  {/if}
  {#if retention && hours / 24 > retention}<p class="hint">History is kept for {retention} days, so older parts of this period are empty.</p>{/if}
</section>

<section class="panel" aria-labelledby="happs-h">
  <header><h2 id="happs-h">Apps in this period</h2><div class="tools muted small">{report?.coverage ?? ''}</div></header>
  <DataTable label="Apps by average CPU" {columns} rows={report?.apps ?? []} key={(a) => a.Identity} sort={{ key: 'cpu', dir: -1 }} empty="No app usage is stored for this period yet." />
</section>
