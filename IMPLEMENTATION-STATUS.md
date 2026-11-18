# Implementation status

Created in the new `vitals-windows` folder. The original plan is in `../vitals-analysis/WINDOWS-IMPLEMENTATION-PLAN.md`.

**Deliverable: runnable Windows x64 preview, not a finished parity/release claim.** The original multi-milestone plan is not fully complete. Native collectors, desktop UI, shared integration contracts and guarded interactive actions are implemented; release and hardware acceptance gates remain.

| Plan area | Delivered | Remaining |
|---|---|---|
| Reference/feasibility | Original REA analysis and screenshot brief applied; native Windows prototypes | Mac runtime contracts and unseen views remain unavailable |
| Collector foundation | Native process-instance identity, CPU/memory/I/O, per-core/physical disk/GPU counters, network/battery, owned scheduler, explicit private local pipe | Larger processor-group/ARM64 matrix and deeper package/helper identity rules |
| Usable desktop | Dashboard, flyouts, app ranking/filter/sort, process inspector, ports, settings, history, CSV/PNG, themes | Full keyboard/screen-reader/high-contrast/DPI matrix and extended daily-use trials |
| Developer workflows | Explicit root/path associations, opt-in absolute argument matching, Codex/Claude session metadata, opt-in Docker inventory (pipe owner verified), UTC app history with bucketed ranges, sustained-threshold insights and opt-in notifications with cooldown | Verified ancestry/project grouping, agent active-state adapters, Gemini logs, container stats/Compose grouping, idle servers and long-range rollups |
| Integrations/actions | JSON/CSV/watch CLI with limit/filter/hours, compact `status` with staleness/health, full `snapshot`, concurrent IPC listeners, stdio MCP read-only annotated tools derived from host contracts (protocol negotiation up to 2025-06-18), exact identity serialization, action assessment, guarded UI close/force and audit | Flexible period/filter/paging contracts beyond current bounds; CLI/MCP mutation intentionally unavailable until equivalent interactive authority is defined |
| Extended desktop | Busiest GPU engine, playback session controls, classic Bluetooth enumeration, dark/system theme, PNG export | Per-adapter/process GPU accounting, BLE battery data, advanced customization and zoomable history charts |
| Distribution | Self-contained portable x64 build, per-user copy installer with backups and rollback, uninstaller, opt-in sign-in startup, app/tray icon, single-source version, NuGet audit enabled | Code signing (needs a publisher certificate), managed updater or runtime servicing channel, clean-machine installation/recovery/uninstall and full hardware release matrix |

Optional NPU, universal sensors/fan writes, AI account quota and reliable per-app watts remain unsupported, as scoped in the original plan. No synthetic readings substitute for them.

The implementation keeps sensitive command-line/session reading behind explicit settings, stores no ambient environments, uses original UI code/assets and contacts no publisher service. Installer validation uses an isolated workspace destination; it does not install or configure the user's real startup environment.

See [VALIDATION.md](VALIDATION.md) for actual checks, performance measurement limits and outstanding acceptance work. Preview binaries are unsigned; a real publisher certificate is needed for a signed release.
