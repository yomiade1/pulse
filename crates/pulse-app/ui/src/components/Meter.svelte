<script lang="ts">
  // A horizontal meter; the fill is a transform so only one style property changes per sample.
  let { value, color = 'accent', label }: { value: number | null; color?: string; label: string } = $props();
  const ratio = $derived(value == null ? 0 : Math.min(1, Math.max(0, value)));
</script>

<div class="meter c-{color}" role="meter" aria-label={label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={value == null ? undefined : Math.round(ratio * 100)}>
  <i style:transform="scaleX({ratio})"></i>
</div>
