<script lang="ts">
  import { dismiss, toasts } from '../lib/ui.svelte';
  import Icon from './Icon.svelte';
</script>

<!-- One polite live region; errors are not modal and never stack up (B2). -->
<div class="toasts" role="status" aria-live="polite" aria-relevant="additions">
  {#each toasts.items as t (t.id)}
    <div class="toast" data-tone={t.tone}>
      <p>{t.text}</p>
      {#if t.action}
        {@const a = t.action}
        <button type="button" onclick={() => { a.run(); dismiss(t.id); }}>{a.label}</button>
      {/if}
      <button type="button" aria-label="Dismiss" onclick={() => dismiss(t.id)}><Icon name="x" /></button>
    </div>
  {/each}
</div>
