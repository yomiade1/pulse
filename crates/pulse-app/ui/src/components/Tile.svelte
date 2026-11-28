<script lang="ts">
  import { router, type ViewId } from '../lib/nav.svelte';
  import Icon from './Icon.svelte';
  import Spark from './Spark.svelte';
  let {
    view, color, label, value, unit = '', sub, data, max,
  }: { view: ViewId; color: string; label: string; value: string; unit?: string; sub: string; data: readonly (number | null)[]; max: number } = $props();
</script>

<button type="button" class="tile c-{color}" onclick={() => router.go(view)} aria-label="{label}: {value}{unit ? ` ${unit}` : ''}, {sub}. Open {label}">
  <span class="k"><Icon name={view} />{label}</span>
  <span class="v num">{value}{#if unit}{" "}<small>{unit}</small>{/if}</span>
  <span class="s">{sub}</span>
  <Spark {data} {max} />
</button>
