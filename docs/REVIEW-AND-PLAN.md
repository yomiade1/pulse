# Pulse review and plan

_Reviewed at commit 81ee238 · 2026-11-28_

Interactive prototype: https://claude.ai/artifact/NuqfupxQ7Rx69tAbpH6FP6 (source: `design/prototype/index.html`)

## Summary

The collector and security design are careful: the local pipe is locked to the current user, messages are bounded, sensitive reads are opt-in, and process termination is well guarded. The weaknesses are in the desktop layer, history storage and distribution. The interface is generated in code and rebuilt every two seconds, six sections are plain text, dark mode is incomplete, and there is no signed installer or update path. I found 37 issues: 7 high, 18 medium, 12 low.

> This review is from reading the source. The app is Windows-only and could not be built or run in this Linux session, so nothing here was reproduced live. Three findings (B5, B6 and parts of B1) are marked "confirm on Windows".

## Decisions needed

- **Interface direction.** Accept the new layout in the prototype, or ask for changes.
- **Technology.** Rust engine + Tauri shell (my recommendation), or stay on C#/WPF. Phases 0 and 1 are identical either way, so this can wait until they finish.
- **Ending a process.** The prototype uses a two-step confirmation that names the process. Today you must type the name. Typing is safer against slips; two-step is faster. Your call.
- **Code signing.** A publisher certificate is needed before any signed installer or updater can ship.

## Findings

| ID | Severity | Area | Finding | Where |
|---|---|---|---|---|
| B1 | High | Reliability | The whole dashboard and flyout are rebuilt on every sample | `src/Pulse.Desktop/MainWindow.xaml.cs:231 (Render), :582 (RenderFlyout), :115 (SizeChanged)` |
| B2 | High | Reliability | One recurring UI fault produces an endless stack of modal error dialogs | `src/Pulse.Desktop/App.xaml.cs:18 (DispatcherUnhandledException)` |
| B3 | High | Correctness | An app's CPU reading goes blank whenever any of its processes is new | `src/Pulse.Core/Models.cs (Accounting.Group)` |
| B4 | High | Accessibility | The process inspector cannot be opened with the keyboard | `src/Pulse.Desktop/MainWindow.xaml (MouseDoubleClick="Inspect"), MainWindow.xaml.cs:507` |
| S1 | High | Security | Releases are unsigned, there is no installer integrity check and no update channel | `Build.ps1, Install-Pulse.ps1, README (Servicing)` |
| U1 | High | UX | Fifteen equal pills are the only navigation | `src/Pulse.Desktop/MainWindow.xaml.cs:55` |
| U2 | High | UX | Six sections are unformatted text | `src/Pulse.Desktop/MainWindow.xaml.cs:272 (PaneText)` |
| B5 | Medium | Reliability | Clicking the tray icon cannot close the flyout _(confirm on Windows)_ | `src/Pulse.Desktop/MainWindow.xaml.cs:98, :721` |
| B6 | Medium | UI | Dark mode leaves several controls unreadable or unthemed _(confirm on Windows)_ | `src/Pulse.Desktop/App.xaml, Theme.cs` |
| B7 | Medium | Correctness | GPU page says "No compatible provider configured" while showing a GPU reading | `src/Pulse.Desktop/MainWindow.xaml.cs:282` |
| B8 | Medium | Performance | History writes one row per app on every sample and never rolls readings up | `src/Pulse.Core/History.cs (Append)` |
| B9 | Medium | Reliability | History failures are retried forever with no back-off or recovery | `src/Pulse.Core/MonitorHost.cs (SampleLoop), History.cs (constructor)` |
| B10 | Medium | Performance | Port inventory opens a process handle per socket on the sampling thread | `src/Pulse.Core/Ports.cs (Read)` |
| B11 | Medium | UX | Window opens at 1450×950 with no saved position, and a second launch shows a message box | `src/Pulse.Desktop/MainWindow.xaml, App.xaml.cs:47` |
| B12 | Medium | Reliability | A damaged settings file silently resets every setting | `src/Pulse.Core/Models.cs (DataPaths.Load)` |
| S2 | Medium | Security | Text controlled by other programs flows straight into AI assistants through MCP | `src/Pulse.Cli/McpServer.cs, src/Pulse.Core/Ipc.cs` |
| S3 | Medium | Security | Command-line access is all-or-nothing, permanent and unlogged | `src/Pulse.Core/Ipc.cs (Inspect), Settings` |
| U3 | Medium | Accessibility | Coloured headings fail contrast requirements | `src/Pulse.Desktop/MainWindow.xaml.cs:245` |
| U4 | Medium | UX | Internal diagnostics are shown as the main status line | `src/Pulse.Desktop/MainWindow.xaml.cs:236` |
| U5 | Medium | UX | All feedback is a blocking message box; Settings needs Save and free-typed numbers | `src/Pulse.Desktop/MainWindow.xaml.cs:741, Inspector.cs` |
| U6 | Medium | UX | The inspector is a separate static window per double-click | `src/Pulse.Desktop/Inspector.cs` |
| U7 | Medium | UX | Sound and Bluetooth need manual Refresh, and volume needs Apply per row | `src/Pulse.Desktop/MainWindow.xaml.cs:338` |
| U8 | Medium | UX | Closing hides to the tray with no explanation; Quit sits next to Settings | `src/Pulse.Desktop/MainWindow.xaml.cs:107` |
| E1 | Medium | Engineering | UI is built imperatively in a 956-line code-behind file | `src/Pulse.Desktop/MainWindow.xaml.cs` |
| E2 | Medium | Engineering | Tests are one custom executable of live-machine checks | `tests/Pulse.Tests/Program.cs, .github/workflows/ci.yml` |
| B13 | Low | Reliability | Quit waits on background loops with no timeout | `src/Pulse.Desktop/MainWindow.xaml.cs:938` |
| B14 | Low | UI | Sparklines are squashed to the left and distorted by a single spike | `src/Pulse.Desktop/MainWindow.xaml.cs:179 (Card)` |
| B15 | Low | UI | Fixed sizes clip text and squeeze columns | `src/Pulse.Desktop/MainWindow.xaml, MainWindow.xaml.cs:184` |
| B16 | Low | CLI | The CLI silently ignores mistyped options | `src/Pulse.Cli/Program.cs` |
| B17 | Low | Performance | Agent session scan re-reads up to 32 log files every 10 seconds | `src/Pulse.Core/Agents.cs` |
| B18 | Low | Correctness | Network totals double-count virtual adapters; disk space covers only the system volume | `src/Pulse.Core/Collector.cs` |
| B19 | Low | Correctness | Most Windows binaries are reported as "signature not verified" | `src/Pulse.Core/ProcessDetails.cs (Verify)` |
| B20 | Low | Correctness | Inspector reports invented zeros for the parent process | `src/Pulse.Core/ProcessDetails.cs (Read), src/Pulse.Desktop/Inspector.cs` |
| S4 | Low | Security | The local pipe is opened and answers even when integrations are off | `src/Pulse.Core/MonitorHost.cs (Start), Ipc.cs (Serve)` |
| S5 | Low | Security | Build pipeline hardening | `.github/workflows/ci.yml, Build.ps1` |
| S6 | Low | Security | The action audit log is not tamper-evident | `src/Pulse.Core/Actions.cs (Audit)` |
| U9 | Low | UX | The tray flyout is a tool window with a title bar and scroll bar | `src/Pulse.Desktop/MainWindow.xaml.cs:688` |

### Details

**B1 · The whole dashboard and flyout are rebuilt on every sample** (High, Reliability)  
Every 2 seconds, and on every resize event, all cards, charts and flyout buttons are destroyed and recreated. Keyboard focus and hover state are lost each tick, a click in the flyout can be dropped when the button is replaced between press and release, screen readers lose their place, and dragging the window edge triggers a render storm. This is also the most likely reason the app misses its own 1% CPU / 150 MB targets recorded in VALIDATION.md.  
_Fix:_ Build the visual tree once and update values in place (bindings or keyed updates). Throttle resize handling.

**B2 · One recurring UI fault produces an endless stack of modal error dialogs** (High, Reliability)  
Each unhandled UI exception opens a blocking message box. If rendering fails once per sample, a new dialog appears every 2 seconds.  
_Fix:_ Show one non-modal error banner, de-duplicate by message, rate-limit, and link to the log.

**B3 · An app's CPU reading goes blank whenever any of its processes is new** (High, Correctness)  
Group CPU is null if any member process has no reading yet. Browsers, terminals and build tools spawn processes constantly, so their CPU flickers to "—", they sink to the bottom of the ranking, and history records no CPU for that interval.  
_Fix:_ Sum the known values and carry a "partial" flag instead of discarding the group.

**B4 · The process inspector cannot be opened with the keyboard** (High, Accessibility)  
Double-click is the only way in. Enter does nothing. Double-clicking a column header or the scrollbar also opens the inspector for whichever row is selected.  
_Fix:_ Handle Enter and a row-level activation; add a visible "Inspect" affordance.

**S1 · Releases are unsigned, there is no installer integrity check and no update channel** (High, Security)  
The build bundles its own .NET runtime, so runtime security fixes only reach users who reinstall by hand. The PowerShell installer is blocked by default execution policy on downloaded files, which trains users to bypass protections.  
_Fix:_ Signed installer (MSI or MSIX), signed auto-update, winget manifest, published hashes and SBOM.

**U1 · Fifteen equal pills are the only navigation** (High, UX)  
No grouping or hierarchy, a permanently "Unavailable" Neural page, and the selected state is a faint tint. Screen readers see fifteen plain buttons with no selected state.  
_Fix:_ Grouped navigation rail (Monitor / Developer / System); hide hardware that is not present.

**U2 · Six sections are unformatted text** (High, UX)  
Ports, Projects, Agents, Containers, History and per-core CPU are a single text block. Nothing can be sorted, filtered, selected or copied. Ports is the headline developer feature.  
_Fix:_ Real tables with sort, filter, copy and row actions.

**B5 · Clicking the tray icon cannot close the flyout** (Medium, Reliability)  
The flyout closes itself on deactivation, then the same click reopens it. Clicking in the first two seconds after launch does nothing, and the flyout is shown before it is positioned, so it can flash in the wrong place.  
_Fix:_ Record the close time and ignore the click that caused it; position before showing; show a "starting" state.

**B6 · Dark mode leaves several controls unreadable or unthemed** (Medium, UI)  
The app-wide TextBlock style sets light text, but ComboBox drop-downs and tooltips keep the default light background, so their text is light-on-light. Title bar, check boxes, text boxes, sliders, scroll bars and message boxes stay in light styling.  
_Fix:_ Theme every control used, enable the dark title bar, and add screenshot checks for both themes.

**B7 · GPU page says "No compatible provider configured" while showing a GPU reading** (Medium, Correctness)  
The explanatory text is hard-coded for GPU and Neural regardless of whether a value is present.  
_Fix:_ Derive the message from the metric status.

**B8 · History writes one row per app on every sample and never rolls readings up** (Medium, Performance)  
With ~150 apps that is ~150 upserts every 2 seconds in a transaction: continuous disk writes, which matter on battery. Raw readings are kept one per sample; at a 1-second interval and 90 days that is about 7.8 million rows.  
_Fix:_ Accumulate app usage in memory and flush once a minute. Add minute and hour roll-up tables and prune raw rows after 24 hours.

**B9 · History failures are retried forever with no back-off or recovery** (Medium, Reliability)  
Only IOException is handled. A corrupt database is reopened on every sample indefinitely. A database written by a newer version disables history permanently with only a status-line message. There is no migration path between schema versions.  
_Fix:_ Back off exponentially, quarantine a corrupt file and start a new one, add explicit migrations, and tell the user once.

**B10 · Port inventory opens a process handle per socket on the sampling thread** (Medium, Performance)  
Every fifth sample, each socket row creates a Process object to re-check start time. On a machine with hundreds of sockets this stalls sampling.  
_Fix:_ Check each PID once per inventory and move the inventory off the sampling loop.

**B11 · Window opens at 1450×950 with no saved position, and a second launch shows a message box** (Medium, UX)  
The default is larger than the work area of a 1366×768 or 150%-scaled laptop. Size and position are not remembered. Launching again does not bring the running window forward.  
_Fix:_ Clamp to the work area, persist placement per monitor, and activate the existing instance.

**B12 · A damaged settings file silently resets every setting** (Medium, Reliability)  
A backup is written on save but never read. The user is not told that settings, project folders and permissions were reset.  
_Fix:_ Fall back to the backup, then defaults, and notify the user.

**S2 · Text controlled by other programs flows straight into AI assistants through MCP** (Medium, Security)  
Process names, paths, command lines, container names and session folders are chosen by arbitrary local software. Returned verbatim as tool output, they are a prompt-injection route into any assistant using Pulse.  
_Fix:_ Mark these fields as untrusted in tool descriptions, return structured content, cap lengths and strip control characters.

**S3 · Command-line access is all-or-nothing, permanent and unlogged** (Medium, Security)  
Once enabled, any process running as the user can read every command line indefinitely. There is no redaction of obvious secrets and no record of reads.  
_Fix:_ Redact common secret patterns by default, offer a time-limited grant, and log access.

**U3 · Coloured headings fail contrast requirements** (Medium, Accessibility)  
On the light card background the metric headings measure about 2.1:1 (amber), 2.6:1 (green), 2.7:1 (pink) and 3.7:1 (blue). WCAG AA requires 4.5:1 for this text size. The colours do not change in dark or high-contrast mode.  
_Fix:_ Theme-aware palette with verified ratios, and never colour alone to signal state.

**U4 · Internal diagnostics are shown as the main status line** (Medium, UX)  
"185 sampled processes · 153 inaccessible/exited · efe672b9" sits under the title. Labels such as "Private commit by app (readable)" and "Machine normalized" are implementation terms.  
_Fix:_ Plain language up front; diagnostics in an About/Health panel.

**U5 · All feedback is a blocking message box; Settings needs Save and free-typed numbers** (Medium, UX)  
Validation, results and errors interrupt with modal boxes. The Save button sits above the Appearance control, there is no Cancel, and thresholds are not configurable.  
_Fix:_ Instant-apply settings with proper controls, inline validation, toasts for results.

**U6 · The inspector is a separate static window per double-click** (Medium, UX)  
Values never refresh, details are a text dump aligned with spaces, and each inspection opens another window.  
_Fix:_ A docked inspector panel with live values and structured fields.

**U7 · Sound and Bluetooth need manual Refresh, and volume needs Apply per row** (Medium, UX)  
Sliders have no accessible name. Nothing appears until Refresh is pressed.  
_Fix:_ Load on open, apply while dragging, label every control.

**U8 · Closing hides to the tray with no explanation; Quit sits next to Settings** (Medium, UX)  
New users will think the app closed, or quit it by accident.  
_Fix:_ One-time hint on first close; move Quit to the tray menu and flyout.

**E1 · UI is built imperatively in a 956-line code-behind file** (Medium, Engineering)  
There are no view models, templates or reusable styles, and the XAML files are single-line. This is the root cause of B1, B6, B14 and B15 and makes every visual change risky.  
_Fix:_ Separate state from views whichever stack is chosen.

**E2 · Tests are one custom executable of live-machine checks** (Medium, Engineering)  
There are no unit tests for pure logic (for example Accounting.Group, where B3 lives), no UI or accessibility automation, and CI does not publish, verify the release or keep artifacts.  
_Fix:_ Unit tests, contract tests for every IPC operation, screenshot and accessibility checks, release verification in CI.

**B13 · Quit waits on background loops with no timeout** (Low, Reliability)  
If a provider is stuck, the tray icon disappears but the process stays alive.  
_Fix:_ Bound shutdown to a few seconds, then exit.

**B14 · Sparklines are squashed to the left and distorted by a single spike** (Low, UI)  
Bars are laid out for 48 samples from the left edge and auto-scaled to the window maximum, visible in the current marketing screenshots. Network charts only show download.  
_Fix:_ Right-align, use a stable "nice" scale, and draw line/area charts with both series.

**B15 · Fixed sizes clip text and squeeze columns** (Low, UI)  
Card descriptions have a fixed height and clip. The app list is a fixed 300px grid inside a scrolling page, so the mouse wheel gets trapped. Fixed column widths leave almost no room for the app name at the minimum window width.  
_Fix:_ Let content size its container; one scroll region; proportional columns with priorities.

**B16 · The CLI silently ignores mistyped options** (Low, CLI)  
"--limt 5" is accepted and ignored. A filter value that starts with "--" is rejected.  
_Fix:_ Reject unknown options; support "--name=value".

**B17 · Agent session scan re-reads up to 32 log files every 10 seconds** (Low, Performance)  
Each pass reads 128 KB from each of the newest 32 files regardless of change.  
_Fix:_ Cache by path, size and modified time.

**B18 · Network totals double-count virtual adapters; disk space covers only the system volume** (Low, Correctness)  
All "up" adapters are summed, including Hyper-V, WSL and VPN adapters that carry the same traffic. A nearly full data drive never raises an alert.  
_Fix:_ Classify adapters and exclude virtual ones from totals; enumerate all fixed volumes.

**B19 · Most Windows binaries are reported as "signature not verified"** (Low, Correctness)  
Only embedded signatures are checked. Windows components are catalog-signed, so they look unsigned.  
_Fix:_ Add catalog verification.

**B20 · Inspector reports invented zeros for the parent process** (Low, Correctness)  
The parent row is built with 0 for memory and threads, which contradicts the project rule that unknown values are never zero. "Copy JSON" before details load copies the text "null".  
_Fix:_ Use nulls; disable actions until data is ready.

**S4 · The local pipe is opened and answers even when integrations are off** (Low, Security)  
The pipe is correctly restricted to the current user and rejects remote clients, but it exists and replies "disabled" when the feature is off, and its four listeners can be held for 10 seconds each by any same-user process.  
_Fix:_ Create the pipe only while integrations are enabled; shorten the read deadline.

**S5 · Build pipeline hardening** (Low, Security)  
Actions are pinned by tag rather than commit, there is no dependency or secret scanning, and runtime packs restore without a lock file.  
_Fix:_ Pin by SHA, enable Dependabot and code scanning, commit lock files, produce an SBOM.

**S6 · The action audit log is not tamper-evident** (Low, Security)  
Any process running as the user can edit or truncate the JSONL file.  
_Fix:_ Acceptable for a per-user tool; document it, or hash-chain entries if enterprise audit is a goal.

**U9 · The tray flyout is a tool window with a title bar and scroll bar** (Low, UX)  
It does not look or behave like a Windows 11 flyout and its content is cut off at common resolutions.  
_Fix:_ Borderless, rounded, sized to content, with compact rows.

## Feature gaps

- **History you can see.** Charts for 24 hours / 7 days / 30 days with zoom; the data is stored today but only exportable.
- **Configurable alerts.** Per-metric thresholds and durations, per-app rules, Windows toast notifications with actions.
- **Process tree and tree actions.** Parent/child view, end tree, suspend/resume, priority; per-process network and GPU use.
- **Port safety.** Flag ports reachable from the network, show the firewall state, copy/open/end from the row.
- **Per-device detail.** Every fixed volume, per-adapter network with virtual adapters separated, GPU memory and temperature where drivers expose it.
- **Projects that work without path luck.** Match by working directory and process ancestry, not only executable path or absolute arguments.
- **Agent and container state.** Running/idle state for agent sessions by matching processes; container CPU/memory, restart loops, Compose grouping.
- **Tray.** Optional live meter icon, global hotkey, quick actions.
- **CLI.** Human-readable tables on a terminal with JSON on request; shell completion.
- **Enterprise.** Signed MSI with silent install, Group Policy/registry policy to lock integrations and command-line access, ARM64 build, auto-update with channel control, SBOM, diagnostics bundle, localisation.

## Interface direction

A new direction, not a polish of the current one. The current layout cannot carry tables, an inspector or history charts. The prototype keeps what is good about Pulse today (per-metric colours, honest "unavailable" states, local-only stance) and changes the structure:

- Grouped navigation rail replaces fifteen pills; hardware that is absent is hidden.
- Live area charts with stable scales replace bar sparklines; history gets its own charts.
- One table component (sort, filter, keyboard, order pauses while you interact) serves apps, ports, projects, containers and history.
- A docked inspector with live values replaces pop-up windows; ending a process is an inline two-step confirmation.
- Toasts and inline states replace message boxes; settings apply instantly and alert thresholds are adjustable.
- Command palette (Ctrl+K), compact tray flyout, light/dark/system themes with checked contrast, layouts down to 400px.

## Technology recommendation

| Option | What it is | For | Against |
|---|---|---|---|
| Rust engine + Tauri 2 shell (recommended) | Engine and CLI in Rust; UI in web technology hosted by WebView2 (preinstalled on Windows 11). | Engine idles at tens of MB and can drop the UI process entirely while in the tray. The prototype becomes the production UI. Installer, signing hooks and auto-update come with the toolchain. CLI/MCP becomes a ~3 MB native exe with instant start. Chromium accessibility is strong. | Two languages. WebView2 uses 100–150 MB while the window is open. Kill-guard and collector code must be ported with care. |
| Stay on C# / WPF, restructure | Keep Core; rebuild the desktop project with view models and themed controls. | Lowest risk and fastest to a better UI. Existing tests keep working. | Keeps the ~165 MB footprint and 150 MB+ self-contained download, no built-in installer/updater, and every control must be restyled by hand to look current. |
| C# + WinUI 3 | Keep Core; new UI on Windows App SDK. | Native Fluent controls and materials. | Tray, flyout and unpackaged deployment need workarounds; similar footprint to WPF; Core still not trimmed. |
| Rust + native toolkit (Slint, egui) | Everything in Rust, no web view. | Smallest footprint. | Weaker accessibility and text handling today; far more custom work to reach a premium look. |

The collectors are already thin wrappers over Win32 APIs, so .NET adds little to the engine and costs most of the footprint. The UI needs a rebuild in any case. Doing both once, behind the existing pipe protocol, is less total work than polishing WPF and migrating later. If time to a better-looking release matters more than footprint and distribution, stay on WPF.

## Plan

Durations are rough estimates for one engineer.

### Phase 0 · Stabilise what ships today (1–2 weeks)

On the current C#/WPF code, regardless of the stack decision.

- Fix B2, B3, B4, B5, B7, B9, B12, B13, S4
- Unit tests for accounting and threshold logic
- Record contract snapshots of every IPC/CLI/MCP operation

**Exit:** 0.2.1 release; contract snapshots checked in

### Phase 1 · Build the regression net (1 week)

Everything later is measured against this.

- Contract tests replay the snapshots against any host
- Kill-guard matrix (system, service, other-user, self, ancestor, reused PID)
- Performance budget in CI: hidden-to-tray CPU and memory
- Screenshot baselines for light, dark, high contrast at 100/150/200%

**Exit:** CI fails on any contract, guard or budget change

### Phase 2 · Engine and CLI in Rust (4–6 weeks)

Skipped if you stay on C#; replaced by view-model restructuring (about 2 weeks).

- Port collectors one at a time behind the same pipe protocol (v2)
- Run C# and Rust hosts side by side and diff snapshots within tolerances
- Ship the Rust CLI/MCP first, against the existing desktop host
- History: batched writes, roll-ups, migrations (B8, B9)

**Exit:** Parity report green on x64 and ARM64; idle under 0.5% CPU and 40 MB

### Phase 3 · New interface from the prototype (4–6 weeks)

Views land in order of use.

- Design tokens and components: table, chart, inspector, toast, switch
- Overview → Apps & processes + inspector → Ports → metric pages → History → Settings → tray flyout
- Keyboard map, screen-reader pass (Narrator, NVDA), high contrast, reduced motion, 200% scaling
- First-run and empty states for every opt-in feature

**Exit:** Accessibility audit passes; no finding in this review reproduces

### Phase 4 · Features (4–6 weeks)

Ordered by value to a developer audience.

- History charts and configurable alerts
- Port exposure insights and row actions
- Process tree and tree actions
- All volumes, per-adapter network, catalog signatures
- Projects by working directory; agent and container state

**Exit:** Each feature ships with contract and UI tests

### Phase 5 · Distribution and enterprise (2–3 weeks)

Needs a code-signing certificate from you.

- Signed installer, auto-update, winget
- Policy keys to lock integrations and command-line access
- SBOM, pinned CI actions, dependency scanning
- Clean-machine install/upgrade/uninstall matrix

**Exit:** 1.0 release candidate

## How regressions are prevented

- The pipe protocol is the seam. Every CLI, MCP and IPC operation gets a recorded contract; old and new hosts must produce the same shape.
- Old and new collectors run side by side on the same machine and are diffed within stated tolerances before the old one is removed.
- The process-action guard has its own test matrix and is ported last, with no behaviour change.
- The current WPF app stays shippable until the replacement passes every gate.
- Screenshot, accessibility and performance budgets run in CI on Windows.

## Delivery sessions

Decision (2026-11-28): Rust engine + Tauri 2 shell. Work runs in at most five separate sessions, each on its own branch cut from the previous one, coordinated from a manager session.

| # | Session | Plan phases | Branch |
|---|---|---|---|
| 1 | Stabilise and build the regression net | 0 + 1 | `phase/1-stabilise` |
| 2 | Rust engine, CLI and MCP | 2 | `phase/2-engine` |
| 3 | Tauri interface from the prototype | 3 | `phase/3-interface` |
| 4 | Features, installer, updates, enterprise policy | 4 + 5 | `phase/4-features` |
| 5 | Repository cleanup and launch | cleanup | `phase/5-launch` |

Scope change for session 1: because the WPF interface will be replaced, phase 0 fixes only defects whose logic carries into the Rust engine or that make 0.2.x unsafe to run (B2, B3, B9, B12, B13, S4, plus B8 if cheap). WPF-only interface rework (B1, B4–B7, B11, B14, B15, U1–U9) is not done in WPF; those findings are acceptance criteria for session 3.
