<script lang="ts" generics="T extends string">
  let {
    options, value, label, disabled = false, onchange,
  }: { options: { value: T; label: string }[]; value: T; label: string; disabled?: boolean; onchange: (v: T) => void } = $props();
</script>

<div class="seg" role="group" aria-label={label}>
  {#each options as o (o.value)}
    <button type="button" aria-pressed={o.value === value} {disabled} onclick={() => onchange(o.value)}>{o.label}</button>
  {/each}
</div>
