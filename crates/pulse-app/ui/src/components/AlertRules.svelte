<script lang="ts">
  // Alert thresholds, durations, per-volume and per-app rules, and the quiet period. Every change saves the whole
  // rule set; the engine validates it and an error is shown under the section.
  import type { AlertRules, AppRule, Volume } from '../lib/types';

  let {
    rules, volumes, error = null, onchange,
  }: { rules: AlertRules; volumes: readonly Volume[]; error?: string | null; onchange: (next: AlertRules) => void } = $props();

  const DURATIONS = [30, 60, 120, 300, 600, 900, 1800];
  const COOLDOWNS = [5, 15, 30, 60, 120, 240, 1440];
  const dur = (s: number) => (s < 60 ? `${s} seconds` : s === 60 ? '1 minute' : `${s / 60} minutes`);
  const cool = (m: number) => (m < 60 ? `${m} minutes` : m === 60 ? '1 hour' : m === 1440 ? '24 hours' : `${m / 60} hours`);
  const withValue = (list: number[], v: number) => [...new Set([...list, v])].sort((a, b) => a - b);

  function set(mut: (r: AlertRules) => void) {
    const next: AlertRules = structuredClone($state.snapshot(rules)) as AlertRules;
    mut(next);
    onchange(next);
  }
  function num(e: Event): number | null {
    const v = (e.currentTarget as HTMLInputElement).value.trim();
    return v === '' ? null : Number(v);
  }

  const overrideOf = (root: string) => rules.VolumeOverrides.find((v) => v.Root.toLowerCase() === root.toLowerCase());
  function volumeMode(root: string, mode: string) {
    set((r) => {
      r.VolumeOverrides = r.VolumeOverrides.filter((v) => v.Root.toLowerCase() !== root.toLowerCase());
      if (mode === 'off') r.VolumeOverrides.push({ Root: root, Enabled: false, FreeGb: r.Volumes.FreeGb });
      else if (mode !== 'default') r.VolumeOverrides.push({ Root: root, Enabled: true, FreeGb: Number(mode) });
    });
  }
  const modeOf = (root: string) => {
    const o = overrideOf(root);
    return !o ? 'default' : !o.Enabled ? 'off' : String(o.FreeGb);
  };

  let newName = $state('');
  let newCpu = $state<number | null>(50);
  let newMem = $state<number | null>(null);
  function addApp(e: SubmitEvent) {
    e.preventDefault();
    const name = newName.trim();
    if (!name) return;
    const rule: AppRule = { Name: name, Enabled: true, CpuPercent: newCpu, MemoryMb: newMem, Seconds: 120 };
    set((r) => r.Apps.push(rule));
    newName = '';
  }
</script>

<div class="rules">
  {#if error}<p class="error-text pad" role="alert" id="rules-e">{error}</p>{/if}
  <fieldset class="opt rule">
    <legend>Machine CPU</legend>
    <label class="check"><input type="checkbox" checked={rules.Cpu.Enabled} onchange={(e) => set((r) => (r.Cpu.Enabled = e.currentTarget.checked))} /> Alert</label>
    <label>above <input type="number" min="1" max="100" step="1" value={rules.Cpu.Threshold} disabled={!rules.Cpu.Enabled}
      onchange={(e) => set((r) => (r.Cpu.Threshold = num(e) ?? 0))} aria-describedby={error ? 'rules-e' : undefined} /> %</label>
    <label>for <select value={String(rules.Cpu.Seconds)} disabled={!rules.Cpu.Enabled} onchange={(e) => set((r) => (r.Cpu.Seconds = Number(e.currentTarget.value)))}>
      {#each withValue(DURATIONS, rules.Cpu.Seconds) as d (d)}<option value={String(d)}>{dur(d)}</option>{/each}</select></label>
  </fieldset>
  <fieldset class="opt rule">
    <legend>Memory in use</legend>
    <label class="check"><input type="checkbox" checked={rules.Memory.Enabled} onchange={(e) => set((r) => (r.Memory.Enabled = e.currentTarget.checked))} /> Alert</label>
    <label>above <input type="number" min="1" max="100" step="1" value={rules.Memory.Threshold} disabled={!rules.Memory.Enabled}
      onchange={(e) => set((r) => (r.Memory.Threshold = num(e) ?? 0))} /> %</label>
    <label>for <select value={String(rules.Memory.Seconds)} disabled={!rules.Memory.Enabled} onchange={(e) => set((r) => (r.Memory.Seconds = Number(e.currentTarget.value)))}>
      {#each withValue(DURATIONS, rules.Memory.Seconds) as d (d)}<option value={String(d)}>{dur(d)}</option>{/each}</select></label>
  </fieldset>
  <fieldset class="opt rule">
    <legend>Free space on every volume</legend>
    <label class="check"><input type="checkbox" checked={rules.Volumes.Enabled} onchange={(e) => set((r) => (r.Volumes.Enabled = e.currentTarget.checked))} /> Alert</label>
    <label>below <input type="number" min="0" max="10000" step="1" value={rules.Volumes.FreeGb} disabled={!rules.Volumes.Enabled}
      onchange={(e) => set((r) => (r.Volumes.FreeGb = num(e) ?? 0))} /> GB</label>
  </fieldset>
  {#if volumes.length}
    <ul class="rows vol-rules" aria-label="Rules per volume">
      {#each volumes as v (v.Root)}
        <li class="row">
          <div class="grow"><span class="mono">{v.Root}</span>{#if v.Label}{" "}<span class="muted">{v.Label}</span>{/if}</div>
          <label class="sr-only" for="vol-{v.Root}">Rule for {v.Root}</label>
          <select id="vol-{v.Root}" value={modeOf(v.Root)} onchange={(e) => volumeMode(v.Root, e.currentTarget.value)}>
            <option value="default">Same as every volume</option>
            {#each withValue([1, 5, 10, 25, 50, 100], overrideOf(v.Root)?.Enabled ? overrideOf(v.Root)!.FreeGb : 10) as g (g)}<option value={String(g)}>Below {g} GB</option>{/each}
            <option value="off">No alert</option>
          </select>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="opt">
    <div class="grow"><label for="cooldown">Quiet period</label><div class="d">After an alert, the same alert is not repeated for this long.</div></div>
    <select id="cooldown" value={String(rules.CooldownMinutes)} onchange={(e) => set((r) => (r.CooldownMinutes = Number(e.currentTarget.value)))}>
      {#each withValue(COOLDOWNS, rules.CooldownMinutes) as c (c)}<option value={String(c)}>{cool(c)}</option>{/each}
    </select>
  </div>

  <h3 class="sub">Apps</h3>
  {#if rules.Apps.length}
    <ul class="rows" aria-label="App rules">
      {#each rules.Apps as a, i (a.Name + i)}
        <li class="row app-rule">
          <div class="grow"><span class="mono">{a.Name}</span>
            <span class="muted">{[a.CpuPercent != null ? `CPU above ${a.CpuPercent}%` : '', a.MemoryMb != null ? `memory above ${a.MemoryMb} MB` : ''].filter(Boolean).join(' or ')} for {dur(a.Seconds)}</span></div>
          <label class="check"><input type="checkbox" checked={a.Enabled} onchange={(e) => set((r) => (r.Apps[i].Enabled = e.currentTarget.checked))} /> On</label>
          <button type="button" class="btn ghost small" aria-label="Remove the rule for {a.Name}" onclick={() => set((r) => r.Apps.splice(i, 1))}>Remove</button>
        </li>
      {/each}
    </ul>
  {:else}
    <p class="hint">No app rules. Add one to hear when a program such as a dev server or a browser uses too much.</p>
  {/if}
  <form class="inline-input app-add" onsubmit={addApp} aria-label="Add an app rule">
    <label for="ar-name" class="sr-only">Program file</label>
    <input id="ar-name" bind:value={newName} placeholder="Program, such as node.exe" autocomplete="off" spellcheck="false" />
    <label>CPU above <input type="number" min="1" max="100" bind:value={newCpu} /> %</label>
    <label>or memory above <input type="number" min="1" bind:value={newMem} /> MB</label>
    <button type="submit" class="btn small">Add rule</button>
  </form>
</div>
