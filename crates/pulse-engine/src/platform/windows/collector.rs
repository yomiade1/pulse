//! The Windows snapshot collector: process inventory and counters, machine CPU, memory, network, volumes,
//! battery and PDH counters. Unknown values are `None`, never zero.

use super::pdh::Counters;
use super::{process, system};
use crate::accounting;
use crate::engine::Sampler;
use crate::model::{Metric, ProcessRow, Snapshot, Volume};
use crate::network::NetworkTotals;
use crate::text;
use crate::time::Timestamp;
use std::collections::HashMap;
use std::time::Instant;

struct Prior {
    cpu_seconds: f64,
    read: Option<u64>,
    write: Option<u64>,
    path: Option<String>,
}

pub struct Collector {
    counters: Counters,
    previous: HashMap<(i32, i64), Prior>,
    network: NetworkTotals,
    last_capacity: i32,
    system_baseline: Option<(u64, u64, u64)>,
    stamp: Option<Instant>,
    last_wall: Option<Timestamp>,
    system_root: Option<String>,
}

impl Collector {
    pub fn new(include_gpu: bool) -> Self {
        let system_root = system::system_directory().and_then(|d| d.get(..3).map(str::to_owned));
        Self {
            counters: Counters::new(include_gpu),
            previous: HashMap::new(),
            network: NetworkTotals::default(),
            last_capacity: 0,
            system_baseline: None,
            stamp: None,
            last_wall: None,
            system_root,
        }
    }

    fn processes(
        &mut self,
        elapsed: f64,
        capacity: i32,
        capacity_changed: bool,
        issues: &mut Vec<String>,
    ) -> Result<Vec<ProcessRow>, String> {
        let pids = process::pids(issues).map_err(|e| super::message(&e))?;
        let mut rows = Vec::with_capacity(pids.len());
        let mut next = HashMap::with_capacity(pids.len());
        for pid in pids {
            let Ok(handle) = process::open_limited(pid) else {
                issues.push(format!("Process {pid}: timing access denied or exited"));
                continue;
            };
            let Some((created, kernel, user)) = process::times(&handle) else {
                issues.push(format!("Process {pid}: timing access denied or exited"));
                continue;
            };
            let pid = pid as i32;
            let seconds = (kernel + user) as f64 / 1e7;
            let key = (pid, created);
            let prior = self.previous.get(&key);
            let cpu = match prior {
                Some(p) if !capacity_changed => {
                    accounting::cpu(p.cpu_seconds, seconds, elapsed, capacity)
                }
                _ => None,
            };
            let path = match prior {
                Some(p) if p.path.is_some() => p.path.clone(),
                _ => process::image_path(&handle).map(|p| text::path(&p)),
            };
            let name = path
                .as_deref()
                .map(|p| text::name(&process::stem(p)))
                .unwrap_or_else(|| format!("PID {pid}"));
            let memory = process::memory(&handle);
            let io = process::io(&handle);
            let io_rate = match (io, prior) {
                (
                    Some((r, w)),
                    Some(Prior {
                        read: Some(pr),
                        write: Some(pw),
                        ..
                    }),
                ) if r >= *pr
                    && w >= *pw
                    && elapsed > 0.0
                    && elapsed <= accounting::MAX_INTERVAL_SECONDS =>
                {
                    Some(((r - pr) + (w - pw)) as f64 / elapsed)
                }
                _ => None,
            };
            next.insert(
                key,
                Prior {
                    cpu_seconds: seconds,
                    read: io.map(|x| x.0),
                    write: io.map(|x| x.1),
                    path: path.clone(),
                },
            );
            let status = match (&memory, &path) {
                (None, _) => "memory unavailable",
                (Some(_), None) => "path unavailable",
                (Some(_), Some(_)) => "available",
            };
            rows.push(ProcessRow {
                pid,
                created,
                name,
                path,
                cpu,
                working_set: memory.map(|m| m.0),
                private_bytes: memory.map(|m| m.1),
                // Thread enumeration belongs to explicit on-demand inspection.
                threads: None,
                status: status.into(),
                read_bytes: io.map(|x| x.0),
                write_bytes: io.map(|x| x.1),
                io_rate,
            });
        }
        self.previous = next;
        Ok(rows)
    }

    fn cpu_total(&mut self, elapsed: f64, capacity_changed: bool) -> Metric {
        let Some((idle, kernel, user)) = system::system_times() else {
            self.system_baseline = None;
            return Metric::new(None, "%", "GetSystemTimes", "failed");
        };
        let mut value = None;
        if let Some((pi, pk, pu)) = self.system_baseline
            && !capacity_changed
            && elapsed > 0.0
            && elapsed <= accounting::MAX_INTERVAL_SECONDS
            && kernel >= pk
            && user >= pu
            && idle >= pi
        {
            let total = (kernel - pk) + (user - pu);
            let di = idle - pi;
            if total > 0 && di <= total {
                value = Some(100.0 * (total - di) as f64 / total as f64);
            }
        }
        self.system_baseline = Some((idle, kernel, user));
        Metric::new(
            value,
            "%",
            "GetSystemTimes",
            if value.is_some() {
                "available"
            } else {
                "warming up"
            },
        )
    }

    fn volumes(&self, issues: &mut Vec<String>) -> (Metric, Metric, Vec<Volume>) {
        let readings = system::fixed_volumes();
        let mut disk_free = Metric::new(None, "B", "DriveInfo", "unavailable");
        let mut disk_total = disk_free.clone();
        let volumes = readings
            .into_iter()
            .map(|v| {
                let system = self
                    .system_root
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(&v.root));
                if system {
                    match (v.free, v.total) {
                        (Some(f), Some(t)) => {
                            disk_free = Metric::available(f as f64, "B", v.root.clone());
                            disk_total = Metric::available(t as f64, "B", v.root.clone());
                        }
                        _ => issues.push(
                            v.error
                                .clone()
                                .unwrap_or_else(|| format!("{}: free space unavailable", v.root)),
                        ),
                    }
                }
                Volume {
                    status: if v.free.is_some() {
                        "available".into()
                    } else {
                        v.error.clone().unwrap_or_else(|| "unavailable".into())
                    },
                    root: v.root,
                    label: v.label.map(|l| text::name(&l)),
                    file_system: v.file_system,
                    free: v.free.map(|f| f as f64),
                    total: v.total.map(|t| t as f64),
                    system,
                }
            })
            .collect();
        (disk_free, disk_total, volumes)
    }
}

impl Sampler for Collector {
    fn sample(&mut self) -> Result<Snapshot, String> {
        let now = Instant::now();
        let elapsed = self
            .stamp
            .map(|s| now.duration_since(s).as_secs_f64())
            .unwrap_or(0.0);
        self.stamp = Some(now);
        let capacity = system::logical_processors();
        let capacity_changed = self.last_capacity != 0 && self.last_capacity != capacity;
        self.last_capacity = capacity;
        let mut issues = Vec::new();
        let rows = self.processes(elapsed, capacity, capacity_changed, &mut issues)?;
        let mut cpu = self.cpu_total(elapsed, capacity_changed);
        let memory = system::memory();
        let adapters = match system::adapters() {
            Ok(a) => a,
            Err(e) => {
                issues.push(e);
                Vec::new()
            }
        };
        let net = self.network.sample(&adapters, elapsed);
        let (disk_free, disk_total, volumes) = self.volumes(&mut issues);
        let power = system::power();
        let battery_known = power
            .as_ref()
            .is_some_and(|p| p.flag & 128 == 0 && p.flag != 255 && p.percent <= 100);
        let pdh = self
            .counters
            .sample(elapsed > 0.0 && elapsed <= accounting::MAX_INTERVAL_SECONDS);
        if capacity > 64 {
            let cores = &self.counters.core_cpu;
            cpu = if cores.len() == capacity as usize {
                Metric::available(
                    cores.iter().filter_map(|c| c.value).sum::<f64>() / cores.len() as f64,
                    "%",
                    "PDH all logical cores",
                )
            } else {
                Metric::new(
                    None,
                    "%",
                    "GetSystemTimes",
                    "unsupported processor-group coverage",
                )
            };
        }
        let at = Timestamp::now();
        let clock_changed = self
            .last_wall
            .is_some_and(|last| (at.seconds_since(last) - elapsed).abs() > 1.0);
        self.last_wall = Some(at);
        if clock_changed {
            issues.push("Wall clock changed; this history interval is excluded".into());
        }
        let memory_metric = |value: Option<f64>| {
            Metric::new(
                value,
                "B",
                "GlobalMemoryStatusEx",
                if memory.is_some() {
                    "available"
                } else {
                    "failed"
                },
            )
        };
        let (battery, power_state) = match &power {
            None => (
                Metric::new(None, "%", "GetSystemPowerStatus", "failed"),
                "Power state unknown",
            ),
            Some(p) => (
                Metric::new(
                    battery_known.then_some(p.percent as f64),
                    "%",
                    "GetSystemPowerStatus",
                    if battery_known {
                        "available"
                    } else {
                        "no battery / unknown battery"
                    },
                ),
                match p.ac {
                    255 => "Power state unknown",
                    1 => "Plugged in",
                    _ => "On battery",
                },
            ),
        };
        let apps = accounting::group(&rows);
        Ok(Snapshot {
            id: uuid::Uuid::new_v4(),
            at,
            interval: elapsed,
            cpu: cpu.stamped(at),
            memory_used: memory_metric(memory.map(|(t, a)| (t - a) as f64)).stamped(at),
            memory_total: memory_metric(memory.map(|(t, _)| t as f64)).stamped(at),
            download: net.download.stamped(at),
            upload: net.upload.stamped(at),
            disk_free: disk_free.stamped(at),
            disk_total: disk_total.stamped(at),
            battery: battery.stamped(at),
            power_state: power_state.into(),
            processes: rows,
            apps,
            issues,
            gpu: Some(pdh.gpu.stamped(at)),
            disk_read: Some(pdh.read.stamped(at)),
            disk_write: Some(pdh.write.stamped(at)),
            core_cpu: Some(
                self.counters
                    .core_cpu
                    .iter()
                    .cloned()
                    .map(|m| m.stamped(at))
                    .collect(),
            ),
            wall_clock_discontinuity: clock_changed,
            volumes,
            adapters: net.adapters,
        })
    }
}
