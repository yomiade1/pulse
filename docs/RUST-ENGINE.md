# Rust engine, CLI and MCP (phase 2)

The Rust workspace replaces `Pulse.Core` and `Pulse.Cli` behind the same pipe protocol (v2). The C# solution still builds and ships the WPF desktop, which keeps embedding its own C# host; nothing in the desktop talks to the Rust host. Session 3 embeds `pulse-engine` in a Tauri 2 app.

## Crates

| Crate | Kind | What it holds |
|---|---|---|
| `crates/pulse-engine` | library | Records (`model`), accounting, thresholds, settings and the data root, history (SQLite, schema 3), the kill guard rules (`guard`), text hygiene (`text`, S2), command-line redaction (`redact`, S3), agent log scanning with a cache (`agents`, B17), project matching, adapter classification (`network`, B18), the `Engine` runtime and, under `platform/windows`, every Win32 collector and provider. |
| `crates/pulse-ipc` | library | The operation table (`spec`, the single source for IPC validation, CLI options and MCP schemas), argument validation (`args`), the reply logic (`answer`), the named-pipe server and client (`pipe`), the stdio MCP server (`mcp`) and `host::EngineEndpoints`, which connects an `Engine` to the protocol. |
| `crates/pulse-host` | binary `pulse-host` | Headless host: the engine plus the pipe server. Used by CI and as the Rust engine until session 3. |
| `crates/pulse-cli` | binary `pulse` | The CLI and `pulse --mcp`, with the 0.2.1 commands, output and exit codes. |
| `crates/pulse-conformance` | test tooling | The fixture validator and suite, `pulse-contracts` (live replay) and `pulse-parity` (side-by-side check). Not shipped. |

Pure logic builds and is tested on any OS (`cargo test --workspace`). Win32 code is behind `cfg(windows)`; on other platforms the `platform` module reports every capability as unavailable so the rest compiles and tests.

### Embedding the engine (for session 3)

```rust
let engine = Arc::new(Engine::new(EngineOptions::platform()));
let events = engine.subscribe();              // Event::{Snapshot, Health, Alert, Notice, Settings}
engine.start()?;
engine.configure(new_settings)?;              // saves settings.json (keeping .bak) and applies them
let report = engine.history(24)?;             // same shape as the `history` operation
let verdict = engine.assess(&row);            // kill guard assessment
let result = engine.execute(&row, true, true, Some("name")); // desktop only, after human confirmation
std::thread::spawn({ let e = engine.clone(); move || pulse_ipc::pipe::serve_while_enabled(e) });
engine.shutdown();                            // bounded to 3 s (B13)
```

Other typed calls: `current`, `ports`, `projects`, `agents`, `containers`, `recent` (last 1800 readings), `insights`, `health`, `inspect`, `wake_report`, `audio_sessions`, `set_audio`, `bluetooth_devices`. A host that embeds the engine should also take `platform::acquire_instance_lock()` (the 0.2.1 desktop's `Local\PulseWindows-<SID>` mutex) so two Pulse processes never write the same history.

### Threads

| Thread | Work |
|---|---|
| `pulse-sampling` | Collector, history append (back-off 5 s → 10 min, quarantine, newer-schema pause), thresholds, events. Interval from settings (1–10 s). |
| `pulse-ports` | Port inventory every five sample intervals, off the sampling loop, one identity check per PID (B10). |
| `pulse-discovery` | Projects, agent sessions (cached by path, size and modification time, B17) and Docker every 10 s; each provider isolated. |
| `pulse-ipc` (host only) | Tokio runtime for the pipe: four listeners, 2 s read deadline, 10 s answer budget, answers computed on the blocking pool. |

## Compatibility with 0.2.1

- Data root: `PULSE_DATA_DIR` when it is a fully qualified path, otherwise `%LOCALAPPDATA%\PulseWindows`.
- `settings.json`: the same PascalCase format; missing properties take defaults, unknown ones are ignored. Recovery from `.bak`, then defaults, with the damaged file kept as `.damaged` (B12). One addition: `RedactCommandLines` (default `true`); the 0.2.1 desktop drops it when it rewrites the file, which restores the default.
- `history.db`: schema 3 read and written in place (same tables, migrations 0→3, `quick_check` on open, quarantine to `history.db.corrupt-<UTC stamp>`, readers never create or migrate). App usage is flushed once a minute (B8). Covered by `history::tests::schema_three_written_by_0_2_1_is_read_and_appended_in_place` and `schema_two_migrates_and_keeps_data`.
- Pipe: `\\.\pipe\PulseWindows-<SID>`, DACL `D:P(A;;GA;;;<SID>)`, remote clients rejected, first-instance flag, four listeners, one line each way, 64 KiB / 4 MiB limits; the pipe exists only while integrations are on (S4). The client refuses a pipe not owned by the current user (as .NET `CurrentUserOnly`).
- `action-audit.jsonl` and `error.log`: same files, same rotation at 1 MiB.

## Findings carried and fixed

| Finding | In the Rust engine |
|---|---|
| B3 | `accounting::group` sums known CPU, counts members without a reading, sets `CpuPartial`. History records `cpu_partial`. |
| B8 | App usage held in memory per (hour, app) and written once per flush interval in one transaction. |
| B9 | Explicit migrations, integrity check, quarantine with a one-time notice, exponential back-off, newer schema left untouched and recording paused for an hour. |
| B10 | Port inventory on its own thread; one `OpenProcess`/`GetProcessTimes` per PID per inventory instead of one `Process` object per socket. |
| B12 | Backup, then defaults, damaged file kept, notice reported in health until settings are saved. |
| B13 | `Engine::shutdown` waits at most 3 s and names threads that did not stop; `pulse-host` then exits. |
| B16 | `pulse` rejects unknown options, positional extras and repeated options (exit 2), accepts `--name=value`, and explains the `=` form for values starting with `--`. |
| B17 | Agent logs are re-read only when their size or modification time changes. |
| B18 | Adapters are classified (`physical`/`virtual` by interface type, the hardware flag and well-known virtual names) and only physical ones count toward the totals; every fixed volume is reported in `Volumes` and non-system volumes under 10 GB raise the low-disk alert and insight. |
| B19 | When a file has no embedded signature, the system catalogs are searched (SHA-256, then SHA-1) and the catalog signature is verified; the publisher comes from the catalog signer. |
| B20 | The inspector's parent row has `null` memory, threads and I/O instead of `0`. |
| S2 | Text from other programs is stripped of control and invisible formatting characters and capped; MCP tool descriptions and server instructions say these fields are untrusted. |
| S3 | Command lines returned by `process` are redacted for common secret patterns (secret-named options and assignments, URL credentials, bearer tokens, well-known token formats) unless `RedactCommandLines` is off; each read is logged to `command-line-access.jsonl` (project scans log one entry per pass). |
| S4 | Pipe created and removed with the integrations setting; 2 s read deadline. |
| Kill guard | `guard::evaluate`, `guard::precheck` and `uninspectable` give the 0.2.1 verdicts, reasons and order; the matrix tests are ported (`guard::tests`). `platform::windows::guard` gathers the facts with the same access pattern as .NET (`PROCESS_ALL_ACCESS` for the target, so an unopenable process is blocked as uninspectable). No IPC, CLI or MCP operation can execute an action; `Engine::execute` exists for the desktop only. |

## Deviations from the session brief, with reasons

- **A fifth crate, `pulse-conformance`.** The live replay and parity check are binaries that must not ship in `pulse-host` or `pulse`; keeping them in their own crate keeps the shipped binaries small.
- **Tokio in `pulse-engine`.** Only for Docker (an HTTP request over the `docker_engine` pipe with a 4 s deadline), on a current-thread runtime inside the discovery thread. Sampling and history use plain threads.
- **`pulse-host` reloads `settings.json` when it changes.** A headless host has no Settings window; the file is the only way to change settings, and the live replay toggles integrations this way.
- **`pulse-host` takes the desktop's single-instance mutex.** Running it next to the 0.2.1 desktop for the same user would otherwise write one history from two processes. The parity check is unaffected: its C# side is `Pulse.Tests.exe --serve-stdio`, which does not take the mutex and uses its own data directory.
- **The inspector opens processes with limited access** (0.2.1 used full access through `Process.Handle`), so more processes can be inspected; fields that cannot be read stay `null`. The guard keeps the 0.2.1 access pattern so verdicts match.
- **Version 0.3.0** for the Rust workspace; the C# solution stays 0.2.1. Protocol stays 2.

## Parity check

`pulse-parity` asks both hosts for `snapshot`, `ports` and `status` back to back (alternating which goes first) for 10 rounds, 3 s apart, after both have warmed up. Both replies must validate against the fixtures in every round. Each other check must pass in at least 80% of rounds:

| Check | Tolerance |
|---|---|
| Process count | within max(10, 10%) |
| Process identities (Pid + Created) | Jaccard ≥ 0.90 |
| Name and path of common processes | ≥ 99% equal |
| Memory of common processes | ≥ 90% within 32 MiB or 25% |
| Per-process CPU known/unknown | ≥ 95% agree |
| App identities (executable path) | Jaccard ≥ 0.90 |
| Presence of Cpu, MemoryUsed, MemoryTotal, Download, Upload, DiskFree, DiskTotal, Battery, Gpu, DiskRead, DiskWrite | both known or both unknown |
| MemoryTotal, DiskTotal, PowerState, CoreCpu count | equal |
| DiskFree | within 1 GiB |
| MemoryUsed | within 5% of total |
| Machine CPU | within 20 points |
| GPU (busiest engine) | within 25 points |
| Battery | within 2 points |
| Ports (protocol, address, port) | Jaccard ≥ 0.95; owning PID equal for ≥ 99% of common rows; resolved identities within max(3, 10%) |
| Status health | both `ok` |

Download and upload values are compared for presence only, because the Rust host intentionally excludes virtual adapters (B18).

## Performance budget

`tests/perf/Measure-RustHost.ps1` starts `pulse-host` with integrations off and 2 s sampling, waits 15 s, then measures 60 s: machine-normalised CPU (process CPU time ÷ wall time ÷ logical processors) and private memory (end and peak). Targets: under 0.5% CPU and 40 MB. The CI job reports the numbers in the run summary and warns when a target is missed; it does not fail the build, because shared runners are noisy (`-Enforce` makes it fail).

## Building and testing

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --target x86_64-pc-windows-msvc -p pulse-host -p pulse-cli
cargo build --release --target aarch64-pc-windows-msvc -p pulse-host -p pulse-cli
target\x86_64-pc-windows-msvc\release\pulse-contracts.exe --host target\x86_64-pc-windows-msvc\release\pulse-host.exe --cli target\x86_64-pc-windows-msvc\release\pulse.exe
cargo deny check
```

The toolchain is pinned in `rust-toolchain.toml`. Run `pulse-contracts` and `pulse-parity` from the repository root so they find `tests/contracts`.
