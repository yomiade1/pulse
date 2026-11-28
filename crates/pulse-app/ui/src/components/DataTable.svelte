<script lang="ts" module>
  import type { Sortable } from '../lib/table';
  export interface Column<T> {
    key: string;
    label: string;
    /** Right-aligned, sorts descending first. */
    numeric?: boolean;
    value: (row: T) => Sortable;
    text: (row: T) => string;
    cls?: string;
    mono?: boolean;
    bar?: { value: (row: T) => number | null; max: number; color: string };
    chip?: (row: T) => { label: string; tone: string } | null;
  }
</script>

<script lang="ts" generics="T">
  // One table for every list: keyed rows whose values update in place (B1), sortable headers with their
  // state announced, a filter, Enter/Space to activate a row and arrow keys between rows (B4), and an order
  // that pauses while the pointer is over the table or focus is inside it.
  import { filterRows, nextSort, reconcile, sortRows, type SortState } from '../lib/table';
  import Icon from './Icon.svelte';

  let {
    columns, rows, key, sort, label, filter = '', onactivate, selected = null, empty = 'Nothing matches that filter.',
    hint = 'Press Enter on a row to inspect it.',
  }: {
    columns: Column<T>[];
    rows: readonly T[];
    key: (row: T) => string;
    sort: SortState;
    label: string;
    filter?: string;
    onactivate?: (row: T, el: HTMLElement) => void;
    selected?: string | null;
    empty?: string;
    hint?: string;
  } = $props();

  // svelte-ignore state_referenced_locally
  let st = $state<SortState>({ ...sort });
  let hovering = $state(false);
  let focused = $state(false);
  let active = $state<string | null>(null);
  let body: HTMLTableSectionElement;

  const col = $derived(columns.find((c) => c.key === st.key) ?? columns[0]);
  const filtered = $derived(filterRows(rows, filter, columns.map((c) => c.text)));
  const byKey = $derived(new Map(filtered.map((r) => [key(r), r])));
  const sortedKeys = $derived(sortRows(filtered, col.value, st.dir, key).map(key));
  let previous: string[] = [];
  let forced = false;
  const order = $derived.by(() => {
    const next = reconcile(previous, sortedKeys, (hovering || focused) && !forced);
    forced = false;
    previous = next;
    return next;
  });
  const tabStop = $derived(active && byKey.has(active) ? active : selected && byKey.has(selected) ? selected : order[0]);

  function choose(c: Column<T>) {
    forced = true;
    st = nextSort(st, c.key, !!c.numeric);
  }

  function rowsEls(): HTMLTableRowElement[] {
    return Array.from(body?.querySelectorAll<HTMLTableRowElement>('tr[data-key]') ?? []);
  }

  function keydown(e: KeyboardEvent, r: T, k: string) {
    const els = rowsEls();
    const i = els.findIndex((el) => el.dataset.key === k);
    let target: HTMLTableRowElement | undefined;
    if (e.key === 'Enter' || e.key === ' ') {
      e.preventDefault();
      onactivate?.(r, e.currentTarget as HTMLElement);
      return;
    }
    if (e.key === 'ArrowDown') target = els[i + 1];
    else if (e.key === 'ArrowUp') target = els[i - 1];
    else if (e.key === 'Home') target = els[0];
    else if (e.key === 'End') target = els[els.length - 1];
    else return;
    e.preventDefault();
    if (target) {
      active = target.dataset.key ?? null;
      target.focus();
    }
  }

  function sortLabel(c: Column<T>): 'ascending' | 'descending' | undefined {
    if (c.key !== st.key) return undefined;
    return st.dir < 0 ? 'descending' : 'ascending';
  }
</script>

<div
  class="tw"
  role="presentation"
  onpointerenter={() => (hovering = true)}
  onpointerleave={() => (hovering = false)}
  onfocusin={() => (focused = true)}
  onfocusout={(e) => {
    const to = e.relatedTarget as Node | null;
    if (!to || !(e.currentTarget as HTMLElement).contains(to)) focused = false;
  }}
>
  <table aria-label={label}>
    {#if onactivate}<caption class="sr-only">{hint}</caption>{/if}
    <thead>
      <tr>
        {#each columns as c (c.key)}
          <th class:n={c.numeric} aria-sort={sortLabel(c)} scope="col">
            <button type="button" onclick={() => choose(c)}>
              {c.label}<span aria-hidden="true">{c.key === st.key ? (st.dir < 0 ? '↓' : '↑') : ''}</span>
            </button>
          </th>
        {/each}
      </tr>
    </thead>
    <tbody bind:this={body}>
      {#each order as k (k)}
        {@const r = byKey.get(k)}
        {#if r}
          <tr
            data-key={k}
            tabindex={onactivate ? (k === tabStop ? 0 : -1) : undefined}
            class:selected={k === selected}
            aria-current={k === selected ? 'true' : undefined}
            onclick={(e) => onactivate?.(r, e.currentTarget)}
            onkeydown={(e) => keydown(e, r, k)}
            onfocus={() => (active = k)}
          >
            {#each columns as c (c.key)}
              {@const chip = c.chip?.(r)}
              <td class="{c.cls ?? ''}" class:n={c.numeric} class:num={c.numeric}>
                {#if c.bar}
                  {@const v = c.bar.value(r)}
                  <span class="cellbar c-{c.bar.color}" aria-hidden="true"><i style:transform="scaleX({v == null ? 0 : Math.min(1, Math.max(0, v / c.bar.max))})"></i></span>
                {/if}
                {#if c.mono}<span class="mono">{c.text(r)}</span>{:else}{c.text(r)}{/if}
                {#if chip}<span class="chip {chip.tone}">{#if chip.tone === 'warn' || chip.tone === 'crit'}<Icon name="warn" />{/if}{chip.label}</span>{/if}
              </td>
            {/each}
          </tr>
        {/if}
      {/each}
    </tbody>
  </table>
  {#if order.length === 0}<p class="hint">{empty}</p>{/if}
</div>
