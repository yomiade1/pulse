<script lang="ts">
  // Changes apply as they are made; a value that cannot be used is explained next to its control (U5).
  import AlertRulesEditor from '../components/AlertRules.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import Switch from '../components/Switch.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { dateTime } from '../lib/format';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { Settings } from '../lib/types';

  const s = $derived(app.settings);
  let errors = $state<Record<string, string>>({});
  let path = $state('');
  let startupBusy = $state(false);

  async function set(patch: Partial<Settings>, done?: string) {
    const e = await app.configure(patch);
    const keys = Object.keys(patch);
    const next = { ...errors };
    for (const k of keys) delete next[k];
    delete next[''];
    if (e) Object.assign(next, e);
    errors = next;
    if (!e && done) toast(done);
    return !e;
  }

  async function startup(on: boolean) {
    startupBusy = true;
    try {
      app.startup = await api.setStartup(on);
    } catch (e) {
      errors = { ...errors, startup: message(e) };
    } finally {
      startupBusy = false;
    }
  }

  async function addTyped() {
    const p = path.trim();
    if (!p) return;
    if (await set({ ProjectRoots: [...(s?.ProjectRoots ?? []), p] })) path = '';
  }
  async function pick() {
    try {
      const f = await api.pickProjectFolder();
      if (f) await set({ ProjectRoots: [...(s?.ProjectRoots ?? []), f] });
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }
  const m = (f: keyof Settings) => app.managed(f);
  const u = $derived(app.update);
  let checking = $state(false);
  async function checkNow() {
    checking = true;
    try {
      app.update = await api.checkUpdates();
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      checking = false;
    }
  }
  async function install() {
    try {
      await api.installUpdate();
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }
  const updateText = $derived.by(() => {
    if (!u || !s) return '';
    switch (u.state) {
      case 'off': return 'Update checks are off.';
      case 'unconfigured': return u.message ?? 'This build cannot install updates.';
      case 'checking': return 'Checking…';
      case 'available': return `Pulse ${u.availableVersion} is available.`;
      case 'installing': return 'Downloading and verifying the update. Pulse restarts when it is installed.';
      case 'current': return u.message ?? `Pulse ${u.currentVersion} is up to date${u.checkedAt ? ` (checked ${dateTime(u.checkedAt)})` : ''}.`;
      case 'error': return u.message ?? 'The last check failed.';
      default: return u.checkedAt ? `Last checked ${dateTime(u.checkedAt)}.` : 'Not checked yet.';
    }
  });
  const channels = [{ value: 'stable', label: 'Stable' }, { value: 'beta', label: 'Beta' }];
  const themes = [{ value: 'System', label: 'System' }, { value: 'Light', label: 'Light' }, { value: 'Dark', label: 'Dark' }];
</script>

<ViewHead title="Settings" sub="Changes save as you make them" />

{#if s}
  <div class="set">
    {#if errors['']}<p class="notice" role="alert">{errors['']}</p>{/if}
    <section class="panel" aria-labelledby="g-h">
      <header><h2 id="g-h">General</h2></header>
      <div class="opt">
        <div class="grow"><div id="theme-l">Appearance</div><div class="d">System follows your Windows light or dark mode</div></div>
        <Segmented label="Appearance" value={s.Theme} options={themes} onchange={(v) => set({ Theme: v })} />
      </div>
      <Switch checked={app.startup.enabled} disabled={startupBusy} label="Start Pulse when I sign in"
        description={app.startup.otherProgram ? `Currently starts another program (${app.startup.otherProgram}); turning this on replaces it.` : 'Starts in the notification area without opening a window'}
        onchange={startup} />
      {#if errors.startup}<p class="error-text pad">{errors.startup}</p>{/if}
      <div class="opt">
        <div class="grow"><label for="interval">Update speed</label><div class="d">How often Pulse takes a reading. Faster updates use slightly more CPU.</div>
          {#if errors.IntervalSeconds}<p class="error-text" id="interval-e">{errors.IntervalSeconds}</p>{/if}</div>
        <select id="interval" value={String(s.IntervalSeconds)} aria-describedby={errors.IntervalSeconds ? 'interval-e' : undefined}
          onchange={(e) => set({ IntervalSeconds: Number(e.currentTarget.value) })}>
          {#each [1, 2, 3, 5, 10] as n (n)}<option value={String(n)}>{n === 1 ? '1 second' : `${n} seconds`}</option>{/each}
        </select>
      </div>
    </section>

    <section class="panel" aria-labelledby="a-h">
      <header><h2 id="a-h">Alerts</h2></header>
      <Switch checked={s.Alerts} label="Tell me about sustained problems"
        description={app.notifications
          ? 'As Windows notifications with an Open button, and in Needs attention.'
          : 'Inside Pulse and in Needs attention. Windows notifications need Pulse to be installed with its installer.'}
        onchange={(v) => set({ Alerts: v })} />
      <AlertRulesEditor rules={s.AlertRules} volumes={app.snapshot?.Volumes ?? []} error={errors.AlertRules ?? null}
        onchange={(r) => set({ AlertRules: r })} />
    </section>

    <section class="panel" aria-labelledby="p-h">
      <header><h2 id="p-h">Privacy and integrations</h2><div class="tools"><span class="chip ok"><Icon name="shield" />Nothing leaves this PC</span></div></header>
      <Switch checked={s.Integrations} managed={m('Integrations')} label="Command line and MCP access"
        description="Lets programs running as you, including AI assistants, read live metrics, process names and ports through the pulse command. Read-only."
        onchange={(v) => set({ Integrations: v }, v ? 'Command line and MCP access is on.' : 'Command line and MCP access is off.')} />
      <Switch checked={s.DetailedProcessAccess} managed={m('DetailedProcessAccess')} disabled={!s.Integrations} label="Include process command lines"
        description="Lets those programs read command lines too. Command lines can contain passwords and tokens, and an AI assistant may send them to its provider. Each read is logged."
        onchange={(v) => set({ DetailedProcessAccess: v }, v ? 'Command lines are now available to command line and MCP clients.' : undefined)} />
      <Switch checked={s.RedactCommandLines} managed={m('RedactCommandLines')} label="Hide secrets in command lines"
        description="Replaces obvious passwords, tokens and keys with [redacted], in Pulse and for integrations."
        onchange={(v) => set({ RedactCommandLines: v })} />
      <Switch checked={s.DockerEnabled} managed={m('DockerEnabled')} label="Docker Desktop containers" description="Reads the container list from the local Docker engine" onchange={(v) => set({ DockerEnabled: v })} />
      <Switch checked={s.AgentLogsEnabled} managed={m('AgentLogsEnabled')} label="Coding-agent sessions" description="Reads session IDs, folders and timestamps from Claude Code and Codex session files. Never prompts or responses." onchange={(v) => set({ AgentLogsEnabled: v })} />
    </section>

    <section class="panel" aria-labelledby="pr-h">
      <header><h2 id="pr-h">Projects</h2><div class="tools"><button type="button" class="btn small" onclick={pick}>Choose folder…</button></div></header>
      {#if s.ProjectRoots?.length}
        <ul class="roots" aria-label="Project folders">
          {#each s.ProjectRoots as r (r)}
            <li><span class="mono">{r}</span><button type="button" class="btn ghost small" aria-label="Remove {r}" onclick={() => set({ ProjectRoots: (s.ProjectRoots ?? []).filter((x) => x !== r) })}>Remove</button></li>
          {/each}
        </ul>
      {/if}
      <form class="inline-input" onsubmit={(e) => { e.preventDefault(); void addTyped(); }}>
        <label for="root-input" class="sr-only">Project folder path</label>
        <input id="root-input" bind:value={path} placeholder="Or type a folder, such as C:\src\app" autocomplete="off" spellcheck="false"
          aria-invalid={!!errors.ProjectRoots} aria-describedby={errors.ProjectRoots ? 'root-e' : undefined} />
        <button type="submit" class="btn small">Add</button>
      </form>
      {#if errors.ProjectRoots}<p class="error-text pad" id="root-e" role="alert">{errors.ProjectRoots}</p>{/if}
      <Switch checked={s.ProjectWorkingDirectories} managed={m('ProjectWorkingDirectories')} label="Also match by working folder"
        description="Counts a process as part of a project when it was started in a folder inside it (terminals, dev servers, build tools). Reads each process's working folder locally, like command lines; each scan is logged."
        onchange={(v) => set({ ProjectWorkingDirectories: v })} />
      <Switch checked={s.ProjectArguments} managed={m('ProjectArguments')} label="Also match by command line"
        description="Counts a process as part of a project when its command line names a file inside the folder (for example node or python scripts). Reads command lines locally; they are not stored."
        onchange={(v) => set({ ProjectArguments: v })} />
    </section>

    <section class="panel" aria-labelledby="u-h">
      <header><h2 id="u-h">Updates</h2></header>
      <Switch checked={s.UpdatesEnabled} managed={m('UpdatesEnabled')} label="Check for updates"
        description="Once a day Pulse asks GitHub Releases whether a newer version exists. Nothing is installed until you choose Install."
        onchange={(v) => set({ UpdatesEnabled: v })} />
      <div class="opt">
        <div class="grow"><div>Channel{#if m('UpdateChannel')} <span class="chip managed">Managed by your organization</span>{/if}</div><div class="d">Beta also offers release candidates before they become stable releases.</div></div>
        <Segmented label="Update channel" value={s.UpdateChannel} options={channels} disabled={m('UpdateChannel') || !s.UpdatesEnabled} onchange={(v) => set({ UpdateChannel: v })} />
      </div>
      <div class="opt">
        <div class="grow"><div role="status" class="update-state">{updateText}</div>
          {#if u?.state === 'available' && u.notes}<div class="d">{u.notes}</div>{/if}</div>
        {#if u?.state === 'available'}
          <button type="button" class="btn primary" onclick={install}>Install and restart</button>
        {:else}
          <button type="button" class="btn" disabled={!s.UpdatesEnabled || checking || u?.state === 'unconfigured' || u?.state === 'installing'} onclick={checkNow}>Check now</button>
        {/if}
      </div>
    </section>

    <section class="panel" aria-labelledby="d-h">
      <header><h2 id="d-h">Data</h2></header>
      <div class="opt">
        <div class="grow"><label for="retention">Keep history for</label><div class="d">Older readings are deleted automatically.</div>
          {#if errors.RetentionDays}<p class="error-text" id="ret-e">{errors.RetentionDays}</p>{/if}</div>
        <select id="retention" value={String(s.RetentionDays)} aria-describedby={errors.RetentionDays ? 'ret-e' : undefined}
          onchange={(e) => set({ RetentionDays: Number(e.currentTarget.value) })}>
          {#each [...new Set([7, 14, 30, 90, 180, 365, s.RetentionDays])].sort((a, b) => a - b) as d (d)}<option value={String(d)}>{d} days</option>{/each}
        </select>
      </div>
      <div class="opt">
        <div class="grow"><div>Data folder</div><div class="d">Settings, history and logs are stored here.</div></div>
        <button type="button" class="btn" onclick={() => api.openDataFolder().catch((e) => toast(message(e), { tone: 'error' }))}>Open folder</button>
      </div>
    </section>
  </div>
{:else}
  <p class="muted">Settings are not available while Pulse is not monitoring.</p>
{/if}
