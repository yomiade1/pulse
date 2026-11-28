//! Live contract replay against a running Rust host (Windows): starts `pulse-host` on a temporary data
//! directory and checks, over the real pipe, everything `tests/Pulse.Tests/HostContracts.cs` checks for the
//! C# host: every operation against its fixture, the pipe-reachable error cases, MCP with and without a host,
//! the pipe existing only while integrations are on (S4), the request read deadline (S4), quarantine of a
//! damaged history file (B9) and bounded shutdown (B13). Also checks CLI exit codes and option handling (B16).
//!
//! Usage: pulse-contracts --host <pulse-host.exe> --cli <pulse.exe>

#[cfg(not(windows))]
fn main() {
    eprintln!("pulse-contracts drives a live host over the Windows named pipe; run it on Windows.");
    std::process::exit(2);
}

#[cfg(windows)]
fn main() {
    match live::run() {
        Ok(()) => println!(
            "PASS: live Rust host contracts for every operation, pipe error cases, MCP with and without a host, integration-gated pipe, read deadline, history quarantine, bounded shutdown, CLI exit codes."
        ),
        Err(e) => {
            eprintln!("FAIL: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(windows)]
mod live {
    use pulse_conformance::Suite;
    use pulse_ipc::pipe;
    use serde_json::{Value, json};
    use std::io::{BufRead, BufReader, Write};
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, Stdio};
    use std::time::{Duration, Instant};

    type R<T> = Result<T, String>;

    fn check(ok: bool, message: impl Into<String>) -> R<()> {
        if ok { Ok(()) } else { Err(message.into()) }
    }

    fn until(what: &str, timeout: Duration, mut condition: impl FnMut() -> bool) -> R<()> {
        let start = Instant::now();
        while !condition() {
            if start.elapsed() > timeout {
                return Err(format!("timed out after {:?}: {what}", timeout));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
    }

    fn arg(name: &str) -> R<PathBuf> {
        let args: Vec<String> = std::env::args().collect();
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .map(PathBuf::from)
            .ok_or_else(|| format!("missing {name} <path>"))
    }

    fn write_settings(dir: &Path, integrations: bool) -> R<()> {
        let text = json!({ "Integrations": integrations, "IntervalSeconds": 1 }).to_string();
        std::fs::write(dir.join("settings.json.tmp"), text).map_err(|e| e.to_string())?;
        std::fs::rename(dir.join("settings.json.tmp"), dir.join("settings.json"))
            .map_err(|e| e.to_string())
    }

    fn answers() -> bool {
        pipe::query("version", None).is_ok()
    }

    /// Runs `pulse --mcp`, sends each line and returns the output lines (one request per process for isolation).
    fn mcp(cli: &Path, data: &Path, line: &str) -> R<Option<String>> {
        let mut child = Command::new(cli)
            .arg("--mcp")
            .env("PULSE_DATA_DIR", data)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        child
            .stdin
            .take()
            .ok_or("stdin")?
            .write_all(format!("{line}\n").as_bytes())
            .map_err(|e| e.to_string())?;
        let output = child.wait_with_output().map_err(|e| e.to_string())?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        check(lines.len() <= 1, format!("more than one MCP reply: {text}"))?;
        Ok(lines.first().map(|l| l.to_string()))
    }

    fn mcp_cases(suite: &Suite, cli: &Path, data: &Path, host: &str) -> R<()> {
        for c in suite.mcp_cases(host) {
            let reply = mcp(cli, data, &c.line)?;
            let errors = suite.check_mcp(&c, reply.as_deref());
            check(
                errors.is_empty(),
                format!("MCP case '{}' ({host}): {}", c.name, errors.join("; ")),
            )?;
        }
        Ok(())
    }

    fn cli(cli: &Path, data: &Path, args: &[&str]) -> R<(i32, String, String)> {
        let out = Command::new(cli)
            .args(args)
            .env("PULSE_DATA_DIR", data)
            .output()
            .map_err(|e| e.to_string())?;
        Ok((
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        ))
    }

    struct Host {
        child: Child,
    }

    impl Drop for Host {
        fn drop(&mut self) {
            let _ = self.child.kill();
        }
    }

    pub fn run() -> R<()> {
        let suite = Suite::open();
        let host_exe = arg("--host")?;
        let cli_exe = arg("--cli")?;
        let data = std::env::temp_dir().join(format!(
            "pulse-host-{}-{}",
            std::process::id(),
            Instant::now().elapsed().as_nanos()
        ));
        std::fs::create_dir_all(&data).map_err(|e| e.to_string())?;
        write_settings(&data, false)?;
        std::fs::write(
            data.join("history.db"),
            "not a database: damaged history fixture.........................................",
        )
        .map_err(|e| e.to_string())?;

        // CLI behaviour that needs no host.
        let (code, out, _) = cli(&cli_exe, &data, &["version"])?;
        check(
            code == 0 && out.starts_with("Pulse Windows "),
            format!("local version: {code} {out}"),
        )?;
        let (code, _, err) = cli(&cli_exe, &data, &["top", "--limt", "5"])?;
        check(
            code == 2 && err.contains("Unknown option '--limt'"),
            format!("unknown option rejected (B16): {code} {err}"),
        )?;
        let (code, _, err) = cli(&cli_exe, &data, &["status"])?;
        check(
            code == 3 && err.starts_with("Cannot query Pulse"),
            format!("absent host exit code: {code} {err}"),
        )?;

        let mut child = Command::new(&host_exe)
            .arg("--stdin-lifetime")
            .env("PULSE_DATA_DIR", &data)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("start host: {e}"))?;
        let stderr = child.stderr.take();
        std::thread::spawn(move || {
            if let Some(s) = stderr {
                for line in BufReader::new(s).lines().map_while(Result::ok) {
                    eprintln!("[pulse-host] {line}");
                }
            }
        });
        let mut host = Host { child };
        let result = replay(&suite, &cli_exe, &data, &mut host);
        if result.is_err() {
            let log = std::fs::read_to_string(data.join("error.log"))
                .unwrap_or_else(|_| "(no error.log)".into());
            eprintln!("--- host error.log ---\n{log}--- end ---");
        }
        result
    }

    fn replay(suite: &Suite, cli_exe: &Path, data: &Path, host: &mut Host) -> R<()> {
        let (cli_exe, data) = (cli_exe.to_path_buf(), data.to_path_buf());

        // B9: the damaged file is moved aside and a working history is started.
        until(
            "damaged history quarantined",
            Duration::from_secs(20),
            || {
                std::fs::read_dir(&data)
                    .map(|d| {
                        d.flatten().any(|f| {
                            f.file_name()
                                .to_string_lossy()
                                .starts_with("history.db.corrupt-")
                        })
                    })
                    .unwrap_or(false)
            },
        )?;
        until(
            "quarantine notice in error.log",
            Duration::from_secs(5),
            || std::fs::read_to_string(data.join("error.log")).is_ok_and(|t| t.contains("damaged")),
        )?;

        // S4: no pipe while integrations are off.
        let clock = Instant::now();
        check(!answers(), "pipe answered while integrations were off")?;
        check(
            clock.elapsed() < Duration::from_secs(4),
            "connect failure is prompt",
        )?;
        mcp_cases(suite, &cli_exe, &data, "absent")?;

        write_settings(&data, true)?;
        until(
            "pipe created after enabling integrations",
            Duration::from_secs(8),
            answers,
        )?;
        let status: Value =
            serde_json::from_str(&pipe::query("status", None)?).map_err(|e| e.to_string())?;
        check(
            !status["Data"]["health"]
                .as_str()
                .unwrap_or("")
                .contains("istory"),
            format!(
                "history recovered after quarantine: {}",
                status["Data"]["health"]
            ),
        )?;

        // Every operation over the pipe validates against its fixture.
        let me = std::process::id() as i64;
        let mut row = None;
        until(
            "own process in the snapshot",
            Duration::from_secs(10),
            || {
                let reply: Value = pipe::query("processes", Some(&json!({ "limit": 2048 })))
                    .ok()
                    .and_then(|r| serde_json::from_str(&r).ok())
                    .unwrap_or(Value::Null);
                row = reply["Data"]["rows"]
                    .as_array()
                    .and_then(|rows| rows.iter().find(|r| r["Pid"] == me).cloned());
                row.is_some()
            },
        )?;
        let row = row.ok_or("own process")?;
        let created = row["Created"]
            .as_str()
            .ok_or("Created is a string")?
            .to_owned();
        until("port inventory", Duration::from_secs(15), || {
            pipe::query("ports", None).is_ok_and(|r| !r.contains("warming up"))
        })?;
        for op in pulse_ipc::spec::operations() {
            let args = match op.name {
                "process" | "can-quit" => Some(json!({ "pid": me, "created": created })),
                "history" => Some(json!({ "hours": 1 })),
                _ => None,
            };
            let reply = pipe::query(op.name, args.as_ref())?;
            let value: Value = serde_json::from_str(&reply).map_err(|e| e.to_string())?;
            let errors = suite.check_reply(&value);
            check(
                errors.is_empty(),
                format!("contract {}: {}", op.name, errors.join("; ")),
            )?;
            check(
                value["Error"].is_null() || op.name == "awake",
                format!("{} failed: {}", op.name, &reply[..reply.len().min(400)]),
            )?;
        }
        let assessment: Value = serde_json::from_str(&pipe::query(
            "can-quit",
            Some(&json!({ "pid": me, "created": created })),
        )?)
        .map_err(|e| e.to_string())?;
        // This process started the host, so it is in the monitor's requesting ancestry and must be protected.
        let reasons = assessment["Data"]["Reasons"].to_string();
        check(
            assessment["Data"]["Verdict"] == "blocked"
                && reasons.contains("requesting process ancestry is protected"),
            format!("guard protects the requesting ancestry: {assessment}"),
        )?;

        for c in suite
            .ipc_cases(me as i32, created.parse().unwrap_or(0))
            .into_iter()
            .filter(|c| c.integrations && c.snapshot && !c.detailed_access && !c.in_process_only)
        {
            let reply = pipe::query_raw(&c.request)?;
            let errors = suite.check_case(&c, &reply);
            check(
                errors.is_empty(),
                format!("pipe case '{}': {}", c.name, errors.join("; ")),
            )?;
        }
        mcp_cases(suite, &cli_exe, &data, "running")?;

        // CLI against the running host.
        let (code, out, _) = cli(&cli_exe, &data, &["top", "--limit=3", "--csv"])?;
        check(
            code == 0
                && out
                    .lines()
                    .next()
                    .is_some_and(|h| h.starts_with("\"Identity\"")),
            format!("CSV output: {code} {out}"),
        )?;
        let (code, out, _) = cli(
            &cli_exe,
            &data,
            &[
                "process",
                "--pid",
                &me.to_string(),
                "--created",
                &created,
                "--arguments",
            ],
        )?;
        check(
            code == 2 && out.contains("disabled"),
            format!("arguments need permission: {code} {out}"),
        )?;

        // S4: an idle client is dropped after the read deadline, not the full answer budget.
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let held = runtime.block_on(async {
            use tokio::io::AsyncReadExt;
            let mut idle = pipe::connect_raw().map_err(|e| e.to_string())?;
            let start = Instant::now();
            let mut buffer = [0u8; 16];
            let read = tokio::time::timeout(Duration::from_secs(8), idle.read(&mut buffer)).await;
            Ok::<_, String>((start.elapsed(), matches!(read, Ok(Ok(0)) | Ok(Err(_)))))
        })?;
        check(
            held.1 && held.0 < pipe::READ_DEADLINE + Duration::from_secs(2),
            format!("idle client held a listener for {:?}", held.0),
        )?;

        write_settings(&data, false)?;
        until(
            "pipe removed after disabling integrations",
            Duration::from_secs(8),
            || !answers(),
        )?;

        // B13: shutdown completes within its bound.
        let clock = Instant::now();
        drop(host.child.stdin.take());
        let mut exited = None;
        until(
            "host exit after stdin closes",
            Duration::from_secs(5),
            || {
                exited = host.child.try_wait().ok().flatten();
                exited.is_some()
            },
        )?;
        check(
            clock.elapsed() < pulse_engine::engine::SHUTDOWN_TIMEOUT + Duration::from_secs(2),
            format!("shutdown took {:?}", clock.elapsed()),
        )?;
        check(
            exited.and_then(|s| s.code()) == Some(0),
            format!("host exit status {exited:?}"),
        )?;
        let _ = std::fs::remove_dir_all(&data);
        Ok(())
    }
}
