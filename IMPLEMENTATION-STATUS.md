# Implementation status

Created in the new `vitals-windows` folder. The original plan is in `../vitals-analysis/WINDOWS-IMPLEMENTATION-PLAN.md`.

**Deliverable (1.0.0-rc.1): release candidate with per-user and per-machine installers, updates and policy; unsigned until a certificate exists.** Session 4 status is summarised in [docs/APP.md](docs/APP.md#10-features-session-4) and [docs/RELEASE.md](docs/RELEASE.md); the table below is the original plan's view, updated where session 4 changed it. The original multi-milestone plan is not fully complete. Native collectors, desktop UI, shared integration contracts and guarded interactive actions are implemented; release and hardware acceptance gates remain.

| Plan area | Delivered | Remaining |
|---|---|---|
| Reference/feasibility | Original REA analysis and screenshot brief applied; native Windows prototypes | Mac runtime contracts and unseen views remain unavailable |
| Collector foundation | Native process-instance identity, CPU/memory/I/O, per-core/physical disk/GPU counters, network/battery, owned scheduler, explicit private local pipe | Larger processor-group/ARM64 matrix and deeper package/helper identity rules |
| Usable desktop | Dashboard, flyouts, app ranking/filter/sort, process inspector, ports, settings, history, CSV/PNG, themes | Full keyboard/screen-reader/high-contrast/DPI matrix and extended daily-use trials |
| Developer workflows | Explicit root/path associations, opt-in absolute argument matching, Codex/Claude session metadata, opt-in Docker inventory (pipe owner verified), UTC app history with bucketed ranges, sustained-threshold insights and opt-in notifications with cooldown | Gemini logs and idle-server detection. (1.0 added: working-folder and parent-process project matching, agent running/idle state, container CPU/memory and Compose grouping, minute/hour roll-ups, configurable alert rules.) |
| Integrations/actions | JSON/CSV/watch CLI with limit/filter/hours, compact `status` with staleness/health, full `snapshot`, concurrent IPC listeners, stdio MCP read-only annotated tools derived from host contracts (protocol negotiation up to 2025-06-18), exact identity serialization, action assessment, guarded UI close/force and audit | Flexible period/filter/paging contracts beyond current bounds; CLI/MCP mutation intentionally unavailable until equivalent interactive authority is defined |
| Extended desktop | Busiest GPU engine, playback session controls, classic Bluetooth enumeration, dark/system theme, PNG export | Per-process GPU accounting, BLE battery data, advanced customization. (1.0 added zoomable history with per-app hourly history.) |
| Distribution | Self-contained portable x64 build, per-user copy installer with backups and rollback, uninstaller, opt-in sign-in startup, app/tray icon, single-source version, NuGet audit enabled | Code signing (CI is ready; needs a certificate or Azure Trusted Signing), a published release with an updater key, physical-machine and ARM64 install matrix. (1.0 added: NSIS and MSI installers tested silently in CI including the 0.2.1 upgrade, updater, Group Policy, SBOM, winget draft, release workflow.) |

Optional NPU, universal sensors/fan writes, AI account quota and reliable per-app watts remain unsupported, as scoped in the original plan. No synthetic readings substitute for them.

The implementation keeps sensitive command-line/session reading behind explicit settings, stores no ambient environments, uses original UI code/assets, and contacts no service other than GitHub Releases for update checks (once a day, off with one switch or by policy). The installer test runs on disposable CI runners, where it installs into the runner account's real profile.

See [VALIDATION.md](VALIDATION.md) for actual checks, performance measurement limits and outstanding acceptance work. Preview binaries are unsigned; a real publisher certificate is needed for a signed release.
