// Toasts: non-modal, de-duplicated, rate-limited feedback (B2, U5). Announced through one polite live region.
export const SERIES_LIMIT = 120;

export type Tone = 'info' | 'warn' | 'error';
export interface Toast {
  id: number;
  text: string;
  tone: Tone;
  action?: { label: string; run: () => void };
}

const MAX = 3;
let next = 1;
const recent = new Map<string, number>();

class Toasts {
  items = $state<Toast[]>([]);
}
export const toasts = new Toasts();

export function toast(text: string, opts: { tone?: Tone; action?: Toast['action']; ms?: number } = {}) {
  const now = Date.now();
  // The same message within 10 s is not repeated.
  const last = recent.get(text);
  if (last && now - last < 10_000) return;
  recent.set(text, now);
  const t: Toast = { id: next++, text, tone: opts.tone ?? 'info', action: opts.action };
  toasts.items = [...toasts.items.slice(-(MAX - 1)), t];
  const ms = opts.ms ?? (t.tone === 'error' || t.action ? 9000 : 5000);
  setTimeout(() => dismiss(t.id), ms);
}

export function dismiss(id: number) {
  toasts.items = toasts.items.filter((t) => t.id !== id);
}
