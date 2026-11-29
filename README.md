# Pulse

A system monitor for Windows, built for people who write software. Pulse groups every process by app, shows which ports are listening and whether the network can reach them, keeps a local history, and follows your projects, containers and coding-agent sessions. A read-only command line and MCP server let scripts and assistants ask the same questions. Everything stays on your PC.

![Pulse overview](marketing/assets/pulse-overview.png)

## Features

- **Overview and live metrics.** CPU (per core), memory, GPU, every fixed drive, network (virtual adapters labelled and kept out of totals) and battery, with charts and a **Needs attention** panel.
- **Apps and processes.** Processes grouped by app, a process tree, and a docked inspector with path, parent, version, architecture and signature. The command line is read only when you ask, with obvious secrets hidden.
- **Guarded actions.** Close a window or end a process or process tree after Pulse re-checks identity, ownership and protected processes. Force needs the exact name typed. See [docs/KILL-GUARD.md](docs/KILL-GUARD.md).
- **Ports.** TCP listeners and UDP bindings with their process, reachability and the Windows Firewall verdict.
- **Developer views.** Projects (processes under your project folders), containers (Docker Desktop, opt-in) and coding-agent sessions (Claude Code and Codex session metadata, opt-in; prompts are never read).
- **History and alerts.** Minute and hour roll-ups kept for 7 days by default (up to 365), zoomable charts, per-app usage, CSV export, and configurable alerts as Windows notifications.
- **Notification area.** Closing the window keeps Pulse monitoring in the tray; click the icon for a quick view.
- **CLI and MCP.** `pulse` prints tables on a terminal and JSON when piped; `pulse --mcp` is a stdio MCP server with 13 read-only tools.
- **Administration.** Per-user and per-machine installers, signed updates from GitHub Releases, and Group Policy templates.

## Install

Download from [Releases](https://github.com/yomiade1/pulse/releases):

- `Pulse_<version>_<arch>-setup.exe` installs for the current user without administrator rights.
- `Pulse_<version>_<arch>_en-US.msi` installs for every user: `msiexec /i <file> /qn ALLUSERS=1`.

Both include the `pulse` CLI and work on Windows 10 (1809) or later, x64 and ARM64. Upgrading from Pulse 0.2.1 keeps settings and history. Deployment, policy and uninstall options are in [docs/ADMINISTRATION.md](docs/ADMINISTRATION.md).

## Privacy

- No account, telemetry or cloud service. Readings, history and logs stay in `%LOCALAPPDATA%\PulseWindows`.
- The only internet request is the daily update check to GitHub Releases, which can be turned off in Settings or by policy. Updates install only when you choose, and every download is verified against the key embedded in the app.
- Optional features (CLI/MCP access, command-line access, working-folder matching, agent sessions, containers, alerts) are off until you turn them on.
- The local pipe accepts only your Windows account, and exists only while CLI and MCP access is on. Command lines need a separate permission, and every read is logged to `command-line-access.jsonl`.
- History stores readings and app names, never command lines or environment variables.

## CLI and MCP

Turn on **Settings › Command line and MCP access**, then:

```powershell
pulse status
pulse top --limit 10
pulse ports --filter 3000
pulse processes --filter node --csv
pulse completion powershell | Out-String | Invoke-Expression
```

For an MCP client, run `pulse.exe --mcp` (per-user install: `%LOCALAPPDATA%\Pulse\pulse.exe`). The full command, option, exit-code and tool reference is in [docs/CLI.md](docs/CLI.md).

## Building from source

Requirements: Windows 10 or 11, the Rust toolchain pinned in `rust-toolchain.toml` (with the MSVC build tools), Node.js 22, and WebView2 (included with Windows 11).

```powershell
cd crates\pulse-app\ui; npm ci; npm run build; cd ..\..\..
cargo build --release -p pulse-app -p pulse-cli
.\target\release\pulse-app.exe
```

For interface work, `npm run build:mock && npm run preview:mock` in `crates/pulse-app/ui` serves the frontend in a browser at http://127.0.0.1:4173 with recorded example data. `packaging\Build-Installers.ps1 -Target x86_64-pc-windows-msvc -Out artifacts\installers` builds the installers.

The workspace also builds and tests on Linux, which CI uses for the portable logic; Win32 code is behind `cfg(windows)` and the app builds as a stub there. How to run each test suite is in [docs/TESTING.md](docs/TESTING.md).

## Documentation

| Document | Contents |
|---|---|
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Crates, threads, the desktop app, data formats and compatibility |
| [docs/CLI.md](docs/CLI.md) | CLI commands, output modes, exit codes and MCP tools |
| [docs/ADMINISTRATION.md](docs/ADMINISTRATION.md) | Installers, upgrades, Group Policy, data locations, diagnostics |
| [docs/KILL-GUARD.md](docs/KILL-GUARD.md) | The rules for ending processes |
| [docs/TESTING.md](docs/TESTING.md) | Test suites, what CI covers, known limitations |
| [docs/RELEASE.md](docs/RELEASE.md) | Signing, the updater key and the release workflow |
| [tests/contracts/README.md](tests/contracts/README.md) | The IPC and MCP contract |
| [CHANGELOG.md](CHANGELOG.md) | Release notes |
| [CONTRIBUTING.md](CONTRIBUTING.md) · [SECURITY.md](SECURITY.md) | Contributing and reporting vulnerabilities |
