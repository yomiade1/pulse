# Architecture

Pulse is a Rust workspace. The engine collects readings and serves them; the desktop app is a Tauri 2 shell around the engine with a Svelte 5 interface; the CLI talks to the engine over a per-user named pipe.

## Crates

| Crate | Kind | Contents |
|---|---|---|
| `crates/pulse-engine` | library | Records (`model`), app accounting, alert rules (`thresholds`), settings and the data root, history (SQLite), Group Policy (`policy`), the process-action guard (`guard`, `tree`), text hygiene (`text`), command-line redaction (`redact`), projects, agents, containers, adapter classification (`network`), firewall verdicts, the `Engine` runtime, and under `platform/windows` every Win32 collector and provider. |
| `crates/pulse-ipc` | library | The operation table (`spec`: the single source for IPC validation, CLI options and MCP schemas), argument validation, reply logic (`answer`), the named-pipe server and client (`pipe`), the stdio MCP server (`mcp`), and `host::EngineEndpoints`, which connects an `Engine` to the protocol. |
| `crates/pulse-app` | binary `pulse-app` | The desktop app: tray, windows, bridge commands, placement, updates, notifications, diagnostics, sign-in start and the upgrade from 0.2.1. Frontend in `ui/`. |
| `crates/pulse-cli` | binary `pulse` | The CLI and `pulse --mcp`. |
| `crates/pulse-host` | binary `pulse-host` | A headless engine and pipe server, used by the contract replay and the performance check. Not shipped. |
| `crates/pulse-conformance` | test tooling | The contract validator and suite, `pulse-fixtures` (fixture generation and drift check) and `pulse-contracts` (live replay). Not shipped. |

Win32 code is behind `cfg(windows)`. On other platforms the `platform` module reports every capability as unavailable, so the portable logic builds and tests anywhere, and `pulse-app` builds as a stub.

## Desktop app

```
pulse-app.exe (one process)
├─ pulse-engine::Engine     sampling, history, ports and discovery threads
├─ pulse-ipc pipe server    only while CLI and MCP access is on
├─ event forwarder          engine events → series buffer, tray tooltip, page events
├─ tray icon and menu       always present
├─ main window (WebView2)   created on open, destroyed on close
└─ flyout (WebView2)        created on tray click, destroyed when it loses focus
```

- **Engine in-process.** `app::start_engine` takes the per-user instance lock (`Local\PulseWindows-<SID>`), creates the engine, subscribes to its events and starts the pipe server on its own thread. If another Pulse process holds the lock, the engine does not start and the window explains why and offers **Try again**.
- **Single instance.** A second launch hands its arguments to the running copy and exits: no arguments bring the window forward, `--background` does nothing, `--quit` quits, `--view=<id>` opens a view.
- **Bridge.** One typed surface (`ui/src/lib/bridge.ts` ↔ `src/app.rs`). Commands cover queries and actions (`bootstrap`, `history`, `inspect`, `assess`, `end_process`, `configure`, `set_audio` and others) and run on the blocking pool, never on the UI thread. The engine pushes events (`pulse://snapshot`, `health`, `alert`, `notice`, `settings`, `ports`, `projects`, `containers`, `agents`); nothing is serialised while no window exists. Engine records cross the bridge in their contract shape (PascalCase, `null` for unknown); app-only records are camelCase and defined in `src/bridge.rs`.
- **First frame.** `bootstrap` returns everything a new window needs, including the last two minutes of samples kept in Rust while the window is closed, so a reopened window shows charts at once.
- **In-place updates.** Large records are Svelte `$state.raw` values replaced per sample and rendered with keyed blocks, so a sample changes text nodes and chart paths rather than rebuilding the view.
- **Settings.** `configure` validates a partial change, saves it through `Engine::configure` (which keeps `settings.json.bak`) and returns the new settings, or a message per field for inline display. Window placement and the close explanation live in `desktop.json`, so `settings.json` keeps its 0.2.1 format.
- **Ending a process.** `end_process` calls `Engine::execute`, which re-assesses the live instance through the guard. The confirmation component (`ui/src/components/ConfirmEnd.svelte`) has two styles, chosen by `CONFIRM_STYLE` in `src/app.rs`: `typed` (default; force needs the exact process name) and `two-step` (force needs a second explicit press; the engine still receives the name).
- **Command lines.** Read only when the person presses **Show command line**, redacted unless **Hide secrets in command lines** is off, and logged to `command-line-access.jsonl`.

### Windows and tray

| Behaviour | Where |
|---|---|
| Closing the main window destroys it and its WebView; the engine and tray stay. | `window_event`, `run` |
| The first close shows one explanation with **Close to the notification area**, **Quit Pulse** and **Keep the window open**. | `CloseSheet.svelte`, `close_to_tray` |
| Placement is remembered per monitor and clamped to the work area on open; otherwise a default that fits the work area. | `placement.rs` |
| Tray left-click toggles the flyout; the click that closed it by taking focus is ignored. | `flyout.rs` |
| The flyout is created hidden, reports its content height, then is sized, placed by the tray inside the work area of the monitor under the cursor, and shown. | `flyout.rs`, `Flyout.svelte` |
| The native title bar follows the Pulse theme. | `apply_theme` |
| Sign-in start: `HKCU\…\Run` value `PulseWindows` = `"<exe>" --background`. | `startup.rs`, `registry.rs` |

### Frontend

`crates/pulse-app/ui`: Vite, Svelte 5 (runes) and TypeScript, no CSS framework. Svelte compiles to direct DOM updates, which suits a page that changes a few hundred text nodes every second or two, and keeps the bundle small.

- **Tokens** (`src/styles/tokens.css`) define light and dark themes; `forced-colors` (Windows high contrast) is handled at the end of `app.css`. A unit test checks every text/background pair at 4.5:1 or more.
- **Fonts** are bundled (Inter, JetBrains Mono); on Windows the system Segoe UI Variable and Cascadia Mono come first. No request leaves the machine.
- **CSP** (`tauri.conf.json`) allows only `'self'`, `data:` images and the IPC origin. There are no inline styles or scripts; the Playwright suite serves the build with the same header and fails on any violation.
- **Only real data.** Absent hardware is hidden from navigation and explained on its page using the metric's own status. Values the engine does not provide are not shown.

## Engine

### Threads

| Thread | Work |
|---|---|
| `pulse-sampling` | Collector, history append, alert evaluation and events, every 1–10 s (2 s by default). |
| `pulse-ports` | Port inventory every five sample intervals, with one identity check per PID, off the sampling loop. Firewall verdicts refresh about once a minute. |
| `pulse-discovery` | Projects, agent sessions (cached by path, size and modification time) and Docker every 10 s; each provider is isolated. |
| `pulse-ipc` | A Tokio runtime for the pipe: four listeners, 2 s read deadline, 10 s answer budget, answers computed on the blocking pool. Tokio is also used for the Docker request inside the discovery thread. |

`Engine::shutdown` waits at most 3 seconds and names any thread that did not stop.

### Embedding

```rust
let engine = Arc::new(Engine::new(EngineOptions::platform()));
let events = engine.subscribe();                 // Event::{Snapshot, Health, Alert, Notice, Settings}
engine.start()?;
engine.configure(new_settings)?;                 // saves settings.json (keeping .bak) and applies them
let verdict = engine.assess(&row);               // guard assessment
let result = engine.execute(&row, true, true, Some("name")); // desktop only, after human confirmation
std::thread::spawn({ let e = engine.clone(); move || pulse_ipc::pipe::serve_while_enabled(e) });
engine.shutdown();
```

A host that embeds the engine must also take `platform::acquire_instance_lock()`, so two Pulse processes never write the same history.

## Data and compatibility

The data formats are those of Pulse 0.2.1, so an upgrade reads existing data in place.

- **Data root:** `PULSE_DATA_DIR` when it is an absolute path, otherwise `%LOCALAPPDATA%\PulseWindows`.
- **`settings.json`:** PascalCase; missing properties take defaults and unknown ones are ignored. If the file cannot be read, Pulse restores `settings.json.bak`, or falls back to defaults, keeps the damaged file as `settings.json.damaged` and says so.
- **`history.db`:** SQLite, schema 4: raw readings kept for 24 hours, minute and hour roll-ups, and per-app hours. Older schemas are migrated explicitly on open; a damaged file is moved to `history.db.corrupt-<UTC stamp>` and a new one started; a database written by a newer version is left untouched and recording pauses. Write failures back off from 5 seconds to 10 minutes. App usage is written once a minute.
- **Pipe:** `\\.\pipe\PulseWindows-<SID>`, DACL limited to the current user, remote clients rejected, one JSON line each way, 64 KiB request and 4 MiB reply limits. It exists only while integrations are on. The client refuses a pipe not owned by the current user. The protocol is version 2 and is fixed by [tests/contracts](../tests/contracts/README.md).
- **Logs:** `error.log`, `action-audit.jsonl` (every end-process request and result) and `command-line-access.jsonl`, each rotated at 1 MiB.
- **Policy** is read from `Software\Policies\Pulse` and applied on top of settings without being written into them; see [ADMINISTRATION.md](ADMINISTRATION.md).

### Behaviour worth knowing

- App CPU sums the members that have a reading and reports how many had none (`CpuUnavailable`, `CpuPartial`), so a newly started process does not blank its app's reading.
- Network totals count physical adapters only, unless none is up. Adapters are classified by interface type, the hardware flag and well-known virtual names.
- Every fixed volume is reported; a non-system volume under 10 GB raises the low-disk alert.
- Text from other programs (names, paths, titles, command lines, agent metadata) is stripped of control and invisible formatting characters and capped in length before it leaves the engine. MCP tool descriptions say these fields are untrusted.
- File signatures are checked for an embedded Authenticode signature, then in the system catalogs.
- No IPC, CLI or MCP operation can end a process; only the desktop app can, after confirmation (see [KILL-GUARD.md](KILL-GUARD.md)).
