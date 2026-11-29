<script lang="ts">
  // Stored history: a preset period, or any span selected by dragging across the chart (or with the zoom
  // buttons, for the keyboard). The apps table and the per-app chart follow the shown span.
  import Chart from '../components/Chart.svelte';
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Segmented from '../components/Segmented.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { bytes, dateTime, duration, pct, rate } from '../lib/format';
  import { densify, pan, selection, zoom, type Range } from '../lib/history';
  import { niceCeil, summarise } from '../lib/scale';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { AppHistory, AppHourPoint, HistoryPoint } from '../lib/types';

  type Preset = '24' | '168' | '720';
  type Metric = 'cpu' | 'memory' | 'network';
  interface Shown { range: Range; bucket: number; points: HistoryPoint[]; apps: AppHistory[]; coverage: string }
  let preset = $state<Preset>('24');
  let metric = $state<Metric>('cpu');
  let zoomed = $state.raw<Range | null>(null);
  let shown = $state.raw<Shown | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let picked = $state.raw<AppHistory | null>(null);
  let series = $state.raw<AppHourPoint[]>([]);
  const hours = $derived(Number(preset));
  const retention = $derived(app.settings?.RetentionDays ?? 30);
  const label: Record<Preset, string> = { '24': '24 hours', '168': '7 days', '720': '30 days' };

  $effect(() => {
    const h = hours;
    const z = zoomed;
    const now = Date.now();
    loading = true;
    const done = (s: Shown) => { if (hours === h && zoomed === z) { shown = s; error = null; } };
    const fail = (e: unknown) => { error = message(e); };
    const request = z
      ? api.historyRange(z.from, z.to).then((r) => done({ range: { from: r.from, to: r.to }, bucket: r.bucketMinutes, points: r.system, apps: r.apps, coverage: r.coverage }))
      : api.history(h).then((r) => done({ range: { from: now - h * 3_600_000, to: now }, bucket: r.bucketMinutes, points: r.system, apps: r.apps, coverage: r.coverage }));
    request.catch(fail).finally(() => (loading = false));
  });

  $effect(() => {
    const a = picked;
    const s = shown;
    if (!a || !s) { series = []; return; }
    api.appHistory(a.Identity, s.range.from, s.range.to).then((r) => { if (picked === a) series = r; }, () => (series = []));
  });

  const memTotal = $derived(app.snapshot?.MemoryTotal.Value ?? null);
  const range = $derived(shown?.range ?? { from: Date.now() - hours * 3_600_000, to: Date.now() });
  const points = $derived(shown?.points ?? []);
  const pick = (p: HistoryPoint) => metric === 'cpu' ? p.Cpu : metric === 'memory' ? (p.Memory != null && memTotal ? (p.Memory / memTotal) * 100 : null) : p.Download;
  const data = $derived(shown ? densify(points, range, shown.bucket, pick) : []);
  const data2 = $derived(metric === 'network' && shown ? densify(points, range, shown.bucket, (p) => p.Upload) : null);
  const sum = $derived(summarise(data));
  const isRate = $derived(metric === 'network');
  const max = $derived(isRate ? niceCeil(Math.max(0, ...data.filter((v): v is number => v != null), ...(data2 ?? []).filter((v): v is number => v != null))) : 100);
  const fmt = (v: number | null) => (isRate ? rate(v) : pct(v));
  const observed = $derived(points.reduce((a, p) => a + p.ObservedSeconds, 0));
  const span = $derived(range.to - range.from);
  const coverage = $derived(span > 0 ? Math.min(100, (observed * 1000 / span) * 100) : 0);
  const names: Record<Metric, string> = { cpu: 'CPU', memory: 'Memory in use', network: 'Download' };
  const periodText = $derived(zoomed ? `${dateTime(range.from)} to ${dateTime(range.to)}` : `the last ${label[preset]}`);

  function select(f0: number, f1: number) {
    const r = selection(f0, f1, range);
    if (r) setZoom(r);
  }
  function setZoom(r: Range | null) {
    zoomed = r;
    picked = null;
  }
  const now = () => Date.now();
  const limit = $derived(Math.max(1, retention));

  const appSeries = $derived(picked ? densify(series.map((p) => ({ At: p.at, Cpu: p.cpu, Memory: p.privateBytes, Download: null, Upload: null, ObservedSeconds: p.observedSeconds })), range, 60, (p) => p.Cpu) : []);
  const appSum = $derived(summarise(appSeries));
  const appMax = $derived(Math.max(5, Math.ceil((appSum.peak ?? 0) / 5) * 5));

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

<ViewHead title="History" sub="Stored on this PC only{app.settings ? ` · kept for ${retention} days` : ''}">
  {#snippet tools()}
    <Segmented label="Reading" value={metric} onchange={(v) => (metric = v)} options={[{ value: 'cpu', label: 'CPU' }, { value: 'memory', label: 'Memory' }, { value: 'network', label: 'Network' }]} />
    <Segmented label="Period" value={zoomed ? ('' as Preset) : preset} onchange={(v) => { preset = v; setZoom(null); }} options={[{ value: '24', label: '24 hours' }, { value: '168', label: '7 days' }, { value: '720', label: '30 days' }]} />
    <button type="button" class="btn" onclick={exportCsv}>Export CSV</button>
  {/snippet}
</ViewHead>

<section class="panel c-{metric === 'cpu' ? 'cpu' : metric === 'memory' ? 'mem' : 'net'}" aria-label="{names[metric]} history" aria-busy={loading}>
  {#if error}
    <p class="hint">{error}</p>
  {:else if shown && points.length === 0}
    <p class="hint">No readings are stored for {periodText} yet.</p>
  {:else}
    <Chart
      {data}
      {data2}
      {max}
      fill
      onselect={select}
      top={fmt(max)}
      middle={fmt(max / 2)}
      start={dateTime(range.from)}
      end={zoomed ? dateTime(range.to) : 'now'}
      label="{names[metric]} for {periodText}: average {fmt(sum.average)}, peak {fmt(sum.peak)}, lowest {fmt(sum.low)}"
    />
    <div class="zoombar">
      <span class="grow muted small" aria-live="polite">{zoomed ? `Showing ${periodText}.` : 'Drag across the chart to zoom in.'}</span>
      <button type="button" class="btn small" onclick={() => setZoom(pan(range, -0.5, now(), limit))}>Earlier</button>
      <button type="button" class="btn small" disabled={!zoomed} onclick={() => setZoom(pan(range, 0.5, now(), limit))}>Later</button>
      <button type="button" class="btn small" onclick={() => setZoom(zoom(range, 0.5, now(), limit))}>Zoom in</button>
      <button type="button" class="btn small" onclick={() => setZoom(zoom(range, 2, now(), limit))}>Zoom out</button>
      <button type="button" class="btn small" disabled={!zoomed} onclick={() => setZoom(null)}>Reset</button>
    </div>
    <dl class="stats">
      <div><dt>Average</dt><dd class="num">{fmt(sum.average)}</dd></div>
      <div><dt>Peak</dt><dd class="num">{fmt(sum.peak)}</dd></div>
      <div><dt>Lowest</dt><dd class="num">{fmt(sum.low)}</dd></div>
      <div><dt>Observed</dt><dd class="num">{pct(coverage)} of the period</dd></div>
    </dl>
  {/if}
  {#if !zoomed && hours / 24 > retention}<p class="hint">History is kept for {retention} days, so older parts of this period are empty.</p>{/if}
</section>

<section class="panel" aria-labelledby="happs-h">
  <header><h2 id="happs-h">Apps in this period</h2><div class="tools muted small">{shown?.coverage ?? ''}</div></header>
  <DataTable label="Apps by average CPU" {columns} rows={shown?.apps ?? []} key={(a) => a.Identity} sort={{ key: 'cpu', dir: -1 }}
    selected={picked?.Identity ?? null} onactivate={(a) => (picked = picked?.Identity === a.Identity ? null : a)}
    hint="Press Enter on an app to see its hourly history." empty="No app usage is stored for this period yet." />
  {#if picked}
    <div class="app-series c-cpu" role="region" aria-label="{picked.Name} hourly history">
      <Chart data={appSeries} max={appMax} fill top={pct(appMax)} middle={pct(appMax / 2)} start={dateTime(range.from)} end={zoomed ? dateTime(range.to) : 'now'}
        label="{picked.Name} CPU per hour for {periodText}: average {pct(appSum.average)}, peak {pct(appSum.peak)}" />
      <p class="hint">{picked.Name}: hourly averages of CPU (share of the whole PC); average memory {bytes(picked.AveragePrivateBytes)}.</p>
    </div>
  {/if}
</section>
