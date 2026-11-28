// Opening and closing the inspector, returning focus to where the person was (B4, U6).
import { app, type Target } from './state.svelte';

let returnTo: HTMLElement | null = null;

export function openInspector(target: Target, from?: HTMLElement | null) {
  const active = document.activeElement as HTMLElement | null;
  returnTo = from ?? (active && active !== document.body ? active : null);
  app.target = target;
}

export function closeInspector() {
  if (!app.target) return;
  app.target = null;
  const el = returnTo;
  returnTo = null;
  if (el && document.contains(el)) el.focus();
  else {
    // The row may have been re-rendered: find it again by key.
    const key = el?.dataset?.key;
    const again = key ? document.querySelector<HTMLElement>(`tr[data-key="${CSS.escape(key)}"]`) : null;
    (again ?? document.querySelector<HTMLElement>('main h1'))?.focus();
  }
}

export function processKey(pid: number, created: string): string {
  return `${pid}:${created}`;
}
