// A recorded replay of the bridge for the Playwright suite (built only with `vite build --mode mock`).
// It answers every command from tests/fixtures/recording.json, keeps settings in memory and pushes the
// recorded snapshots as engine events. Query options:
//   ?manual            do not tick on a timer; tests call window.__pulseMock.tick()
//   ?scenario=desktop  no GPU reading and no battery (absent hardware)
//   ?scenario=blocked  another Pulse holds the instance lock
//   ?hinted            the close-to-tray explanation was already shown
//   ?scenario=managed  administrative policy locks integrations, command lines and the update channel
//   ?update=available  an update is waiting to be installed
import recording from '../../../tests/fixtures/recording.json';
import type { Transport } from '../bridge';
import type { Bootstrap, ProcessDetail, ProcessRow, Settings, Snapshot } from '../types';

type Handler = (payload: unknown) => void;
const params = new URLSearchParams(location.search);
const scenario = params.get('scenario') ?? '';
const listeners = new Map<string, Set<Handler>>();
const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
let frame = 0;
let settings: Settings = structuredClone(recording.bootstrap.settings as Settings);
let startup = { enabled: false, otherProgram: null as string | null };
const ended = new Set<string>();
const MANAGED = {
  locked: {
    Integrations: 'machine', DetailedProcessAccess: 'machine', ProjectArguments: 'machine', ProjectWorkingDirectories: 'machine',
    RedactCommandLines: 'machine', UpdateChannel: 'user',
  } as Record<string, 'machine' | 'user'>,
  ignored: [],
};
const policy = scenario === 'managed' ? MANAGED : { locked: {} as Record<string, 'machine' | 'user'>, ignored: [] };
if (scenario === 'managed') settings = { ...settings, Integrations: false, DetailedProcessAccess: false, UpdateChannel: 'stable' };
let update = params.get('update') === 'available'
  ? { ...recording.bootstrap.update, state: 'available', availableVersion: '1.0.0', notes: 'Fixes and improvements.' }
  : { ...recording.bootstrap.update };

function shape(s: Snapshot): Snapshot {
  let out = s;
  if (ended.size) {
    out = { ...out, Processes: out.Processes.filter((p) => !ended.has(`${p.Pid}:${p.Created}`)) };
  }
  if (scenario === 'desktop') {
    out = {
      ...out,
      Gpu: { ...(out.Gpu as NonNullable<Snapshot['Gpu']>), Value: null, Status: 'no GPU engine counters' },
      Battery: { ...out.Battery, Value: null, Status: 'no battery / unknown battery' },
      PowerState: 'Plugged in',
    };
  }
  return out;
}

function current(): Snapshot {
  return shape(recording.snapshots[frame % recording.snapshots.length] as Snapshot);
}

function emit(event: string, payload: unknown) {
  for (const h of listeners.get(event) ?? []) h(structuredClone(payload));
}

function tick() {
  frame++;
  emit('pulse://snapshot', current());
}

function find(pid: number, created: string): ProcessRow {
  const p = current().Processes.find((x) => x.Pid === pid && x.Created === created);
  if (!p) throw 'This process has exited, or its ID now belongs to another process.';
  return p;
}

function protectedReason(p: ProcessRow): string | null {
  if (p.Pid <= 4) return 'The monitor and system processes are protected';
  if (!p.Path) return 'Executable identity unavailable';
  if (/^C:\\Windows\\/i.test(p.Path)) return 'Windows system executables are protected';
  if (/pulse-app\.exe$/i.test(p.Path)) return 'The monitor and system processes are protected';
  return null;
}

function detail(p: ProcessRow, args: boolean): ProcessDetail {
  const parent = current().Processes.find((x) => x.Name === 'explorer.exe') ?? null;
  return {
    Process: p,
    Lifecycle: 'Live at inspection',
    CommandLine: args ? `"${p.Path ?? p.Name}" --port 3000 --token=[redacted]` : null,
    Version: p.Path ? '22.11.0.0' : null,
    Architecture: 'x64',
    Parent: parent && parent.Pid !== p.Pid ? { ...parent, PrivateBytes: null, WorkingSet: null, Threads: null, ReadBytes: null, WriteBytes: null, IoRate: null } : null,
    Signature: p.Path ? 'On-disk signature trusted (offline; revocation not checked)' : 'Unavailable',
    Publisher: p.Path ? 'Example Publisher Ltd' : null,
    UserTicks: 1_200_000,
    KernelTicks: 300_000,
    PeakWorkingSet: p.WorkingSet,
    Handles: 412,
    Issues: [],
  };
}

// A plausible tree for the recording: within an app the oldest process starts the others; apps started after
// explorer.exe were started by it; a creation-time check keeps a newer "parent" out, as the engine does.
function treeLinks() {
  const procs = current().Processes;
  const older = (a: ProcessRow, b: ProcessRow) => BigInt(a.Created) <= BigInt(b.Created);
  const explorer = procs.find((p) => p.Name === 'explorer.exe');
  const terminal = procs.find((p) => p.Name === 'WindowsTerminal.exe');
  return procs.map((p) => {
    if (p.Name === 'pulse-app.exe' && terminal && older(terminal, p)) return { pid: p.Pid, created: p.Created, parentPid: terminal.Pid, parentCreated: terminal.Created };
    const sameApp = procs.filter((q) => q.Name === p.Name && q !== p && older(q, p) && q.Created !== p.Created);
    const head = sameApp.sort((a, b) => (BigInt(a.Created) < BigInt(b.Created) ? -1 : 1))[0];
    const parent = head ?? (explorer && explorer !== p && p.Pid > 4 && p.Path && !/\\Windows\\/i.test(p.Path) && older(explorer, p) ? explorer : null);
    return { pid: p.Pid, created: p.Created, parentPid: parent?.Pid ?? null, parentCreated: parent?.Created ?? null };
  });
}

function treeMembers(root: ProcessRow): ProcessRow[] {
  const links = treeLinks();
  const procs = current().Processes;
  const out: ProcessRow[] = [];
  const walk = (pid: number, created: string) => {
    for (const l of links.filter((x) => x.parentPid === pid && x.parentCreated === created)) {
      walk(l.pid, l.created);
      out.push(procs.find((q) => q.Pid === l.pid && q.Created === l.created)!);
    }
  };
  walk(root.Pid, root.Created);
  return out;
}

function assessTree(root: ProcessRow) {
  const members = treeMembers(root).map((m) => {
    const reason = protectedReason(m);
    return { pid: m.Pid, created: m.Created, name: m.Name, verdict: reason ? 'blocked' : 'human_review', reasons: [reason ?? 'Unsaved work and child processes are unknown; confirm before ending it.'] };
  });
  const rootReason = protectedReason(root);
  const reasons = [
    ...(rootReason ? [`${root.Name} (PID ${root.Pid}) is protected: ${rootReason}`] : []),
    ...members.filter((m) => m.verdict === 'blocked').map((m) => `${m.name} (PID ${m.pid}) is protected: ${m.reasons.join('; ')}`),
  ];
  return {
    root: { Pid: root.Pid, Created: root.Created, Verdict: rootReason ? 'blocked' : 'human_review', Reasons: [rootReason ?? 'Unsaved work'], GracefulAvailable: false, ForceAvailable: !rootReason },
    members, allowed: reasons.length === 0, reasons,
  };
}

const handlers: Record<string, (a: Record<string, unknown>) => unknown> = {
  bootstrap: () => {
    if (scenario === 'blocked') {
      return { ...recording.bootstrap, blocked: 'Another copy of Pulse is already monitoring this PC: the headless pulse-host or the older Pulse desktop. Quit it, then choose Try again.', settings: null, snapshot: null, series: [], ports: null, projects: null };
    }
    return {
      ...recording.bootstrap,
      snapshot: current(),
      settings,
      startup,
      closeHintShown: params.has('hinted'),
      containers: settings.DockerEnabled ? recording.containers : null,
      agents: settings.AgentLogsEnabled ? recording.agents : null,
      view: params.get('view'),
      policy,
      update: { ...update, managed: 'UpdateChannel' in policy.locked },
      notifications: params.has('notifications'),
    };
  },
  retry_engine: () => { throw 'Another copy of Pulse is still running.'; },
  health_report: () => recording.health,
  insights: () => [],
  history: (a) => (recording.history as Record<string, unknown>)[String(a.hours)] ?? recording.history[24],
  history_range: (a) => {
    const from = a.from as number, to = a.to as number;
    const T0 = Date.parse('2026-11-28T09:00:00Z');
    const key = [24, 168, 720].find((h) => T0 - h * 3_600_000 <= from) ?? 720;
    const r = (recording.history as Record<string, { bucketMinutes: number; system: { At: number }[]; apps: unknown[] }>)[String(key)];
    return {
      from, to, bucketMinutes: r.bucketMinutes, system: r.system.filter((p) => p.At >= from && p.At <= to), apps: r.apps,
      coverage: `${r.bucketMinutes}-minute UTC buckets; apps over the whole UTC hours that intersect the range`,
    };
  },
  app_history: (a) => {
    const from = a.from as number, to = a.to as number;
    const app = (recording.history[720].apps as { Identity: string; AverageCpu: number | null; AveragePrivateBytes: number | null }[]).find((x) => x.Identity === a.identity);
    if (!app) return [];
    const out = [];
    for (let t = Math.floor(from / 3_600_000) * 3_600_000, i = 0; t <= to && i < 2000; t += 3_600_000, i++) {
      out.push({ at: t, cpu: app.AverageCpu == null ? null : Math.round(app.AverageCpu * (1 + 0.4 * Math.sin(i / 3)) * 10) / 10, privateBytes: app.AveragePrivateBytes, observedSeconds: 3600 });
    }
    return out;
  },
  export_history: (a) => `C:\\Users\\dev\\Downloads\\pulse-history-${a.hours}h-20261128T090000Z.csv`,
  inspect: (a) => detail(find(a.pid as number, a.created as string), !!a.arguments),
  assess: (a) => {
    const p = find(a.pid as number, a.created as string);
    const reason = protectedReason(p);
    return {
      Pid: p.Pid, Created: p.Created, Verdict: reason ? 'blocked' : 'human_review',
      Reasons: [reason ?? 'Unsaved work and child processes are unknown; confirm before ending it.'],
      GracefulAvailable: !reason && /chrome|Code|slack|Spotify/.test(p.Name), ForceAvailable: !reason,
    };
  },
  process_tree: () => treeLinks(),
  assess_tree: (a) => assessTree(find(a.pid as number, a.created as string)),
  end_tree: (a) => {
    const root = find(a.pid as number, a.created as string);
    if (a.confirmation !== root.Name) return { Status: 'refused', Message: 'Type the exact process name to confirm force termination' };
    const t = assessTree(root);
    if (!t.allowed) return { Status: 'refused', Message: `Nothing was ended. ${t.reasons.join(' ')}` };
    for (const m of [...treeMembers(root), root]) ended.add(`${m.Pid}:${m.Created}`);
    return { Status: 'requested', Message: `Termination requested for all ${t.members.length + 1} processes in the tree, children first.` };
  },
  end_process: (a) => {
    const p = find(a.pid as number, a.created as string);
    if (a.force && a.confirmation !== p.Name) return { Status: 'refused', Message: 'Type the exact process name to confirm force termination' };
    if (a.force) {
      ended.add(`${p.Pid}:${p.Created}`);
      return { Status: 'requested', Message: 'Termination requested for the verified process instance only; descendants were not terminated.' };
    }
    return { Status: 'requested', Message: 'Window close requested. The app may prompt to save or refuse to close.' };
  },
  configure: (a) => {
    const patch = a.patch as Partial<Settings>;
    const errors: Record<string, string> = {};
    for (const [k, v] of Object.entries(patch)) {
      if (k in policy.locked) { errors[k] = 'Your organization manages this setting.'; continue; }
      if (k === 'ProjectRoots') {
        for (const root of v as string[]) {
          if (!/^[A-Za-z]:\\|^\\\\/.test(root)) errors[k] = `“${root}” is not a full folder path, such as C:\\src\\app.`;
          else if (/missing/i.test(root)) errors[k] = `The folder “${root}” does not exist.`;
        }
      }
      if (k === 'AlertRules') {
        const r = v as Settings['AlertRules'];
        if (!(r.Cpu.Threshold >= 1 && r.Cpu.Threshold <= 100) || !(r.Memory.Threshold >= 1 && r.Memory.Threshold <= 100)) errors[k] = 'Choose a percentage between 1 and 100.';
      }
      if (k === 'IntervalSeconds' && !((v as number) >= 1 && (v as number) <= 10)) errors[k] = 'Choose an update speed between 1 and 10 seconds.';
    }
    if (Object.keys(errors).length) throw errors;
    settings = { ...settings, ...patch };
    if (patch.ProjectRoots && patch.ProjectRoots.length === 0) settings.ProjectRoots = null;
    setTimeout(() => {
      emit('pulse://settings', settings);
      if (patch.DockerEnabled) emit('pulse://containers', recording.containers);
      if (patch.AgentLogsEnabled) emit('pulse://agents', recording.agents);
    }, 0);
    return settings;
  },
  set_startup: (a) => (startup = { enabled: !!a.enabled, otherProgram: null }),
  audio_sessions: () => recording.audio,
  set_audio: () => null,
  bluetooth_devices: () => recording.bluetooth,
  wake_report: () => recording.wake,
  pick_project_folder: () => 'C:\\src\\docs-site',
  reveal_path: () => null,
  open_data_folder: () => null,
  open_local_port: (a) => { if (!(Number(a.port) >= 1 && Number(a.port) <= 65535)) throw 'That port cannot be opened.'; return null; },
  open_main: () => null,
  flyout_ready: () => null,
  hide_flyout: () => null,
  close_to_tray: () => null,
  quit_app: () => null,
  update_status: () => update,
  check_updates: () => (update = { ...update, state: 'current', checkedAt: Date.parse('2026-11-28T09:00:00Z'), message: null }),
  install_update: () => { update = { ...update, state: 'installing' }; setTimeout(() => emit('pulse://update', update), 0); return null; },
  diagnostics_bundle: () => 'C:\\Users\\dev\\Downloads\\pulse-diagnostics-20261128T090000Z.zip',
};

export const transport: Transport = {
  async invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
    calls.push({ cmd, args: args ? structuredClone(args) : undefined });
    const h = handlers[cmd];
    if (!h) throw `Unknown command ${cmd}`;
    await Promise.resolve();
    return structuredClone(h(args ?? {})) as T;
  },
  async listen<T>(event: string, handler: (payload: T) => void) {
    const set = listeners.get(event) ?? new Set<Handler>();
    set.add(handler as Handler);
    listeners.set(event, set);
    return () => set.delete(handler as Handler);
  },
};

declare global {
  interface Window {
    __pulseMock: {
      tick: () => void;
      emit: (event: string, payload: unknown) => void;
      calls: typeof calls;
      frame: () => number;
    };
  }
}
window.__pulseMock = { tick, emit, calls, frame: () => frame };
if (!params.has('manual') && scenario !== 'blocked') setInterval(tick, 2000);
