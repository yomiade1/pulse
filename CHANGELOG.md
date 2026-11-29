# Changelog

## 1.0.0-rc.1

The first release candidate of Pulse 1.0: a new desktop app, a faster engine, installers and automatic updates. Upgrading from 0.2.1 keeps your settings and history.

### New

- **A new app.** Grouped navigation, a command palette (Ctrl+K), a docked inspector with live values, and settings that apply as you change them. Every view works from the keyboard and in light, dark and high-contrast themes.
- **Notification area.** Closing the window keeps Pulse monitoring in the tray; the first time, Pulse says so. Click the icon for a quick view next to the clock. A closed window uses no WebView memory.
- **Ports.** A firewall column shows whether Windows Firewall lets other devices reach each port, and exposure on the Overview is based on it. Copy an address, open a local port in the browser or jump to its process.
- **Process tree.** See which process started which, and end a whole tree after confirming with its name. Any protected member stops the whole request.
- **History.** Drag across a chart to zoom, step earlier or later, and see per-app CPU by the hour. Long ranges load quickly from minute and hour roll-ups.
- **Alerts.** Choose CPU and memory thresholds and how long they must last, free-space limits per drive, per-app rules and a quiet period. Alerts appear as Windows notifications with an **Open** button.
- **Developer views.** Coding-agent sessions show whether each agent is running or idle. Containers show CPU, memory and their Compose project. Projects can also match processes by working folder (opt-in).
- **All drives and honest network totals.** Every fixed volume is listed; virtual adapters (VPN, WSL, Hyper-V) are labelled and left out of the totals.
- **CLI.** Aligned tables on a terminal, JSON when piped or with `--json`, `--name=value` options, and PowerShell tab completion (`pulse completion powershell`).
- **Installers and updates.** A per-user setup and a per-machine MSI for x64 and ARM64. Pulse checks for updates daily (Stable or Beta) and installs only when you choose.
- **Administration.** Group Policy templates to turn off integrations, command-line access, agent sessions, containers or updates, or to pin the update channel. About & health saves a diagnostics bundle without history or command lines.

### Changed

- Command lines returned to the CLI and MCP have obvious secrets replaced by `[redacted]` (turn off **Hide secrets in command lines** to see them in full), and every read is logged.
- Text from other programs is cleaned of control characters and capped in length, and MCP tools mark it as untrusted.
- The local pipe exists only while command line and MCP access is on.
- The `agents` MCP tool description now explains the running, idle, not running and unknown states.
- When Pulse cannot be reached, the CLI and MCP now say to start Pulse and turn on **Command line and MCP access**.
- App CPU no longer goes blank when one of the app's processes has just started.
- A damaged settings file or history database is recovered automatically, and Pulse tells you what happened.

### Fixed

- The quick view's charts drew as solid black shapes instead of tinted lines.

### Removed

- The 0.2.1 PowerShell installer and portable ZIP. Use the setup or the MSI; the setup migrates an existing 0.2.1 install.
