<script lang="ts">
  import CloseSheet from './components/CloseSheet.svelte';
  import Empty from './components/Empty.svelte';
  import Inspector from './components/Inspector.svelte';
  import Palette from './components/Palette.svelte';
  import Rail from './components/Rail.svelte';
  import Toasts from './components/Toasts.svelte';
  import TopBar from './components/TopBar.svelte';
  import { api, message } from './lib/bridge';
  import { closeInspector } from './lib/inspect';
  import { isView, router, TITLES } from './lib/nav.svelte';
  import { app } from './lib/state.svelte';
  import { toast } from './lib/ui.svelte';
  import About from './views/About.svelte';
  import Agents from './views/Agents.svelte';
  import Containers from './views/Containers.svelte';
  import Cpu from './views/Cpu.svelte';
  import Devices from './views/Devices.svelte';
  import Gpu from './views/Gpu.svelte';
  import History from './views/History.svelte';
  import Memory from './views/Memory.svelte';
  import Network from './views/Network.svelte';
  import Overview from './views/Overview.svelte';
  import Ports from './views/Ports.svelte';
  import Processes from './views/Processes.svelte';
  import Projects from './views/Projects.svelte';
  import Settings from './views/Settings.svelte';
  import Storage from './views/Storage.svelte';

  const VIEWS = {
    overview: Overview, processes: Processes, cpu: Cpu, memory: Memory, gpu: Gpu, storage: Storage, network: Network,
    ports: Ports, projects: Projects, containers: Containers, agents: Agents, devices: Devices, history: History,
    settings: Settings, about: About,
  };

  let railOpen = $state(false);
  let palette = $state(false);
  let paletteReturn: HTMLElement | null = null;
  let retrying = $state(false);
  let main: HTMLElement;

  const start = location.hash.slice(1);
  router.go(isView(start) ? start : 'overview', false);
  void app.start((v) => router.go(v)).then(() => {
    if (isView(app.initialView)) router.go(app.initialView, false);
  });
  window.addEventListener('hashchange', () => {
    const v = location.hash.slice(1);
    if (isView(v) && v !== router.view) router.go(v);
  });

  const View = $derived(VIEWS[router.view]);
  $effect(() => {
    document.title = `${TITLES[router.view]} · Pulse`;
  });
  $effect(() => {
    // A new view starts at the top.
    void router.view;
    if (main) main.scrollTop = 0;
  });

  function openPalette() {
    paletteReturn = document.activeElement as HTMLElement | null;
    palette = true;
  }

  function keydown(e: KeyboardEvent) {
    if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'k') {
      e.preventDefault();
      if (!palette) openPalette();
      return;
    }
    if (e.key === 'Escape' && !palette && !app.closeRequested) {
      if (railOpen) railOpen = false;
      else if (app.target) closeInspector();
    }
  }

  async function retry() {
    retrying = true;
    try {
      await api.retryEngine();
      app.apply(await api.bootstrap());
    } catch (e) {
      toast(message(e), { tone: 'error' });
    } finally {
      retrying = false;
    }
  }
</script>

<svelte:window onkeydown={keydown} />

<a class="skip" href="#main" onclick={(e) => { e.preventDefault(); main.focus(); }}>Skip to content</a>
<div class="window">
  <TopBar {railOpen} onmenu={() => (railOpen = !railOpen)} onsearch={openPalette} />
  <Rail open={railOpen} onnavigate={() => { railOpen = false; closeInspector(); }} />
  <main id="main" tabindex="-1" bind:this={main} aria-label={TITLES[router.view]}>
    <div class="view">
      {#if !app.ready}
        <p class="muted">Starting Pulse…</p>
      {:else if app.blocked}
        <section class="panel">
          <Empty icon="warn" title="Pulse is not monitoring">
            <p>{app.blocked}</p>
            <button type="button" class="btn primary" disabled={retrying} onclick={retry}>{retrying ? 'Trying…' : 'Try again'}</button>
          </Empty>
        </section>
      {:else}
        {#key router.view}<View />{/key}
      {/if}
    </div>
  </main>
  <Inspector />
  {#if palette}
    <Palette onclose={(restore) => { palette = false; if (restore) paletteReturn?.focus(); }} />
  {/if}
  {#if app.closeRequested}<CloseSheet />{/if}
  <Toasts />
</div>
