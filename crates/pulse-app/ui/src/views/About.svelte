<script lang="ts">
  // Diagnostics live here instead of the main status line (U4).
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { count, dateTime } from '../lib/format';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { HealthReport } from '../lib/types';

  let h = $state.raw<HealthReport | null>(null);
  let error = $state<string | null>(null);
  $effect(() => {
    const load = () => api.healthReport().then((r) => { h = r; error = null; }, (e) => (error = message(e)));
    void load();
    const t = setInterval(load, 5000);
    return () => clearInterval(t);
  });
  const problems = $derived(h?.health ? h.health.split('; ') : []);
  const locked = $derived(Object.entries(app.policy.locked));
  const NAMES: Record<string, string> = {
    Integrations: 'Command line and MCP access', DetailedProcessAccess: 'Include process command lines',
    ProjectArguments: 'Match projects by command line', ProjectWorkingDirectories: 'Match projects by working folder',
    RedactCommandLines: 'Hide secrets in command lines', UpdatesEnabled: 'Check for updates', UpdateChannel: 'Update channel',
    AgentLogsEnabled: 'Coding-agent sessions', DockerEnabled: 'Docker Desktop containers',
  };
  let saving = $state(false);
  async function bundle() {
    saving = true;
    try {
      const path = await api.diagnosticsBundle();
      toast(`Diagnostics saved to ${path}`, { action: { label: 'Show', run: () => api.revealPath(path) } });
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      saving = false;
    }
  }
</script>

<ViewHead title="About & health" sub="Pulse {app.version} · protocol {h?.protocol ?? '—'}" />

{#if error}<p class="notice">{error}</p>{/if}
<section class="panel" aria-labelledby="st-h">
  <header><h2 id="st-h">Status</h2><div class="tools">{#if h}<span class="chip {problems.length ? 'warn' : 'ok'}">{problems.length ? 'Needs attention' : 'Healthy'}</span>{/if}</div></header>
  {#if problems.length}
    <ul class="rows">{#each problems as p (p)}<li class="row"><div class="grow">{p}</div></li>{/each}</ul>
  {:else}
    <p class="hint">Every collector is working.</p>
  {/if}
</section>

{#if h}
  <section class="panel" aria-labelledby="sample-h">
    <header><h2 id="sample-h">Latest reading</h2></header>
    <dl class="stats">
      <div><dt>Taken</dt><dd>{dateTime(h.sampledAt)}</dd></div>
      <div><dt>Interval</dt><dd class="num">{h.interval != null ? `${h.interval.toFixed(1)} s` : '—'}</dd></div>
      <div><dt>Processes</dt><dd class="num">{count(h.processes)}</dd></div>
      <div><dt>Memory not readable</dt><dd class="num">{count(h.processesWithoutMemory)}</dd></div>
      <div><dt>CPU not yet known</dt><dd class="num">{count(h.processesWithoutCpu)}</dd></div>
    </dl>
    <p class="hint">Windows does not let a normal user read every process (for example protected system services). Those show “—”, never a made-up zero.</p>
    {#if h.snapshotIssues.length || h.portIssues.length}
      <ul class="rows">{#each [...h.snapshotIssues, ...h.portIssues] as i (i)}<li class="row d"><div class="grow">{i}</div></li>{/each}</ul>
    {/if}
  </section>

  <section class="panel" aria-labelledby="files-h">
    <header><h2 id="files-h">Files and integrations</h2></header>
    <dl class="kv pad">
      <dt>Data folder</dt><dd><span class="mono">{h.dataDir}</span> <button type="button" class="btn ghost small" onclick={() => api.openDataFolder().catch((e) => toast(message(e), { tone: 'error' }))}>Open</button></dd>
      <dt>Error log</dt><dd class="mono">{h.errorLog}</dd>
      <dt>Integrations</dt><dd>{h.integrations ? `On · ${h.pipe ?? 'pipe name unavailable'}` : 'Off (no local pipe exists)'}</dd>
    </dl>
  </section>

  <section class="panel" aria-labelledby="pol-h">
    <header><h2 id="pol-h">Managed settings</h2></header>
    {#if locked.length}
      <ul class="rows">{#each locked as [field, scope] (field)}<li class="row"><div class="grow">{NAMES[field] ?? field}</div><span class="chip">{scope === 'machine' ? 'Computer policy' : 'User policy'}</span></li>{/each}</ul>
    {:else}
      <p class="hint">No setting is managed by policy on this PC.</p>
    {/if}
    {#if app.policy.ignored.length}
      <p class="hint">Policy values Pulse did not understand: {app.policy.ignored.join('; ')}</p>
    {/if}
  </section>

  <section class="panel" aria-labelledby="sup-h">
    <header><h2 id="sup-h">Support</h2></header>
    <div class="opt">
      <div class="grow"><div>Diagnostics file</div><div class="d">Saves a zip to Downloads with versions, health, policy, the error log, process actions Pulse took and your settings without project folders. No history, process names or command lines.</div></div>
      <button type="button" class="btn" disabled={saving} onclick={bundle}>Save diagnostics</button>
    </div>
    <p class="hint">Windows notifications: {app.notifications ? 'available' : 'not available (Pulse was not installed with an installer); alerts appear inside Pulse'}.</p>
  </section>

  {#if h.notices.length}
    <section class="panel" aria-labelledby="not-h">
      <header><h2 id="not-h">Messages since Pulse started</h2></header>
      <ul class="rows">{#each h.notices as n, i (i)}<li class="row"><div class="grow">{n}</div></li>{/each}</ul>
    </section>
  {/if}
{/if}
