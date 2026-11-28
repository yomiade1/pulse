# Pulse Windows

A native Windows reconstruction inspired by the supplied Vitals references. Original C#/WPF implementation; no Mac binaries, branding, screenshots, licensing or update services are bundled. Working release: **0.2.1 preview**. Target: Windows 11 x64.

## Run

Double-click **Start-Pulse.cmd** from this source folder, or run **artifacts/Pulse-Windows/Pulse.Desktop.exe**. Inside the portable ZIP, run `Pulse.Desktop.exe` directly. The published folder is self-contained: no SDK or .NET installation is required. `artifacts/Pulse-Windows-x64.zip` is the portable distribution.

Optional per-user installation: run `powershell -File Install-Pulse.ps1`. It copies the published build to `%LOCALAPPDATA%/Programs/PulseWindows`, creates a Start menu shortcut and backs up recognized previous installations. It installs no service or startup task and makes no elevation request. Quit Pulse before updating; if the final swap fails, the previous version is restored from its backup. To uninstall, quit Pulse and run `powershell -File Uninstall-Pulse.ps1` from the installation directory. It removes only a recognized installation, its Start menu shortcut and its sign-in entry. Add `-RemoveData` to also erase `%LOCALAPPDATA%/PulseWindows` (settings/history/audit records) and `-RemoveBackups` to delete installer backups.

Closing the main window leaves the collector in the notification area. Click its icon for a live flyout; right-click for Open/Quit. **Quit** stops collection and releases the pipe, database and counters. Settings offers opt-in **Start Pulse when I sign in** (a per-user `HKCU\...\Run` entry that starts in the notification area) and opt-in notifications for sustained high CPU/memory (two observed minutes, 30-minute cooldown) and low disk space.

A failed UI action (for example exporting over a file that is open elsewhere) is logged to `%LOCALAPPDATA%/PulseWindows/error.log` (rotated at 1 MiB) and shown as one notification-area notice; a fault that repeats is shown once per 10 minutes, with at most one notice every 30 seconds, instead of a dialog per occurrence. It does not close Pulse. Collector, history, discovery and IPC loops retry after failures and report their current health in the status line and in `status`.

Recovery (0.2.1): if `settings.json` cannot be read, Pulse restores `settings.json.bak`, or falls back to defaults when the backup is unusable too, keeps the damaged file as `settings.json.damaged` and tells you. If the history database is damaged it is renamed to `history.db.corrupt-<time>` and a new one is started; other history failures are retried with a back-off of 5 seconds up to 10 minutes. A history written by a newer Pulse is left untouched and recording pauses. Schema upgrades run as explicit, numbered migrations. Quit finishes within a few seconds even if a provider is stuck.

## Implemented

- Responsive overview, category navigation, rounded metric cards, shared sparklines, memory donuts, searchable/sortable app ranking and process inspector; live Overview/CPU tray views.
- System and per-core CPU; process CPU normalized to machine processor count; physical memory versus per-app private commit; process I/O explicitly separated from physical disk throughput.
- System-volume capacity, PDH physical-disk read/write throughput, aggregate interface transfer rates, busiest GPU engine and battery/AC state. Missing providers have explicit unavailable states.
- Process identity uses PID plus native creation time; sampling holds a limited-query process handle. App identity uses executable path, with isolated unknown identities. Inaccessible process fields remain null and coverage is visible.
- IPv4/IPv6 TCP listeners and UDP bindings, owner creation-time checks, loopback/wildcard/interface labels and inventory coverage errors.
- SQLite WAL history, duration-weighted UTC-hour app buckets, minute system queries, bounded retention and session CSV export. No command lines or environments are stored in history.
- Explicit project roots; optional developer-command-line matching using Windows argument parsing and absolute path boundaries. Nested roots select the deepest match; no arbitrary project-directory crawling.
- Opt-in Codex/Claude JSONL **metadata** discovery. It does not claim a session is currently working/waiting, infer quota, read prompts into the UI or implement Gemini logs. Unknown schemas are not synthesized.
- Opt-in local Docker Desktop Engine API container inventory over its named pipe. No network engine scanning or container mutation; guest stats are not conflated with host VM counters.
- Native playback-session enumeration and explicit volume/mute controls; known classic Bluetooth devices; on-demand `powercfg /requests` diagnostics without overrides/elevation.
- On-demand process version, architecture, command line, parent creation ordering, CPU/memory facts and offline on-disk Authenticode verification. Publisher identity is separate from trust, and running-image equivalence is not asserted.
- Local read-only CLI/stdio MCP with bounded versioned IPC, explicit current-user ACL and rejected remote pipe clients. Integrations start disabled; command-line access has a second permission switch.
- Supervised background work: a failing sample, provider or IPC request is reported and retried instead of silently stopping collection or the pipe server.
- Interactive action assessment, graceful window-close request and separately typed-name force confirmation. Rechecks identity, owner, critical/system/service targets and requesting ancestry; records requests/results locally. CLI/MCP cannot terminate processes or bypass review.
- Light/dark/system theme, keyboard focus styling, per-monitor-aware window manifest and cursor-monitor flyout placement. Full accessibility/DPI validation remains pending.

## CLI and MCP

First enable local integrations in Settings. The local pipe exists only while integrations are enabled; with them off, the CLI exits with code 3 ("Cannot query Pulse") and MCP tools return an error result. Use `artifacts/Pulse-Windows/Pulse.Cli.exe help` for commands. JSON is canonical and includes protocol version, data or a tagged error. `status` is a compact summary (metrics, counts, five busiest apps, `stale` flag and collector `health`); `snapshot` returns the full collector record. `top`, `processes` and `ports` accept `--limit` and `--filter` and support CSV (fields are quoted and spreadsheet formula prefixes neutralized); `history` accepts `--hours` (1–720). `--watch` refreshes until Ctrl+C. Responses disclose total and omitted rows. Example:

```powershell
.\artifacts\Pulse-Windows\Pulse.Cli.exe top --limit 10 --csv
.\artifacts\Pulse-Windows\Pulse.Cli.exe processes --filter node
.\artifacts\Pulse-Windows\Pulse.Cli.exe status --watch
.\artifacts\Pulse-Windows\Pulse.Cli.exe process --pid 1234 --created 638000000000000000
.\artifacts\Pulse-Windows\Pulse.Cli.exe can-quit --pid 1234 --created 638000000000000000
```

Creation ticks are serialized as decimal strings so JavaScript/MCP clients preserve the full 64-bit identity. Use the **actual Created value from `processes`**, not the illustrative number above. Add `--arguments` only with separate detailed-access permission enabled. MCP clients launch `Pulse.Cli.exe --mcp`; it accepts protocol `2025-06-18`, `2025-03-26` or `2024-11-05` and exposes read-only tools annotated `readOnlyHint`, including `awake`. Tool schemas are generated from the same operation contracts the desktop host validates, and tool results contain only the data (no IPC envelope) to keep agent context small. The IPC protocol is version 2; update the CLI and desktop together. No credentials, environments or cloud backend are required.

`awake` runs `powercfg /requests`, which Windows only permits for administrators. In a normal (non-elevated) session it returns `requires_elevation` immediately rather than failing slowly.

## Rust engine (phase 2 preview)

`crates/` holds a Rust replacement for `Pulse.Core` and `Pulse.Cli` behind the same pipe protocol (v2): `pulse-host` (headless engine and pipe server) and `pulse` (the CLI and `pulse --mcp`, same commands, options and exit codes; unknown options are rejected and `--name=value` is accepted). It reads and writes the same data root, `settings.json` and history database, so it can take over a 0.2.1 installation's data. The WPF desktop still uses its own C# host; do not run `pulse-host` and the desktop for the same user at the same time (the host refuses to start while the desktop holds its single-instance lock). Design, compatibility, contract additions and the parity and performance checks are described in [docs/RUST-ENGINE.md](docs/RUST-ENGINE.md).

```powershell
cargo build --release -p pulse-host -p pulse-cli
.\target\release\pulse-host.exe          # integrations must be on in settings.json for the pipe to exist
.\target\release\pulse.exe top --limit=5
```

## Build and verify

Pinned SDK: .NET **10.0.403** in `global.json`. A project-local SDK was downloaded to `.dotnet` during implementation; it is an ignored development dependency, not installed system-wide. Source projects use no NuGet package dependencies; SQLite is Windows' inbox `winsqlite3.dll`.

```powershell
powershell -File Build.ps1 -Test
powershell -File Build.ps1 -Publish
```

`-Test` runs two suites. `tests/Pulse.UnitTests` covers pure logic (accounting, thresholds, CSV, argument validation, history aggregation and migrations on a temporary database, settings recovery, the kill-guard rules in [docs/KILL-GUARD.md](docs/KILL-GUARD.md)) and the contract fixtures; it needs no test framework package and also runs on Linux (`dotnet build Pulse.slnx -c Release -p:EnableWindowsTargeting=true -p:RestoreSources=https://api.nuget.org/v3/index.json`, which fetches the Windows targeting pack, then `dotnet tests/Pulse.UnitTests/bin/Release/net10.0-windows/Pulse.UnitTests.dll`). `tests/Pulse.Tests` is the native integration suite. The CLI/MCP contract is fixed by language-neutral fixtures in [tests/contracts](tests/contracts/README.md); CI fails when the code and the fixtures disagree.

The publish step obtains official .NET runtime packs from NuGet when not cached, with NuGet vulnerability auditing enabled. It does not install unrelated software. The version is defined once in `Directory.Build.props`. The app icon is generated by `tools/New-PulseIcon.ps1`. Tests use real Windows counters, temporary SQLite files, disposable loopback listeners and one owned test child for guarded termination. Some restricted execution sandboxes virtualize listeners so both IP Helper and `netstat` omit them; run native integration tests in an ordinary user session. No user app is terminated by tests. UI smoke mode: `Pulse.Desktop.exe --smoke <output-directory>`; use `PULSE_DATA_DIR` to select isolated test storage.

Run `powershell -File tests/Verify-Release.ps1` to check the published build in isolated workspace folders. Native tests and installer scripts were exercised with Windows PowerShell 5.1.

See [VALIDATION.md](VALIDATION.md) and [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md) for executed checks and remaining plan work. This preview is **unsigned**, is not a claim of complete Mac parity and has not passed the full Windows hardware/release matrix.

**Servicing:** the build is self-contained, so .NET runtime security fixes reach users only when Pulse is rebuilt and redistributed. There is no auto-updater yet; republish with the latest .NET 10 servicing SDK for each runtime security release.

Native API references: [Core Audio session enumeration](https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessionmanager2-getsessionenumerator), [audio session instance identity](https://learn.microsoft.com/en-us/windows/desktop/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getsessioninstanceidentifier), [PDH counter-array semantics](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw). Further rationale and REA evidence are in the sibling `vitals-analysis` folder.
