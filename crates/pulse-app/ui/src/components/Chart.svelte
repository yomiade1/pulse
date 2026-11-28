<script lang="ts">
  // The large chart with axis labels. `label` is the text equivalent read by screen readers (it states the
  // current, average and peak values); the drawing itself is decorative. With `onselect`, dragging across the
  // chart selects a time span (fractions of the width); keyboard users get the zoom buttons next to the chart.
  import { geometry } from '../lib/scale';
  let {
    data, data2 = null, max, top, middle, start, end = 'now', label, onselect, fill = false,
  }: {
    data: readonly (number | null)[];
    data2?: readonly (number | null)[] | null;
    max: number;
    top: string;
    middle: string;
    start: string;
    end?: string;
    label: string;
    onselect?: (f0: number, f1: number) => void;
    /** Spread the data over the full width (a time axis) instead of right-aligning it in 60 slots. */
    fill?: boolean;
  } = $props();
  const slots = $derived(fill ? Math.max(2, data.length) : Math.max(60, data.length));
  const g = $derived(geometry(data, max, slots));
  const g2 = $derived(data2 ? geometry(data2, max, slots) : null);
  let drag = $state<{ a: number; b: number } | null>(null);
  let plot: HTMLDivElement;
  const frac = (e: PointerEvent) => {
    const r = plot.getBoundingClientRect();
    return Math.max(0, Math.min(1, (e.clientX - r.left) / Math.max(1, r.width)));
  };
  function down(e: PointerEvent) {
    if (!onselect || e.button !== 0) return;
    plot.setPointerCapture(e.pointerId);
    const f = frac(e);
    drag = { a: f, b: f };
  }
  function move(e: PointerEvent) {
    if (drag) drag = { ...drag, b: frac(e) };
  }
  function up(e: PointerEvent) {
    if (!drag) return;
    const d = { ...drag, b: frac(e) };
    drag = null;
    onselect?.(d.a, d.b);
  }
</script>

<div class="chartbox">
  <div class="yl num" aria-hidden="true"><span>{top}</span><span>{middle}</span><span>0</span></div>
  <!-- Dragging is a pointer shortcut; the History view offers the same zoom and pan as buttons. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="plot" class:selectable={!!onselect} bind:this={plot} onpointerdown={down} onpointermove={move} onpointerup={up}
    onpointercancel={() => (drag = null)}>
    <svg class="chart" viewBox="0 0 100 40" preserveAspectRatio="none" role="img" aria-label={label} focusable="false">
      <path class="a" d={g.area} />
      <path class="l" d={g.line} />
      {#if g2}<path class="l2" d={g2.line} />{/if}
    </svg>
    {#if drag}
      <div class="sel" aria-hidden="true" style:left="{Math.min(drag.a, drag.b) * 100}%" style:width="{Math.abs(drag.b - drag.a) * 100}%"></div>
    {/if}
  </div>
  <div class="xl" aria-hidden="true"><span>{start}</span><span>{end}</span></div>
</div>
