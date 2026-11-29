# Installing and managing Pulse

## Installers

| | Per-user setup (recommended) | Per-machine MSI |
|---|---|---|
| File | `Pulse_<version>_<arch>-setup.exe` (NSIS) | `Pulse_<version>_<arch>_en-US.msi` (WiX) |
| Installs to | `%LOCALAPPDATA%\Pulse` | `%ProgramFiles%\Pulse` |
| Administrator rights | not needed | required |
| Silent install | `setup.exe /S` | `msiexec /i Pulse.msi /qn ALLUSERS=1` |
| Silent uninstall | `"%LOCALAPPDATA%\Pulse\uninstall.exe" /S` (add `/DELETEAPPDATA` to remove settings and history too) | `msiexec /x Pulse.msi /qn` |
| Start menu | `Pulse` (current user) | `Pulse\Pulse` (all users) |

Both contain `pulse-app.exe` and the CLI `pulse.exe`, and register the app identity `app.pulse.windows` on the Start menu shortcut, which Windows needs to show Pulse's notifications. A copy that was not installed shows alerts inside the app only. The setup installs the WebView2 runtime if it is missing (Windows 11 includes it).

**Uninstall** removes the program files, shortcuts and the sign-in entry (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `PulseWindows`) when it points at the installed app. The MSI removes the entry of the person who runs the uninstall; other people's entries point at a missing file and do nothing. Settings, history and logs are kept unless the per-user uninstaller is given `/DELETEAPPDATA`.

**Upgrading from Pulse 0.2.1** (the earlier PowerShell install in `%LOCALAPPDATA%\Programs\PulseWindows`): the setup closes a running `Pulse.Desktop.exe`. On its first start, the new app points the sign-in entry at itself if it pointed at the old folder, removes the old `Pulse Windows` shortcut and deletes the old folder (only if it holds its `pulse-install.json` marker and nothing from it is running; otherwise it says so and retries at the next start). Settings and history are read in place and the history database is migrated. Code: `crates/pulse-app/src/legacy.rs`, `packaging/nsis/hooks.nsh`, `packaging/wix/pulse.wxs`.

## Updates

When **Check for updates** is on (the default), Pulse checks GitHub Releases once a day and offers **Install and restart**; nothing installs without that click. Each download is verified against the public key embedded in the app before it runs.

- **Stable** follows the latest published release.
- **Beta** also includes pre-releases.
- A per-machine MSI install updates through the MSI and asks for elevation. Organisations that deploy the MSI usually turn updates off by policy and deploy new versions themselves.

## Group Policy

Templates: `packaging/policy/Pulse.admx` and `en-US/Pulse.adml` (copy them to `%SystemRoot%\PolicyDefinitions` or the central store; also attached to each release as `pulse-policy-templates.zip`). Values live in `Software\Policies\Pulse` under HKLM (Computer Configuration) or HKCU (User Configuration). A computer value wins, and an explicit computer `0` is not overridden by a user value. Pulse re-reads policy every 30 seconds.

| Value | Type | Effect |
|---|---|---|
| `DisableIntegrations` | DWORD 1 | No local pipe; the CLI and MCP cannot read data |
| `DisableCommandLineAccess` | DWORD 1 | No command lines or working folders are read for integrations or project matching; the inspector always redacts command lines |
| `DisableUpdates` | DWORD 1 | No update checks or installs |
| `UpdateChannel` | REG_SZ `stable` or `beta` | The update channel is fixed |
| `DisableAgentSessions` | DWORD 1 | Coding-agent sessions are off |
| `DisableContainers` | DWORD 1 | The Docker provider is off |

Policy is applied on top of the saved settings and never written into `settings.json`, so lifting a policy restores the person's own choice. Settings marks each locked control **Managed by your organization**, and About & health lists the managed settings and any value Pulse did not understand. Code: `crates/pulse-engine/src/policy.rs`.

## Data and files

| Path | Contents |
|---|---|
| `%LOCALAPPDATA%\PulseWindows\settings.json` (and `.bak`) | Settings |
| `…\desktop.json` | Window placement per monitor and whether the close explanation was shown |
| `…\history.db` | History (SQLite), kept for the configured retention (7 days by default, up to 365) |
| `…\error.log` | Errors, rotated at 1 MiB |
| `…\action-audit.jsonl` | Every request to end a process and its result |
| `…\command-line-access.jsonl` | Every command-line read and project scan that read command lines or working folders |

Set `PULSE_DATA_DIR` to an absolute path to use another folder (useful for testing). `pulse-app.exe --background` starts in the notification area (this is what **Start Pulse when I sign in** runs); `pulse-app.exe --quit` asks a running copy to quit.

## Diagnostics

About & health › **Save diagnostics** writes `pulse-diagnostics-<UTC>.zip` to Downloads with `about.json` (versions, Windows build, install state, health, policy, update state), `error.log`, `action-audit.jsonl`, `settings.json` with project folders and app-rule names replaced, and `desktop.json` without window positions. History, command-line logs, process names and command lines are never included. Code: `crates/pulse-app/src/diagnostics.rs`.
