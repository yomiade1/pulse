<script lang="ts">
  // The view heading takes focus after navigation so screen readers announce the new view.
  import type { Snippet } from 'svelte';
  import { router } from '../lib/nav.svelte';
  let { title, sub = '', tools }: { title: string; sub?: string; tools?: Snippet } = $props();
  let h: HTMLHeadingElement;
  $effect(() => {
    // First mount after a navigation.
    if (router.visits > 0) h?.focus({ preventScroll: true });
  });
</script>

<div class="vh">
  <div>
    <h1 bind:this={h} tabindex="-1">{title}</h1>
    {#if sub}<p>{sub}</p>{/if}
  </div>
  {#if tools}<div class="tools">{@render tools()}</div>{/if}
</div>
