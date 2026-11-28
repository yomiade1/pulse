<script lang="ts">
  import Empty from '../components/Empty.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { ago, dateTime } from '../lib/format';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';

  const on = $derived(!!app.settings?.AgentLogsEnabled);
  const inv = $derived(app.agents);
  const STATE: Record<string, { label: string; tone: string }> = {
    running: { label: 'Running', tone: 'ok' },
    idle: { label: 'Idle', tone: 'warn' },
    'not running': { label: 'Not running', tone: '' },
  };
  const stateOf = (s: string) => STATE[s] ?? { label: 'Unknown', tone: '' };
  const counts = $derived({
    running: (inv?.Sessions ?? []).filter((s) => s.State === 'running').length,
    idle: (inv?.Sessions ?? []).filter((s) => s.State === 'idle').length,
  });
  const sessions = $derived((inv?.Sessions ?? []).toSorted((a, b) => b.Modified.localeCompare(a.Modified)));
  async function enable() {
    const e = await app.configure({ AgentLogsEnabled: true });
    toast(e ? Object.values(e).join(' ') : 'Agent sessions turned on. You can turn this off in Settings.', { tone: e ? 'error' : 'info' });
  }
</script>

<ViewHead title="AI agents" sub={on && inv ? `${counts.running} running · ${counts.idle} idle · ${inv.Sessions.length} sessions found` : 'Coding-agent sessions found on this PC'} />

{#if !on}
  <section class="panel">
    <Empty icon="agents" title="See which coding agents have sessions here">
      <p>Pulse can list Claude Code and Codex sessions from their local session files. It reads session IDs, project folders and timestamps. It never reads prompts or responses.</p>
      <button type="button" class="btn primary" onclick={enable}>Turn on agent sessions</button>
    </Empty>
  </section>
{:else}
  <section class="panel" aria-label="Agent sessions">
    {#if sessions.length}
      <ul class="rows">
        {#each sessions as a (a.Provider + a.Id)}
          <li class="row">
            <span class="chip">{a.Provider}</span>
            <span class="chip {stateOf(a.State).tone}">{stateOf(a.State).label}</span>
            <div class="grow">
              <div class="t">{a.Project ?? 'No project folder recorded'}</div>
              <div class="d"><span class="mono">{a.Id}</span> · last written {ago(a.Modified)} ({dateTime(a.Modified)})</div>
            </div>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="hint">{inv ? 'No agent sessions were found.' : 'Looking for agent sessions…'}</p>
    {/if}
    <p class="hint">Running: a Claude Code or Codex process is working in the session’s folder and the session was written in the last two minutes. Idle: the process is there but the session has been quiet. Pulse reads only the working folder of those agent programs and session metadata, never prompts or responses.</p>
    {#if inv?.Issues.length}<p class="hint">{inv.Issues.join('; ')}</p>{/if}
  </section>
{/if}
