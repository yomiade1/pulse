//! Side-by-side parity check (Windows): runs the 0.2.1 C# host (through `Pulse.Tests.exe --serve-stdio`,
//! which answers protocol lines on stdin/stdout from an in-process `MonitorHost`) and the Rust `pulse-host`
//! (over its pipe) on the same machine, asks both for `snapshot`, `ports` and `status` at about the same
//! moment for several rounds, and compares them within the tolerances in `pulse_conformance::parity`.
//!
//! Usage: pulse-parity --host <pulse-host.exe> --csharp <Pulse.Tests.exe> [--rounds N] [--out DIR]

#[cfg(not(windows))]
fn main() {
    eprintln!("pulse-parity runs both hosts side by side; run it on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    match run::main() {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("FAIL: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
mod run {
    use pulse_conformance::{Suite, parity};
    use pulse_ipc::answer::request_line;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::path::PathBuf;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
    use std::time::{Duration, Instant};

    type R<T> = Result<T, String>;

    fn arg(name: &str) -> Option<String> {
        let args: Vec<String> = std::env::args().collect();
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    }

    struct CSharp {
        child: Child,
        input: ChildStdin,
        output: BufReader<ChildStdout>,
    }

    impl CSharp {
        fn ask(&mut self, line: &str) -> R<String> {
            writeln!(self.input, "{line}").map_err(|e| e.to_string())?;
            self.input.flush().map_err(|e| e.to_string())?;
            let mut reply = String::new();
            self.output
                .read_line(&mut reply)
                .map_err(|e| e.to_string())?;
            if reply.is_empty() {
                return Err("C# host closed its output".into());
            }
            Ok(reply.trim_end().to_owned())
        }
    }

    struct Guard(Vec<Child>);
    impl Drop for Guard {
        fn drop(&mut self) {
            for c in &mut self.0 {
                let _ = c.kill();
            }
        }
    }

    fn data_dir(tag: &str, integrations: bool) -> R<PathBuf> {
        let dir = std::env::temp_dir().join(format!("pulse-parity-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(
            dir.join("settings.json"),
            json!({ "Integrations": integrations, "IntervalSeconds": 2 }).to_string(),
        )
        .map_err(|e| e.to_string())?;
        Ok(dir)
    }

    fn parse(line: &str) -> R<Value> {
        serde_json::from_str(line).map_err(|e| format!("{e}: {line}"))
    }

    fn ready(v: &Value) -> bool {
        v["Error"].is_null() && !v["Data"]["Cpu"]["Value"].is_null()
    }

    pub fn main() -> R<bool> {
        let suite = Suite::open();
        let host = arg("--host").ok_or("missing --host <pulse-host.exe>")?;
        let csharp = arg("--csharp").ok_or("missing --csharp <Pulse.Tests.exe>")?;
        let rounds: usize = arg("--rounds").and_then(|r| r.parse().ok()).unwrap_or(10);
        let out = PathBuf::from(arg("--out").unwrap_or_else(|| ".".into()));
        std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;

        let mut cs_child = Command::new(&csharp)
            .arg("--serve-stdio")
            .env("PULSE_DATA_DIR", data_dir("csharp", false)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("start C# host: {e}"))?;
        let input = cs_child.stdin.take().ok_or("C# stdin")?;
        let output = BufReader::new(cs_child.stdout.take().ok_or("C# stdout")?);
        let rust_child = Command::new(&host)
            .arg("--stdin-lifetime")
            .env("PULSE_DATA_DIR", data_dir("rust", true)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("start Rust host: {e}"))?;
        let mut cs = CSharp {
            child: cs_child,
            input,
            output,
        };
        let mut guard = Guard(vec![rust_child]);

        let rust = |op: &str, args: Option<&Value>| pulse_ipc::pipe::query(op, args);
        let ports_args = json!({ "limit": 4096 });
        let start = Instant::now();
        loop {
            let c = cs
                .ask(&request_line("status", None))
                .and_then(|l| parse(&l));
            let r = rust("status", None).and_then(|l| parse(&l));
            let cp = cs
                .ask(&request_line("ports", Some(&ports_args)))
                .unwrap_or_default();
            let rp = rust("ports", Some(&ports_args)).unwrap_or_default();
            if c.as_ref().is_ok_and(ready)
                && r.as_ref().is_ok_and(ready)
                && cp.contains("\"Rows\"")
                && rp.contains("\"Rows\"")
            {
                break;
            }
            if start.elapsed() > Duration::from_secs(90) {
                return Err(format!("hosts did not warm up: C# {c:?}, Rust {r:?}"));
            }
            std::thread::sleep(Duration::from_millis(500));
        }

        let mut all = Vec::new();
        let mut contract_errors = Vec::new();
        for round in 0..rounds {
            let mut replies: Vec<(&str, Value, Value)> = Vec::new();
            for (op, args) in [
                ("snapshot", None),
                ("ports", Some(&ports_args)),
                ("status", None),
            ] {
                let line = request_line(op, args);
                // Alternate who is asked first so neither host is systematically later.
                let (c, r) = if round % 2 == 0 {
                    let c = cs.ask(&line)?;
                    (c, rust(op, args)?)
                } else {
                    let r = rust(op, args)?;
                    (cs.ask(&line)?, r)
                };
                let (c, r) = (parse(&c)?, parse(&r)?);
                for (who, v) in [("C#", &c), ("Rust", &r)] {
                    let errors = suite.check_reply(v);
                    if !errors.is_empty() {
                        contract_errors
                            .push(format!("round {round} {who} {op}: {}", errors.join("; ")));
                    }
                }
                replies.push((op, c, r));
            }
            let mut checks = Vec::new();
            for (op, c, r) in &replies {
                checks.extend(match *op {
                    "snapshot" => parity::snapshots(&c["Data"], &r["Data"]),
                    "ports" => parity::ports(&c["Data"], &r["Data"]),
                    _ => parity::status(&c["Data"], &r["Data"]),
                });
            }
            checks.push(parity::Check {
                name: "replies valid against the contract fixtures".into(),
                tolerance: "both hosts, every round",
                csharp: String::new(),
                rust: String::new(),
                pass: contract_errors.is_empty(),
            });
            all.push(checks);
            std::thread::sleep(Duration::from_secs(3));
        }
        drop(cs.input);
        let _ = cs.child.wait();
        if let Some(mut c) = guard.0.pop() {
            drop(c.stdin.take());
            let _ = c.wait();
        }

        let threshold = 0.8;
        let (rows, ok) = parity::summarize(&all, threshold);
        let report = json!({ "rounds": rounds, "threshold": threshold, "pass": ok, "checks": rows, "contractErrors": contract_errors });
        std::fs::write(
            out.join("parity-report.json"),
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        let mut md = format!(
            "## Parity: C# 0.2.1 host vs Rust host\n\n{rounds} rounds; a check passes when it passed in at least {:.0}% of rounds. Overall: **{}**\n\n| Check | Tolerance | Rounds passed | Last C# | Last Rust |\n|---|---|---|---|---|\n",
            threshold * 100.0,
            if ok { "pass" } else { "FAIL" }
        );
        for r in report["checks"].as_array().into_iter().flatten() {
            md.push_str(&format!(
                "| {} {} | {} | {}/{} | {} | {} |\n",
                if r["pass"] == true { "✅" } else { "❌" },
                r["check"].as_str().unwrap_or(""),
                r["tolerance"].as_str().unwrap_or(""),
                r["passedRounds"],
                r["rounds"],
                r["lastCSharp"].as_str().unwrap_or(""),
                r["lastRust"].as_str().unwrap_or("")
            ));
        }
        for e in &contract_errors {
            md.push_str(&format!("\n- contract: {e}"));
        }
        std::fs::write(out.join("parity-report.md"), &md).map_err(|e| e.to_string())?;
        println!("{md}");
        Ok(ok)
    }
}
