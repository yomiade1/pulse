// Sections, grouped as in the prototype (U1). Hardware that is not present is left out of the rail; its view
// still opens (from a link or the palette) and explains why there is nothing to show.
import type { Snapshot } from './types';

export type ViewId =
  | 'overview' | 'processes' | 'cpu' | 'memory' | 'gpu' | 'storage' | 'network'
  | 'ports' | 'projects' | 'containers' | 'agents' | 'devices' | 'history' | 'settings' | 'about';

export const GROUPS: { label: string; items: { id: ViewId; title: string }[] }[] = [
  { label: 'Monitor', items: [
    { id: 'overview', title: 'Overview' }, { id: 'processes', title: 'Apps & processes' }, { id: 'cpu', title: 'CPU' },
    { id: 'memory', title: 'Memory' }, { id: 'gpu', title: 'GPU' }, { id: 'storage', title: 'Storage' }, { id: 'network', title: 'Network' },
  ] },
  { label: 'Developer', items: [
    { id: 'ports', title: 'Ports' }, { id: 'projects', title: 'Projects' }, { id: 'containers', title: 'Containers' }, { id: 'agents', title: 'AI agents' },
  ] },
  { label: 'System', items: [{ id: 'devices', title: 'Devices & power' }, { id: 'history', title: 'History' }] },
];

export const TITLES: Record<ViewId, string> = {
  ...(Object.fromEntries(GROUPS.flatMap((g) => g.items.map((i) => [i.id, i.title]))) as Record<ViewId, string>),
  settings: 'Settings',
  about: 'About & health',
};

export function isView(v: string | null | undefined): v is ViewId {
  return !!v && v in TITLES;
}

/** A GPU reading exists (or is starting): otherwise the GPU section is hidden (B7). */
export function hasGpu(s: Snapshot | null): boolean {
  const g = s?.Gpu;
  return !!g && (g.Value != null || /warming/i.test(g.Status));
}

export function hasBattery(s: Snapshot | null): boolean {
  return s?.Battery.Value != null;
}

export function visibleIn(id: ViewId, s: Snapshot | null): boolean {
  if (id === 'gpu') return s == null || hasGpu(s);
  return true;
}

class Router {
  view = $state<ViewId>('overview');
  /** Incremented on each navigation so the view heading can take focus. */
  visits = $state(0);

  go(v: string, focus = true) {
    const id: ViewId = isView(v) ? v : 'overview';
    this.view = id;
    if (focus) this.visits++;
    try {
      history.replaceState(null, '', `#${id}`);
    } catch {
      /* not available in some test contexts */
    }
  }
}

export const router = new Router();
