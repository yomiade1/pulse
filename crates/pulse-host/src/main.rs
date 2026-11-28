//! `pulse-host`: the engine and the pipe server without a window. Settings are read from the data root
//! (`PULSE_DATA_DIR` or `%LOCALAPPDATA%\PulseWindows`) and reloaded when the file changes.

use pulse_engine::{Engine, EngineOptions};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const HELP: &str = "pulse-host - headless Pulse engine and local pipe server

Usage: pulse-host [--stdin-lifetime]

  --stdin-lifetime   Exit when standard input is closed (for supervisors and tests)
  --version          Print the version
  --help             Show this help

The pipe exists only while integrations are enabled in settings.json. Edits to the file are applied
within about two seconds. Exit codes: 0 stopped, 2 bad arguments, 4 another Pulse host or desktop is
already running for this user, 5 the engine could not start.";

static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
fn install_ctrl_handler() {
    use windows::Win32::System::Console::SetConsoleCtrlHandler;
    use windows::core::BOOL;
    unsafe extern "system" fn handler(_kind: u32) -> BOOL {
        STOP.store(true, Ordering::SeqCst);
        true.into()
    }
    // SAFETY: the handler only stores to an atomic.
    let _ = unsafe { SetConsoleCtrlHandler(Some(handler), true) };
}

#[cfg(not(windows))]
fn install_ctrl_handler() {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut stdin_lifetime = false;
    for a in &args {
        match a.as_str() {
            "--stdin-lifetime" => stdin_lifetime = true,
            "--version" => {
                println!(
                    "pulse-host {}; IPC v{}",
                    pulse_engine::VERSION,
                    pulse_engine::PROTOCOL
                );
                return;
            }
            "--help" | "-h" | "help" => {
                println!("{HELP}");
                return;
            }
            other => {
                eprintln!("Unknown option '{other}'. Run 'pulse-host --help'.");
                std::process::exit(2);
            }
        }
    }
    let Some(_lock) = pulse_engine::platform::acquire_instance_lock() else {
        eprintln!("Another Pulse host or desktop is already running for this user.");
        std::process::exit(4);
    };
    install_ctrl_handler();
    let engine = Arc::new(Engine::new(EngineOptions::platform()));
    if let Some(notice) = engine.startup_notice() {
        eprintln!("{notice}");
    }
    if let Err(e) = engine.start() {
        eprintln!("Engine could not start: {e}");
        std::process::exit(5);
    }
    eprintln!(
        "pulse-host {} running; data in {}",
        pulse_engine::VERSION,
        engine.settings_store().root().display()
    );

    #[cfg(windows)]
    let ipc = {
        let engine = engine.clone();
        std::thread::Builder::new()
            .name("pulse-ipc-supervisor".into())
            .spawn(move || {
                if let Err(e) = pulse_ipc::pipe::serve_while_enabled(engine.clone()) {
                    engine.report_failure("ipc", format!("Local integration server stopped: {e}"));
                }
            })
    };
    #[cfg(windows)]
    let _ = &ipc;

    if stdin_lifetime {
        std::thread::spawn(|| {
            let mut sink = Vec::new();
            let _ = std::io::Read::read_to_end(&mut std::io::stdin(), &mut sink);
            STOP.store(true, Ordering::SeqCst);
        });
    }
    while !STOP.load(Ordering::SeqCst) {
        engine.reload_settings_if_changed();
        std::thread::sleep(Duration::from_millis(250));
    }
    let stuck = engine.shutdown();
    if !stuck.is_empty() {
        eprintln!("Stopped with threads still running: {}", stuck.join(", "));
    }
    std::process::exit(0);
}
