//! `pulse`: query a running Pulse host over the local pipe, or serve MCP over stdio (`--mcp`).
//! Exit codes: 0 success, 2 bad arguments or a host error reply, 3 the host could not be reached.

mod completion;
mod human;
mod options;

use pulse_engine::csv;
use serde_json::Value;
use std::io::{IsTerminal, Write};

fn help() -> String {
    format!(
        "Pulse Windows {} (IPC v{})

Commands:
  status                       Compact live summary with staleness and health
  snapshot                     Full collector record (large)
  top        [--limit N] [--filter TEXT]   App CPU ranking (default 25 rows)
  processes  [--limit N] [--filter TEXT]   Process instances (default 200 rows)
  ports      [--limit N] [--filter TEXT]   TCP listeners and UDP bindings
  history    [--hours N]       Stored history, 1-720 hours (default 24)
  projects | agents | containers | battery | insights | awake | version
  process  --pid PID --created UTC_TICKS [--arguments]
  can-quit --pid PID --created UTC_TICKS

  completion powershell        Print a PowerShell completion script

Output: a readable table on a terminal; the JSON reply when piped or redirected, or with --json.
Options: --watch (refresh every 2 s), --csv (top/processes/ports), --json, --mcp (stdio MCP server)
Values can be given as --name VALUE or --name=VALUE (use the second form for values starting with --).
Start Pulse and turn on Command line and MCP access in Settings first.
--arguments also needs Include process command lines.",
        pulse_engine::VERSION,
        pulse_engine::PROTOCOL
    )
}

fn csv_value(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(if *b { "True" } else { "False" }.into()),
        other => Some(other.to_string()),
    }
}

fn print_csv(reply: &Value) -> Result<(), String> {
    let mut data = &reply["Data"];
    if let Some(rows) = data.get("rows").or_else(|| data.get("Rows")) {
        data = rows;
    }
    let rows = data
        .as_array()
        .ok_or("CSV requires an operation returning rows")?;
    let mut out = std::io::stdout().lock();
    if let Some(first) = rows.first().and_then(Value::as_object) {
        let _ = writeln!(out, "{}", csv::row(first.keys().map(|k| Some(k.as_str()))));
        for row in rows.iter().filter_map(Value::as_object) {
            let values: Vec<Option<String>> = row.values().map(csv_value).collect();
            let _ = writeln!(out, "{}", csv::row(values.iter().map(|v| v.as_deref())));
        }
    }
    Ok(())
}

fn run(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--mcp") {
        let stdin = std::io::stdin();
        let mut input = stdin.lock();
        let mut output = std::io::stdout().lock();
        return match pulse_ipc::mcp::run(&mut input, &mut output, &|op, arguments| {
            pulse_ipc::pipe::query(op, arguments)
        }) {
            Ok(()) => 0,
            Err(e) => {
                eprintln!("{e}");
                1
            }
        };
    }
    let Some(command) = args.first() else {
        println!("{}", help());
        return 0;
    };
    if matches!(command.as_str(), "help" | "--help" | "-h") {
        println!("{}", help());
        return 0;
    }
    if command == "completion" {
        return match args.get(1).map(String::as_str) {
            Some("powershell") if args.len() == 2 => {
                print!("{}", completion::powershell());
                0
            }
            _ => {
                eprintln!("Usage: pulse completion powershell");
                2
            }
        };
    }
    if matches!(command.as_str(), "version" | "--version")
        && args[1..].iter().all(|a| a == "--json")
    {
        // Answered locally so it works without a running host.
        println!(
            "Pulse Windows {}; IPC v{}",
            pulse_engine::VERSION,
            pulse_engine::PROTOCOL
        );
        return 0;
    }
    let Some(spec) = pulse_ipc::spec::find(command) else {
        eprintln!("Unknown command '{command}'. Run 'pulse help'.");
        return 2;
    };
    let invocation = match options::parse(spec, &args[1..]) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let arguments =
        (!invocation.arguments.is_empty()).then(|| Value::Object(invocation.arguments.clone()));
    // Tables only for a person at a terminal; scripts (pipes, redirects, --json) keep the exact reply line.
    let human = !invocation.json && !invocation.csv && std::io::stdout().is_terminal();
    let width = std::env::var("COLUMNS")
        .ok()
        .and_then(|c| c.parse::<usize>().ok())
        .unwrap_or(120);
    loop {
        let line = match pulse_ipc::pipe::query(spec.name, arguments.as_ref()) {
            Ok(l) => l,
            Err(e) => {
                eprintln!(
                    "Cannot query Pulse: {e}. Start Pulse and turn on Command line and MCP access in Settings."
                );
                return 3;
            }
        };
        let reply: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                eprintln!(
                    "Cannot query Pulse: invalid reply ({e}). Start Pulse and turn on Command line and MCP access in Settings."
                );
                return 3;
            }
        };
        if !reply["Error"].is_null() {
            if human {
                eprintln!(
                    "Pulse could not answer: {} ({})",
                    reply["Error"]["Message"]
                        .as_str()
                        .unwrap_or("unknown error"),
                    reply["Error"]["Code"].as_str().unwrap_or("error")
                );
            } else {
                println!("{line}");
            }
            return 2;
        }
        if human {
            if invocation.watch {
                // Clear the screen between refreshes (virtual-terminal sequences, supported by Windows consoles).
                print!("\x1b[2J\x1b[H");
            }
            print!("{}", human::render(spec.name, &reply["Data"], width));
            let _ = std::io::stdout().flush();
        } else if invocation.csv {
            if let Err(e) = print_csv(&reply) {
                eprintln!("{e}");
                return 2;
            }
        } else {
            println!("{line}");
        }
        if !invocation.watch {
            return 0;
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}
