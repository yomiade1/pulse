<script lang="ts">
  import { pct } from '../lib/format';
  import { GROUPS, router, visibleIn, type ViewId } from '../lib/nav.svelte';
  import { app } from '../lib/state.svelte';
  import Icon from './Icon.svelte';

  let { open = false, onnavigate }: { open?: boolean; onnavigate: () => void } = $props();

  const s = $derived(app.snapshot);
  const live = $derived.by((): Partial<Record<ViewId, string>> => {
    if (!s) return {};
    const mem = s.MemoryUsed.Value != null && s.MemoryTotal.Value ? (s.MemoryUsed.Value / s.MemoryTotal.Value) * 100 : null;
    return {
      cpu: pct(s.Cpu.Value),
      memory: pct(mem),
      gpu: s.Gpu?.Value != null ? pct(s.Gpu.Value) : '',
      ports: app.ports ? String(app.ports.Rows.length) : '',
    };
  });

  function go(id: ViewId) {
    router.go(id);
    onnavigate();
  }
</script>

<nav class="rail" class:open id="rail" aria-label="Sections">
  <!-- The groups scroll if they must; Settings and About stay pinned at the bottom of the rail. -->
  <div class="groups">
  {#each GROUPS as g (g.label)}
    <h2 id="nav-{g.label}">{g.label}</h2>
    <ul aria-labelledby="nav-{g.label}">
      {#each g.items.filter((i) => visibleIn(i.id, s)) as item (item.id)}
        <li>
          <button type="button" class="nav" aria-current={router.view === item.id ? 'page' : undefined} onclick={() => go(item.id)}>
            <Icon name={item.id} /><span>{item.title}</span>
            {#if live[item.id]}<span class="live num" aria-hidden="true">{live[item.id]}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {/each}
  </div>
  <ul class="foot">
    <li><button type="button" class="nav" aria-current={router.view === 'settings' ? 'page' : undefined} onclick={() => go('settings')}><Icon name="settings" /><span>Settings</span></button></li>
    <li><button type="button" class="nav" aria-current={router.view === 'about' ? 'page' : undefined} onclick={() => go('about')}><Icon name="about" /><span>About &amp; health</span></button></li>
  </ul>
</nav>
