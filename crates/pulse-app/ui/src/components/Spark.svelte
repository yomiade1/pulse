<script lang="ts">
  // A small area chart. Only the two path attributes change per sample.
  import { geometry } from '../lib/scale';
  let { data, max, cls = 'spark' }: { data: readonly (number | null)[]; max: number; cls?: string } = $props();
  const g = $derived(geometry(data, max));
</script>

<svg class={cls} viewBox="0 0 100 40" preserveAspectRatio="none" aria-hidden="true" focusable="false">
  <path class="a" d={g.area} />
  <path class="l" d={g.line} />
</svg>
