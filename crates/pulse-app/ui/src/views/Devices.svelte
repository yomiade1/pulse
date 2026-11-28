<script lang="ts">
  // Audio sessions and Bluetooth load when the view opens and refresh while it is open; volume applies while
  // dragging (U7).
  import Meter from '../components/Meter.svelte';
  import ViewHead from '../components/ViewHead.svelte';
  import { api, message } from '../lib/bridge';
  import { pct } from '../lib/format';
  import { hasBattery } from '../lib/nav.svelte';
  import { app } from '../lib/state.svelte';
  import type { AudioSession, BluetoothDevice, WakeReport } from '../lib/types';

  let audio = $state<AudioSession[] | null>(null);
  let audioError = $state<string | null>(null);
  let bt = $state.raw<BluetoothDevice[] | null>(null);
  let btError = $state<string | null>(null);
  let wake = $state.raw<WakeReport | null>(null);
  let wakeBusy = $state(false);
  let dragging: string | null = null;
  const pending = new Map<string, number>();
  const s = $derived(app.snapshot);

  async function loadAudio() {
    try {
      const next = await api.audioSessions();
      // Keep the slider the person is dragging where it is.
      audio = next.map((n) => (n.Id === dragging ? (audio?.find((a) => a.Id === n.Id) ?? n) : n));
      audioError = null;
    } catch (e) {
      audioError = message(e);
    }
  }
  async function loadBt() {
    try {
      bt = await api.bluetoothDevices();
      btError = null;
    } catch (e) {
      btError = message(e);
    }
  }
  $effect(() => {
    void loadAudio();
    void loadBt();
    const t = setInterval(() => void loadAudio(), 3000);
    const b = setInterval(() => void loadBt(), 15000);
    return () => { clearInterval(t); clearInterval(b); };
  });

  function apply(a: AudioSession) {
    // Coalesce rapid slider movement: at most one call per session every 60 ms, always ending on the last value.
    if (pending.has(a.Id)) return;
    pending.set(a.Id, window.setTimeout(() => {
      pending.delete(a.Id);
      const cur = audio?.find((x) => x.Id === a.Id);
      if (cur) api.setAudio(cur.Id, cur.Volume, cur.Muted).catch((e) => (audioError = message(e)));
    }, 60));
  }

  async function checkWake() {
    wakeBusy = true;
    try { wake = await api.wakeReport(); } finally { wakeBusy = false; }
  }
</script>

<ViewHead title="Devices & power" sub="App volume, Bluetooth devices and battery" />

<div class="cols">
  <section class="panel" aria-labelledby="vol-h">
    <header><h2 id="vol-h">App volume</h2></header>
    {#if audioError}
      <p class="hint">{audioError}</p>
    {:else if audio == null}
      <p class="hint">Reading audio sessions…</p>
    {:else if audio.length === 0}
      <p class="hint">No app is playing or holding an audio session.</p>
    {:else}
      <ul class="rows">
        {#each audio as a (a.Id)}
          <li class="row">
            <div class="grow"><label class="t" for="vol-{a.Id}">{a.Name}</label></div>
            <input type="range" id="vol-{a.Id}" min="0" max="100" step="1" value={Math.round(a.Volume * 100)}
              aria-valuetext="{Math.round(a.Volume * 100)}%{a.Muted ? ', muted' : ''}"
              onpointerdown={() => (dragging = a.Id)} onpointerup={() => (dragging = null)} onblur={() => (dragging = null)}
              oninput={(e) => { a.Volume = Number(e.currentTarget.value) / 100; apply(a); }} />
            <output class="num vol-out" for="vol-{a.Id}">{Math.round(a.Volume * 100)}%</output>
            <button type="button" class="btn ghost" aria-pressed={a.Muted} aria-label="Mute {a.Name}" onclick={() => { a.Muted = !a.Muted; apply(a); }}>{a.Muted ? 'Unmute' : 'Mute'}</button>
          </li>
        {/each}
      </ul>
      <p class="hint">Changes apply as you drag.</p>
    {/if}
  </section>

  <div class="stackcol">
    <section class="panel" aria-labelledby="bt-h">
      <header><h2 id="bt-h">Bluetooth</h2></header>
      {#if btError}
        <p class="hint">{btError}</p>
      {:else if bt == null}
        <p class="hint">Reading Bluetooth devices…</p>
      {:else if bt.length === 0}
        <p class="hint">No paired Bluetooth devices.</p>
      {:else}
        <ul class="rows">
          {#each bt as d (d.Address)}
            <li class="row">
              <span class="chip {d.Connected ? 'ok' : ''}">{d.Connected ? 'Connected' : d.Paired ? 'Paired' : 'Known'}</span>
              <div class="grow"><div class="t">{d.Name || d.Address}</div><div class="d">Battery: {d.Battery}</div></div>
            </li>
          {/each}
        </ul>
      {/if}
    </section>

    {#if hasBattery(s) && s}
      <section class="panel c-batt" aria-labelledby="batt-h">
        <header><h2 id="batt-h">Battery</h2><div class="tools muted">{s.PowerState}</div></header>
        <div class="pad">
          <div class="big"><b class="num">{pct(s.Battery.Value)}</b></div>
          <div class="mt10"><Meter value={(s.Battery.Value ?? 0) / 100} color="batt" label="Battery charge" /></div>
        </div>
      </section>
    {:else if s}
      <section class="panel" aria-labelledby="power-h">
        <header><h2 id="power-h">Power</h2></header>
        <p class="hint">{s.PowerState}. No battery was found.</p>
      </section>
    {/if}

    <section class="panel" aria-labelledby="wake-h">
      <header><h2 id="wake-h">Keeping this PC awake</h2><div class="tools"><button type="button" class="btn small" disabled={wakeBusy} onclick={checkWake}>{wakeBusy ? 'Checking…' : 'Check now'}</button></div></header>
      {#if wake}
        {#if wake.Status === 'requires_elevation'}
          <p class="hint">Windows only shows this to administrators. Run <span class="mono">powercfg /requests</span> in an administrator terminal.</p>
        {:else}
          <pre class="cmd pad">{wake.Output || 'Nothing is keeping this PC awake.'}</pre>
        {/if}
      {:else}
        <p class="hint">Lists apps and drivers that stop Windows from sleeping.</p>
      {/if}
    </section>
  </div>
</div>
