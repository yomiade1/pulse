// Application state. Large records (snapshot, inventories, series) are held as raw state and replaced
// wholesale when the engine pushes a new one; views derive what they show, and keyed blocks update existing
// elements in place instead of rebuilding the view (B1).
import { api, message, on } from './bridge';
import { applyTheme } from './theme';
import { SERIES_LIMIT, toast } from './ui.svelte';
import type {
  AgentInventory, Alert, AppRow, Bootstrap, ConfirmStyle, ContainerInventory, PortInventory, ProcessRow,
  PolicyView, ProjectInventory, SeriesPoint, Settings, Snapshot, StartupState, UpdateStatus,
} from './types';

export type Target =
  | { kind: 'app'; identity: string }
  | { kind: 'process'; pid: number; created: string };

class AppState {
  ready = $state(false);
  blocked = $state<string | null>(null);
  version = $state('');
  settings = $state.raw<Settings | null>(null);
  snapshot = $state.raw<Snapshot | null>(null);
  series = $state.raw<SeriesPoint[]>([]);
  ports = $state.raw<PortInventory | null>(null);
  projects = $state.raw<ProjectInventory | null>(null);
  containers = $state.raw<ContainerInventory | null>(null);
  agents = $state.raw<AgentInventory | null>(null);
  health = $state<string | null>(null);
  insights = $state.raw<string[]>([]);
  notices = $state.raw<string[]>([]);
  alerts = $state.raw<Alert[]>([]);
  startup = $state.raw<StartupState>({ enabled: false, otherProgram: null });
  closeHintShown = $state(false);
  closeRequested = $state(false);
  confirmStyle = $state<ConfirmStyle>('typed');
  /** Set when the window opened on a specific view (from the flyout or the command line). */
  initialView = $state<string | null>(null);
  target = $state.raw<Target | null>(null);
  policy = $state.raw<PolicyView>({ locked: {}, ignored: [] });
  update = $state.raw<UpdateStatus | null>(null);
  /** Windows notifications are available (an installer registered Pulse). */
  notifications = $state(false);
  private insightTimer = 0;

  apply(b: Bootstrap) {
    this.version = b.version;
    this.blocked = b.blocked;
    this.settings = b.settings;
    this.snapshot = b.snapshot;
    this.series = b.series;
    this.ports = b.ports;
    this.projects = b.projects;
    this.containers = b.containers;
    this.agents = b.agents;
    this.health = b.health;
    this.insights = b.insights;
    this.notices = b.notices;
    this.startup = b.startup;
    this.closeHintShown = b.closeHintShown;
    this.confirmStyle = b.confirmStyle;
    this.initialView = b.view;
    this.policy = b.policy;
    this.update = b.update;
    this.notifications = b.notifications;
    if (b.settings) applyTheme(b.settings.Theme);
    this.ready = true;
  }

  async start(onNavigate?: (view: string) => void) {
    await Promise.all([
      on('pulse://snapshot', (s) => this.pushSnapshot(s)),
      on('pulse://health', (h) => (this.health = h)),
      on('pulse://alert', (a) => {
        this.alerts = [...this.alerts.slice(-9), a];
        toast(`${a.Title}. ${a.Message}`, { tone: 'warn' });
      }),
      on('pulse://notice', (n) => {
        this.notices = [...this.notices, n];
        toast(n, { tone: 'warn' });
      }),
      on('pulse://settings', (s) => {
        this.settings = s;
        applyTheme(s.Theme);
      }),
      on('pulse://ports', (p) => (this.ports = p)),
      on('pulse://projects', (p) => (this.projects = p)),
      on('pulse://containers', (c) => (this.containers = c)),
      on('pulse://agents', (a) => (this.agents = a)),
      on('pulse://policy', (p) => (this.policy = p)),
      on('pulse://update', (u) => (this.update = u)),
      on('pulse://navigate', (v) => onNavigate?.(v)),
      on('pulse://close-requested', () => (this.closeRequested = true)),
    ]);
    try {
      this.apply(await api.bootstrap());
    } catch (e) {
      this.blocked = message(e);
      this.ready = true;
    }
    for (const n of this.notices) toast(n, { tone: 'warn' });
  }

  pushSnapshot(s: Snapshot) {
    this.snapshot = s;
    const p: SeriesPoint = {
      at: Date.parse(s.At),
      cpu: s.Cpu.Value,
      memoryUsed: s.MemoryUsed.Value,
      memoryTotal: s.MemoryTotal.Value,
      download: s.Download.Value,
      upload: s.Upload.Value,
      gpu: s.Gpu?.Value ?? null,
      diskRead: s.DiskRead?.Value ?? null,
      diskWrite: s.DiskWrite?.Value ?? null,
    };
    const next = this.series.length >= SERIES_LIMIT ? this.series.slice(1) : this.series.slice();
    next.push(p);
    this.series = next;
    // Insights are cheap but not pushed; refresh them every fifth sample.
    if (++this.insightTimer % 5 === 0) {
      api.insights().then((i) => (this.insights = i), () => {});
    }
  }

  async configure(patch: Partial<Settings>): Promise<Record<string, string> | null> {
    try {
      this.settings = await api.configure(patch);
      applyTheme(this.settings.Theme);
      return null;
    } catch (e) {
      if (e && typeof e === 'object') return e as Record<string, string>;
      return { '': message(e) };
    }
  }

  /** Where policy fixes a setting, if it does. */
  managed(field: keyof Settings): boolean {
    return field in this.policy.locked;
  }

  // ---- lookups ----

  processesOf(identity: string): ProcessRow[] {
    return (this.snapshot?.Processes ?? []).filter((p) => appIdentity(p) === identity);
  }

  app(identity: string): AppRow | undefined {
    return this.snapshot?.Apps.find((a) => a.Identity === identity);
  }

  process(pid: number, created: string): ProcessRow | undefined {
    return this.snapshot?.Processes.find((p) => p.Pid === pid && p.Created === created);
  }

  /** The app a process belongs to, by executable identity. */
  appOf(p: ProcessRow): AppRow | undefined {
    const id = appIdentity(p);
    return this.snapshot?.Apps.find((a) => a.Identity === id);
  }
}

/** As the engine groups processes (accounting::identity): the upper-cased executable path, or an isolated key
 * when the path is unknown so unrelated processes are never merged. */
export function appIdentity(p: ProcessRow): string {
  return p.Path ? p.Path.toUpperCase() : `unknown:${p.Pid}:${p.Created}`;
}

export const app = new AppState();
