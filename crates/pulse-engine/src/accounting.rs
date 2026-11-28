//! CPU/rate arithmetic and app grouping. Pure; mirrors `Pulse.Accounting` in 0.2.1.

use crate::model::{AppRow, ProcessRow};
use std::collections::HashMap;

/// Longest sample interval treated as continuous. Longer gaps (sleep, suspension) produce no rate.
pub const MAX_INTERVAL_SECONDS: f64 = 15.0;

/// Machine-normalised CPU percent from two cumulative CPU-second readings.
pub fn cpu(previous: f64, current: f64, seconds: f64, cores: i32) -> Option<f64> {
    if seconds <= 0.0 || seconds > MAX_INTERVAL_SECONDS || current < previous || cores < 1 {
        return None;
    }
    Some(((current - previous) / seconds / cores as f64 * 100.0).clamp(0.0, 100.0))
}

/// Per-second rate between two cumulative counters.
pub fn rate(previous: i64, current: i64, seconds: f64) -> Option<f64> {
    if current < previous || seconds <= 0.0 || seconds > MAX_INTERVAL_SECONDS {
        return None;
    }
    Some((current - previous) as f64 / seconds)
}

/// Unsigned variant of [`rate`] for 64-bit counters.
pub fn rate_u64(previous: u64, current: u64, seconds: f64) -> Option<f64> {
    if current < previous || seconds <= 0.0 || seconds > MAX_INTERVAL_SECONDS {
        return None;
    }
    Some((current - previous) as f64 / seconds)
}

/// App identity: the executable path upper-cased (Windows paths are case-insensitive), or an isolated
/// per-instance key when the path is unknown so unrelated processes are never merged.
pub fn identity(p: &ProcessRow) -> String {
    match &p.path {
        Some(path) => upper_invariant(path),
        None => format!("unknown:{}:{}", p.pid, p.created),
    }
}

/// Culture-invariant upper-casing, close to .NET `ToUpperInvariant` (simple one-to-one case mapping).
pub fn upper_invariant(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(u), None) => u,
                _ => c, // Multi-character expansions (for example 'ß') are kept as-is, as .NET does.
            }
        })
        .collect()
}

/// Groups process rows into apps. Known CPU readings are summed; members without one are counted (B3).
/// Ordered by CPU descending with unknown CPU last; ties keep first-seen order.
pub fn group(rows: &[ProcessRow]) -> Vec<AppRow> {
    let mut order: Vec<String> = Vec::new();
    let mut groups: HashMap<String, Vec<&ProcessRow>> = HashMap::new();
    for row in rows {
        let key = identity(row);
        groups
            .entry(key.clone())
            .or_insert_with(|| {
                order.push(key);
                Vec::new()
            })
            .push(row);
    }
    let mut apps: Vec<AppRow> = order
        .into_iter()
        .map(|key| {
            let members = &groups[&key];
            let cpu_known: Vec<f64> = members.iter().filter_map(|p| p.cpu).collect();
            let memory_known: Vec<i64> = members.iter().filter_map(|p| p.private_bytes).collect();
            let cpu = if cpu_known.is_empty() {
                None
            } else {
                Some(cpu_known.iter().sum())
            };
            let cpu_unavailable = (members.len() - cpu_known.len()) as i32;
            AppRow {
                name: members[0].name.clone(),
                cpu,
                private_bytes: if memory_known.is_empty() {
                    None
                } else {
                    Some(memory_known.iter().sum())
                },
                processes: members.len() as i32,
                memory_unavailable: (members.len() - memory_known.len()) as i32,
                cpu_unavailable,
                cpu_partial: cpu.is_some() && cpu_unavailable > 0,
                identity: key,
            }
        })
        .collect();
    // Stable sort keeps insertion order for equal CPU, as LINQ OrderByDescending does.
    apps.sort_by(|a, b| b.cpu.unwrap_or(-1.0).total_cmp(&a.cpu.unwrap_or(-1.0)));
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::samples;

    #[test]
    fn cpu_is_machine_normalized_and_clamped() {
        assert_eq!(cpu(0.0, 2.0, 2.0, 4), Some(25.0));
        assert_eq!(cpu(0.0, 100.0, 1.0, 1), Some(100.0));
    }

    #[test]
    fn cpu_rejects_resets_gaps_and_bad_input() {
        assert_eq!(cpu(2.0, 1.0, 2.0, 4), None, "counter reset");
        assert_eq!(cpu(0.0, 1.0, 0.0, 4), None, "zero interval");
        assert_eq!(cpu(0.0, 1.0, 20.0, 4), None, "sleep gap");
        assert_eq!(cpu(0.0, 1.0, 2.0, 0), None, "no cores");
    }

    #[test]
    fn rate_rejects_resets_and_gaps() {
        assert_eq!(rate(50, 100, 2.0), Some(25.0));
        assert_eq!(rate(100, 50, 2.0), None);
        assert_eq!(rate(0, 50, 16.0), None);
        assert_eq!(rate_u64(100, 50, 2.0), None);
    }

    #[test]
    fn identity_uses_path_case_insensitively_or_isolates_unknown_paths() {
        assert_eq!(
            identity(&samples::process(1, Some(r"c:\a.exe"))),
            r"C:\A.EXE"
        );
        let unknown = samples::process(7, None);
        assert_eq!(identity(&unknown), format!("unknown:7:{}", unknown.created));
    }

    #[test]
    fn group_keeps_distinct_identities() {
        let mut a = samples::process(3, None);
        a.created = 1;
        let mut b = samples::process(3, None);
        b.created = 2;
        let groups = group(&[
            samples::process(1, Some(r"C:\a\app.exe")),
            samples::process(2, Some(r"C:\b\app.exe")),
            a,
            b,
        ]);
        assert_eq!(
            groups.len(),
            4,
            "display names and reused PIDs are not merged"
        );
        assert_eq!(
            group(&[
                samples::process(1, Some(r"C:\a.exe")),
                samples::process(2, Some(r"c:\A.exe"))
            ])
            .len(),
            1
        );
    }

    #[test]
    fn group_sums_known_cpu_and_flags_partial() {
        let rows = [
            samples::process_cpu(1, r"C:\b.exe", Some(10.0)),
            samples::process_cpu(2, r"C:\b.exe", Some(5.5)),
            samples::process_cpu(3, r"C:\b.exe", None),
        ];
        let app = &group(&rows)[0];
        assert!((app.cpu.unwrap() - 15.5).abs() < 1e-9);
        assert_eq!(app.cpu_unavailable, 1);
        assert!(app.cpu_partial);
        assert_eq!(app.processes, 3);
    }

    #[test]
    fn group_cpu_is_null_only_when_no_member_has_a_reading() {
        let app = &group(&[
            samples::process_cpu(1, r"C:\b.exe", None),
            samples::process_cpu(2, r"C:\b.exe", None),
        ])[0];
        assert_eq!(app.cpu, None);
        assert_eq!(app.cpu_unavailable, 2);
        assert!(!app.cpu_partial);
        let full = &group(&[samples::process_cpu(1, r"C:\c.exe", Some(0.0))])[0];
        assert!(full.cpu == Some(0.0) && !full.cpu_partial && full.cpu_unavailable == 0);
    }

    #[test]
    fn group_orders_by_cpu_with_unknown_last() {
        let rows = [
            samples::process_cpu(1, r"C:\low.exe", Some(1.0)),
            samples::process_cpu(2, r"C:\none.exe", None),
            samples::process_cpu(3, r"C:\high.exe", Some(9.0)),
            samples::process_cpu(4, r"C:\high.exe", None),
        ];
        let ids: Vec<_> = group(&rows).into_iter().map(|g| g.identity).collect();
        assert_eq!(ids.join(","), r"C:\HIGH.EXE,C:\LOW.EXE,C:\NONE.EXE");
    }

    #[test]
    fn group_memory_counts_unavailable_members() {
        let mut a = samples::process(1, Some(r"C:\m.exe"));
        a.private_bytes = Some(100);
        let mut b = samples::process(2, Some(r"C:\m.exe"));
        b.private_bytes = None;
        let app = &group(&[a, b])[0];
        assert_eq!(app.private_bytes, Some(100));
        assert_eq!(app.memory_unavailable, 1);
        let mut c = samples::process(1, Some(r"C:\n.exe"));
        c.private_bytes = None;
        assert_eq!(group(&[c])[0].private_bytes, None);
    }
}
