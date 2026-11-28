<script lang="ts">
  import Empty from '../components/Empty.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { ago, dateTime } from '../lib/format';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';

  const on = $derived(!!app.settings?.AgentLogsEnabled);
  const inv = $derived(app.agents);
  const sessions = $derived((inv?.Sessions ?? []).toSorted((a, b) => b.Modified.localeCompare(a.Modified)));
  async function enable() {
    const e = await app.configure({ AgentLogsEnabled: true });
    toast(e ? Object.values(e).join(' ') : 'Agent sessions turned on. You can turn this off in Settings.', { tone: e ? 'error' : 'info' });
  }
</script>

<ViewHead title="AI agents" sub="Coding-agent sessions found on this PC" />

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
    <p class="hint">Pulse reads session metadata only, so it cannot tell whether an agent is working right now; a recent “last written” time is the best sign.</p>
    {#if inv?.Issues.length}<p class="hint">{inv.Issues.join('; ')}</p>{/if}
  </section>
{/if}
