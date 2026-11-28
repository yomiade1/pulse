//! The engine runtime: sampling, history, port inventory and optional discovery on supervised threads, with
//! a typed API and an event stream for in-process hosts.

use crate::agents::AgentScanner;
use crate::history::{self, History};
use crate::model::*;
use crate::policy::Policy;
use crate::resilience::{Backoff, Worker, error_log, wait_all};
use crate::settings::{Settings, SettingsStore};
use crate::thresholds::ThresholdMonitor;
use crate::time::Timestamp;
use crate::{platform, projects, redact, text};
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, RwLock, mpsc};
use std::time::{Duration, Instant};

/// Produces snapshots. The Windows collector implements it; tests supply synthetic ones.
pub trait Sampler: Send {
    fn sample(&mut self) -> Result<Snapshot, String>;
}

pub type SamplerFactory = Box<dyn Fn() -> Result<Box<dyn Sampler>, String> + Send + Sync>;

/// Something the engine wants an embedding host to know.
#[derive(Clone, Debug)]
pub enum Event {
    /// A new snapshot.
    Snapshot(Arc<Snapshot>),
    /// The current health problems, or `None` when every source has recovered.
    Health(Option<String>),
    /// A sustained threshold was crossed.
    Alert(Alert),
    /// A one-time message the user should see once (recovered settings, quarantined history).
    Notice(String),
    /// Settings changed (through [`Engine::configure`] or an edit of the file).
    Settings(Arc<Settings>),
}

pub struct EngineOptions {
    pub root: PathBuf,
    pub sampler: SamplerFactory,
    pub history_flush: Duration,
    /// Run the port inventory and optional discovery threads.
    pub providers: bool,
    /// Reads administrative policy; called at start and every 30 s.
    pub policy: PolicySource,
}

pub type PolicySource = Box<dyn Fn() -> Policy + Send + Sync>;

impl EngineOptions {
    /// The platform collector with the default data root.
    pub fn platform() -> Self {
        Self {
            root: crate::settings::data_root(),
            sampler: Box::new(platform::new_sampler),
            history_flush: Duration::from_secs(60),
            providers: true,
            policy: Box::new(crate::policy::read),
        }
    }
}

/// Stored history in the shape of the `history` operation.
#[derive(Clone, Debug, Serialize)]
pub struct HistoryReport {
    pub hours: i32,
    #[serde(rename = "bucketMinutes")]
    pub bucket_minutes: i32,
    pub system: Vec<HistoryPoint>,
    pub apps: Vec<AppHistory>,
    pub coverage: String,
}

pub const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(3);
const RECENT_LIMIT: usize = 1800;

struct Shared {
    store: SettingsStore,
    sampler: SamplerFactory,
    history_flush: Duration,
    stop: AtomicBool,
    generation: AtomicU64,
    gate: Mutex<()>,
    wake: Condvar,
    /// Settings in force: the saved settings with policy applied.
    settings: RwLock<Arc<Settings>>,
    /// Settings as the person saved them.
    user_settings: RwLock<Arc<Settings>>,
    policy: RwLock<Arc<Policy>>,
    policy_source: PolicySource,
    settings_stamp: Mutex<Option<(std::time::SystemTime, u64)>>,
    current: RwLock<Option<Arc<Snapshot>>>,
    ports: RwLock<Option<Arc<PortInventory>>>,
    containers: RwLock<Option<Arc<ContainerInventory>>>,
    agents: RwLock<Option<Arc<AgentInventory>>>,
    projects: RwLock<Option<Arc<ProjectInventory>>>,
    recent: Mutex<VecDeque<SystemReading>>,
    failures: Mutex<BTreeMap<String, String>>,
    thresholds: ThresholdMonitor,
    subscribers: Mutex<Vec<mpsc::Sender<Event>>>,
}

fn read<T: Clone>(lock: &RwLock<T>) -> T {
    lock.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn write<T>(lock: &RwLock<T>, value: T) {
    *lock.write().unwrap_or_else(|e| e.into_inner()) = value;
}

impl Shared {
    fn emit(&self, event: Event) {
        let mut subs = self.subscribers.lock().unwrap_or_else(|e| e.into_inner());
        subs.retain(|s| s.send(event.clone()).is_ok());
    }

    fn health(&self) -> Option<String> {
        let f = self.failures.lock().unwrap_or_else(|e| e.into_inner());
        if f.is_empty() {
            None
        } else {
            Some(f.values().cloned().collect::<Vec<_>>().join("; "))
        }
    }

    fn report(&self, source: &str, message: String) {
        let changed = {
            let mut f = self.failures.lock().unwrap_or_else(|e| e.into_inner());
            f.insert(source.to_owned(), message.clone()) != Some(message)
        };
        if changed {
            self.emit(Event::Health(self.health()));
        }
    }

    fn recovered(&self, source: &str) {
        let removed = self
            .failures
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(source)
            .is_some();
        if removed {
            self.emit(Event::Health(self.health()));
        }
    }

    fn notify(&self, message: String) {
        error_log::note(&message);
        self.emit(Event::Notice(message));
    }

    fn stopping(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    /// Sleeps up to `timeout`; returns early on shutdown or (when `on_settings`) on a settings change.
    fn sleep(&self, timeout: Duration, on_settings: bool) {
        let start_generation = self.generation.load(Ordering::SeqCst);
        let deadline = Instant::now() + timeout;
        let mut guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.stopping()
                || (on_settings && self.generation.load(Ordering::SeqCst) != start_generation)
            {
                return;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            guard = self
                .wake
                .wait_timeout(guard, left)
                .unwrap_or_else(|e| e.into_inner())
                .0;
        }
    }

    fn signal(&self) {
        let _guard = self.gate.lock().unwrap_or_else(|e| e.into_inner());
        self.wake.notify_all();
    }

    fn settings(&self) -> Arc<Settings> {
        read(&self.settings)
    }

    /// Recomputes the settings in force from the saved settings and policy and tells every thread.
    fn apply_effective(&self) {
        let user = read(&self.user_settings);
        let value = Arc::new(read(&self.policy).apply(&user));
        write(&self.settings, value.clone());
        write(&self.projects, None);
        write(&self.agents, None);
        write(&self.containers, None);
        self.generation.fetch_add(1, Ordering::SeqCst);
        self.signal();
        self.emit(Event::Settings(value));
    }

    fn history_path(&self) -> PathBuf {
        self.store.root().join("history.db")
    }
}

/// The monitoring engine. Cheap to share behind an `Arc`.
pub struct Engine {
    shared: Arc<Shared>,
    workers: Mutex<Vec<Worker>>,
    startup_notice: Option<String>,
    providers: bool,
}

impl Engine {
    pub fn new(options: EngineOptions) -> Self {
        let store = SettingsStore::new(options.root);
        let (settings, notice) = store.load();
        let policy = (options.policy)();
        let effective = policy.apply(&settings);
        let shared = Arc::new(Shared {
            settings_stamp: Mutex::new(store.stamp()),
            store,
            sampler: options.sampler,
            history_flush: options.history_flush,
            stop: AtomicBool::new(false),
            generation: AtomicU64::new(0),
            gate: Mutex::new(()),
            wake: Condvar::new(),
            settings: RwLock::new(Arc::new(effective)),
            user_settings: RwLock::new(Arc::new(settings)),
            policy: RwLock::new(Arc::new(policy)),
            policy_source: options.policy,
            current: RwLock::new(None),
            ports: RwLock::new(None),
            containers: RwLock::new(None),
            agents: RwLock::new(None),
            projects: RwLock::new(None),
            recent: Mutex::new(VecDeque::new()),
            failures: Mutex::new(BTreeMap::new()),
            thresholds: ThresholdMonitor::new(),
            subscribers: Mutex::new(Vec::new()),
        });
        if let Some(n) = &notice {
            shared
                .failures
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert("settings".into(), n.clone());
            error_log::note(n);
        }
        Self {
            shared,
            workers: Mutex::new(Vec::new()),
            startup_notice: notice,
            providers: options.providers,
        }
    }

    /// Starts the sampling, port and discovery threads.
    pub fn start(&self) -> std::io::Result<()> {
        let mut workers = self.workers.lock().unwrap_or_else(|e| e.into_inner());
        if !workers.is_empty() {
            return Err(std::io::Error::other("Engine already started"));
        }
        let s = self.shared.clone();
        workers.push(Worker::spawn("sampling", move || sample_loop(&s))?);
        if self.providers {
            let s = self.shared.clone();
            workers.push(Worker::spawn("ports", move || ports_loop(&s))?);
            let s = self.shared.clone();
            workers.push(Worker::spawn("discovery", move || discovery_loop(&s))?);
        }
        Ok(())
    }

    /// Stops every thread, waiting at most [`SHUTDOWN_TIMEOUT`]. Returns the names of threads that did not stop (B13).
    pub fn shutdown(&self) -> Vec<&'static str> {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.signal();
        let workers = std::mem::take(&mut *self.workers.lock().unwrap_or_else(|e| e.into_inner()));
        let stuck = wait_all(workers, SHUTDOWN_TIMEOUT);
        if !stuck.is_empty() {
            error_log::note(&format!(
                "Shutdown timed out: did not stop within {} s: {}",
                SHUTDOWN_TIMEOUT.as_secs(),
                stuck.join(", ")
            ));
        }
        stuck
    }

    pub fn subscribe(&self) -> mpsc::Receiver<Event> {
        let (tx, rx) = mpsc::channel();
        self.shared
            .subscribers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(tx);
        rx
    }

    pub fn current(&self) -> Option<Arc<Snapshot>> {
        read(&self.shared.current)
    }

    /// The settings in force (saved settings with administrative policy applied).
    pub fn settings(&self) -> Arc<Settings> {
        self.shared.settings()
    }

    /// The settings as saved, before policy. Changes from the person start from these.
    pub fn user_settings(&self) -> Arc<Settings> {
        read(&self.shared.user_settings)
    }

    pub fn policy(&self) -> Arc<Policy> {
        read(&self.shared.policy)
    }

    /// Re-reads policy; when it changed, applies it and emits the new settings. Returns true on a change.
    pub fn refresh_policy(&self) -> bool {
        refresh_policy(&self.shared)
    }

    pub fn settings_store(&self) -> &SettingsStore {
        &self.shared.store
    }

    /// A counter that changes whenever settings change.
    pub fn settings_generation(&self) -> u64 {
        self.shared.generation.load(Ordering::SeqCst)
    }

    /// Waits up to `timeout` for a settings change or shutdown.
    pub fn wait_for_settings(&self, timeout: Duration) {
        self.shared.sleep(timeout, true);
    }

    pub fn stopping(&self) -> bool {
        self.shared.stopping()
    }

    /// The message shown once when settings had to be recovered at startup.
    pub fn startup_notice(&self) -> Option<&str> {
        self.startup_notice.as_deref()
    }

    /// Saves and applies settings (as the person chose them; policy is applied on top).
    pub fn configure(&self, value: Settings) -> std::io::Result<()> {
        self.shared.store.save(&value)?;
        *self
            .shared
            .settings_stamp
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = self.shared.store.stamp();
        self.apply(value);
        Ok(())
    }

    fn apply(&self, value: Settings) {
        write(&self.shared.user_settings, Arc::new(value));
        self.shared.recovered("settings");
        self.shared.apply_effective();
    }

    /// Reloads settings when another program changed the file. Returns true when settings were applied.
    pub fn reload_settings_if_changed(&self) -> bool {
        let stamp = self.shared.store.stamp();
        {
            let mut last = self
                .shared
                .settings_stamp
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if *last == stamp {
                return false;
            }
            *last = stamp;
        }
        let (settings, notice) = self.shared.store.load();
        if let Some(n) = notice {
            self.shared.report("settings", n.clone());
            self.shared.notify(n);
            *self
                .shared
                .settings_stamp
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = self.shared.store.stamp();
        }
        if *self.user_settings() == settings {
            return false;
        }
        self.apply(settings);
        true
    }

    pub fn ports(&self) -> Option<Arc<PortInventory>> {
        read(&self.shared.ports)
    }

    pub fn containers(&self) -> Option<Arc<ContainerInventory>> {
        read(&self.shared.containers)
    }

    pub fn agents(&self) -> Option<Arc<AgentInventory>> {
        read(&self.shared.agents)
    }

    pub fn projects(&self) -> Option<Arc<ProjectInventory>> {
        read(&self.shared.projects)
    }

    pub fn recent(&self) -> Vec<SystemReading> {
        self.shared
            .recent
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect()
    }

    /// Current health problems by source, joined; `None` when healthy.
    pub fn health(&self) -> Option<String> {
        self.shared.health()
    }

    /// Records a problem for a source owned by the embedding host (for example "ipc").
    pub fn report_failure(&self, source: &str, message: impl Into<String>) {
        self.shared.report(source, message.into());
    }

    pub fn report_recovered(&self, source: &str) {
        self.shared.recovered(source);
    }

    pub fn insights(&self) -> Vec<String> {
        self.shared
            .thresholds
            .describe(self.current().as_deref(), &self.settings().alert_rules)
    }

    pub fn history_path(&self) -> PathBuf {
        self.shared.history_path()
    }

    /// Stored history for the last `hours` (time-weighted buckets of about 1440 rows plus per-app hours).
    pub fn history(&self, hours: i32) -> Result<HistoryReport, history::HistoryError> {
        read_history(&self.history_path(), hours)
    }

    /// Stored history between two instants (Unix ms).
    pub fn history_between(
        &self,
        from: i64,
        to: i64,
    ) -> Result<RangeReport, history::HistoryError> {
        read_history_between(&self.history_path(), from, to)
    }

    /// One app's hourly history between two instants (Unix ms).
    pub fn app_history(
        &self,
        identity: &str,
        from: i64,
        to: i64,
    ) -> Result<Vec<history::AppHourPoint>, history::HistoryError> {
        read_app_history(&self.history_path(), identity, from, to)
    }

    /// Inspects an exact process instance. With `arguments`, the command line is read, cleaned, redacted unless
    /// redaction is turned off, and the read is logged (S3). Permission is checked by the caller.
    pub fn inspect(&self, row: &ProcessRow, arguments: bool, caller: &str) -> ProcessDetail {
        let mut detail = platform::inspect(row, arguments);
        if arguments && let Some(command) = detail.command_line.take() {
            let redact_on = self.settings().redact_command_lines;
            let (shown, redactions) = if redact_on {
                redact::command_line(&command)
            } else {
                (command, 0)
            };
            detail.command_line = Some(text::command_line(&shown));
            log_command_line_read(&self.shared.store, row, caller, redact_on, redactions);
        }
        detail
    }

    /// Assesses whether an exact process instance may be closed interactively. Never terminates anything.
    pub fn assess(&self, row: &ProcessRow) -> ActionAssessment {
        platform::assess(row)
    }

    /// Ends a process after human confirmation, re-checking the guard on the live instance. For the desktop
    /// only: no integration surface calls this.
    pub fn execute(
        &self,
        row: &ProcessRow,
        force: bool,
        human_confirmed: bool,
        confirmation_name: Option<&str>,
    ) -> ActionResult {
        if let Some(refused) =
            crate::guard::precheck(row, force, human_confirmed, confirmation_name)
        {
            return refused;
        }
        platform::execute(row, force, &self.shared.store)
    }

    /// Verified parent links for every process in the latest snapshot.
    pub fn process_tree(&self) -> Vec<crate::tree::TreeLink> {
        let Some(s) = self.current() else {
            return Vec::new();
        };
        crate::tree::links(&s.processes, &platform::parent_pids())
    }

    fn tree_members(&self, root: &ProcessRow) -> Vec<ProcessRow> {
        let Some(s) = self.current() else {
            return Vec::new();
        };
        let links = crate::tree::links(&s.processes, &platform::parent_pids());
        crate::tree::descendants(root, &s.processes, &links)
    }

    /// Assesses a process and every descendant on their live instances. Never terminates anything.
    pub fn assess_tree(&self, root: &ProcessRow) -> crate::tree::TreeAssessment {
        let members = self.tree_members(root);
        let pairs: Vec<_> = members
            .iter()
            .take(crate::tree::MAX_MEMBERS)
            .map(|m| (m.clone(), platform::assess(m)))
            .collect();
        let extra = members.len().saturating_sub(pairs.len());
        let mut a = crate::tree::assess(root, platform::assess(root), &pairs);
        if extra > 0 {
            a.allowed = false;
            a.reasons
                .push(format!("{extra} more processes were not assessed."));
        }
        a
    }

    /// Ends a process and its descendants (force), children first, after human confirmation with the root's
    /// exact name. Every member is re-assessed now, and nothing is ended unless all pass; each member is then
    /// ended through the same guarded path as a single process, which checks it once more. Desktop only.
    pub fn execute_tree(
        &self,
        root: &ProcessRow,
        human_confirmed: bool,
        confirmation_name: Option<&str>,
    ) -> ActionResult {
        if let Some(refused) =
            crate::guard::precheck(root, true, human_confirmed, confirmation_name)
        {
            return refused;
        }
        let members = self.tree_members(root);
        let assessment = self.assess_tree(root);
        let order = match crate::tree::plan(
            root,
            &assessment,
            &members,
            human_confirmed,
            confirmation_name,
        ) {
            Ok(o) => o,
            Err(refused) => return refused,
        };
        let total = order.len();
        let mut ended = 0;
        let mut problems = Vec::new();
        for m in &order {
            let r = platform::execute(m, true, &self.shared.store);
            if r.status == "requested" {
                ended += 1;
            } else {
                problems.push(format!("{} (PID {}): {}", m.name, m.pid, r.message));
            }
        }
        if problems.is_empty() {
            ActionResult::new(
                "requested",
                format!(
                    "Termination requested for all {total} processes in the tree, children first."
                ),
            )
        } else {
            ActionResult::new(
                if ended == 0 { "failed" } else { "partial" },
                format!(
                    "Ended {ended} of {total}. Not ended: {}",
                    problems.join("; ")
                ),
            )
        }
    }

    pub fn wake_report(&self) -> WakeReport {
        platform::wake_report()
    }

    pub fn audio_sessions(&self) -> Result<Vec<AudioSession>, String> {
        platform::audio_sessions()
    }

    pub fn set_audio(&self, id: &str, level: f32, mute: bool) -> Result<(), String> {
        platform::set_audio(id, level, mute)
    }

    pub fn bluetooth_devices(&self) -> Result<Vec<BluetoothDevice>, String> {
        platform::bluetooth_devices()
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        if !self
            .workers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
        {
            self.shutdown();
        }
    }
}

/// Appends one entry per explicit command-line read to `command-line-access.jsonl` (S3).
fn log_command_line_read(
    store: &SettingsStore,
    row: &ProcessRow,
    caller: &str,
    redacted: bool,
    redactions: usize,
) {
    let entry = serde_json::json!({
        "at": Timestamp::now(),
        "caller": caller,
        "pid": row.pid,
        "created": row.created.to_string(),
        "name": row.name,
        "redaction": redacted,
        "redactions": redactions,
    });
    let _ = crate::resilience::append_rotated(
        &store.root().join("command-line-access.jsonl"),
        &format!("{entry}\n"),
        1024 * 1024,
    );
}

/// Stored history between two instants, for the desktop's zoomable charts.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RangeReport {
    pub from: i64,
    pub to: i64,
    pub bucket_minutes: i32,
    pub system: Vec<HistoryPoint>,
    pub apps: Vec<AppHistory>,
    pub coverage: String,
}

/// System buckets (about 1440 per range at most) and the busiest apps between `from` and `to` (Unix ms).
pub fn read_history_between(
    path: &std::path::Path,
    from: i64,
    to: i64,
) -> Result<RangeReport, history::HistoryError> {
    let (from, to) = (from.min(to), from.max(to));
    let hours = ((to - from) as f64 / 3_600_000.0).max(1.0 / 60.0);
    let bucket = history::bucket_minutes(hours);
    let (f, t) = (
        Timestamp::from_unix_millis(from),
        Timestamp::from_unix_millis(to),
    );
    let (system, apps) = match History::open_reader(path)? {
        Some(mut h) => (
            h.read_system_between(f, t, bucket)?,
            h.read_apps_between(f, t, 100)?,
        ),
        None => (vec![], vec![]),
    };
    Ok(RangeReport {
        from,
        to,
        bucket_minutes: bucket,
        system,
        apps,
        coverage: format!(
            "{bucket}-minute UTC buckets; apps over the whole UTC hours that intersect the range"
        ),
    })
}

/// One app's hourly averages between `from` and `to` (Unix ms).
pub fn read_app_history(
    path: &std::path::Path,
    identity: &str,
    from: i64,
    to: i64,
) -> Result<Vec<history::AppHourPoint>, history::HistoryError> {
    match History::open_reader(path)? {
        Some(mut h) => h.read_app_series(
            identity,
            Timestamp::from_unix_millis(from.min(to)),
            Timestamp::from_unix_millis(from.max(to)),
        ),
        None => Ok(vec![]),
    }
}

pub fn read_history(
    path: &std::path::Path,
    hours: i32,
) -> Result<HistoryReport, history::HistoryError> {
    let bucket = history::bucket_minutes(hours as f64);
    let since = Timestamp::now().add_seconds(-(hours as f64) * 3600.0);
    let reader = History::open_reader(path)?;
    let (system, apps) = match reader {
        Some(mut h) => (h.read_system(since, bucket)?, h.read_apps(since, 100)?),
        None => {
            return Ok(HistoryReport {
                hours,
                bucket_minutes: bucket,
                system: vec![],
                apps: vec![],
                coverage: "No history recorded yet".into(),
            });
        }
    };
    Ok(HistoryReport {
        hours,
        bucket_minutes: bucket,
        system,
        apps,
        coverage: format!(
            "UTC {bucket}-minute system buckets; app selection includes whole intersecting UTC hours; top 100 apps by CPU time"
        ),
    })
}

fn refresh_policy(s: &Shared) -> bool {
    let next = (s.policy_source)();
    if *read(&s.policy) == next {
        return false;
    }
    write(&s.policy, Arc::new(next));
    s.apply_effective();
    true
}

const POLICY_REFRESH: Duration = Duration::from_secs(30);

fn interval(s: &Shared) -> Duration {
    Duration::from_secs(s.settings().interval_seconds.clamp(1, 10) as u64)
}

fn sample_loop(s: &Shared) {
    let mut collector: Option<Box<dyn Sampler>> = None;
    let mut history: Option<History> = None;
    let mut consecutive_failures = 0;
    // History retries back off from 5 seconds to 10 minutes instead of reopening on every sample (B9).
    let mut retry = Backoff::new(Duration::from_secs(5), Duration::from_secs(600));
    let mut policy_checked = Instant::now();
    while !s.stopping() {
        let started = Instant::now();
        if policy_checked.elapsed() >= POLICY_REFRESH {
            policy_checked = started;
            refresh_policy(s);
        }
        // A collector that keeps failing is rebuilt so PDH/query handles are reacquired.
        if consecutive_failures >= 3 {
            collector = None;
            consecutive_failures = 0;
        }
        if collector.is_none() {
            match (s.sampler)() {
                Ok(c) => collector = Some(c),
                Err(e) => s.report("collector", format!("Collector failed (retrying): {e}")),
            }
        }
        if let Some(c) = collector.as_mut() {
            match c.sample() {
                Err(e) => {
                    consecutive_failures += 1;
                    s.report("collector", format!("Collector failed (retrying): {e}"));
                }
                Ok(snapshot) => {
                    consecutive_failures = 0;
                    s.recovered("collector");
                    let snapshot = Arc::new(snapshot);
                    write(&s.current, Some(snapshot.clone()));
                    {
                        let mut recent = s.recent.lock().unwrap_or_else(|e| e.into_inner());
                        recent.push_back(SystemReading {
                            snapshot_id: snapshot.id,
                            at: snapshot.at,
                            interval: snapshot.interval,
                            cpu: snapshot.cpu.clone(),
                            memory_used: snapshot.memory_used.clone(),
                            download: snapshot.download.clone(),
                            upload: snapshot.upload.clone(),
                        });
                        while recent.len() > RECENT_LIMIT {
                            recent.pop_front();
                        }
                    }
                    if retry.ready(Timestamp::now()) {
                        history = record_history(s, history, &snapshot, &mut retry);
                    }
                    for alert in s.thresholds.observe(&snapshot, &s.settings().alert_rules) {
                        s.emit(Event::Alert(alert));
                    }
                    s.emit(Event::Snapshot(snapshot));
                    s.signal();
                }
            }
        }
        s.sleep(
            interval(s)
                .saturating_sub(started.elapsed())
                .max(Duration::from_millis(200)),
            false,
        );
    }
    drop(history);
}

/// One history attempt. Corrupt files are quarantined and replaced; other failures back off; a newer schema pauses recording.
fn record_history(
    s: &Shared,
    history: Option<History>,
    snapshot: &Snapshot,
    retry: &mut Backoff,
) -> Option<History> {
    let now = Timestamp::now();
    let path = s.history_path();
    let mut h = match history {
        Some(h) => h,
        None => match History::open_writer(&path, s.history_flush) {
            Ok((h, quarantined)) => {
                if let Some(moved) = quarantined {
                    s.notify(format!("The history database was damaged. It was moved to {} and a new history was started.", moved.display()));
                }
                h
            }
            Err(e) => return history_failed(s, e, retry, now),
        },
    };
    match h.append(snapshot, s.settings().retention_days) {
        Ok(()) => {
            retry.succeed();
            s.recovered("history");
            Some(h)
        }
        Err(e) if e.corrupt() && !e.newer => {
            // Damage found while writing: close the handle so the file can be moved, then start fresh next sample.
            drop(h);
            match history::quarantine(&path) {
                Ok(moved) => s.notify(format!("The history database was damaged ({e}). It was moved to {} and a new history was started.", moved.display())),
                Err(m) => {
                    let delay = retry.fail(now);
                    s.report("history", format!("History is damaged and could not be moved aside (retrying in {} s): {m}", delay.as_secs()));
                }
            }
            None
        }
        Err(e) => {
            drop(h);
            history_failed(s, e, retry, now)
        }
    }
}

fn history_failed(
    s: &Shared,
    e: history::HistoryError,
    retry: &mut Backoff,
    now: Timestamp,
) -> Option<History> {
    if e.newer {
        retry.defer(now, Duration::from_secs(3600));
        s.report("history", "History was recorded by a newer Pulse version; recording is paused so that data is not changed. Update Pulse to resume.".into());
    } else {
        let delay = retry.fail(now);
        s.report(
            "history",
            format!(
                "History unavailable (retrying in {} s): {e}",
                delay.as_secs()
            ),
        );
    }
    None
}

/// Port inventory off the sampling thread (B10), every five sample intervals, starting with the first snapshot.
fn ports_loop(s: &Shared) {
    // Firewall rules change rarely and take a few hundred COM calls to read: refreshed about once a minute.
    let mut firewall: Option<crate::firewall::Facts> = None;
    let mut firewall_read: Option<Instant> = None;
    while !s.stopping() {
        let Some(snapshot) = read(&s.current) else {
            s.sleep(Duration::from_millis(250), false);
            continue;
        };
        match platform::read_ports(&snapshot.processes) {
            Ok(mut inventory) => {
                if firewall_read.is_none_or(|t| t.elapsed() >= Duration::from_secs(60)) {
                    firewall_read = Some(Instant::now());
                    match platform::read_firewall() {
                        Ok(f) => {
                            firewall = Some(f);
                            s.recovered("firewall");
                        }
                        Err(e) => {
                            firewall = None;
                            if cfg!(windows) {
                                s.report(
                                    "firewall",
                                    format!("Windows Firewall rules could not be read: {e}"),
                                );
                            }
                        }
                    }
                }
                annotate_firewall(&mut inventory, &snapshot, firewall.as_ref());
                write(&s.ports, Some(Arc::new(inventory)));
                s.recovered("ports");
            }
            Err(e) => s.report("ports", format!("Port inventory failed: {e}")),
        }
        s.sleep(interval(s) * 5, false);
    }
}

/// Adds the firewall verdict to every row, using the owning process's executable path.
fn annotate_firewall(
    inventory: &mut PortInventory,
    snapshot: &Snapshot,
    facts: Option<&crate::firewall::Facts>,
) {
    let Some(facts) = facts else { return };
    for row in &mut inventory.rows {
        let path = row.created.and_then(|c| {
            snapshot
                .processes
                .iter()
                .find(|p| p.pid == row.pid && p.created == c)
                .and_then(|p| p.path.clone())
        });
        row.firewall = Some(crate::firewall::evaluate(row, path.as_deref(), facts));
    }
}

/// Projects, agent sessions and containers every 10 seconds. Each provider is isolated: one failing source
/// neither stops the loop nor blanks the others.
fn discovery_loop(s: &Shared) {
    let mut scanner = AgentScanner::new();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    while !s.stopping() {
        let generation = s.generation.load(Ordering::SeqCst);
        let settings = s.settings();
        let projects = read(&s.current).map(|snapshot| {
            let mut reads = 0usize;
            let roots = settings.project_roots.clone().unwrap_or_default();
            let mut cwd_reads = 0usize;
            let options = projects::Options {
                arguments: settings.project_arguments,
                working_directories: settings.project_working_directories,
            };
            let links = if roots.is_empty() {
                Vec::new()
            } else {
                crate::tree::links(&snapshot.processes, &platform::parent_pids())
            };
            let inventory = projects::read_with(
                &roots,
                &snapshot.processes,
                &options,
                |row| {
                    reads += 1;
                    platform::read_command_line(row)
                },
                |row| {
                    cwd_reads += 1;
                    platform::read_working_directory(row)
                },
                &links,
            );
            if reads > 0 || cwd_reads > 0 {
                // One entry per pass, in the same log as command-line reads (S3); nothing read is stored.
                let entry = serde_json::json!({ "at": Timestamp::now(), "caller": "projects", "reads": reads, "workingDirectoryReads": cwd_reads, "returned": false });
                let _ = crate::resilience::append_rotated(&s.store.root().join("command-line-access.jsonl"), &format!("{entry}\n"), 1024 * 1024);
            }
            Arc::new(inventory)
        });
        s.recovered("projects");
        let agents = settings.agent_logs_enabled.then(|| {
            let mut inventory = scanner.read();
            // Running/idle: the working folders of agent command-line processes (only those programs), unless
            // policy turns command-line access off. Logged like other working-folder reads; not kept.
            let folders = if read(&s.policy).disable_command_line_access.is_some() {
                None
            } else {
                read(&s.current).map(|snapshot| {
                    let mut folders = Vec::new();
                    let mut reads = 0usize;
                    for p in snapshot
                        .processes
                        .iter()
                        .filter(|p| crate::agents::is_agent_program(&p.name))
                        .take(64)
                    {
                        reads += 1;
                        if let Some(d) = platform::read_working_directory(p) {
                            folders.push(d);
                        }
                    }
                    if reads > 0 {
                        let entry = serde_json::json!({ "at": Timestamp::now(), "caller": "agents", "workingDirectoryReads": reads, "returned": false });
                        let _ = crate::resilience::append_rotated(&s.store.root().join("command-line-access.jsonl"), &format!("{entry}\n"), 1024 * 1024);
                    }
                    folders
                })
            };
            crate::agents::classify(&mut inventory.sessions, folders.as_deref(), Timestamp::now());
            s.recovered("agents");
            Arc::new(inventory)
        });
        let containers = if settings.docker_enabled {
            match &runtime {
                Ok(rt) => {
                    s.recovered("containers");
                    Some(Arc::new(rt.block_on(platform::read_containers())))
                }
                Err(e) => {
                    s.report(
                        "containers",
                        format!("containers discovery failed (retrying): {e}"),
                    );
                    None
                }
            }
        } else {
            None
        };
        if s.generation.load(Ordering::SeqCst) == generation {
            write(&s.projects, projects);
            write(&s.agents, agents);
            write(&s.containers, containers);
        }
        s.sleep(Duration::from_secs(10), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    struct Fake {
        n: u32,
        fail_first: u32,
    }

    impl Sampler for Fake {
        fn sample(&mut self) -> Result<Snapshot, String> {
            self.n += 1;
            if self.n <= self.fail_first {
                return Err("synthetic failure".into());
            }
            let mut s =
                samples::snapshot(Some(Timestamp::now()), 1.0, Some(5.0), None, None, false);
            s.id = uuid::Uuid::new_v4();
            Ok(s)
        }
    }

    fn engine(root: PathBuf, fail_first: u32) -> Engine {
        Engine::new(EngineOptions {
            root,
            sampler: Box::new(move || Ok(Box::new(Fake { n: 0, fail_first }) as Box<dyn Sampler>)),
            history_flush: Duration::ZERO,
            providers: false,
            policy: Box::new(Policy::default),
        })
    }

    fn until(what: &str, timeout: Duration, mut check: impl FnMut() -> bool) {
        let start = Instant::now();
        while !check() {
            assert!(start.elapsed() < timeout, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn samples_records_history_and_shuts_down_promptly() {
        let root = crate::settings::temp_root("engine");
        SettingsStore::new(&root)
            .save(&Settings {
                interval_seconds: 1,
                ..Settings::default()
            })
            .unwrap();
        let e = engine(root.clone(), 0);
        let events = e.subscribe();
        e.start().unwrap();
        until("snapshot", Duration::from_secs(5), || e.current().is_some());
        assert!(matches!(
            events.recv_timeout(Duration::from_secs(5)),
            Ok(Event::Snapshot(_)) | Ok(Event::Health(_))
        ));
        until("history file", Duration::from_secs(5), || {
            root.join("history.db").exists()
        });
        let report = e.history(1).unwrap();
        assert!(!report.system.is_empty());
        let clock = Instant::now();
        assert!(e.shutdown().is_empty());
        assert!(clock.elapsed() < SHUTDOWN_TIMEOUT + Duration::from_secs(1));
    }

    #[test]
    fn collector_failures_are_reported_and_recovered() {
        let root = crate::settings::temp_root("engine");
        SettingsStore::new(&root)
            .save(&Settings {
                interval_seconds: 1,
                ..Settings::default()
            })
            .unwrap();
        let e = engine(root, 1);
        let events = e.subscribe();
        e.start().unwrap();
        let mut saw_failure = false;
        until("recovery", Duration::from_secs(8), || {
            while let Ok(ev) = events.try_recv() {
                if let Event::Health(Some(h)) = &ev
                    && h.contains("Collector failed")
                {
                    saw_failure = true;
                }
            }
            saw_failure && e.health().is_none() && e.current().is_some()
        });
        e.shutdown();
    }

    #[test]
    fn damaged_history_is_quarantined_with_a_notice() {
        let root = crate::settings::temp_root("engine");
        SettingsStore::new(&root)
            .save(&Settings {
                interval_seconds: 1,
                ..Settings::default()
            })
            .unwrap();
        std::fs::write(
            root.join("history.db"),
            "not a database: damaged history fixture.........................................",
        )
        .unwrap();
        let e = engine(root.clone(), 0);
        let events = e.subscribe();
        e.start().unwrap();
        let mut notice = false;
        until("quarantine", Duration::from_secs(8), || {
            while let Ok(ev) = events.try_recv() {
                if let Event::Notice(n) = ev {
                    notice |= n.contains("damaged");
                }
            }
            notice
                && std::fs::read_dir(&root).unwrap().flatten().any(|f| {
                    f.file_name()
                        .to_string_lossy()
                        .starts_with("history.db.corrupt-")
                })
        });
        assert!(e.health().is_none_or(|h| !h.contains("history")));
        e.shutdown();
    }

    #[test]
    fn recovered_settings_are_reported_until_saved() {
        let root = crate::settings::temp_root("engine");
        std::fs::write(root.join("settings.json"), "{").unwrap();
        let e = engine(root, 0);
        assert!(e.startup_notice().is_some());
        assert!(e.health().unwrap().contains("Settings could not be read"));
        e.configure((*e.settings()).clone()).unwrap();
        assert!(e.health().is_none());
    }

    #[test]
    fn policy_wins_over_settings_without_changing_the_saved_file() {
        let root = crate::settings::temp_root("engine");
        let store = SettingsStore::new(&root);
        store
            .save(&Settings {
                integrations: true,
                docker_enabled: true,
                ..Settings::default()
            })
            .unwrap();
        let locked = Arc::new(AtomicBool::new(true));
        let flag = locked.clone();
        let e = Engine::new(EngineOptions {
            root,
            sampler: Box::new(|| Err("none".into())),
            history_flush: Duration::ZERO,
            providers: false,
            policy: Box::new(move || {
                let mut p = Policy::default();
                if flag.load(Ordering::SeqCst) {
                    p.disable_integrations = Some(crate::policy::Scope::Machine);
                }
                p
            }),
        });
        assert!(!e.settings().integrations && e.settings().docker_enabled);
        assert!(e.user_settings().integrations);
        let events = e.subscribe();
        // A change made by the person is saved as chosen; policy still applies on top.
        e.configure(Settings {
            interval_seconds: 3,
            ..(*e.user_settings()).clone()
        })
        .unwrap();
        assert!(!e.settings().integrations && e.settings().interval_seconds == 3);
        assert!(
            store.load().0.integrations,
            "saved settings keep the choice"
        );
        assert!(!e.refresh_policy());
        locked.store(false, Ordering::SeqCst);
        assert!(e.refresh_policy());
        assert!(
            e.settings().integrations,
            "lifting the policy restores the choice"
        );
        let mut saw = 0;
        while let Ok(ev) = events.try_recv() {
            if matches!(ev, Event::Settings(_)) {
                saw += 1;
            }
        }
        assert_eq!(saw, 2);
    }

    #[test]
    fn external_settings_edits_are_applied() {
        let root = crate::settings::temp_root("engine");
        let store = SettingsStore::new(&root);
        store.save(&Settings::default()).unwrap();
        let e = engine(root, 0);
        assert!(!e.reload_settings_if_changed());
        std::thread::sleep(Duration::from_millis(20));
        let generation = e.settings_generation();
        std::fs::write(
            store.file(),
            r#"{"Integrations":true,"IntervalSeconds":1,"RetentionDays":7}"#,
        )
        .unwrap();
        assert!(e.reload_settings_if_changed());
        assert!(e.settings().integrations);
        assert_ne!(e.settings_generation(), generation);
    }
}
