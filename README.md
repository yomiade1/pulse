# Pulse Windows

A Windows system monitor for developers: CPU, memory, GPU, storage, network, ports, projects, containers and coding-agent sessions, with a local CLI and MCP server. Original implementation; no Mac binaries, branding, screenshots, licensing or update services are bundled. Target: Windows 11 x64 (ARM64 builds, not yet run on ARM64 hardware).

The current app is **1.0.0-rc.1**: a Tauri 2 desktop app (`crates/pulse-app`) with the Rust engine running in-process (`crates/pulse-engine`), and the Rust `pulse` CLI. See [docs/APP.md](docs/APP.md) for the app's architecture and [docs/RUST-ENGINE.md](docs/RUST-ENGINE.md) for the engine. The C#/WPF 0.2.1 sources are still in `src/` and still built and tested in CI, but they are no longer released; they will be removed.

## Install

Release builds come as a per-user setup (`Pulse_<version>_x64-setup.exe`, no administrator rights) and a per-machine MSI (silent: `msiexec /i Pulse_<msi-version>_x64_en-US.msi /qn ALLUSERS=1`); both include the `pulse` CLI and a Start menu shortcut. Installing over Pulse 0.2.1 keeps settings and history and removes the old copy on first start. Updates come from GitHub Releases (Settings › Updates; Stable or Beta; nothing installs without a click). Organisations can manage Pulse with Group Policy (`packaging/policy`). CI builds unsigned installers until a signing certificate is configured. Details: [docs/RELEASE.md](docs/RELEASE.md).

## Run from source

Build once (needs Node.js 22, the Rust toolchain from `rust-toolchain.toml`, and the WebView2 runtime, which Windows 11 includes):

```powershell
cd crates\pulse-app\ui; npm ci; npm run build; cd ..\..\..
cargo build --release -p pulse-app -p pulse-cli
```

Then double-click **Start-Pulse.cmd**, or run `target\release\pulse-app.exe`. CI publishes unsigned installers as the `Pulse-Windows-x64` and `Pulse-Windows-arm64` artifacts; `packaging\Build-Installers.ps1` builds them locally.

- **Window and tray.** Closing the window keeps Pulse monitoring in the notification area; the first time, Pulse says so and offers Quit. Left-click the tray icon for a quick view next to the clock (click again or press Escape to close it); right-click for Open and Quit. While the window is closed its web view is destroyed, so only the engine stays in memory.
- **One copy.** Starting Pulse again brings the running window forward. `pulse-app.exe --background` starts in the tray (used by **Start Pulse when I sign in**, which writes the per-user `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `PulseWindows`); `pulse-app.exe --quit` asks the running copy to quit. Pulse will not start its engine while `pulse-host` or the 0.2.1 desktop is running for the same user, and explains this in the window.
- **Data.** Settings, history and logs stay in `%LOCALAPPDATA%\PulseWindows` (or `PULSE_DATA_DIR`), in the same formats as 0.2.1. Window placement per monitor and the close explanation are kept in `desktop.json` there.
- **CLI and MCP.** Turn on **Command line and MCP access** in Settings; the local pipe exists only while it is on. Then use `target\release\pulse.exe` (see below).

Recovery: if `settings.json` cannot be read, Pulse restores `settings.json.bak`, or falls back to defaults when the backup is unusable too, keeps the damaged file as `settings.json.damaged` and tells you. If the history database is damaged it is renamed to `history.db.corrupt-<time>` and a new one is started; other history failures are retried with a back-off of 5 seconds up to 10 minutes. A history written by a newer Pulse is left untouched and recording pauses. Quit finishes within a few seconds even if a provider is stuck.

## CLI and MCP

First enable local integrations in Settings. The local pipe exists only while integrations are enabled; with them off, the CLI exits with code 3 ("Cannot query Pulse") and MCP tools return an error result. Use `target\release\pulse.exe help` for commands. On a terminal the CLI prints aligned tables; piped or redirected output, and `--json`, is the reply line exactly as the host sent it. `pulse completion powershell | Out-String | Invoke-Expression` (for example in `$PROFILE`) adds tab completion. JSON is canonical and includes protocol version, data or a tagged error. `status` is a compact summary (metrics, counts, five busiest apps, `stale` flag and collector `health`); `snapshot` returns the full collector record. `top`, `processes` and `ports` accept `--limit` and `--filter` and support CSV (fields are quoted and spreadsheet formula prefixes neutralized); `history` accepts `--hours` (1–720). `--watch` refreshes until Ctrl+C. Responses disclose total and omitted rows. Example:

```powershell
.\target\release\pulse.exe top --limit 10 --csv
.\target\release\pulse.exe processes --filter node
.\target\release\pulse.exe status --watch
.\target\release\pulse.exe process --pid 1234 --created 638000000000000000
.\target\release\pulse.exe can-quit --pid 1234 --created 638000000000000000
```

Creation ticks are serialized as decimal strings so JavaScript/MCP clients preserve the full 64-bit identity. Use the **actual Created value from `processes`**, not the illustrative number above. Add `--arguments` only with separate detailed-access permission enabled. MCP clients launch `pulse.exe --mcp`; it accepts protocol `2025-06-18`, `2025-03-26` or `2024-11-05` and exposes read-only tools annotated `readOnlyHint`, including `awake`. Tool schemas are generated from the same operation contracts the desktop host validates, and tool results contain only the data (no IPC envelope) to keep agent context small. The IPC protocol is version 2; update the CLI and app together. No credentials, environments or cloud backend are required.

`awake` runs `powercfg /requests`, which Windows only permits for administrators. In a normal (non-elevated) session it returns `requires_elevation` immediately rather than failing slowly.

## Headless engine

`crates/` holds a Rust replacement for `Pulse.Core` and `Pulse.Cli` behind the same pipe protocol (v2): `pulse-host` (headless engine and pipe server) and `pulse` (the CLI and `pulse --mcp`, same commands, options and exit codes; unknown options are rejected and `--name=value` is accepted). It reads and writes the same data root, `settings.json` and history database, so it can take over a 0.2.1 installation's data. The desktop app embeds the same engine; do not run `pulse-host` and the app for the same user at the same time (whichever starts second refuses to monitor while the other holds the single-instance lock). Design, compatibility, contract additions and the parity and performance checks are described in [docs/RUST-ENGINE.md](docs/RUST-ENGINE.md).

```powershell
cargo build --release -p pulse-host -p pulse-cli
.\target\release\pulse-host.exe          # integrations must be on in settings.json for the pipe to exist
.\target\release\pulse.exe top --limit=5
```

## Build and verify

Desktop app and Rust workspace:

```powershell
cargo fmt --all --check; cargo clippy --workspace --all-targets -- -D warnings; cargo test --workspace
cd crates\pulse-app\ui
npm ci; npm run check; npm test          # types, then unit tests (formatting, scales, table logic, colour contrast)
npx playwright test                      # screenshots, axe and keyboard walkthroughs against a recorded bridge
npm run build; cd ..; ui\node_modules\.bin\tauri build --no-bundle
powershell -File tests\app\Smoke-App.ps1 -App target\release\pulse-app.exe -Cli target\release\pulse.exe
```

`cargo test` needs `crates/pulse-app/ui/dist` only on Windows (the app embeds it); on other platforms `pulse-app` builds a stub and runs its portable tests. Details in [docs/APP.md](docs/APP.md).

Legacy C# solution (0.2.1):

Pinned SDK: .NET **10.0.403** in `global.json`. A project-local SDK was downloaded to `.dotnet` during implementation; it is an ignored development dependency, not installed system-wide. Source projects use no NuGet package dependencies; SQLite is Windows' inbox `winsqlite3.dll`.

```powershell
powershell -File Build.ps1 -Test
powershell -File Build.ps1 -PublishLegacy
```

`-Test` runs two suites. `tests/Pulse.UnitTests` covers pure logic (accounting, thresholds, CSV, argument validation, history aggregation and migrations on a temporary database, settings recovery, the kill-guard rules in [docs/KILL-GUARD.md](docs/KILL-GUARD.md)) and the contract fixtures; it needs no test framework package and also runs on Linux (`dotnet build Pulse.slnx -c Release -p:EnableWindowsTargeting=true -p:RestoreSources=https://api.nuget.org/v3/index.json`, which fetches the Windows targeting pack, then `dotnet tests/Pulse.UnitTests/bin/Release/net10.0-windows/Pulse.UnitTests.dll`). `tests/Pulse.Tests` is the native integration suite. The CLI/MCP contract is fixed by language-neutral fixtures in [tests/contracts](tests/contracts/README.md); CI fails when the code and the fixtures disagree.

The publish step obtains official .NET runtime packs from NuGet when not cached, with NuGet vulnerability auditing enabled. It does not install unrelated software. The version is defined once in `Directory.Build.props`. The app icon is generated by `tools/New-PulseIcon.ps1`. Tests use real Windows counters, temporary SQLite files, disposable loopback listeners and one owned test child for guarded termination. Some restricted execution sandboxes virtualize listeners so both IP Helper and `netstat` omit them; run native integration tests in an ordinary user session. No user app is terminated by tests. UI smoke mode: `Pulse.Desktop.exe --smoke <output-directory>`; use `PULSE_DATA_DIR` to select isolated test storage.

Run `powershell -File tests/Verify-Release.ps1` to check the published legacy build in isolated workspace folders. Native tests and installer scripts were exercised with Windows PowerShell 5.1.

See [VALIDATION.md](VALIDATION.md) and [IMPLEMENTATION-STATUS.md](IMPLEMENTATION-STATUS.md) for executed checks and remaining plan work. This preview is **unsigned**, is not a claim of complete Mac parity and has not passed the full Windows hardware/release matrix.

**Servicing:** the build is self-contained, so .NET runtime security fixes reach users only when Pulse is rebuilt and redistributed. There is no auto-updater yet; republish with the latest .NET 10 servicing SDK for each runtime security release.

Native API references: [Core Audio session enumeration](https://learn.microsoft.com/en-us/windows/win32/api/audiopolicy/nf-audiopolicy-iaudiosessionmanager2-getsessionenumerator), [audio session instance identity](https://learn.microsoft.com/en-us/windows/desktop/api/audiopolicy/nf-audiopolicy-iaudiosessioncontrol2-getsessioninstanceidentifier), [PDH counter-array semantics](https://learn.microsoft.com/en-us/windows/win32/api/pdh/nf-pdh-pdhgetformattedcounterarrayw). Further rationale and REA evidence are in the sibling `vitals-analysis` folder.

## 0.2.1 (legacy C#/WPF, not released)

The sections below describe the 0.2.1 C# implementation, kept for reference until its sources are removed. `Build.ps1 -PublishLegacy` publishes it to `artifacts/legacy-wpf` for the legacy smoke test only, and `Install-Pulse.ps1` installs that legacy build.

### Implemented (0.2.1)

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
