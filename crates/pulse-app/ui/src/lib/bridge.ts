// The single typed bridge between the page and the engine. Every query and action is a command here; every
// pushed update is an event. The transport is the Tauri one in the app and a recorded replay in tests.
import { transport } from '$bridge';
import type {
  ActionAssessment, ActionResult, Alert, AgentInventory, AppHourPoint, RangeReport, AudioSession, BluetoothDevice, Bootstrap,
  ContainerInventory, FieldErrors, HealthReport, HistoryReport, PortInventory, ProcessDetail,
  PolicyView, ProjectInventory, TreeAssessment, TreeLink, Settings, Snapshot, StartupState, UpdateStatus, WakeReport,
} from './types';

export interface Transport {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (payload: T) => void): Promise<() => void>;
}

export interface Events {
  'pulse://snapshot': Snapshot;
  'pulse://health': string | null;
  'pulse://alert': Alert;
  'pulse://notice': string;
  'pulse://settings': Settings;
  'pulse://ports': PortInventory;
  'pulse://projects': ProjectInventory;
  'pulse://containers': ContainerInventory;
  'pulse://agents': AgentInventory;
  'pulse://policy': PolicyView;
  'pulse://update': UpdateStatus;
  'pulse://navigate': string;
  'pulse://close-requested': null;
}

export function on<K extends keyof Events>(event: K, handler: (payload: Events[K]) => void): Promise<() => void> {
  return transport.listen<Events[K]>(event, handler);
}

/** A command failure as plain text (the engine already words its errors for people). */
export function message(e: unknown): string {
  if (typeof e === 'string') return e;
  if (e && typeof e === 'object') {
    const values = Object.values(e as Record<string, unknown>).filter((v) => typeof v === 'string');
    if (values.length) return values.join(' ');
  }
  return 'Something went wrong.';
}

const call = transport.invoke;

export const api = {
  bootstrap: () => call<Bootstrap>('bootstrap'),
  retryEngine: () => call<void>('retry_engine'),
  healthReport: () => call<HealthReport>('health_report'),
  insights: () => call<string[]>('insights'),
  history: (hours: number) => call<HistoryReport>('history', { hours }),
  exportHistory: (hours: number) => call<string>('export_history', { hours }),
  historyRange: (from: number, to: number) => call<RangeReport>('history_range', { from, to }),
  appHistory: (identity: string, from: number, to: number) => call<AppHourPoint[]>('app_history', { identity, from, to }),
  inspect: (pid: number, created: string, args: boolean) =>
    call<ProcessDetail>('inspect', { pid, created, arguments: args }),
  assess: (pid: number, created: string) => call<ActionAssessment>('assess', { pid, created }),
  processTree: () => call<TreeLink[]>('process_tree'),
  assessTree: (pid: number, created: string) => call<TreeAssessment>('assess_tree', { pid, created }),
  endTree: (pid: number, created: string, confirmation: string) => call<ActionResult>('end_tree', { pid, created, confirmation }),
  endProcess: (pid: number, created: string, force: boolean, confirmation: string | null) =>
    call<ActionResult>('end_process', { pid, created, force, confirmation }),
  /** Rejects with FieldErrors. */
  configure: (patch: Partial<Settings>) => call<Settings>('configure', { patch }),
  setStartup: (enabled: boolean) => call<StartupState>('set_startup', { enabled }),
  audioSessions: () => call<AudioSession[]>('audio_sessions'),
  setAudio: (id: string, level: number, mute: boolean) => call<void>('set_audio', { id, level, mute }),
  bluetoothDevices: () => call<BluetoothDevice[]>('bluetooth_devices'),
  wakeReport: () => call<WakeReport>('wake_report'),
  pickProjectFolder: () => call<string | null>('pick_project_folder'),
  revealPath: (path: string) => call<void>('reveal_path', { path }),
  openDataFolder: () => call<void>('open_data_folder'),
  openLocalPort: (port: number) => call<void>('open_local_port', { port }),
  openMain: (view: string | null) => call<void>('open_main', { view }),
  flyoutReady: (height: number) => call<void>('flyout_ready', { height }),
  hideFlyout: () => call<void>('hide_flyout'),
  closeToTray: () => call<void>('close_to_tray'),
  quit: () => call<void>('quit_app'),
  updateStatus: () => call<UpdateStatus>('update_status'),
  checkUpdates: () => call<UpdateStatus>('check_updates'),
  installUpdate: () => call<void>('install_update'),
  diagnosticsBundle: () => call<string>('diagnostics_bundle'),
};

export type FieldErrorsOf = FieldErrors;
