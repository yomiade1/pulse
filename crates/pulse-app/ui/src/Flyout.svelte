<script lang="ts">
  // The tray flyout: borderless, sized to its content, compact rows. It is created when the tray icon is
  // clicked and destroyed when it loses focus; the host shows it only after this page reports its height.
  import { tick } from 'svelte';
  import Spark from './components/Spark.svelte';
  import { api } from './lib/bridge';
  import { bytes, pct, rate } from './lib/format';
  import { hasGpu, type ViewId } from './lib/nav.svelte';
  import { StableScale } from './lib/scale';
  import { memoryPercent } from './lib/series';
  import { app } from './lib/state.svelte';

  let root: HTMLElement;
  const netScale = new StableScale();
  const diskScale = new StableScale();

  void app.start().then(async () => {
    await tick();
    await document.fonts?.ready;
    void api.flyoutReady(Math.ceil(root.getBoundingClientRect().height));
    root.querySelector<HTMLElement>('button')?.focus();
  });

  const s = $derived(app.snapshot);
  const pts = $derived(app.series);
  const total = $derived(s?.MemoryTotal.Value ?? null);
  const down = $derived(pts.map((p) => p.download));
  const disk = $derived(pts.map((p) => (p.diskRead == null && p.diskWrite == null ? null : (p.diskRead ?? 0) + (p.diskWrite ?? 0))));
  const netMax = $derived(netScale.update(down.slice(-60)));
  const diskMax = $derived(diskScale.update(disk.slice(-60)));
  const rows = $derived.by(() => {
    const r: { view: ViewId; label: string; color: string; value: string; data: (number | null)[]; max: number }[] = [
      { view: 'cpu', label: 'CPU', color: 'cpu', value: pct(s?.Cpu.Value), data: pts.map((p) => p.cpu), max: 100 },
      { view: 'memory', label: 'Memory', color: 'mem', value: bytes(s?.MemoryUsed.Value), data: pts.map((p) => memoryPercent(p, total)), max: 100 },
    ];
    if (hasGpu(s)) r.push({ view: 'gpu', label: 'GPU', color: 'gpu', value: pct(s?.Gpu?.Value), data: pts.map((p) => p.gpu), max: 100 });
    r.push({ view: 'network', label: 'Network', color: 'net', value: rate(s?.Download.Value), data: down, max: netMax });
    r.push({ view: 'storage', label: 'Disk', color: 'disk', value: rate((s?.DiskRead?.Value ?? 0) + (s?.DiskWrite?.Value ?? 0)), data: disk, max: diskMax });
    return r;
  });
  // The busiest apps keep their order while the pointer is over them so a click never lands on the wrong row.
  let hovering = $state(false);
  let shown: string[] = [];
  const top = $derived.by(() => {
    const apps = s?.Apps ?? [];
    const sorted = apps.toSorted((a, b) => (b.Cpu ?? -1) - (a.Cpu ?? -1)).slice(0, 4);
    if (hovering && shown.length) {
      const byId = new Map(apps.map((a) => [a.Identity, a]));
      const kept = shown.map((id) => byId.get(id)).filter((a) => a != null);
      if (kept.length) return kept;
    }
    shown = sorted.map((a) => a.Identity);
    return sorted;
  });

  function open(view: string | null) {
    void api.openMain(view);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape') void api.hideFlyout(); }} />

<div class="flyout" bind:this={root} role="dialog" aria-label="Pulse quick view">
  <header><b>Pulse</b><span class="muted small">{s ? `${s.Processes.length} processes` : 'Starting…'}</span></header>
  {#if app.blocked}
    <p class="hint">{app.blocked}</p>
  {:else}
    {#each rows as r (r.view)}
      <button type="button" class="frow c-{r.color}" onclick={() => open(r.view)} aria-label="{r.label} {r.value}, open {r.label}">
        <span class="k">{r.label}</span><span class="v num">{r.value}</span><Spark data={r.data} max={r.max} cls="fspark" />
      </button>
    {/each}
    <h3 id="fly-apps">Busiest apps</h3>
    <div role="list" aria-labelledby="fly-apps" onpointerenter={() => (hovering = true)} onpointerleave={() => (hovering = false)}>
      {#each top as a (a.Identity)}
        <div role="listitem">
          <button type="button" class="frow app" onclick={() => open('processes')}><span>{a.Name}</span><span class="num muted">{pct(a.Cpu)}</span></button>
        </div>
      {/each}
    </div>
  {/if}
  <footer>
    <button type="button" class="btn primary" onclick={() => open(null)}>Open Pulse</button>
    <button type="button" class="btn" onclick={() => open('settings')}>Settings</button>
    <span class="spacer"></span>
    <button type="button" class="btn ghost" onclick={() => void api.quit()}>Quit</button>
  </footer>
</div>
