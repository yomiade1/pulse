<script lang="ts">
  // The large chart with axis labels. `label` is the text equivalent read by screen readers (it states the
  // current, average and peak values); the drawing itself is decorative.
  import { geometry } from '../lib/scale';
  let {
    data, data2 = null, max, top, middle, start, end = 'now', label,
  }: {
    data: readonly (number | null)[];
    data2?: readonly (number | null)[] | null;
    max: number;
    top: string;
    middle: string;
    start: string;
    end?: string;
    label: string;
  } = $props();
  const slots = $derived(Math.max(60, data.length));
  const g = $derived(geometry(data, max, slots));
  const g2 = $derived(data2 ? geometry(data2, max, slots) : null);
</script>

<div class="chartbox">
  <div class="yl num" aria-hidden="true"><span>{top}</span><span>{middle}</span><span>0</span></div>
  <svg class="chart" viewBox="0 0 100 40" preserveAspectRatio="none" role="img" aria-label={label} focusable="false">
    <path class="a" d={g.area} />
    <path class="l" d={g.line} />
    {#if g2}<path class="l2" d={g2.line} />{/if}
  </svg>
  <div class="xl" aria-hidden="true"><span>{start}</span><span>{end}</span></div>
</div>
