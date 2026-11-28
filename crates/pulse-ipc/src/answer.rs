//! Turns one request line into one reply, in the 0.2.1 order of checks:
//! read → version → integrations → operation → arguments → `version` → snapshot → operation.

use crate::args::{Arguments, Invalid};
use crate::spec;
use pulse_engine::accounting::upper_invariant;
use pulse_engine::model::{ActionAssessment, PortInventory, ProcessDetail, ProcessRow, Snapshot};
use pulse_engine::time::Timestamp;
use pulse_engine::{PROTOCOL, VERSION};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ReplyError {
    #[serde(rename = "Code")]
    pub code: String,
    #[serde(rename = "Message")]
    pub message: String,
}

/// The reply envelope.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Reply {
    #[serde(rename = "Version")]
    pub version: i32,
    #[serde(rename = "Operation")]
    pub operation: String,
    #[serde(rename = "Data")]
    pub data: Option<Value>,
    #[serde(rename = "Error")]
    pub error: Option<ReplyError>,
}

impl Reply {
    pub fn fail(operation: &str, code: &str, message: impl Into<String>) -> Self {
        Self {
            version: PROTOCOL,
            operation: operation.into(),
            data: None,
            error: Some(ReplyError {
                code: code.into(),
                message: message.into(),
            }),
        }
    }

    pub fn ok(operation: &str, data: Value) -> Self {
        Self {
            version: PROTOCOL,
            operation: operation.into(),
            data: Some(data),
            error: None,
        }
    }

    pub fn to_line(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| r#"{"Version":2,"Operation":"","Data":null,"Error":{"Code":"internal_error","Message":"serialization failed"}}"#.into())
    }
}

/// A provider failure, mapped to an error code.
#[derive(Debug, Clone)]
pub enum Failure {
    Invalid(String),
    Source(String),
    Internal(String),
}

impl From<Invalid> for Failure {
    fn from(e: Invalid) -> Self {
        Failure::Invalid(e.0)
    }
}

/// The host-side surface the answer is computed from.
pub trait Endpoints: Send + Sync {
    fn current(&self) -> Option<Arc<Snapshot>>;
    fn enabled(&self) -> bool;
    fn detailed_access(&self) -> bool {
        false
    }
    fn health(&self) -> Option<String> {
        None
    }
    fn inspect(&self, row: &ProcessRow, arguments: bool) -> ProcessDetail;
    fn assess(&self, row: &ProcessRow) -> ActionAssessment;
    /// Host-provided operations (ports, projects, agents, containers, awake, history, insights).
    /// `Ok(None)` means the host does not provide the operation.
    fn extra(&self, operation: &str, args: &Arguments) -> Result<Option<Value>, Failure>;
    fn report(&self, _context: &str, _message: &str) {}
    /// The transport is healthy again (a pipe instance was created).
    fn recovered(&self) {}
}

pub fn stale(s: &Snapshot, now: Timestamp) -> bool {
    now.seconds_since(s.at) > (3.0 * s.interval).max(15.0)
}

fn to_value<T: Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap_or(Value::Null)
}

/// The `status` summary.
pub fn summary(s: &Snapshot, now: Timestamp, health: Option<String>) -> Value {
    let age = (now.seconds_since(s.at) * 10.0).round_ties_even() / 10.0;
    let top: Vec<Value> = s.apps.iter().take(5).map(|a| json!({ "Name": a.name, "Cpu": a.cpu, "PrivateBytes": a.private_bytes, "Processes": a.processes })).collect();
    json!({
        "Id": s.id,
        "At": s.at,
        "Interval": s.interval,
        "stale": stale(s, now),
        "ageSeconds": age,
        "health": health.unwrap_or_else(|| "ok".into()),
        "Cpu": s.cpu,
        "MemoryUsed": s.memory_used,
        "MemoryTotal": s.memory_total,
        "Download": s.download,
        "Upload": s.upload,
        "DiskFree": s.disk_free,
        "DiskTotal": s.disk_total,
        "DiskRead": s.disk_read,
        "DiskWrite": s.disk_write,
        "Gpu": s.gpu,
        "Battery": s.battery,
        "PowerState": s.power_state,
        "coreCpu": s.core_cpu.as_ref().map(|c| c.iter().map(|m| m.value).collect::<Vec<_>>()),
        "processes": s.processes.len(),
        "apps": s.apps.len(),
        "issues": s.issues.len(),
        "topApps": top,
    })
}

/// Case-insensitive substring match of any field (an empty filter matches everything).
pub fn matches(filter: Option<&str>, fields: &[Option<&str>]) -> bool {
    match filter {
        None | Some("") => true,
        Some(f) => {
            let needle = upper_invariant(f);
            fields
                .iter()
                .flatten()
                .any(|field| upper_invariant(field).contains(&needle))
        }
    }
}

pub fn page<T: Serialize>(rows: Vec<&T>, limit: usize) -> Value {
    let total = rows.len();
    let shown: Vec<Value> = rows.into_iter().take(limit).map(to_value).collect();
    let omitted = total - shown.len();
    json!({ "rows": shown, "total": total, "omitted": omitted })
}

/// The `ports` reply for an inventory.
pub fn ports(p: &PortInventory, args: &Arguments) -> Value {
    let filter = args.text("filter");
    let rows: Vec<_> = p
        .rows
        .iter()
        .filter(|r| {
            matches(
                filter,
                &[
                    r.process.as_deref(),
                    Some(&r.address),
                    Some(&r.port.to_string()),
                ],
            )
        })
        .collect();
    let limit = args.integer("limit").unwrap_or(200).max(0) as usize;
    let total = rows.len();
    let shown: Vec<Value> = rows.into_iter().take(limit).map(to_value).collect();
    json!({ "At": p.at, "Rows": shown, "total": total, "omitted": total.saturating_sub(limit), "Issues": p.issues })
}

fn created_ticks(args: &Arguments) -> Result<i64, Invalid> {
    args.text("created")
        .filter(|t| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|t| t.parse::<i64>().ok())
        .filter(|c| *c > 0)
        .ok_or_else(|| Invalid("created must be a positive UTC tick string, preserving 64-bit identity in JavaScript clients".into()))
}

fn find<'a>(s: &'a Snapshot, args: &Arguments) -> Result<&'a ProcessRow, Invalid> {
    let pid = args.integer("pid").unwrap_or(-1);
    let created = created_ticks(args)?;
    s.processes
        .iter()
        .find(|p| p.pid as i64 == pid && p.created == created)
        .ok_or_else(|| Invalid("Process instance is no longer in the current snapshot".into()))
}

fn unknown_operation() -> String {
    format!(
        "Unknown command; expected one of {}",
        spec::operations()
            .iter()
            .map(|o| o.name)
            .collect::<Vec<_>>()
            .join(", ")
    )
}

struct Request {
    version: i64,
    operation: String,
    arguments: Option<Value>,
}

fn read_request(line: &str) -> Result<Request, String> {
    let root: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let Value::Object(o) = root else {
        return Err("Expected Version, Operation and optional Arguments".into());
    };
    if o.keys()
        .any(|k| !matches!(k.as_str(), "Version" | "Operation" | "Arguments"))
    {
        return Err("Expected Version, Operation and optional Arguments".into());
    }
    let version = match o.get("Version") {
        None => 0,
        Some(v) => v
            .as_i64()
            .filter(|n| i32::try_from(*n).is_ok())
            .ok_or("The JSON value could not be converted to System.Int32. Path: $.Version")?,
    };
    let operation = match o.get("Operation") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(_) => {
            return Err(
                "The JSON value could not be converted to System.String. Path: $.Operation".into(),
            );
        }
    };
    Ok(Request {
        version,
        operation,
        arguments: o.get("Arguments").cloned(),
    })
}

/// Computes the reply for one request line. Never panics into the caller; unexpected faults become `internal_error`.
pub fn answer(line: &str, e: &dyn Endpoints) -> Reply {
    let request = match read_request(line) {
        Ok(r) => r,
        Err(message) => return Reply::fail("", "invalid_request", message),
    };
    let op = request.operation.as_str();
    if request.version != PROTOCOL as i64 {
        return Reply::fail(
            op,
            "version_mismatch",
            format!(
                "Supported protocol version is {PROTOCOL}; update the CLI and desktop together"
            ),
        );
    }
    if !e.enabled() {
        return Reply::fail(
            op,
            "disabled",
            "Integrations disabled. Enable in desktop Settings.",
        );
    }
    let Some(spec) = spec::find(op) else {
        return Reply::fail(op, "unknown_operation", unknown_operation());
    };
    let args = match Arguments::parse(request.arguments.as_ref(), spec) {
        Ok(a) => a,
        Err(Invalid(m)) => return Reply::fail(op, "invalid_request", m),
    };
    if op == "version" {
        return Reply::ok(op, json!({ "version": VERSION, "protocol": PROTOCOL }));
    }
    let Some(s) = e.current() else {
        return Reply::fail(op, "warming_up", "Collector warming up");
    };
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(
        || -> Result<Option<Value>, Failure> {
            Ok(Some(match op {
                "status" => summary(&s, Timestamp::now(), e.health()),
                "snapshot" => to_value(&*s),
                "top" => {
                    let filter = args.text("filter");
                    page(
                        s.apps
                            .iter()
                            .filter(|a| matches(filter, &[Some(&a.name), Some(&a.identity)]))
                            .collect(),
                        args.integer("limit").unwrap_or(25) as usize,
                    )
                }
                "processes" => {
                    let filter = args.text("filter");
                    let mut rows: Vec<_> = s
                        .processes
                        .iter()
                        .filter(|p| matches(filter, &[Some(&p.name), p.path.as_deref()]))
                        .collect();
                    rows.sort_by(|a, b| b.cpu.unwrap_or(-1.0).total_cmp(&a.cpu.unwrap_or(-1.0)));
                    page(rows, args.integer("limit").unwrap_or(200) as usize)
                }
                "battery" => json!({ "Battery": s.battery, "PowerState": s.power_state }),
                "process" => {
                    let arguments = args.flag("arguments");
                    if arguments && !e.detailed_access() {
                        return Err(Failure::Invalid(
                            "Detailed process argument access is disabled in Settings".into(),
                        ));
                    }
                    to_value(&e.inspect(find(&s, &args)?, arguments))
                }
                "can-quit" => to_value(&e.assess(find(&s, &args)?)),
                _ => return e.extra(op, &args),
            }))
        },
    ));
    match result {
        Ok(Ok(Some(data))) => Reply::ok(op, data),
        Ok(Ok(None)) => Reply::fail(
            op,
            "unavailable",
            format!("This host does not provide {op}"),
        ),
        Ok(Err(Failure::Invalid(m))) => Reply::fail(op, "invalid_request", m),
        Ok(Err(Failure::Source(m))) => Reply::fail(op, "source_failed", m),
        Ok(Err(Failure::Internal(m))) => {
            e.report(&format!("IPC {op} failed"), &m);
            Reply::fail(op, "internal_error", m)
        }
        Err(panic) => {
            let m = panic
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".into());
            e.report(&format!("IPC {op} failed"), &m);
            Reply::fail(op, "internal_error", format!("Panic: {m}"))
        }
    }
}

/// Builds a request line.
pub fn request_line(operation: &str, arguments: Option<&Value>) -> String {
    json!({ "Version": PROTOCOL, "Operation": operation, "Arguments": arguments }).to_string()
}
