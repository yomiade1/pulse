<script lang="ts">
  // Ctrl+K: go to a section, inspect an app, find a port or run a command.
  import { openInspector } from '../lib/inspect';
  import { router, TITLES, visibleIn, type ViewId } from '../lib/nav.svelte';
  import { app } from '../lib/state.svelte';
  import { api } from '../lib/bridge';

  let { onclose }: { onclose: (restore: boolean) => void } = $props();
  let q = $state('');
  let i = $state(0);
  let input: HTMLInputElement;

  interface Cmd { t: string; h: string; run: () => void }
  const all = $derived.by((): Cmd[] => {
    const s = app.snapshot;
    const views = (Object.keys(TITLES) as ViewId[])
      .filter((v) => visibleIn(v, s))
      .map((v) => ({ t: `Go to ${TITLES[v]}`, h: 'Section', run: () => router.go(v) }));
    const apps = (s?.Apps ?? []).map((a) => ({
      t: `Inspect ${a.Name}`, h: `${a.Processes} ${a.Processes === 1 ? 'process' : 'processes'}`,
      run: () => { router.go('processes', false); openInspector({ kind: 'app', identity: a.Identity }, null); },
    }));
    const ports = (app.ports?.Rows ?? []).map((p) => ({ t: `Port ${p.Port} ${p.Protocol}`, h: p.Process ?? `PID ${p.Pid}`, run: () => router.go('ports') }));
    const cmds: Cmd[] = [
      { t: 'Export history as CSV (24 hours)', h: 'Command', run: () => router.go('history') },
      { t: 'Change theme', h: 'Command', run: () => router.go('settings') },
      { t: 'Quit Pulse', h: 'Command', run: () => void api.quit() },
    ];
    return [...views, ...cmds, ...apps, ...ports];
  });
  const list = $derived(
    all.filter((c) => (c.t + ' ' + c.h).toLowerCase().includes(q.trim().toLowerCase())).slice(0, 9),
  );
  const sel = $derived(Math.min(i, Math.max(0, list.length - 1)));

  $effect(() => input?.focus());

  function run(c: Cmd) {
    onclose(false);
    c.run();
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'ArrowDown') { i = Math.min(sel + 1, list.length - 1); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { i = Math.max(sel - 1, 0); e.preventDefault(); }
    else if (e.key === 'Enter' && list[sel]) { e.preventDefault(); run(list[sel]); }
    else if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); onclose(true); }
    else if (e.key === 'Tab') e.preventDefault();
  }
</script>

<div class="scrim" role="presentation" onmousedown={(e) => { if (e.target === e.currentTarget) onclose(true); }}>
  <div class="palette" role="dialog" aria-modal="true" aria-label="Search and commands">
    <input
      bind:this={input}
      bind:value={q}
      oninput={() => (i = 0)}
      onkeydown={keydown}
      type="text"
      placeholder="Type an app, port or command"
      role="combobox"
      aria-expanded="true"
      aria-controls="palette-list"
      aria-autocomplete="list"
      aria-label="Search apps, ports and commands"
      aria-activedescendant={list.length ? `po${sel}` : undefined}
    />
    <ul id="palette-list" role="listbox" aria-label="Results">
      {#each list as c, n (c.t + n)}
        <li role="option" id="po{n}" aria-selected={n === sel} onclick={() => run(c)} onkeydown={() => {}}>{c.t}<span>{c.h}</span></li>
      {:else}
        <li role="option" aria-selected="false" aria-disabled="true" class="muted">No matches</li>
      {/each}
    </ul>
  </div>
</div>
