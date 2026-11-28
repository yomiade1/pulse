<script lang="ts">
  // Shown the first time the window is closed (U8): Pulse keeps monitoring in the notification area.
  import { api } from '../lib/bridge';
  import { app } from '../lib/state.svelte';
  let first: HTMLButtonElement;
  $effect(() => first?.focus());
  function keep() {
    app.closeRequested = false;
    app.closeHintShown = true;
    void api.closeToTray();
  }
</script>

<div class="scrim" role="presentation">
  <div class="sheet" role="alertdialog" aria-modal="true" aria-labelledby="close-t" aria-describedby="close-d"
    tabindex="-1"
    onkeydown={(e) => { if (e.key === 'Escape') { e.preventDefault(); app.closeRequested = false; } }}>
    <h2 id="close-t">Pulse keeps running in the notification area</h2>
    <p id="close-d">Closing the window does not stop monitoring. Click the Pulse icon by the clock to see a quick view, or right-click it and choose Quit to stop Pulse. This message appears once.</p>
    <div class="actions">
      <button type="button" class="btn primary" bind:this={first} onclick={keep}>Close to the notification area</button>
      <button type="button" class="btn" onclick={() => void api.quit()}>Quit Pulse</button>
      <button type="button" class="btn ghost" onclick={() => (app.closeRequested = false)}>Keep the window open</button>
    </div>
  </div>
</div>
