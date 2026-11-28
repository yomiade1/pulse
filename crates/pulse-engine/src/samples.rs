//! Synthetic records for tests and contract checks. Every field is populated so serialization covers each shape.

use crate::accounting;
use crate::model::{AppRow, Metric, ProcessRow, Snapshot, Volume};
use crate::time::Timestamp;
use uuid::Uuid;

pub fn at() -> Timestamp {
    Timestamp::parse("2026-01-01T01:00:01Z").expect("fixture timestamp")
}

pub const CREATED_BASE: i64 = 638_000_000_000_000_000;

pub fn process(pid: i32, path: Option<&str>) -> ProcessRow {
    ProcessRow {
        pid,
        created: CREATED_BASE + pid as i64,
        name: "app".into(),
        path: path.map(str::to_owned),
        cpu: Some(1.0),
        working_set: Some(10),
        private_bytes: Some(20),
        threads: Some(1),
        status: "available".into(),
        read_bytes: Some(100),
        write_bytes: Some(200),
        io_rate: Some(3.5),
    }
}

pub fn process_cpu(pid: i32, path: &str, cpu: Option<f64>) -> ProcessRow {
    ProcessRow {
        cpu,
        ..process(pid, Some(path))
    }
}

pub fn metric(value: Option<f64>, unit: &str) -> Metric {
    Metric {
        value,
        unit: unit.into(),
        source: "fixture".into(),
        status: if value.is_some() {
            "available"
        } else {
            "unavailable"
        }
        .into(),
        measured_at: value.map(|_| at()),
    }
}

pub fn default_processes() -> Vec<ProcessRow> {
    let mut no_memory = process(102, None);
    no_memory.private_bytes = None;
    vec![
        process(100, Some(r"C:\Tools\app.exe")),
        process_cpu(101, r"C:\Tools\app.exe", None),
        no_memory,
    ]
}

/// Builds a snapshot like the 0.2.1 `Samples.Snapshot` fixture.
pub fn snapshot(
    at_: Option<Timestamp>,
    interval: f64,
    cpu: Option<f64>,
    apps: Option<Vec<AppRow>>,
    processes: Option<Vec<ProcessRow>>,
    discontinuity: bool,
) -> Snapshot {
    let processes = processes.unwrap_or_else(default_processes);
    let apps = apps.unwrap_or_else(|| accounting::group(&processes));
    Snapshot {
        id: Uuid::parse_str("11111111-2222-3333-4444-555555555555").expect("fixture id"),
        at: at_.unwrap_or_else(at),
        interval,
        cpu: metric(cpu, "%"),
        memory_used: metric(Some(8e9), "bytes"),
        memory_total: metric(Some(16e9), "bytes"),
        download: metric(Some(1000.0), "bytes/s"),
        upload: metric(Some(500.0), "bytes/s"),
        disk_free: metric(Some(2e11), "bytes"),
        disk_total: metric(Some(5e11), "bytes"),
        battery: metric(None, "%"),
        power_state: "AC".into(),
        processes,
        apps,
        issues: vec!["fixture issue".into()],
        gpu: Some(metric(Some(3.0), "%")),
        disk_read: Some(metric(Some(10.0), "bytes/s")),
        disk_write: Some(metric(Some(20.0), "bytes/s")),
        core_cpu: Some(vec![metric(Some(10.0), "%"), metric(None, "%")]),
        wall_clock_discontinuity: discontinuity,
        volumes: vec![Volume {
            root: r"C:\".into(),
            label: Some("Windows".into()),
            file_system: Some("NTFS".into()),
            free: Some(2e11),
            total: Some(5e11),
            system: true,
            status: "available".into(),
        }],
        adapters: vec![],
    }
}

/// The default fixture snapshot.
pub fn default_snapshot() -> Snapshot {
    snapshot(None, 2.0, Some(12.5), None, None, false)
}
