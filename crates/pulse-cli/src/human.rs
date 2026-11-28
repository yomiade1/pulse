//! Human-readable output for a terminal: aligned tables for row operations and a label/value list for records.
//! Used only when standard output is a terminal and `--json`/`--csv` were not given; piped output and `--json`
//! stay the exact reply line, so scripts see the same bytes as before.

use serde_json::Value;

fn bytes(v: &Value) -> String {
    let Some(b) = v.as_f64() else {
        return "—".into();
    };
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut x = b;
    let mut i = 0;
    while x >= 1024.0 && i < units.len() - 1 {
        x /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{x:.0} B")
    } else if x >= 100.0 {
        format!("{x:.0} {}", units[i])
    } else {
        format!("{x:.1} {}", units[i])
    }
}

fn pct(v: &Value) -> String {
    v.as_f64().map_or("—".into(), |x| format!("{x:.1}%"))
}

fn text(v: &Value) -> String {
    match v {
        Value::Null => "—".into(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.into(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!("{} items", a.len()),
        Value::Object(o) => {
            // A metric: its value and unit.
            if let Some(val) = o.get("Value") {
                let unit = o.get("Unit").and_then(Value::as_str).unwrap_or("");
                return match unit {
                    "percent" | "%" => pct(val),
                    "bytes" => bytes(val),
                    "bytes/s" | "bytes per second" => {
                        let b = bytes(val);
                        if b == "—" { b } else { format!("{b}/s") }
                    }
                    _ if val.is_null() => "—".into(),
                    _ => format!("{} {unit}", text(val)).trim().to_owned(),
                };
            }
            if let Some(s) = o.get("State").and_then(Value::as_str) {
                return s.to_owned();
            }
            format!("{} fields", o.len())
        }
    }
}

/// One column: header, how to read a cell, right-aligned.
struct Col {
    head: &'static str,
    cell: fn(&Value) -> String,
    right: bool,
}

fn table(rows: &[Value], cols: &[Col], width: usize) -> String {
    let cells: Vec<Vec<String>> = rows
        .iter()
        .map(|r| cols.iter().map(|c| (c.cell)(r)).collect())
        .collect();
    let mut w: Vec<usize> = cols.iter().map(|c| c.head.chars().count()).collect();
    for row in &cells {
        for (i, c) in row.iter().enumerate() {
            w[i] = w[i].max(c.chars().count());
        }
    }
    // Shrink the widest left-aligned column until the table fits the terminal.
    let total = |w: &[usize]| w.iter().sum::<usize>() + 2 * (w.len().saturating_sub(1));
    while total(&w) > width {
        let Some((i, _)) = w
            .iter()
            .enumerate()
            .filter(|(i, n)| !cols[*i].right && **n > 8)
            .max_by_key(|(_, n)| **n)
        else {
            break;
        };
        w[i] -= 1;
    }
    let fit = |s: &str, n: usize| -> String {
        if s.chars().count() <= n {
            s.to_owned()
        } else {
            let mut t: String = s.chars().take(n.saturating_sub(1)).collect();
            t.push('…');
            t
        }
    };
    let line = |values: Vec<String>| -> String {
        let parts: Vec<String> = values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let v = fit(v, w[i]);
                if cols[i].right {
                    format!("{v:>width$}", width = w[i])
                } else {
                    format!("{v:<width$}", width = w[i])
                }
            })
            .collect();
        parts.join("  ").trim_end().to_owned()
    };
    let mut out = line(cols.iter().map(|c| c.head.to_owned()).collect());
    out.push('\n');
    out.push_str(&line(w.iter().map(|n| "─".repeat(*n)).collect()));
    out.push('\n');
    for row in cells {
        out.push_str(&line(row));
        out.push('\n');
    }
    out
}

fn list(data: &Value) -> String {
    let Some(o) = data.as_object() else {
        return format!("{}\n", text(data));
    };
    let width = o.keys().map(|k| k.chars().count()).max().unwrap_or(0);
    let mut out = String::new();
    for (k, v) in o {
        let value = match v {
            Value::Array(a) if a.iter().all(|x| x.is_string()) && !a.is_empty() => a
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("; "),
            Value::Array(a) if a.is_empty() => "none".into(),
            other => text(other),
        };
        out.push_str(&format!("{k:<width$}  {value}\n"));
    }
    out
}

macro_rules! col {
    ($head:expr, $f:expr) => {
        Col {
            head: $head,
            cell: $f,
            right: false,
        }
    };
    ($head:expr, $f:expr, right) => {
        Col {
            head: $head,
            cell: $f,
            right: true,
        }
    };
}

fn footer(data: &Value, shown: usize) -> String {
    match (
        data.get("total").and_then(Value::as_i64),
        data.get("omitted").and_then(Value::as_i64),
    ) {
        (Some(t), Some(o)) if o > 0 => format!("{shown} of {t} shown; use --limit to see more.\n"),
        _ => String::new(),
    }
}

/// Renders a successful reply's `Data` for `operation`.
pub fn render(operation: &str, data: &Value, width: usize) -> String {
    let width = width.clamp(40, 400);
    let rows = |key: &str| data.get(key).and_then(Value::as_array).cloned();
    let out = match operation {
        "top" => rows("rows").map(|r| {
            table(
                &r,
                &[
                    col!("App", |r| text(&r["Name"])),
                    col!(
                        "CPU",
                        |r| if r["CpuPartial"] == true {
                            format!("≥ {}", pct(&r["Cpu"]))
                        } else {
                            pct(&r["Cpu"])
                        },
                        right
                    ),
                    col!("Memory", |r| bytes(&r["PrivateBytes"]), right),
                    col!("Processes", |r| text(&r["Processes"]), right),
                ],
                width,
            ) + &footer(data, r.len())
        }),
        "processes" => rows("rows").map(|r| {
            table(
                &r,
                &[
                    col!("PID", |r| text(&r["Pid"]), right),
                    col!("Process", |r| text(&r["Name"])),
                    col!("CPU", |r| pct(&r["Cpu"]), right),
                    col!("Memory", |r| bytes(&r["PrivateBytes"]), right),
                    col!("Threads", |r| text(&r["Threads"]), right),
                    col!("Path", |r| text(&r["Path"])),
                ],
                width,
            ) + &footer(data, r.len())
        }),
        "ports" => rows("Rows").map(|r| {
            table(
                &r,
                &[
                    col!("Port", |r| text(&r["Port"]), right),
                    col!("Protocol", |r| text(&r["Protocol"])),
                    col!("Address", |r| text(&r["Address"])),
                    col!("Reach", |r| match r["Binding"].as_str() {
                        Some("loopback") => "this PC".into(),
                        Some("wildcard") => "all interfaces".into(),
                        Some("interface") => "network address".into(),
                        _ => text(&r["Binding"]),
                    }),
                    col!("Firewall", |r| r.get("Firewall").map_or("—".into(), text)),
                    col!("PID", |r| text(&r["Pid"]), right),
                    col!("Process", |r| text(&r["Process"])),
                ],
                width,
            ) + &footer(data, r.len())
        }),
        "projects" => rows("Projects").map(|r| {
            table(
                &r,
                &[
                    col!("Project folder", |r| text(&r["Root"])),
                    col!(
                        "Processes",
                        |r| r["Processes"].as_array().map_or(0, |a| a.len()).to_string(),
                        right
                    ),
                ],
                width,
            ) + &format!("{}\n", text(&data["Coverage"]))
        }),
        "agents" => rows("Sessions").map(|r| {
            table(
                &r,
                &[
                    col!("Agent", |r| text(&r["Provider"])),
                    col!("State", |r| text(&r["State"])),
                    col!("Project", |r| text(&r["Project"])),
                    col!("Last written", |r| text(&r["Modified"])),
                ],
                width,
            )
        }),
        "containers" => rows("Rows").map(|r| {
            table(
                &r,
                &[
                    col!("Name", |r| text(&r["Name"])),
                    col!("State", |r| text(&r["State"])),
                    col!("Compose", |r| r
                        .get("ComposeProject")
                        .map_or("—".into(), text)),
                    col!("CPU", |r| r.get("Cpu").map_or("—".into(), pct), right),
                    col!(
                        "Memory",
                        |r| r.get("Memory").map_or("—".into(), bytes),
                        right
                    ),
                    col!("Image", |r| text(&r["Image"])),
                ],
                width,
            )
        }),
        "history" => rows("apps").map(|r| {
            let points = data["system"].as_array().map_or(0, |a| a.len());
            format!(
                "{} hours in {}-minute buckets: {points} buckets stored.\n\n",
                text(&data["hours"]),
                text(&data["bucketMinutes"])
            ) + &table(
                &r,
                &[
                    col!("App", |r| text(&r["Name"])),
                    col!("Average CPU", |r| pct(&r["AverageCpu"]), right),
                    col!(
                        "Average memory",
                        |r| bytes(&r["AveragePrivateBytes"]),
                        right
                    ),
                ],
                width,
            )
        }),
        "insights" => data.as_array().map(|a| {
            if a.is_empty() {
                "Nothing needs attention.\n".into()
            } else {
                a.iter().map(|i| format!("• {}\n", text(i))).collect()
            }
        }),
        "status" => Some({
            let mut s = list(&serde_json::json!({
                "Updated": data["At"], "Health": data["health"], "CPU": data["Cpu"], "Memory used": data["MemoryUsed"],
                "Memory total": data["MemoryTotal"], "Download": data["Download"], "Upload": data["Upload"],
                "Disk free": data["DiskFree"], "GPU": data["Gpu"], "Battery": data["Battery"], "Power": data["PowerState"],
                "Processes": data["processes"], "Apps": data["apps"],
            }));
            if let Some(top) = data["topApps"].as_array().filter(|t| !t.is_empty()) {
                s.push('\n');
                s.push_str(&table(
                    top,
                    &[
                        col!("Busiest apps", |r| text(&r["Name"])),
                        col!("CPU", |r| pct(&r["Cpu"]), right),
                        col!("Memory", |r| bytes(&r["PrivateBytes"]), right),
                    ],
                    width,
                ));
            }
            s
        }),
        _ => None,
    };
    out.unwrap_or_else(|| list(data))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const GB: f64 = 1024.0 * 1024.0 * 1024.0;

    fn gb(v: f64) -> Value {
        json!(v * GB)
    }

    #[test]
    fn top_is_an_aligned_table_with_units() {
        let data = json!({"rows": [
            {"Name": "chrome.exe", "Cpu": 12.345, "PrivateBytes": 1_610_612_736u64, "Processes": 12, "CpuPartial": true},
            {"Name": "node.exe", "Cpu": null, "PrivateBytes": 524_288_000u64, "Processes": 3, "CpuPartial": false}
        ], "total": 40, "omitted": 38});
        let t = render("top", &data, 80);
        let lines: Vec<&str> = t.lines().collect();
        assert_eq!(lines[0], "App             CPU  Memory  Processes");
        assert!(lines[1].starts_with("──────────"));
        assert_eq!(lines[2], "chrome.exe  ≥ 12.3%  1.5 GB         12");
        assert_eq!(lines[3], "node.exe          —  500 MB          3");
        assert_eq!(lines[4], "2 of 40 shown; use --limit to see more.");
    }

    #[test]
    fn long_text_is_shortened_to_the_terminal_width() {
        let data = json!({"rows": [{"Pid": 4, "Name": "x", "Cpu": 1.0, "PrivateBytes": 1, "Threads": 2, "Path": "C:\\a\\very\\long\\path\\to\\some\\program\\that\\does\\not\\fit\\in\\the\\terminal\\at\\all.exe"}], "total": 1, "omitted": 0});
        let t = render("processes", &data, 60);
        assert!(t.lines().all(|l| l.chars().count() <= 60), "{t}");
        assert!(t.contains('…'));
    }

    #[test]
    fn ports_show_reach_and_firewall_and_records_are_label_lists() {
        let ports = json!({"Rows": [{"Port": 3000, "Protocol": "TCP listen", "Address": "0.0.0.0", "Binding": "wildcard", "Pid": 9, "Process": "node.exe", "Firewall": {"State": "allowed", "Rule": "Node"}}]});
        let t = render("ports", &ports, 120);
        assert!(t.contains("all interfaces") && t.contains("allowed") && t.contains("node.exe"));
        let rec = render(
            "battery",
            &json!({"Battery": {"Value": 81.0, "Unit": "percent"}, "PowerState": "On battery"}),
            80,
        );
        assert_eq!(rec, "Battery     81.0%\nPowerState  On battery\n");
        assert_eq!(
            render("insights", &json!([]), 80),
            "Nothing needs attention.\n"
        );
        assert_eq!(
            render("projects", &json!({"status": "warming up"}), 80),
            "status  warming up\n"
        );
    }

    #[test]
    fn status_summarises_metrics() {
        let data = json!({"At": "2026-11-28T09:00:00Z", "health": "ok", "Cpu": {"Value": 7.5, "Unit": "percent"},
            "MemoryUsed": {"Value": 8.0 * GB, "Unit": "bytes"}, "MemoryTotal": {"Value": gb(32.0), "Unit": "bytes"},
            "Download": {"Value": 2048.0, "Unit": "bytes/s"}, "Upload": {"Value": null, "Unit": "bytes/s"}, "DiskFree": {"Value": null, "Unit": "bytes"},
            "Gpu": null, "Battery": {"Value": null, "Unit": "percent"}, "PowerState": "Plugged in", "processes": 150, "apps": 40, "topApps": []});
        let t = render("status", &data, 80);
        assert!(t.contains("CPU           7.5%"), "{t}");
        assert!(
            t.contains("Memory total  32.0 GB")
                && t.contains("Download      2.0 KB/s")
                && t.contains("Upload        —")
        );
    }
}
