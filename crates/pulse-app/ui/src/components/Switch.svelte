<script lang="ts">
  // `managed` marks a setting fixed by administrative policy: the switch is disabled and says why.
  let {
    checked, label, description = '', disabled = false, managed = false, onchange,
  }: { checked: boolean; label: string; description?: string; disabled?: boolean; managed?: boolean; onchange: (v: boolean) => void } = $props();
  const id = `sw-${Math.random().toString(36).slice(2, 9)}`;
</script>

<div class="opt">
  <div class="grow">
    <div id="{id}-l">{label}{#if managed} <span class="chip managed">Managed by your organization</span>{/if}</div>
    {#if description}<div class="d" id="{id}-d">{description}</div>{/if}
  </div>
  <button
    type="button"
    class="switch"
    role="switch"
    aria-checked={checked}
    aria-labelledby="{id}-l"
    aria-describedby={description ? `${id}-d` : undefined}
    disabled={disabled || managed}
    onclick={() => onchange(!checked)}
  ></button>
</div>
