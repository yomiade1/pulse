// Records exactly as the engine sends them (the contract shapes in tests/contracts, PascalCase), plus the
// app-only bridge types (camelCase). Unknown values are null, never zero.

export interface Metric {
  Value: number | null;
  Unit: string;
  Source: string;
  Status: string;
  MeasuredAt: string | null;
}

export interface ProcessRow {
  Pid: number;
  /** UTC ticks as a decimal string (exceeds 2^53). */
  Created: string;
  Name: string;
  Path: string | null;
  Cpu: number | null;
  WorkingSet: number | null;
  PrivateBytes: number | null;
  Threads: number | null;
  Status: string;
  ReadBytes: number | null;
  WriteBytes: number | null;
  IoRate: number | null;
}

export interface AppRow {
  Identity: string;
  Name: string;
  Cpu: number | null;
  PrivateBytes: number | null;
  Processes: number;
  MemoryUnavailable: number;
  CpuUnavailable: number;
  CpuPartial: boolean;
}

export interface Volume {
  Root: string;
  Label: string | null;
  FileSystem: string | null;
  Free: number | null;
  Total: number | null;
  System: boolean;
  Status: string;
}

export interface Adapter {
  Name: string;
  Description: string;
  Kind: string;
  Included: boolean;
  Download: number | null;
  Upload: number | null;
}

export interface Snapshot {
  Id: string;
  At: string;
  Interval: number;
  Cpu: Metric;
  MemoryUsed: Metric;
  MemoryTotal: Metric;
  Download: Metric;
  Upload: Metric;
  DiskFree: Metric;
  DiskTotal: Metric;
  Battery: Metric;
  PowerState: string;
  Processes: ProcessRow[];
  Apps: AppRow[];
  Issues: string[];
  Gpu: Metric | null;
  DiskRead: Metric | null;
  DiskWrite: Metric | null;
  CoreCpu: Metric[] | null;
  WallClockDiscontinuity: boolean;
  Volumes?: Volume[];
  Adapters?: Adapter[];
}

export interface PortRow {
  Protocol: string;
  Address: string;
  Port: number;
  Pid: number;
  Created: string | null;
  Process: string | null;
  Binding: string;
  IdentityStatus: string;
  /** Added in 1.0; absent from older hosts, null when the firewall could not be read. */
  Firewall?: FirewallState | null;
}

export interface FirewallState {
  State: 'local' | 'allowed' | 'blocked' | 'allowed by default' | 'blocked by default' | 'off' | 'unknown' | string;
  Rule: string | null;
}

export interface PortInventory {
  At: string;
  Rows: PortRow[];
  Issues: string[];
}

export interface ProjectProcess {
  Pid: number;
  Created: string;
  Name: string;
  Cpu: number | null;
  PrivateBytes: number | null;
  Evidence: string;
}

export interface ProjectRow {
  Root: string;
  Processes: ProjectProcess[];
}

export interface ProjectInventory {
  At: string;
  Projects: ProjectRow[];
  Unassociated: number;
  Coverage: string;
}

export interface AgentSession {
  Provider: string;
  Id: string;
  Project: string | null;
  Source: string;
  Modified: string;
  State: string;
  Schema: string;
}

export interface AgentInventory {
  At: string;
  Sessions: AgentSession[];
  Issues: string[];
}

export interface ContainerRow {
  Id: string;
  Name: string;
  Image: string;
  State: string;
  Status: string;
  Ports: string;
  /** Added in 1.0 (optional). */
  ComposeProject?: string | null;
  ComposeService?: string | null;
  Cpu?: number | null;
  Memory?: number | null;
  MemoryLimit?: number | null;
}

export interface ContainerInventory {
  At: string;
  Rows: ContainerRow[];
  Status: string;
  Total: number | null;
  Omitted: number | null;
}

export interface ProcessDetail {
  Process: ProcessRow;
  Lifecycle: string;
  CommandLine: string | null;
  Version: string | null;
  Architecture: string;
  Parent: ProcessRow | null;
  Signature: string;
  Publisher: string | null;
  UserTicks: number | null;
  KernelTicks: number | null;
  PeakWorkingSet: number | null;
  Handles: number | null;
  Issues: string[];
}

export interface ActionAssessment {
  Pid: number;
  Created: string;
  Verdict: string;
  Reasons: string[];
  GracefulAvailable: boolean;
  ForceAvailable: boolean;
}

export interface ActionResult {
  Status: string;
  Message: string;
}

export interface AudioSession {
  Id: string;
  Pid: number;
  Name: string;
  Volume: number;
  Muted: boolean;
}

export interface BluetoothDevice {
  Address: string;
  Name: string;
  Connected: boolean;
  Paired: boolean;
  Battery: string;
}

export interface WakeReport {
  At: string;
  Status: string;
  ExitCode: number | null;
  Output: string;
}

export interface Alert {
  Kind: string;
  Title: string;
  Message: string;
}

export interface HistoryPoint {
  At: number;
  Cpu: number | null;
  Memory: number | null;
  Download: number | null;
  Upload: number | null;
  ObservedSeconds: number;
}

export interface AppHistory {
  Identity: string;
  Name: string;
  AverageCpu: number | null;
  AveragePrivateBytes: number | null;
  MemoryObservedSeconds: number;
  CpuObservedSeconds: number;
  CpuPartialSeconds: number;
}

export interface HistoryReport {
  hours: number;
  bucketMinutes: number;
  system: HistoryPoint[];
  apps: AppHistory[];
  coverage: string;
}

/** History between two instants (desktop only; camelCase app record). */
export interface RangeReport {
  from: number;
  to: number;
  bucketMinutes: number;
  system: HistoryPoint[];
  apps: AppHistory[];
  coverage: string;
}

export interface AppHourPoint {
  at: number;
  cpu: number | null;
  privateBytes: number | null;
  observedSeconds: number;
}

export interface Settings {
  Integrations: boolean;
  IntervalSeconds: number;
  RetentionDays: number;
  ProjectRoots: string[] | null;
  DockerEnabled: boolean;
  AgentLogsEnabled: boolean;
  DetailedProcessAccess: boolean;
  Theme: 'System' | 'Light' | 'Dark' | string;
  ProjectArguments: boolean;
  Alerts: boolean;
  RedactCommandLines: boolean;
  ProjectWorkingDirectories: boolean;
  UpdatesEnabled: boolean;
  UpdateChannel: 'stable' | 'beta' | string;
  AlertRules: AlertRules;
}

export interface ThresholdRule {
  Enabled: boolean;
  Threshold: number;
  Seconds: number;
}

export interface VolumeRule {
  Root: string;
  Enabled: boolean;
  FreeGb: number;
}

export interface AppRule {
  Name: string;
  Enabled: boolean;
  CpuPercent: number | null;
  MemoryMb: number | null;
  Seconds: number;
}

export interface AlertRules {
  Cpu: ThresholdRule;
  Memory: ThresholdRule;
  Volumes: VolumeRule;
  VolumeOverrides: VolumeRule[];
  Apps: AppRule[];
  CooldownMinutes: number;
}

// ---- app bridge types (camelCase) ----

export interface SeriesPoint {
  at: number;
  cpu: number | null;
  memoryUsed: number | null;
  memoryTotal: number | null;
  download: number | null;
  upload: number | null;
  gpu: number | null;
  diskRead: number | null;
  diskWrite: number | null;
}

export interface StartupState {
  enabled: boolean;
  otherProgram: string | null;
}

export type ConfirmStyle = 'typed' | 'two-step';

export interface Bootstrap {
  version: string;
  protocol: number;
  blocked: string | null;
  settings: Settings | null;
  snapshot: Snapshot | null;
  series: SeriesPoint[];
  ports: PortInventory | null;
  projects: ProjectInventory | null;
  containers: ContainerInventory | null;
  agents: AgentInventory | null;
  health: string | null;
  insights: string[];
  notices: string[];
  startup: StartupState;
  closeHintShown: boolean;
  view: string | null;
  confirmStyle: ConfirmStyle;
  policy: PolicyView;
  update: UpdateStatus;
  notifications: boolean;
}

export interface PolicyView {
  /** settings.json field name → where the policy is set. */
  locked: Record<string, 'machine' | 'user'>;
  ignored: string[];
}

export interface UpdateStatus {
  state: 'off' | 'unconfigured' | 'idle' | 'checking' | 'current' | 'available' | 'installing' | 'error' | string;
  channel: string;
  currentVersion: string;
  availableVersion: string | null;
  notes: string | null;
  checkedAt: number | null;
  message: string | null;
  managed: boolean;
}

export interface HealthReport {
  version: string;
  protocol: number;
  health: string | null;
  notices: string[];
  snapshotIssues: string[];
  portIssues: string[];
  processes: number;
  processesWithoutMemory: number;
  processesWithoutCpu: number;
  sampledAt: string | null;
  interval: number | null;
  dataDir: string;
  errorLog: string;
  integrations: boolean;
  pipe: string | null;
}

/** Field name to message; the empty key is a message for the whole change. */
export type FieldErrors = Record<string, string>;

export interface TreeLink {
  pid: number;
  created: string;
  parentPid: number | null;
  parentCreated: string | null;
}

export interface TreeMember {
  pid: number;
  created: string;
  name: string;
  verdict: string;
  reasons: string[];
}

export interface TreeAssessment {
  root: ActionAssessment;
  members: TreeMember[];
  allowed: boolean;
  reasons: string[];
}
