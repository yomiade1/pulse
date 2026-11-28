<script lang="ts">
  import DataTable, { type Column } from '../components/DataTable.svelte';
  import Empty from '../components/Empty.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { bytes, pct } from '../lib/format';
  import { openInspector } from '../lib/inspect';
  import { router } from '../lib/nav.svelte';
  import { app } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { ProjectProcess } from '../lib/types';

  const roots = $derived(app.settings?.ProjectRoots ?? []);
  const inv = $derived(app.projects);
  const byRoot = $derived(new Map((inv?.Projects ?? []).map((p) => [p.Root.toLowerCase(), p.Processes])));
  const columns: Column<ProjectProcess>[] = [
    { key: 'name', label: 'Process', cls: 'name', value: (p) => p.Name, text: (p) => p.Name },
    { key: 'pid', label: 'PID', numeric: true, value: (p) => p.Pid, text: (p) => String(p.Pid) },
    { key: 'cpu', label: 'CPU', numeric: true, value: (p) => p.Cpu, text: (p) => pct(p.Cpu), bar: { value: (p) => p.Cpu, max: 50, color: 'cpu' } },
    { key: 'mem', label: 'Memory', numeric: true, value: (p) => p.PrivateBytes, text: (p) => bytes(p.PrivateBytes) },
    { key: 'ev', label: 'Matched by', value: (p) => p.Evidence, text: (p) => p.Evidence },
  ];

  async function add() {
    try {
      const folder = await api.pickProjectFolder();
      if (!folder) return;
      const errors = await app.configure({ ProjectRoots: [...roots, folder] });
      if (errors) toast(Object.values(errors).join(' '), { tone: 'error' });
      else toast(`Added ${folder}. Matching processes appear within about 10 seconds.`);
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }

  async function remove(root: string) {
    const errors = await app.configure({ ProjectRoots: roots.filter((r) => r !== root) });
    if (errors) toast(Object.values(errors).join(' '), { tone: 'error' });
    else toast(`Removed ${root}.`);
  }
</script>

<ViewHead title="Projects" sub="Running processes grouped by the folders you chose">
  {#snippet tools()}<button type="button" class="btn" onclick={add}>Add folder…</button>{/snippet}
</ViewHead>

{#if roots.length === 0}
  <section class="panel">
    <Empty icon="projects" title="Group processes by project">
      <p>Choose the folders your projects live in. Pulse lists processes whose executable is inside a folder{app.settings?.ProjectArguments ? ', or whose command line names a file inside it' : ''}. It does not search your disk.</p>
      <button type="button" class="btn primary" onclick={add}>Add a project folder</button>
    </Empty>
  </section>
{:else}
  {#each roots as root (root)}
    {@const procs = byRoot.get(root.toLowerCase()) ?? []}
    <section class="panel" aria-label="Project {root}">
      <header>
        <h2 class="mono">{root}</h2>
        <div class="tools">
          <span class="muted num small">{procs.length ? `${pct(procs.reduce((a, p) => a + (p.Cpu ?? 0), 0))} CPU · ${bytes(procs.reduce((a, p) => a + (p.PrivateBytes ?? 0), 0))}` : ''}</span>
          <button type="button" class="btn ghost small" onclick={() => remove(root)} aria-label="Remove {root}">Remove</button>
        </div>
      </header>
      {#if procs.length}
        <DataTable label="Processes in {root}" {columns} rows={procs} key={(p) => `${p.Pid}:${p.Created}`} sort={{ key: 'cpu', dir: -1 }}
          onactivate={(p, el) => openInspector({ kind: 'process', pid: p.Pid, created: p.Created }, el)} />
      {:else}
        <p class="hint">{inv ? 'No running process matches this folder.' : 'Looking for matching processes…'}</p>
      {/if}
    </section>
  {/each}
  {#if inv}<p class="muted small">{inv.Coverage}{inv.Unassociated ? ` · ${inv.Unassociated} processes are not in any project` : ''}. Matching by command line is {app.settings?.ProjectArguments ? 'on' : 'off'} (<button type="button" class="btn ghost small" onclick={() => router.go('settings')}>change in Settings</button>).</p>{/if}
{/if}
