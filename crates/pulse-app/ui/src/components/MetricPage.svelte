<script lang="ts">
  import type { Snippet } from 'svelte';
  import { router } from '../lib/nav.svelte';
  import Chart from './Chart.svelte';
  import ViewHead from './ViewHead.svelte';

  let {
    title, sub = '', color, color2 = color, big, legend = null, data, data2 = null, max, top, middle, start, label, stats, children,
  }: {
    title: string;
    sub?: string;
    color: string;
    color2?: string;
    big: string;
    legend?: [string, string] | null;
    data: readonly (number | null)[];
    data2?: readonly (number | null)[] | null;
    max: number;
    top: string;
    middle: string;
    start: string;
    label: string;
    stats: [string, string][];
    children?: Snippet;
  } = $props();
</script>

<ViewHead {title} {sub}>
  {#snippet tools()}
    <span class="chip ok">Live</span>
    <button type="button" class="btn ghost" onclick={() => router.go('history')}>Open history</button>
  {/snippet}
</ViewHead>

<section class="panel c-{color}" aria-label="{title} now">
  <div class="pad">
    <div class="big">
      <b class="num">{big}</b>
      {#if legend}
        <div class="legend" aria-hidden="true"><span><i></i>{legend[0]}</span><span class="c-{color2}"><i class="d"></i>{legend[1]}</span></div>
      {/if}
    </div>
  </div>
  <Chart {data} {data2} {max} {top} {middle} {start} {label} />
  <dl class="stats">
    {#each stats as [k, v] (k)}<div><dt>{k}</dt><dd class="num">{v}</dd></div>{/each}
  </dl>
</section>
{@render children?.()}
