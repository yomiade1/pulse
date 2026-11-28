// Writes recording.json: a deterministic replay of what the engine sends over the bridge, in the exact contract
// shapes (tests/contracts). It is example data for tests, not a reading of any real PC. The Rust test
// `ui_recording_matches_the_contracts` validates every record against the contract schemas.
//
//   node tests/fixtures/make-recording.mjs
import { writeFileSync } from 'node:fs';

let seed = 42;
const rnd = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
const r = (a, b) => a + rnd() * (b - a);
const KB = 1024, MB = 1024 * KB, GB = 1024 * MB;
const T0 = Date.parse('2026-11-28T09:00:00Z');
const FRAMES = 12;
const INTERVAL = 2;
const ticks = (ms) => (BigInt(Math.round(ms)) * 10000n + 621355968000000000n).toString();
const iso = (ms) => new Date(ms).toISOString().replace('.000Z', '+00:00');
const uuid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;

// [name, path, count, cpu, private MB]
const APPS = [
  ['chrome.exe', 'C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe', 6, 6.2, 4300],
  ['Code.exe', 'C:\\Users\\dev\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe', 5, 4.1, 3900],
  ['node.exe', 'C:\\Program Files\\nodejs\\node.exe', 3, 11.5, 820],
  ['Docker Desktop.exe', 'C:\\Program Files\\Docker\\Docker\\Docker Desktop.exe', 2, 1.8, 2600],
  ['postgres.exe', 'C:\\Program Files\\PostgreSQL\\17\\bin\\postgres.exe', 4, 0.6, 410],
  ['WindowsTerminal.exe', 'C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal_1.22\\WindowsTerminal.exe', 1, 0.4, 210],
  ['slack.exe', 'C:\\Users\\dev\\AppData\\Local\\slack\\slack.exe', 3, 0.9, 940],
  ['python.exe', 'C:\\Python313\\python.exe', 2, 3.3, 360],
  ['explorer.exe', 'C:\\Windows\\explorer.exe', 1, 0.3, 180],
  ['Spotify.exe', 'C:\\Users\\dev\\AppData\\Roaming\\Spotify\\Spotify.exe', 3, 0.5, 420],
  ['pulse-app.exe', 'C:\\Users\\dev\\AppData\\Local\\Programs\\Pulse\\pulse-app.exe', 1, 0.2, 28],
  ['build-cache.exe', 'C:\\src\\web-app\\tools\\build-cache.exe', 1, 0.1, 64],
  ['svchost.exe', 'C:\\Windows\\System32\\svchost.exe', 4, 0.7, 150],
];

// Stable process identities.
let pid = 1000;
const procs = [];
for (const [name, path, count, cpu, mem] of APPS) {
  for (let i = 0; i < count; i++) {
    pid += 4 + Math.floor(rnd() * 40);
    procs.push({ pid, created: ticks(T0 - 3600_000 * r(0.2, 30)), name, path, base: cpu / count, mem: (mem * MB) / count });
  }
}
// Protected processes Pulse cannot read fully.
procs.push({ pid: 4, created: ticks(T0 - 86400_000 * 3), name: 'System', path: null, base: 0.8, mem: null });
procs.push({ pid: 2216, created: ticks(T0 - 86400_000 * 3), name: 'MsMpEng.exe', path: null, base: 1.2, mem: null });

const metric = (value, unit, source, at, status = value == null ? 'unavailable' : 'available') => ({
  Value: value, Unit: unit, Source: source, Status: status, MeasuredAt: iso(at),
});

function frame(i) {
  const at = T0 + i * INTERVAL * 1000;
  const processes = procs.map((p, n) => {
    // One newly started chrome helper has no CPU reading in the first frame (B3: partial app CPU).
    const fresh = i === 0 && n === 1;
    const cpu = p.mem == null && p.pid !== 4 ? null : fresh ? null : Math.max(0, p.base * r(0.4, 1.8));
    return {
      Pid: p.pid, Created: p.created, Name: p.name, Path: p.path,
      Cpu: cpu == null ? null : Math.round(cpu * 100) / 100,
      WorkingSet: p.mem == null ? null : Math.round(p.mem * 1.3),
      PrivateBytes: p.mem == null ? null : Math.round(p.mem * r(0.98, 1.02)),
      Threads: p.mem == null ? null : 8 + (p.pid % 40),
      Status: p.mem == null ? 'limited' : 'available',
      ReadBytes: p.mem == null ? null : 1000000 + p.pid * 1000 + i * 4096,
      WriteBytes: p.mem == null ? null : 500000 + p.pid * 500 + i * 2048,
      IoRate: p.mem == null ? null : Math.round(r(0, 200 * KB)),
    };
  });
  const groups = new Map();
  for (const p of processes) {
    const id = p.Path ? p.Path.toUpperCase() : `unknown:${p.Pid}:${p.Created}`;
    const g = groups.get(id) ?? { Identity: id, Name: p.Name, Cpu: null, PrivateBytes: null, Processes: 0, MemoryUnavailable: 0, CpuUnavailable: 0, CpuPartial: false };
    g.Processes++;
    if (p.Cpu == null) g.CpuUnavailable++;
    else g.Cpu = Math.round(((g.Cpu ?? 0) + p.Cpu) * 100) / 100;
    if (p.PrivateBytes == null) g.MemoryUnavailable++;
    else g.PrivateBytes = (g.PrivateBytes ?? 0) + p.PrivateBytes;
    groups.set(id, g);
  }
  const apps = [...groups.values()].map((g) => ({ ...g, CpuPartial: g.Cpu != null && g.CpuUnavailable > 0 }));
  apps.sort((a, b) => (b.Cpu ?? -1) - (a.Cpu ?? -1));
  const cpu = Math.min(100, processes.reduce((a, p) => a + (p.Cpu ?? 0), 0) * 0.9 + r(1, 4));
  const used = 19.4 * GB + r(-200, 200) * MB;
  const down = r(120, 900) * KB * (i === 7 ? 6 : 1);
  const up = r(20, 120) * KB;
  return {
    Id: uuid(i + 1), At: iso(at), Interval: i === 0 ? 0 : INTERVAL,
    Cpu: metric(i === 0 ? null : Math.round(cpu * 10) / 10, '%', 'GetSystemTimes', at, i === 0 ? 'warming up' : 'available'),
    MemoryUsed: metric(Math.round(used), 'B', 'GlobalMemoryStatusEx', at),
    MemoryTotal: metric(32 * GB, 'B', 'GlobalMemoryStatusEx', at),
    Download: metric(Math.round(down), 'B/s', 'Physical adapters (virtual adapters excluded)', at),
    Upload: metric(Math.round(up), 'B/s', 'Physical adapters (virtual adapters excluded)', at),
    DiskFree: metric(412 * GB, 'B', 'C:\\', at),
    DiskTotal: metric(953 * GB, 'B', 'C:\\', at),
    Battery: metric(82, '%', 'GetSystemPowerStatus', at),
    PowerState: 'Plugged in',
    Processes: processes,
    Apps: apps,
    Issues: ['2 processes could not be fully read (access denied)'],
    Gpu: metric(Math.round(r(4, 30) * 10) / 10, '%', 'PDH GPU Engine (busiest engine)', at),
    DiskRead: metric(Math.round(r(0.2, 6) * MB), 'B/s', 'PDH PhysicalDisk(_Total)', at),
    DiskWrite: metric(Math.round(r(0.1, 3) * MB), 'B/s', 'PDH PhysicalDisk(_Total)', at),
    CoreCpu: Array.from({ length: 8 }, (_, c) => metric(Math.round(Math.min(100, cpu + r(-12, 18)) * 10) / 10, '%', `PDH Processor(${c})`, at)),
    WallClockDiscontinuity: false,
    Volumes: [
      { Root: 'C:\\', Label: 'Windows', FileSystem: 'NTFS', Free: 412 * GB, Total: 953 * GB, System: true, Status: 'available' },
      { Root: 'D:\\', Label: 'Data', FileSystem: 'NTFS', Free: 7.1 * GB, Total: 1863 * GB, System: false, Status: 'available' },
    ],
    Adapters: [
      { Name: 'Wi-Fi', Description: 'Intel(R) Wi-Fi 6E AX211 160MHz', Kind: 'physical', Included: true, Download: Math.round(down), Upload: Math.round(up) },
      { Name: 'vEthernet (WSL)', Description: 'Hyper-V Virtual Ethernet Adapter', Kind: 'virtual', Included: false, Download: Math.round(down * 0.3), Upload: Math.round(up * 0.2) },
    ],
  };
}

const snapshots = Array.from({ length: FRAMES }, (_, i) => frame(i));
const last = snapshots[snapshots.length - 1];
const byName = (n) => procs.find((p) => p.name === n);

const series = Array.from({ length: 60 }, (_, i) => {
  const at = T0 - (60 - i) * INTERVAL * 1000;
  return {
    at, cpu: Math.round(r(10, 35) * 10) / 10, memoryUsed: Math.round(19.2 * GB + r(-300, 300) * MB), memoryTotal: 32 * GB,
    download: Math.round(r(60, 800) * KB), upload: Math.round(r(10, 100) * KB), gpu: Math.round(r(3, 25) * 10) / 10,
    diskRead: Math.round(r(0.2, 5) * MB), diskWrite: Math.round(r(0.1, 2) * MB),
  };
});

const FW = {
  loopback: { State: 'local', Rule: null },
  3000: { State: 'allowed', Rule: 'Node.js JavaScript Runtime' },
  8787: { State: 'blocked by default', Rule: null },
  5353: { State: 'allowed', Rule: 'Google Chrome (mDNS-In)' },
  49664: { State: 'blocked', Rule: 'Block Slack inbound' },
  445: { State: 'allowed', Rule: 'File and Printer Sharing (SMB-In)' },
};
const port = (Port, Protocol, Address, Binding, name) => {
  const p = byName(name);
  const Firewall = Binding === 'loopback' ? FW.loopback : FW[Port] ?? { State: 'unknown', Rule: null };
  return { Protocol, Address, Port, Pid: p.pid, Created: p.created, Process: name, Binding, IdentityStatus: 'verified', Firewall };
};
const ports = {
  At: iso(T0),
  Rows: [
    port(3000, 'TCP listen', '0.0.0.0', 'wildcard', 'node.exe'),
    port(9229, 'TCP listen', '127.0.0.1', 'loopback', 'node.exe'),
    port(5432, 'TCP listen', '127.0.0.1', 'loopback', 'postgres.exe'),
    port(5432, 'TCP listen', '::1', 'loopback', 'postgres.exe'),
    port(8000, 'TCP listen', '127.0.0.1', 'loopback', 'python.exe'),
    port(8787, 'TCP listen', '0.0.0.0', 'wildcard', 'build-cache.exe'),
    port(2375, 'TCP listen', '127.0.0.1', 'loopback', 'Docker Desktop.exe'),
    port(5353, 'UDP bind', '0.0.0.0', 'wildcard', 'chrome.exe'),
    port(49664, 'TCP listen', '192.168.1.24', 'interface', 'slack.exe'),
    { Protocol: 'TCP listen', Address: '0.0.0.0', Port: 445, Pid: 4, Created: null, Process: 'System', Binding: 'wildcard', IdentityStatus: 'creation time unavailable', Firewall: FW[445] },
  ],
  Issues: [],
};

const proj = (name, evidence) => {
  const p = byName(name);
  return { Pid: p.pid, Created: p.created, Name: name, Cpu: 1.5, PrivateBytes: Math.round(p.mem), Evidence: evidence };
};
const projects = {
  At: iso(T0),
  Projects: [
    { Root: 'C:\\src\\web-app', Processes: [proj('build-cache.exe', 'Executable path under configured root')] },
    { Root: 'C:\\src\\api', Processes: [] },
  ],
  Unassociated: procs.length - 1,
  Coverage: 'Executable paths only; command-line matching is off',
};

const containers = {
  At: iso(T0),
  Rows: [
    { Id: 'a1b2c3d4e5f6', Name: 'web-app-db', Image: 'postgres:17', State: 'running', Status: 'Up 3 hours', Ports: '0.0.0.0:5433->5432/tcp', ComposeProject: 'web-app', ComposeService: 'db', Cpu: 1.8, Memory: 182 * MB, MemoryLimit: 8 * GB },
    { Id: 'b2c3d4e5f6a1', Name: 'web-app-redis', Image: 'redis:7.4', State: 'running', Status: 'Up 3 hours', Ports: '6379/tcp', ComposeProject: 'web-app', ComposeService: 'redis', Cpu: 0.3, Memory: 14 * MB, MemoryLimit: 8 * GB },
    { Id: 'c3d4e5f6a1b2', Name: 'api-worker', Image: 'api:dev', State: 'restarting', Status: 'Restarting (1) 12 seconds ago', Ports: '', ComposeProject: 'api', ComposeService: 'worker', Cpu: null, Memory: null, MemoryLimit: null },
    { Id: 'd4e5f6a1b2c3', Name: 'mailhog', Image: 'mailhog/mailhog', State: 'exited', Status: 'Exited (0) 2 days ago', Ports: '', ComposeProject: null, ComposeService: null, Cpu: null, Memory: null, MemoryLimit: null },
  ],
  Status: 'available',
  Total: 4,
  Omitted: 0,
};

const STATE = 'unknown (log metadata does not prove active work)';
const agents = {
  At: iso(T0),
  Sessions: [
    { Provider: 'Claude Code', Id: '7f3c2a10-5d4e-4b8a-9c21-0e6f5a3b2c11', Project: 'C:\\src\\web-app', Source: 'C:\\Users\\dev\\.claude\\projects\\web-app\\7f3c2a10.jsonl', Modified: iso(T0 - 12_000), State: 'running', Schema: 'claude-jsonl-v1' },
    { Provider: 'Codex', Id: 'rollout-2026-11-28T06-02-11', Project: 'C:\\src\\api', Source: 'C:\\Users\\dev\\.codex\\sessions\\2026\\11\\28\\rollout.jsonl', Modified: iso(T0 - 3 * 3600_000), State: 'idle', Schema: 'codex-jsonl-v1' },
  ],
  Issues: [],
};

function history(hours) {
  const bucket = hours <= 24 ? 1 : hours <= 168 ? 7 : 30;
  const n = Math.min(1440, Math.floor((hours * 60) / bucket));
  let v = 22;
  const system = Array.from({ length: n }, (_, i) => {
    v = Math.max(2, Math.min(95, v + r(-6, 6) + Math.sin(i / 9) * 2));
    return {
      At: T0 - (n - i) * bucket * 60_000, Cpu: Math.round(v * 10) / 10, Memory: Math.round(18 * GB + v * 80 * MB),
      Download: Math.round(r(50, 900)) * KB, Upload: Math.round(r(10, 90)) * KB, ObservedSeconds: bucket * 60 * (i % 37 === 0 ? 0.5 : 1),
    };
  });
  const apps = APPS.slice(0, 8).map(([name, path], i) => ({
    Identity: path.toUpperCase(), Name: name, AverageCpu: Math.round((14 - i * 1.5) * 10) / 10, AveragePrivateBytes: (900 - i * 80) * MB,
    MemoryObservedSeconds: hours * 3600 * 0.9, CpuObservedSeconds: hours * 3600 * (0.9 - i * 0.05), CpuPartialSeconds: i === 0 ? 120 : 0,
  }));
  return { hours, bucketMinutes: bucket, system, apps, coverage: 'Per-app usage is written once a minute' };
}

const settings = {
  Integrations: false, IntervalSeconds: 2, RetentionDays: 30, ProjectRoots: ['C:\\src\\web-app', 'C:\\src\\api'],
  DockerEnabled: false, AgentLogsEnabled: false, DetailedProcessAccess: false, Theme: 'System', ProjectArguments: false,
  Alerts: true, RedactCommandLines: true, ProjectWorkingDirectories: false, UpdatesEnabled: true, UpdateChannel: 'stable',
  AlertRules: {
    Cpu: { Enabled: true, Threshold: 85, Seconds: 120 },
    Memory: { Enabled: true, Threshold: 90, Seconds: 120 },
    Volumes: { Root: '', Enabled: true, FreeGb: 10 },
    VolumeOverrides: [],
    Apps: [{ Name: 'node.exe', Enabled: true, CpuPercent: 50, MemoryMb: null, Seconds: 300 }],
    CooldownMinutes: 30,
  },
};

const update = {
  state: 'current', channel: 'stable', currentVersion: '1.0.0-rc.1', availableVersion: null, notes: null,
  checkedAt: T0 - 3600_000, message: null, managed: false,
};

const recording = {
  $comment: 'Generated by tests/fixtures/make-recording.mjs. Example data in the contract shapes; not a real PC.',
  bootstrap: {
    version: '1.0.0-rc.1', protocol: 2, blocked: null, settings, snapshot: snapshots[0], series, ports, projects,
    containers: null, agents: null, health: null, insights: [], notices: [], startup: { enabled: false, otherProgram: null },
    closeHintShown: false, view: null, confirmStyle: 'typed', policy: { locked: {}, ignored: [] }, update, notifications: false,
  },
  snapshots,
  containers,
  agents,
  history: { 24: history(24), 168: history(168), 720: history(720) },
  audio: [
    { Id: '{0.0.0.00000000}.{spotify}|1', Pid: byName('Spotify.exe').pid, Name: 'Spotify', Volume: 0.62, Muted: false },
    { Id: '{0.0.0.00000000}.{chrome}|1', Pid: byName('chrome.exe').pid, Name: 'Google Chrome', Volume: 1, Muted: false },
    { Id: '{0.0.0.00000000}.{system}|1', Pid: 0, Name: 'System sounds', Volume: 0.25, Muted: true },
  ],
  bluetooth: [
    { Address: '00:1B:66:AA:BB:01', Name: 'WH-1000XM5', Connected: true, Paired: true, Battery: 'Not reported' },
    { Address: '00:1B:66:AA:BB:02', Name: 'MX Master 3S', Connected: true, Paired: true, Battery: 'Not reported' },
    { Address: '00:1B:66:AA:BB:03', Name: 'Pixel 9', Connected: false, Paired: true, Battery: 'Not reported' },
  ],
  wake: { At: iso(T0), Status: 'requires_elevation', ExitCode: null, Output: '' },
  health: {
    version: '1.0.0-rc.1', protocol: 2, health: null, notices: [], snapshotIssues: last.Issues, portIssues: [],
    processes: last.Processes.length, processesWithoutMemory: 2, processesWithoutCpu: 1, sampledAt: last.At, interval: 2,
    dataDir: 'C:\\Users\\dev\\AppData\\Local\\PulseWindows', errorLog: 'C:\\Users\\dev\\AppData\\Local\\PulseWindows\\error.log',
    integrations: false, pipe: null,
  },
};

writeFileSync(new URL('./recording.json', import.meta.url), JSON.stringify(recording, null, 1) + '\n');
console.log(`recording.json: ${snapshots.length} snapshots, ${procs.length} processes`);
