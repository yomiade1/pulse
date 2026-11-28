//! Side-by-side comparison of a C# and a Rust host's replies taken at about the same moment on the same
//! machine. Shapes are already fixed by the contract fixtures; this checks behaviour within stated tolerances:
//! counts, identities, metric presence, and values within deltas that allow for the samples being taken a
//! few hundred milliseconds apart.

use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// One named check for one round.
#[derive(Debug, Clone)]
pub struct Check {
    pub name: String,
    pub tolerance: &'static str,
    pub csharp: String,
    pub rust: String,
    pub pass: bool,
}

fn metric(s: &Value, key: &str) -> Option<f64> {
    s[key]["Value"].as_f64()
}

fn present(s: &Value, key: &str) -> bool {
    !s[key]["Value"].is_null()
}

fn jaccard<T: std::hash::Hash + Eq>(a: &HashSet<T>, b: &HashSet<T>) -> f64 {
    let union = a.union(b).count();
    if union == 0 {
        1.0
    } else {
        a.intersection(b).count() as f64 / union as f64
    }
}

fn show(v: Option<f64>) -> String {
    v.map(|x| format!("{x:.1}"))
        .unwrap_or_else(|| "null".into())
}

fn within(a: Option<f64>, b: Option<f64>, delta: f64) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => (x - y).abs() <= delta,
        (None, None) => true,
        _ => false,
    }
}

fn identities(rows: &Value) -> HashMap<(i64, String), &Value> {
    rows.as_array()
        .map(|r| {
            r.iter()
                .filter_map(|p| Some(((p["Pid"].as_i64()?, p["Created"].as_str()?.to_owned()), p)))
                .collect()
        })
        .unwrap_or_default()
}

fn close_bytes(a: Option<i64>, b: Option<i64>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => {
            let d = (x - y).abs() as f64;
            d <= 32.0 * 1024.0 * 1024.0 || d <= 0.25 * x.max(y) as f64
        }
        (None, None) => true,
        _ => false,
    }
}

/// Compares two `snapshot` replies' `Data`.
pub fn snapshots(c: &Value, r: &Value) -> Vec<Check> {
    let mut checks = Vec::new();
    let mut add =
        |name: &str, tolerance: &'static str, csharp: String, rust: String, pass: bool| {
            checks.push(Check {
                name: name.to_owned(),
                tolerance,
                csharp,
                rust,
                pass,
            })
        };

    let (cp, rp) = (identities(&c["Processes"]), identities(&r["Processes"]));
    let (cn, rn) = (cp.len() as f64, rp.len() as f64);
    add(
        "process count",
        "within max(10, 10%)",
        cn.to_string(),
        rn.to_string(),
        (cn - rn).abs() <= 10f64.max(0.1 * cn.max(rn)),
    );
    let (ck, rk): (HashSet<_>, HashSet<_>) =
        (cp.keys().cloned().collect(), rp.keys().cloned().collect());
    let overlap = jaccard(&ck, &rk);
    add(
        "process identities (Pid + Created)",
        "Jaccard >= 0.90",
        format!("{}", ck.len()),
        format!("{} (Jaccard {overlap:.3})", rk.len()),
        overlap >= 0.90,
    );
    let common: Vec<_> = ck.intersection(&rk).collect();
    let same_path = common
        .iter()
        .filter(|k| cp[k]["Path"] == rp[k]["Path"] && cp[k]["Name"] == rp[k]["Name"])
        .count();
    let path_ratio = if common.is_empty() {
        1.0
    } else {
        same_path as f64 / common.len() as f64
    };
    add(
        "name and path of common processes",
        ">= 99% equal",
        format!("{} common", common.len()),
        format!("{:.1}% equal", path_ratio * 100.0),
        path_ratio >= 0.99,
    );
    let memory_close = common
        .iter()
        .filter(|k| {
            close_bytes(
                cp[k]["PrivateBytes"].as_i64(),
                rp[k]["PrivateBytes"].as_i64(),
            ) && close_bytes(cp[k]["WorkingSet"].as_i64(), rp[k]["WorkingSet"].as_i64())
        })
        .count();
    let memory_ratio = if common.is_empty() {
        1.0
    } else {
        memory_close as f64 / common.len() as f64
    };
    add(
        "per-process memory of common processes",
        ">= 90% within 32 MiB or 25%",
        format!("{} common", common.len()),
        format!("{:.1}% close", memory_ratio * 100.0),
        memory_ratio >= 0.90,
    );
    let both_have_cpu = common
        .iter()
        .filter(|k| cp[k]["Cpu"].is_null() == rp[k]["Cpu"].is_null())
        .count();
    let cpu_presence = if common.is_empty() {
        1.0
    } else {
        both_have_cpu as f64 / common.len() as f64
    };
    add(
        "per-process CPU presence",
        ">= 95% agree on known/unknown",
        String::new(),
        format!("{:.1}% agree", cpu_presence * 100.0),
        cpu_presence >= 0.95,
    );

    let apps = |s: &Value| -> HashSet<String> {
        s["Apps"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x["Identity"].as_str().map(str::to_owned))
                    .filter(|i| !i.starts_with("unknown:"))
                    .collect()
            })
            .unwrap_or_default()
    };
    let (ca, ra) = (apps(c), apps(r));
    let app_overlap = jaccard(&ca, &ra);
    add(
        "app identities (executable path)",
        "Jaccard >= 0.90",
        ca.len().to_string(),
        format!("{} (Jaccard {app_overlap:.3})", ra.len()),
        app_overlap >= 0.90,
    );

    for key in [
        "Cpu",
        "MemoryUsed",
        "MemoryTotal",
        "Download",
        "Upload",
        "DiskFree",
        "DiskTotal",
        "Battery",
        "Gpu",
        "DiskRead",
        "DiskWrite",
    ] {
        add(
            &format!("{key} presence"),
            "both known or both unknown",
            present(c, key).to_string(),
            present(r, key).to_string(),
            present(c, key) == present(r, key),
        );
    }
    add(
        "MemoryTotal",
        "equal",
        show(metric(c, "MemoryTotal")),
        show(metric(r, "MemoryTotal")),
        metric(c, "MemoryTotal") == metric(r, "MemoryTotal"),
    );
    add(
        "DiskTotal (system volume)",
        "equal",
        show(metric(c, "DiskTotal")),
        show(metric(r, "DiskTotal")),
        metric(c, "DiskTotal") == metric(r, "DiskTotal"),
    );
    add(
        "DiskFree (system volume)",
        "within 1 GiB",
        show(metric(c, "DiskFree")),
        show(metric(r, "DiskFree")),
        within(
            metric(c, "DiskFree"),
            metric(r, "DiskFree"),
            1024.0 * 1024.0 * 1024.0,
        ),
    );
    let total = metric(c, "MemoryTotal").unwrap_or(0.0);
    add(
        "MemoryUsed",
        "within 5% of total",
        show(metric(c, "MemoryUsed")),
        show(metric(r, "MemoryUsed")),
        within(
            metric(c, "MemoryUsed"),
            metric(r, "MemoryUsed"),
            0.05 * total,
        ),
    );
    add(
        "Cpu (machine)",
        "within 20 points",
        show(metric(c, "Cpu")),
        show(metric(r, "Cpu")),
        within(metric(c, "Cpu"), metric(r, "Cpu"), 20.0),
    );
    add(
        "Battery",
        "within 2 points",
        show(metric(c, "Battery")),
        show(metric(r, "Battery")),
        within(metric(c, "Battery"), metric(r, "Battery"), 2.0),
    );
    add(
        "Gpu (busiest engine)",
        "within 25 points",
        show(metric(c, "Gpu")),
        show(metric(r, "Gpu")),
        within(metric(c, "Gpu"), metric(r, "Gpu"), 25.0),
    );
    add(
        "PowerState",
        "equal",
        c["PowerState"].to_string(),
        r["PowerState"].to_string(),
        c["PowerState"] == r["PowerState"],
    );
    let cores = |s: &Value| s["CoreCpu"].as_array().map(Vec::len);
    add(
        "CoreCpu count",
        "equal",
        format!("{:?}", cores(c)),
        format!("{:?}", cores(r)),
        cores(c) == cores(r),
    );
    checks
}

/// Compares two `ports` replies' `Data`.
pub fn ports(c: &Value, r: &Value) -> Vec<Check> {
    let rows = |s: &Value| -> HashMap<(String, String, i64), Value> {
        s["Rows"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        Some((
                            (
                                p["Protocol"].as_str()?.to_owned(),
                                p["Address"].as_str()?.to_owned(),
                                p["Port"].as_i64()?,
                            ),
                            p.clone(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let (cr, rr) = (rows(c), rows(r));
    let (ck, rk): (HashSet<_>, HashSet<_>) =
        (cr.keys().cloned().collect(), rr.keys().cloned().collect());
    let overlap = jaccard(&ck, &rk);
    let common: Vec<_> = ck.intersection(&rk).collect();
    let same_pid = common
        .iter()
        .filter(|k| cr[k]["Pid"] == rr[k]["Pid"])
        .count();
    let pid_ratio = if common.is_empty() {
        1.0
    } else {
        same_pid as f64 / common.len() as f64
    };
    let resolved = |m: &HashMap<_, Value>| m.values().filter(|p| !p["Created"].is_null()).count();
    vec![
        Check {
            name: "listeners and bindings (protocol, address, port)".into(),
            tolerance: "Jaccard >= 0.95",
            csharp: ck.len().to_string(),
            rust: format!("{} (Jaccard {overlap:.3})", rk.len()),
            pass: overlap >= 0.95,
        },
        Check {
            name: "owning PID of common rows".into(),
            tolerance: ">= 99% equal",
            csharp: format!("{} common", common.len()),
            rust: format!("{:.1}% equal", pid_ratio * 100.0),
            pass: pid_ratio >= 0.99,
        },
        Check {
            name: "rows with resolved identity".into(),
            tolerance: "within max(3, 10%)",
            csharp: resolved(&cr).to_string(),
            rust: resolved(&rr).to_string(),
            pass: (resolved(&cr) as f64 - resolved(&rr) as f64).abs()
                <= 3f64.max(0.1 * resolved(&cr) as f64),
        },
    ]
}

/// Compares two `status` replies' `Data`.
pub fn status(c: &Value, r: &Value) -> Vec<Check> {
    vec![Check {
        name: "status health".into(),
        tolerance: "both \"ok\"",
        csharp: c["health"].to_string(),
        rust: r["health"].to_string(),
        pass: c["health"] == "ok" && r["health"] == "ok",
    }]
}

/// Summary rows: for each check name, the share of rounds that passed. A check passes overall when it passed in
/// at least `threshold` of the rounds (sampling noise can fail an individual round).
pub fn summarize(rounds: &[Vec<Check>], threshold: f64) -> (Vec<Value>, bool) {
    let mut order: Vec<String> = Vec::new();
    let mut tally: HashMap<String, (usize, usize, &'static str, String, String)> = HashMap::new();
    for round in rounds {
        for check in round {
            let e = tally.entry(check.name.clone()).or_insert_with(|| {
                order.push(check.name.clone());
                (0, 0, check.tolerance, String::new(), String::new())
            });
            e.0 += usize::from(check.pass);
            e.1 += 1;
            e.3 = check.csharp.clone();
            e.4 = check.rust.clone();
        }
    }
    let mut ok = true;
    let rows = order
        .into_iter()
        .map(|name| {
            let (passed, total, tolerance, c, r) = &tally[&name];
            let share = *passed as f64 / *total as f64;
            ok &= share >= threshold;
            json!({ "check": name, "tolerance": tolerance, "passedRounds": passed, "rounds": total, "pass": share >= threshold, "lastCSharp": c, "lastRust": r })
        })
        .collect();
    (rows, ok)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulse_engine::samples;

    #[test]
    fn identical_snapshots_pass_every_check() {
        let s = serde_json::to_value(samples::default_snapshot()).unwrap();
        assert!(
            snapshots(&s, &s).iter().all(|c| c.pass),
            "{:?}",
            snapshots(&s, &s)
                .into_iter()
                .filter(|c| !c.pass)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn differences_beyond_tolerance_fail() {
        let c = serde_json::to_value(samples::default_snapshot()).unwrap();
        let mut r = c.clone();
        r["MemoryTotal"]["Value"] = json!(1.0);
        r["Cpu"]["Value"] = Value::Null;
        let failed: Vec<String> = snapshots(&c, &r)
            .into_iter()
            .filter(|x| !x.pass)
            .map(|x| x.name)
            .collect();
        assert!(
            failed.iter().any(|n| n == "MemoryTotal") && failed.iter().any(|n| n == "Cpu presence")
        );
    }

    #[test]
    fn summary_uses_the_round_threshold() {
        let pass = Check {
            name: "x".into(),
            tolerance: "t",
            csharp: String::new(),
            rust: String::new(),
            pass: true,
        };
        let fail = Check {
            pass: false,
            ..pass.clone()
        };
        let rounds = vec![
            vec![pass.clone()],
            vec![pass.clone()],
            vec![pass.clone()],
            vec![pass],
            vec![fail],
        ];
        assert!(summarize(&rounds, 0.8).1);
        assert!(!summarize(&rounds, 0.9).1);
    }
}
