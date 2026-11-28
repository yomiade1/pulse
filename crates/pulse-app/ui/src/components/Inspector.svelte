<script lang="ts">
  // The docked inspector (U6): live values from each sample, structured details read once on request, the
  // command line only when asked for (redacted, S3), and actions through the engine's guard.
  import { api, message } from '../lib/bridge';
  import { baseName, bytes, count, dateTime, duration, pct, rate, ticksToDate } from '../lib/format';
  import { closeInspector, openInspector, processKey } from '../lib/inspect';
  import { router } from '../lib/nav.svelte';
  import { app, appIdentity } from '../lib/state.svelte';
  import { toast } from '../lib/ui.svelte';
  import type { TreeAssessment, ActionAssessment, ProcessDetail, ProcessRow } from '../lib/types';
  import ConfirmEnd from './ConfirmEnd.svelte';
  import Icon from './Icon.svelte';

  const target = $derived(app.target);
  const appRow = $derived(target?.kind === 'app' ? app.app(target.identity) : undefined);
  const members = $derived(
    target?.kind === 'app'
      ? app.processesOf(target.identity).toSorted((a, b) => (b.Cpu ?? -1) - (a.Cpu ?? -1))
      : [],
  );
  const proc = $derived(target?.kind === 'process' ? app.process(target.pid, target.created) : undefined);
  const procKey = $derived(target?.kind === 'process' ? processKey(target.pid, target.created) : '');
  const ports = $derived(
    proc ? (app.ports?.Rows ?? []).filter((r) => r.Pid === proc.Pid && r.Created === proc.Created) : [],
  );

  let detail = $state.raw<ProcessDetail | null>(null);
  let detailError = $state<string | null>(null);
  let assessment = $state.raw<ActionAssessment | null>(null);
  let commandLine = $state<string | null>(null);
  let commandLoading = $state(false);
  let confirm = $state<'graceful' | 'force' | 'tree' | null>(null);
  let children = $state(0);
  let tree = $state.raw<TreeAssessment | null>(null);
  let busy = $state(false);
  let heading = $state<HTMLHeadingElement>();
  let loadedFor = '';

  // Details and the guard verdict are read once per inspected process, not per sample.
  $effect(() => {
    const k = procKey;
    if (!k || k === loadedFor || target?.kind !== 'process') return;
    loadedFor = k;
    detail = null;
    detailError = null;
    assessment = null;
    commandLine = null;
    confirm = null;
    children = 0;
    tree = null;
    const { pid, created } = target;
    api.processTree().then(
      (links) => { if (loadedFor === k) children = links.filter((l) => l.parentPid === pid && l.parentCreated === created).length; },
      () => {},
    );
    api.inspect(pid, created, false).then(
      (d) => { if (loadedFor === k) detail = d; },
      (e) => { if (loadedFor === k) detailError = message(e); },
    );
    api.assess(pid, created).then(
      (a) => { if (loadedFor === k) assessment = a; },
      () => {},
    );
  });

  $effect(() => {
    if (target) heading?.focus({ preventScroll: true });
  });

  function inspectProcess(p: ProcessRow) {
    openInspector({ kind: 'process', pid: p.Pid, created: p.Created }, null);
  }

  async function showCommandLine() {
    if (target?.kind !== 'process') return;
    commandLoading = true;
    try {
      const d = await api.inspect(target.pid, target.created, true);
      commandLine = d.CommandLine ?? '';
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      commandLoading = false;
    }
  }

  async function copy(text: string, what: string) {
    try {
      await navigator.clipboard.writeText(text);
      toast(`${what} copied.`);
    } catch {
      toast(`Could not copy the ${what.toLowerCase()}. Select it and press Ctrl+C.`, { tone: 'error' });
    }
  }

  async function prepareTree() {
    if (target?.kind !== 'process') return;
    try {
      tree = await api.assessTree(target.pid, target.created);
      if (tree.allowed) confirm = 'tree';
    } catch (e) {
      toast(message(e), { tone: 'error' });
    }
  }

  async function endTree(confirmation: string | null) {
    if (target?.kind !== 'process' || !confirmation) return;
    busy = true;
    try {
      const r = await api.endTree(target.pid, target.created, confirmation);
      const ok = r.Status === 'requested';
      toast(r.Message, { tone: ok ? 'info' : 'error' });
      confirm = null;
      tree = null;
      if (ok) closeInspector();
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      busy = false;
    }
  }

  async function end(confirmation: string | null) {
    if (target?.kind !== 'process' || !confirm) return;
    if (confirm === 'tree') return endTree(confirmation);
    busy = true;
    const force = confirm === 'force';
    try {
      const r = await api.endProcess(target.pid, target.created, force, confirmation);
      // "requested" (and "action_requested_audit_failed") mean the action went ahead.
      const ok = r.Status.includes('requested');
      toast(r.Message, { tone: ok ? 'info' : 'error' });
      confirm = null;
      if (ok && force) closeInspector();
      else assessment = await api.assess(target.pid, target.created).catch(() => assessment);
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      busy = false;
    }
  }

  function signatureTone(s: string): string {
    if (/trusted/i.test(s) && !/not (verified|trusted)|untrusted/i.test(s)) return 'ok';
    if (/unavailable|unknown/i.test(s)) return '';
    return 'warn';
  }

  const started = $derived(proc ? ticksToDate(proc.Created) : null);
</script>

{#if target}
  <!-- Escape closes the inspector (handled by the window); inside the confirmation it cancels that first. -->
  <aside class="drawer" aria-labelledby="inspector-title">
    <header>
      <div class="grow">
        {#if target.kind === 'app'}
          <h2 id="inspector-title" tabindex="-1" bind:this={heading}>{appRow?.Name ?? 'App'}</h2>
          <div class="muted">
            {appRow ? `${count(appRow.Processes)} ${appRow.Processes === 1 ? 'process' : 'processes'}` : 'No longer running'}
          </div>
        {:else}
          <h2 id="inspector-title" tabindex="-1" bind:this={heading}>{proc?.Name ?? detail?.Process.Name ?? 'Process'}</h2>
          <div class="muted num">Process {target.pid}{proc ? '' : ' · exited'}</div>
          {#if detail}
            <div class="actions mt8">
              <span class="chip {signatureTone(detail.Signature)}"><Icon name={signatureTone(detail.Signature) === 'ok' ? 'shield' : 'warn'} />{detail.Signature}{detail.Publisher ? ` · ${detail.Publisher}` : ''}</span>
            </div>
          {/if}
        {/if}
      </div>
      <button type="button" class="icon-btn" aria-label="Close inspector" onclick={closeInspector}><Icon name="x" /></button>
    </header>

    <div class="body">
      {#if target.kind === 'app'}
        {#if appRow}
          <dl class="trio">
            <div class="c-cpu"><dt>CPU</dt><dd class="num">{appRow.CpuPartial && appRow.Cpu != null ? `≥ ${pct(appRow.Cpu)}` : pct(appRow.Cpu)}</dd></div>
            <div class="c-mem"><dt>Memory</dt><dd class="num">{bytes(appRow.PrivateBytes)}</dd></div>
            <div class="c-accent"><dt>Processes</dt><dd class="num">{count(appRow.Processes)}</dd></div>
          </dl>
          {#if appRow.CpuPartial}<p class="muted">Some of its processes have just started, so CPU is a lower bound until their next reading.</p>{/if}
          {#if !appRow.Identity.startsWith('unknown:') && members[0]?.Path}
            <dl class="kv">
              <dt>Location</dt>
              <dd><span class="mono">{members[0].Path}</span> <button type="button" class="icon-btn" aria-label="Copy path" onclick={() => copy(members[0].Path ?? '', 'Path')}><Icon name="copy" /></button></dd>
            </dl>
          {/if}
          <section aria-labelledby="members-h">
            <h3 id="members-h" class="sub-h">Processes · choose one to see details or end it</h3>
            <ul class="members">
              {#each members as p (processKey(p.Pid, p.Created))}
                <li><button type="button" onclick={() => inspectProcess(p)}><span>{p.Name} <span class="muted num">· {p.Pid}</span></span><span class="num muted">{pct(p.Cpu)} · {bytes(p.PrivateBytes)}</span></button></li>
              {/each}
            </ul>
          </section>
        {:else}
          <p class="muted">This app is no longer running.</p>
        {/if}
      {:else}
        <dl class="trio">
          <div class="c-cpu"><dt>CPU</dt><dd class="num">{pct(proc?.Cpu)}</dd></div>
          <div class="c-mem"><dt>Memory</dt><dd class="num">{bytes(proc?.PrivateBytes)}</dd></div>
          <div class="c-disk"><dt>Disk I/O</dt><dd class="num">{rate(proc?.IoRate)}</dd></div>
        </dl>
        {#if detailError}<p class="error-text" role="status">{detailError}</p>{/if}
        <dl class="kv">
          <dt>Location</dt>
          <dd>
            {#if proc?.Path ?? detail?.Process.Path}
              {@const path = proc?.Path ?? detail?.Process.Path ?? ''}
              <span class="mono">{path}</span>
              <button type="button" class="icon-btn" aria-label="Copy path" onclick={() => copy(path, 'Path')}><Icon name="copy" /></button>
              <button type="button" class="btn ghost small" onclick={() => api.revealPath(path).catch((e) => toast(message(e), { tone: 'error' }))}>Show in folder</button>
            {:else}
              <span class="muted">Not available (Windows does not let Pulse read it)</span>
            {/if}
          </dd>
          <dt>Started</dt>
          <dd>{started ? `${dateTime(started)} · running ${duration((Date.now() - started.getTime()) / 1000)}` : '—'}</dd>
          {#if detail}
            <dt>Architecture</dt><dd>{detail.Architecture}</dd>
            <dt>Version</dt><dd>{detail.Version ?? '—'}</dd>
            <dt>Started by</dt>
            <dd>
              {#if detail.Parent}
                {@const parent = detail.Parent}
                {#if app.process(parent.Pid, parent.Created)}
                  <button type="button" class="btn ghost small" onclick={() => inspectProcess(parent)}>{parent.Name} · {parent.Pid}</button>
                {:else}{parent.Name} · {parent.Pid}{/if}
              {:else}<span class="muted">Unknown or no longer running</span>{/if}
            </dd>
            <dt>Threads</dt><dd class="num">{count(proc?.Threads)}</dd>
            <dt>Handles</dt><dd class="num">{count(detail.Handles)}</dd>
            <dt>Peak memory</dt><dd class="num">{bytes(detail.PeakWorkingSet)} working set</dd>
          {/if}
          <dt>Listening on</dt>
          <dd>
            {#if ports.length}
              {#each ports as p (p.Protocol + p.Address + p.Port)}
                <button type="button" class="btn ghost small mono" onclick={() => { closeInspector(); router.go('ports'); }}>{p.Protocol} :{p.Port}</button>{' '}
              {/each}
            {:else}<span class="muted">No ports</span>{/if}
          </dd>
          <dt>Command line</dt>
          <dd>
            {#if commandLine != null}
              <pre class="cmd">{commandLine || '(empty)'}</pre>
              <div class="actions mt6">
                <button type="button" class="btn small" onclick={() => copy(commandLine ?? '', 'Command line')}>Copy</button>
                {#if app.settings?.RedactCommandLines !== false}<span class="muted">Passwords and tokens are replaced with [redacted].</span>{/if}
              </div>
            {:else}
              <button type="button" class="btn small" disabled={commandLoading || !proc} onclick={showCommandLine}>{commandLoading ? 'Reading…' : 'Show command line'}</button>
            {/if}
          </dd>
        </dl>

        <section aria-label="Actions">
          {#if !proc}
            <p class="muted">This process has exited.</p>
          {:else if confirm}
            <ConfirmEnd name={proc.Name} mode={confirm} style={app.confirmStyle} {busy} members={tree?.members.map((m) => `${m.name} (PID ${m.pid})`) ?? []}
              onconfirm={end} oncancel={() => { confirm = null; tree = null; }} />
          {:else if !assessment}
            <p class="muted">Checking whether Pulse can end this process…</p>
          {:else if assessment.Verdict === 'blocked'}
            <div class="insight flush">
              <Icon name="shield" />
              <div>
                <p><b>Pulse won’t end this process.</b></p>
                <ul class="muted reasons">
                  {#each assessment.Reasons as reason (reason)}<li>{reason}</li>{/each}
                </ul>
              </div>
            </div>
          {:else}
            <div class="actions">
              {#if assessment.GracefulAvailable}<button type="button" class="btn" onclick={() => (confirm = 'graceful')}>Close window</button>{/if}
              {#if assessment.ForceAvailable}<button type="button" class="btn" onclick={() => (confirm = 'force')}>End process…</button>{/if}
              {#if assessment.ForceAvailable && children > 0}<button type="button" class="btn" onclick={prepareTree}>End process tree…</button>{/if}
            </div>
            {#if tree && !tree.allowed}
              <div class="insight flush" role="status">
                <Icon name="shield" />
                <div>
                  <p><b>Pulse won’t end this tree.</b> Every process in it must be safe to end.</p>
                  <ul class="muted reasons">{#each tree.reasons as reason (reason)}<li>{reason}</li>{/each}</ul>
                </div>
              </div>
            {/if}
            <p class="muted small mt8">{assessment.Reasons[0] ?? ''}</p>
          {/if}
        </section>
        {#if detail?.Issues.length}
          <details>
            <summary class="muted">Details Pulse could not read ({detail.Issues.length})</summary>
            <ul class="muted">{#each detail.Issues as i (i)}<li>{i}</li>{/each}</ul>
          </details>
        {/if}
      {/if}
    </div>
  </aside>
{/if}
