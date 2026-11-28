<script lang="ts">
  // The status line says in plain words whether readings are live; details are in About & health (U4).
  import { clock } from '../lib/format';
  import { router } from '../lib/nav.svelte';
  import { app } from '../lib/state.svelte';
  import Icon from './Icon.svelte';

  let { railOpen, onmenu, onsearch }: { railOpen: boolean; onmenu: () => void; onsearch: () => void } = $props();
  const updated = $derived(app.snapshot ? clock(app.snapshot.At) : null);
</script>

<header class="bar">
  <button type="button" class="icon-btn menu-btn" aria-label="Sections" aria-expanded={railOpen} aria-controls="rail" onclick={onmenu}><Icon name="menu" /></button>
  <div class="brand"><svg viewBox="0 0 24 24" aria-hidden="true"><path d="M2 13h4l3-8 5 15 3-7h5" /></svg>Pulse</div>
  <button type="button" class="search" aria-label="Search and commands (Ctrl+K)" aria-keyshortcuts="Control+K" onclick={onsearch}>
    <Icon name="search" /><span>Search apps, ports, commands</span><kbd>Ctrl K</kbd>
  </button>
  <div class="spacer"></div>
  {#if app.blocked}
    <span class="health"><i class="dot warn"></i><span class="label">Not monitoring</span></span>
  {:else if app.health}
    <button type="button" class="health" onclick={() => router.go('about')}><i class="dot warn"></i><span class="label">Limited<span class="long">{' · some readings are unavailable'}</span></span><span class="sr-only">, open About &amp; health</span></button>
  {:else if updated}
    <span class="health"><i class="dot"></i><span class="label">Live<span class="long">{' · updated '}<b class="num">{updated}</b></span></span></span>
  {:else}
    <span class="health"><i class="dot idle"></i><span class="label">Starting…</span></span>
  {/if}
</header>
