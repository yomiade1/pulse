# Validation record

## 0.3.0 desktop app (phase 3, 2026-11-28)

Run by GitHub Actions in CI run [46197024572](https://github.com/yomiade1/pulse/actions/runs/46197024572) at commit `646cfc8` (all ten jobs passed) and again at `d66b3c3` in run [46198292637](https://github.com/yomiade1/pulse/actions/runs/46198292637) (status-line spacing fix; all jobs passed). Also run on Linux during development: the Rust tests, clippy for `x86_64-pc-windows-gnu` (the Windows code was compiled there, not run), `cargo deny`, and the whole frontend suite.

- `app-windows` (`windows-latest`, 4 logical processors, screen 1024×768): `tauri build --no-bundle` for x64, then `tests/app/Smoke-App.ps1` on a fresh data directory with integrations turned on in `settings.json`. The main window opened (placed at 958×701, inside the work area), the CLI `status` reached the engine over the pipe and two replies 5 s apart carried different snapshot IDs, health `ok`. A screenshot of the real window is in the `app-smoke` artifact and `docs/screenshots/app-windows-ci-overview.png`. After WM_CLOSE the window closed, all six WebView2 processes exited, Pulse stayed running and the engine kept sampling. `pulse-app.exe --quit` ended the running copy in 0.05 s with exit code 0; no `error.log` was written.

  | Phase (60 s each) | CPU, share of the machine | pulse-app private memory | Including WebView2 processes |
  |---|---|---|---|
  | Window open (Overview) | 0.451% (1.094 CPU-s) | 12.1 MB (peak 12.3) | 125 MB (peak 130.1), 7 processes |
  | Hidden to tray | 0.019% (0.047 CPU-s) | 12.1 MB (peak 12.1) | 12.1 MB, 1 process |

  One sample on a shared runner, not a budget; the phase 2 targets (0.5%, 40 MB) are met while hidden.
- `app-windows-arm64`: `tauri build` for `aarch64-pc-windows-msvc` and the CLI built; not run (no ARM64 runner).
- `app-frontend` (Ubuntu): `npm audit` clean, `svelte-check` with warnings as errors, 91 unit tests (formatting, scales, table logic, colour contrast of every token pair in both themes), production build, and 111 Playwright tests against the recorded bridge served with the app's CSP: 42 screenshot comparisons (light, dark, forced colours × 100/150/200%, 400 px, five views, flyout), 45 axe audits with no serious or critical violations, 10 keyboard-only walkthroughs, 14 behaviour checks (in-place updates, paused ordering, absent hardware, chart alignment, no CSP violations, toasts, narrow and 200% layouts).
- `rust-linux` and `rust-windows`: 132 Rust tests including 22 in `pulse-app` (placement, flyout toggle and position, settings validation, series, CSV, sign-in value, and the recording checked against the contract schemas). `rust-deny` passes with MPL-2.0 added for Tauri's HTML tooling. The C# jobs (`build-and-test`, `legacy-wpf-smoke`), the contract replay, parity and the host performance job still pass.

Not verified: Narrator or NVDA (cannot run in CI); Windows high-contrast themes (only Chromium's forced-colors emulation); WebView2 at 150% or 200% scaling and multi-monitor placement on a real display; the tray flyout on a real taskbar (the click toggle and position are unit-tested, the flyout page is screenshot-tested, but no CI step clicks the tray icon); sign-in launch after an actual sign-in; the folder picker; audio, Bluetooth and Docker against real devices; any run in an ordinary non-elevated session or on ARM64. The screenshot baselines are Linux Chromium renders with the bundled fonts, not Windows renders.

## 0.3.0 Rust engine, CLI and MCP (phase 2, 2026-11-28)

Run by GitHub Actions in CI run [46183090014](https://github.com/yomiade1/pulse/actions/runs/46183090014) at commit `d038e63` (all seven jobs passed). The Rust tests were also run on Linux during development; Win32 code was only compiled there (cross-check against MinGW), never run.

- `rust-linux` (Ubuntu) and `rust-windows` (`windows-latest`): `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test`: 110 tests passed on both (85 engine, 15 contract fixtures in process, 4 ipc, 3 cli, 3 parity logic). Release builds for x64 and ARM64 succeeded; ARM64 binaries were built but not run (no ARM64 runner).
- Live contract replay (`pulse-contracts` against a real `pulse-host`): every operation over the pipe matched its fixture, the pipe-reachable `errors.json` cases and the MCP `absent`/`running` cases passed, a damaged `history.db` was quarantined with a notice (B9), the pipe did not exist with integrations off and disappeared again after turning them off (S4), an idle client was dropped within the read deadline (S4), the guard blocked the requesting process ancestry, shutdown finished within its bound (B13), and the CLI rejected `--limt` with exit 2 and reported an absent host with exit 3 (B16).
- `rust-parity` (C# 0.2.1 host and Rust host side by side, 10 rounds): every check passed in 10 of 10 rounds, including process count (150 vs 149), identical process and app identities, names and paths, memory total, system-volume size and free space, GPU, core count, power state, 67 of 67 port rows with the same owning PIDs, and both healthy. An earlier run of the same check found a real defect (a transient `ERROR_PIPE_BUSY` stuck in health), fixed in `d038e63`.
- `rust-performance` (host hidden, integrations off, 2 s sampling, 60 s window, 4 logical processors): 0.039% machine CPU (0.094 CPU-s), 8.1 MB private memory (8.2 MB peak), 17.2 MB working set. Targets: under 0.5% and 40 MB.
- `rust-deny`: licenses, advisories, bans and sources passed (after moving to rusqlite 0.43 for RUSTSEC-2026-0459 and removing `chrono`, RUSTSEC-2026-0543).
- C# `build-and-test` (including the contract drift check after the S2 description change) and `release-smoke` still pass.

Not verified: any run in an ordinary non-elevated desktop session or on a physical machine; ARM64 execution; Docker, audio and Bluetooth providers against real devices; catalog signature results on real system binaries (the inspector is exercised only for the test process); redaction against real command lines beyond the unit cases; upgrade of a real 0.2.1 user's data directory (covered by schema 2 and 3 fixtures only); `Engine::execute` (no test terminates a process).

## 0.2.1 stabilisation (2026-11-28)

Everything below was run by GitHub Actions on `windows-latest` (Windows 10.0.26100, an administrator runner account) in CI run [46176763285](https://github.com/yomiade1/pulse/actions/runs/46176763285) at commit `ca1f14f`. The unit suite was also run on Linux (Ubuntu 24.04, system SQLite) during development. Nothing here was run on a physical laptop or in an ordinary non-elevated desktop session.

- `Build.ps1 -Test`: Release build with zero warnings and errors.
  - `tests/Pulse.UnitTests`: 72 passed, 0 failed. Covers B3 partial app CPU, thresholds, CSV escaping, argument validation, staleness, bucket sizing, history aggregation on a temporary database (time weighting, hour split, clock gap, partial CPU coverage, batching until flush, retention), schema 2 to 3 migration with existing rows kept, newer-schema refusal, quarantine of a damaged file, settings recovery from `.bak` and to defaults, back-off, notice de-duplication and rate limit, bounded shutdown, every kill-guard rule in `docs/KILL-GUARD.md`, and the contract fixtures (operation table, every operation's reply shape in populated and placeholder states, all `errors.json` cases in-process, host-free MCP cases, validator detects added/removed/retyped fields).
  - `tests/Pulse.Tests` (native integration): passed, including the new live host check. A real `MonitorHost` started with a damaged `history.db`, moved it to `history.db.corrupt-*`, raised the notice and recorded fresh history (B9). With integrations off the pipe did not exist and MCP returned an `isError` result; after enabling, every operation's reply over the pipe matched its fixture, the pipe-reachable error cases and MCP `running` cases passed, an idle client was dropped within the 2 s read deadline, and after disabling the pipe disappeared (S4). Host shutdown finished within its 3 s bound (B13).
- Contract drift check: regenerating the derived fixtures produced no difference from the checked-in files.
- `Build.ps1 -Publish` and `tests/Verify-Release.ps1`: packaged startup and clean shutdown, `snapshot`, `status`, process query, CSV, stdio MCP, wide/narrow/dark/flyout/inspector renders, isolated install, backed-up update and uninstall passed; no `error.log`. Spot check on the runner: 10.4 s elapsed, 0.80 CPU s (1.92% machine CPU), 104,673,280 sampled peak private bytes, 215,928,832 lifetime peak working set. A CI runner is not a reference machine; these figures are not comparable with the 0.2.0 laptop figures below. The evidence is kept as the `release-smoke` artifact for 14 days.

Not verified: the B2 notice and the B13 forced exit in the interactive desktop (the notice path is covered only by the unit test of its gate; no test triggers a real UI fault or a hung provider), the settings recovery notice as shown on screen, behaviour after a real crash mid-flush (up to one minute of per-app history can be lost by design), and migration of a database written by a real 0.2.0 install (the test builds an equivalent schema 2 file). WPF interface findings (B1, B4–B7, B11, B14, B15, U1–U9) were intentionally not changed in this release.

## 0.2.0 hardening and features (2026-11-18)

Executed on Windows 11 in an ordinary user session:

- `Build.ps1 -Test`: Release build with zero warnings/errors; native integration suite passed. New regression coverage: an IPC handler exception returns `internal_error` and the server keeps serving; a slow request does not block another client (verified to fail when the server is reduced to one listener); compact `status` with staleness; `top`/`processes` limit, filter and host-side bound validation; read-only history reader never creates a database; history bucket sizing; sustained CPU alert only after two observed minutes, with cooldown and reset on unknown readings; supervisor loop retries after failing iterations; CSV formula neutralization; argument contract parsing; MCP protocol negotiation, read-only annotations, schemas derived from host contracts, data-only results, rejection of CLI-only operations.
- `Build.ps1 -Publish` (NuGet audit enabled) and `tests/Verify-Release.ps1`: packaged startup/clean shutdown, `snapshot`, compact non-stale `status`, process query, CSV, stdio MCP, wide/narrow/dark/flyout/inspector renders, isolated install, backed-up update, install-marker version equal to the executable version and isolated uninstall (directory and backups removed) passed. No `error.log` was produced. Spot check: 11.0 s elapsed, 0.58 CPU s (0.66% machine CPU), 171,212,800 sampled peak private bytes. The 150 MB memory target remains unmet.
- `powercfg /requests` was confirmed to require elevation in a non-elevated session; `awake` now reports `requires_elevation` without spawning it.

Not exercised: real tray balloon delivery, sign-in launch after an actual sign-out, Docker pipe-owner check against a running Docker engine, installer rollback on a forced move failure, and the full accessibility/DPI matrix.

## 0.1.0 record

Windows x64 preview. Build/test outputs and rendered PNGs are retained under `artifacts/`. Earlier failed test runs exposed an IPC stream-disposal bug and produced Windows crash dialogs; the stream ownership was corrected, test exceptions now return stderr/exit code 1, and test-process error mode suppresses native crash dialogs without changing machine policy. An intentional handled failure verified exit code 1.

Native integration checks previously passed in an ordinary user context: CPU/reset/gap accounting, grouping identity, real system/process counters, temporary SQLite persistence/coverage, IPv4 TCP and IPv6 UDP ownership, process inspection/reused-PID refusal, opt-in IPC, shared snapshot IDs, MCP handshake/schema/argument validation and guarded termination of one disposable owned child. Audio enumeration returned one session and classic Bluetooth enumeration returned four devices. Volume/mute writes and real Docker Engine behavior have not been exercised.

The restricted execution sandbox sometimes omitted new loopback test listeners from both IP Helper and Windows netstat. The same strict tests passed outside that context; sandbox failures are retained as environment-limited observations, not reported as passing provider verification.

Visual smoke tests rendered wide/narrow Overview and flyout views, found a reentrant flyout-close bug, and verified the structural event-ownership fix. Later smoke coverage adds dark theme, inspector and an isolated-data performance spot check. Pixel fidelity to the Mac app is not claimed.

Performance work removed repeated per-process inventory queries, caches image paths by process instance and retains only compact system readings for session export. A bounded console collector profile separated cold/warm samples and GPU enabled/disabled sampling; per-stage CPU counters have coarse timer resolution. Early visual-smoke performance figures included expensive observer-side Process.Refresh/SystemProcessInfo work and bitmap allocations, so they are not valid before/after idle benchmarks. Final native-observer figures and release checks will be recorded after the standalone run.

Still unverified: the complete laptop/desktop/admin-access matrix, multi-monitor 150/200% DPI, suspend/resume, long-running database growth/recovery, real Docker restarts/stats, ARM64, notification/UI latency gates, accessibility audit, and signed clean-machine installation/upgrade/uninstall. Short spot checks do not establish the full performance budgets.


## Executed release checks

- `Build.ps1 -Test -Publish`: Release solution build succeeded with zero warnings/errors; native integration suite passed; self-contained desktop and CLI published and ZIP created.
- `tests/Verify-Release.ps1`: direct packaged executable startup/shutdown, live JSON snapshot, exact creation-tick string, process query, CSV, real stdio MCP, wide/narrow/dark/flyout/inspector renders, isolated per-user-style installation and backed-up update passed. No real Start menu shortcut or startup task was created. Executable digests matched after copying.
- Malformed/truncated/unknown agent metadata fixtures passed after the final parser-boundary cleanup. Docker transport disables system proxies, bounds both version/container responses and reports truncation; a real Docker engine remains unverified.
- An intentional test-runner exception returned exit code 1 through stderr. No remaining Pulse test process/error window was found during the follow-up inspection. The source formatting helper also reports failures through its process boundary; source formatting checked exact Roslyn token equivalence before writing.

The final visual smoke run uses native process-memory queries for its observer, avoiding the observer's earlier repeated system-inventory work. The initial standalone sample recorded 10.91 seconds elapsed, 0.891 seconds process CPU (1.02% normalized over eight logical processors), sampled peak private bytes 178,012,160 and lifetime peak working set 287,076,352. This phase follows bitmap rendering and is a short spot check, not an idle benchmark or long-running process-family memory gate. It exceeded the initial 1%/150 MB targets; those gates remain open. New runs retain separate timestamped evidence directories, with `artifacts/latest-validation-run.txt` identifying the latest run.


## Final packaged UI verification

Final run: `release-check-20261106014059`. Standalone startup/shutdown, CLI JSON/process/CSV, stdio MCP and isolated installation/update passed. Visual review caught stale local theme brushes; cards, navigation, secondary text, inspector surfaces and donut text/track now use dynamic resources. The smoke run asserts the updated card/detail brush references immediately after the theme switch. The final dark screenshot was inspected and its main readings and navigation are legible. This does not establish the full accessibility contrast matrix.

Final post-render spot check: 10.95 seconds elapsed, 0.734 CPU seconds, 0.84% machine CPU, 165,240,832 sampled peak private bytes and 273,833,984 lifetime peak working-set bytes. This is a short single-host sample after screenshot allocations, with Docker/agent providers disabled. The memory target remains unmet in this workload; full reference idle, sustained CPU, process-family peak and long-running database gates remain open. Redundant isolated installer copies are removed after recording their executable digests; rendered evidence and logs are retained.
