<script lang="ts">
  // The confirmation for ending a process, in one place so its style can change later. Graceful close needs
  // one confirmation in both styles. Force needs the exact process name typed ("typed", the 0.2.1 safety level)
  // or a second explicit button press ("two-step", the prototype's design). The engine checks the name again.
  // Ending a tree is a force action on every member and confirms with the root's name, listing the members.
  import type { ConfirmStyle } from '../lib/types';
  let {
    name, mode, style, busy = false, members = [], onconfirm, oncancel,
  }: {
    name: string;
    mode: 'graceful' | 'force' | 'tree';
    members?: string[];
    style: ConfirmStyle;
    busy?: boolean;
    onconfirm: (confirmation: string | null) => void;
    oncancel: () => void;
  } = $props();
  let typed = $state('');
  let first = $state<HTMLElement>();
  const id = `cf-${Math.random().toString(36).slice(2, 9)}`;
  const needsTyping = $derived(mode !== 'graceful' && style === 'typed');
  const ok = $derived(!needsTyping || typed === name);
  $effect(() => {
    first?.focus();
  });
</script>

<div
  class="confirm"
  role="alertdialog"
  aria-labelledby="{id}-t"
  aria-describedby="{id}-d"
  tabindex="-1"
  onkeydown={(e) => {
    if (e.key === 'Escape') {
      e.stopPropagation();
      oncancel();
    }
  }}
>
  {#if mode === 'graceful'}
    <p id="{id}-t"><b>Ask {name} to close?</b></p>
    <p id="{id}-d">Pulse asks its window to close, as if you clicked its close button. It may ask you to save your work.</p>
  {:else if mode === 'tree'}
    <p id="{id}-t"><b>End {name} and the {members.length} {members.length === 1 ? 'process' : 'processes'} it started?</b></p>
    <div id="{id}-d">
      <p>Unsaved work in any of them will be lost. Pulse checks each one again and ends them, the ones they started first. Each attempt is recorded in the action log.</p>
      <ul class="tree-members mono">{#each members.slice(0, 12) as m, i (i)}<li>{m}</li>{/each}{#if members.length > 12}<li class="muted">and {members.length - 12} more</li>{/if}</ul>
    </div>
  {:else}
    <p id="{id}-t"><b>End {name} now?</b></p>
    <p id="{id}-d">Unsaved work in it will be lost. Only this process ends; processes it started keep running. The attempt is recorded in the action log.</p>
    {/if}
  {#if needsTyping}
      <label for="{id}-i">Type <span class="mono">{name}</span> to confirm</label>
      <input
        id="{id}-i"
        bind:this={first}
        bind:value={typed}
        autocomplete="off"
        spellcheck="false"
        aria-invalid={typed.length > 0 && !name.startsWith(typed)}
        onkeydown={(e) => {
          if (e.key === 'Enter' && ok && !busy) onconfirm(typed);
        }}
      />
  {/if}
  <div class="actions">
    {#if needsTyping}
      <button type="button" class="btn" onclick={oncancel}>Keep running</button>
    {:else}
      <button type="button" class="btn" bind:this={first} onclick={oncancel}>Keep running</button>
    {/if}
    <button
      type="button"
      class="btn danger"
      aria-disabled={!ok || busy}
      onclick={() => {
        if (ok && !busy) onconfirm(mode !== 'graceful' ? (needsTyping ? typed : name) : null);
      }}
    >{mode === 'graceful' ? 'Close window' : mode === 'tree' ? `End all ${members.length + 1}` : `End ${name}`}</button>
  </div>
</div>
