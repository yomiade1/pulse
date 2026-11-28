//! Records exchanged over the pipe protocol. Property names are part of the contract
//! (`tests/contracts`): records use PascalCase, unknown values are `None` (JSON `null`), never zero.

use crate::time::{Timestamp, ticks_string, ticks_string_option};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// One measured value with its unit, source and status. `value` is `None` when unknown.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Metric {
    pub value: Option<f64>,
    pub unit: String,
    pub source: String,
    pub status: String,
    pub measured_at: Option<Timestamp>,
}

impl Metric {
    pub fn new(
        value: Option<f64>,
        unit: &str,
        source: impl Into<String>,
        status: impl Into<String>,
    ) -> Self {
        Self {
            value,
            unit: unit.into(),
            source: source.into(),
            status: status.into(),
            measured_at: None,
        }
    }

    /// An available reading.
    pub fn available(value: f64, unit: &str, source: impl Into<String>) -> Self {
        Self::new(Some(value), unit, source, "available")
    }

    pub fn stamped(mut self, at: Timestamp) -> Self {
        self.measured_at = Some(at);
        self
    }
}

/// A process instance. Identity is `pid` plus `created` (UTC ticks, serialized as a decimal string).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProcessRow {
    pub pid: i32,
    #[serde(with = "ticks_string")]
    pub created: i64,
    pub name: String,
    pub path: Option<String>,
    pub cpu: Option<f64>,
    pub working_set: Option<i64>,
    pub private_bytes: Option<i64>,
    pub threads: Option<i32>,
    pub status: String,
    pub read_bytes: Option<u64>,
    pub write_bytes: Option<u64>,
    pub io_rate: Option<f64>,
}

/// Processes grouped by executable identity. `cpu` sums the members that have a reading (B3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppRow {
    pub identity: String,
    pub name: String,
    pub cpu: Option<f64>,
    pub private_bytes: Option<i64>,
    pub processes: i32,
    pub memory_unavailable: i32,
    pub cpu_unavailable: i32,
    /// True when `cpu` is a lower bound because some members had no reading.
    pub cpu_partial: bool,
}

/// A fixed volume (B18). Added in 0.3.0; the system volume is also reported as `DiskFree`/`DiskTotal`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Volume {
    pub root: String,
    pub label: Option<String>,
    pub file_system: Option<String>,
    pub free: Option<f64>,
    pub total: Option<f64>,
    pub system: bool,
    pub status: String,
}

/// A network adapter with its classification (B18). Added in 0.3.0. Only `included` adapters count toward
/// `Download`/`Upload`; virtual adapters (Hyper-V, WSL, VPN, tunnels) carry traffic already counted elsewhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Adapter {
    pub name: String,
    pub description: String,
    pub kind: String,
    pub included: bool,
    pub download: Option<f64>,
    pub upload: Option<f64>,
}

/// One collector record.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Snapshot {
    pub id: Uuid,
    pub at: Timestamp,
    pub interval: f64,
    pub cpu: Metric,
    pub memory_used: Metric,
    pub memory_total: Metric,
    pub download: Metric,
    pub upload: Metric,
    pub disk_free: Metric,
    pub disk_total: Metric,
    pub battery: Metric,
    pub power_state: String,
    pub processes: Vec<ProcessRow>,
    pub apps: Vec<AppRow>,
    pub issues: Vec<String>,
    pub gpu: Option<Metric>,
    pub disk_read: Option<Metric>,
    pub disk_write: Option<Metric>,
    pub core_cpu: Option<Vec<Metric>>,
    pub wall_clock_discontinuity: bool,
    /// Every fixed volume (B18, added in 0.3.0).
    #[serde(default)]
    pub volumes: Vec<Volume>,
    /// Network adapters with classification (B18, added in 0.3.0).
    #[serde(default)]
    pub adapters: Vec<Adapter>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PortRow {
    pub protocol: String,
    pub address: String,
    pub port: i32,
    pub pid: i32,
    #[serde(with = "ticks_string_option")]
    pub created: Option<i64>,
    pub process: Option<String>,
    pub binding: String,
    pub identity_status: String,
    /// Whether Windows Firewall lets the network reach this port (1.0); `null` when it could not be read.
    #[serde(default)]
    pub firewall: Option<FirewallState>,
}

/// The firewall verdict for one port; see `firewall.rs`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct FirewallState {
    /// `local`, `allowed`, `blocked`, `allowed by default`, `blocked by default`, `off` or `unknown`.
    pub state: String,
    /// The rule that decided, when one did.
    pub rule: Option<String>,
}

impl FirewallState {
    pub fn new(state: &str, rule: Option<String>) -> Self {
        Self {
            state: state.to_owned(),
            rule,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct PortInventory {
    pub at: Timestamp,
    pub rows: Vec<PortRow>,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProjectProcess {
    pub pid: i32,
    #[serde(with = "ticks_string")]
    pub created: i64,
    pub name: String,
    pub cpu: Option<f64>,
    pub private_bytes: Option<i64>,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProjectRow {
    pub root: String,
    pub processes: Vec<ProjectProcess>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProjectInventory {
    pub at: Timestamp,
    pub projects: Vec<ProjectRow>,
    pub unassociated: i32,
    pub coverage: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AgentSession {
    pub provider: String,
    pub id: String,
    pub project: Option<String>,
    pub source: String,
    pub modified: Timestamp,
    pub state: String,
    pub schema: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AgentInventory {
    pub at: Timestamp,
    pub sessions: Vec<AgentSession>,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ContainerRow {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub ports: String,
    /// Added in 1.0 (optional in the contract): Compose project and service from the labels.
    #[serde(default)]
    pub compose_project: Option<String>,
    #[serde(default)]
    pub compose_service: Option<String>,
    /// Share of the whole machine from one stats sample; `null` when stopped or not read.
    #[serde(default)]
    pub cpu: Option<f64>,
    /// Memory in use without file cache, and the limit, in bytes.
    #[serde(default)]
    pub memory: Option<i64>,
    #[serde(default)]
    pub memory_limit: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ContainerInventory {
    pub at: Timestamp,
    pub rows: Vec<ContainerRow>,
    pub status: String,
    pub total: Option<i32>,
    pub omitted: Option<i32>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ProcessDetail {
    pub process: ProcessRow,
    pub lifecycle: String,
    pub command_line: Option<String>,
    pub version: Option<String>,
    pub architecture: String,
    pub parent: Option<ProcessRow>,
    pub signature: String,
    pub publisher: Option<String>,
    pub user_ticks: Option<i64>,
    pub kernel_ticks: Option<i64>,
    pub peak_working_set: Option<i64>,
    pub handles: Option<i32>,
    pub issues: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct WakeReport {
    pub at: Timestamp,
    pub status: String,
    pub exit_code: Option<i32>,
    pub output: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ActionAssessment {
    pub pid: i32,
    #[serde(with = "ticks_string")]
    pub created: i64,
    pub verdict: String,
    pub reasons: Vec<String>,
    pub graceful_available: bool,
    pub force_available: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct ActionResult {
    pub status: String,
    pub message: String,
}

impl ActionResult {
    pub fn new(status: &str, message: impl Into<String>) -> Self {
        Self {
            status: status.into(),
            message: message.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AudioSession {
    pub id: String,
    pub pid: u32,
    pub name: String,
    pub volume: f32,
    pub muted: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct BluetoothDevice {
    pub address: String,
    pub name: String,
    pub connected: bool,
    pub paired: bool,
    pub battery: String,
}

/// A threshold alert raised once a condition has been sustained.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct Alert {
    pub kind: String,
    pub title: String,
    pub message: String,
}

/// Compact system reading kept in memory for recent charts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct SystemReading {
    pub snapshot_id: Uuid,
    pub at: Timestamp,
    pub interval: f64,
    pub cpu: Metric,
    pub memory_used: Metric,
    pub download: Metric,
    pub upload: Metric,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct HistoryPoint {
    pub at: i64,
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
    pub download: Option<f64>,
    pub upload: Option<f64>,
    pub observed_seconds: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct AppHistory {
    pub identity: String,
    pub name: String,
    pub average_cpu: Option<f64>,
    pub average_private_bytes: Option<f64>,
    pub memory_observed_seconds: f64,
    pub cpu_observed_seconds: f64,
    pub cpu_partial_seconds: f64,
}
