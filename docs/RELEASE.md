# Installers, updates, signing and policy (phase 5)

## Installers

`packaging/Build-Installers.ps1 -Target <x86_64|aarch64>-pc-windows-msvc` builds both installers with the Tauri bundler.

| | Per-user setup (default) | Per-machine MSI |
|---|---|---|
| File | `Pulse_<version>_<arch>-setup.exe` (NSIS) | `Pulse_<msi-version>_<arch>_en-US.msi` (WiX) |
| Installs to | `%LOCALAPPDATA%\Pulse` | `%ProgramFiles%\Pulse` |
| Elevation | none | required |
| Silent | `setup.exe /S` | `msiexec /i Pulse.msi /qn ALLUSERS=1` |
| Silent uninstall | `"%LOCALAPPDATA%\Pulse\uninstall.exe" /S` (add `/DELETEAPPDATA` to also remove settings and history) | `msiexec /x Pulse.msi /qn` |
| Start menu | `Pulse.lnk` (per user) | `Pulse.lnk` (all users) |

Both contain `pulse-app.exe` and the CLI `pulse.exe`, and give the Start menu shortcut the app identity `app.pulse.windows`, which Windows needs to show Pulse's notifications. A build that was not installed shows alerts inside Pulse only.

**MSI version.** MSI product versions cannot carry a pre-release label, so the MSI of `1.0.0-rc.1` is version `0.99.1` (`bundle.windows.wix.version` in `tauri.conf.json`), which sorts before `1.0.0`. Remove that override for `1.0.0` so the MSI takes the product version. The MSI upgrade code is fixed (`6c1d4f0e-5d2b-4a6f-9b1e-7a3c2e9d4f10`); never change it.

**Uninstall.** Removes the program files, shortcuts and the sign-in entry (`HKCU\…\Run` value `PulseWindows`) when it starts the installed app. The per-machine MSI removes the entry of the person who runs the uninstall; other people's entries point at a missing file and do nothing. Settings, history and logs in `%LOCALAPPDATA%\PulseWindows` are kept unless the per-user uninstaller is asked to delete app data.

**Upgrade from 0.2.1** (the PowerShell install in `%LOCALAPPDATA%\Programs\PulseWindows`). The setup closes a running `Pulse.Desktop.exe` (it holds the instance lock). On its first start, an installed 1.0 app points the `PulseWindows` Run value at itself if it pointed into the old folder, deletes the `Pulse Windows` Start menu shortcut and deletes the old folder (only with its `pulse-install.json` marker, and only when nothing from it is running; otherwise it explains and retries next start). It reports what it did once. The data root is read in place: `settings.json` keeps every 0.2.1 value (new 1.0 fields take defaults) and `history.db` is migrated in place. Code: `crates/pulse-app/src/legacy.rs`, `packaging/nsis/hooks.nsh`, `packaging/wix/pulse.wxs`.

## Code signing

There is no certificate yet. CI signs only when secrets exist; otherwise every artifact is unsigned and nothing fails. `packaging/sign/Sign-File.ps1` is used as Tauri's `signCommand` (app, CLI sidecar, NSIS setup and uninstaller, MSI) and for the CLI shipped on its own. Add the secrets under **Settings › Secrets and variables › Actions**. With both kinds present, Azure is used.

**Azure Trusted Signing (Artifact Signing)**, recommended:

| Secret | Value |
|---|---|
| `AZURE_TENANT_ID` | Directory (tenant) ID of the app registration |
| `AZURE_CLIENT_ID` | Application (client) ID |
| `AZURE_CLIENT_SECRET` | A client secret of that app registration |
| `AZURE_SIGNING_ENDPOINT` | The account's region endpoint, for example `https://eus.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT` | Trusted Signing account name |
| `AZURE_SIGNING_PROFILE` | Certificate profile name |

Give the app registration the **Trusted Signing Certificate Profile Signer** role on the certificate profile. The workflows install `Microsoft.Trusted.Signing.Client` 1.0.95 for the `signtool /dlib` plug-in.

**A code-signing certificate file (.pfx)**:

| Secret | Value |
|---|---|
| `WINDOWS_CERTIFICATE` | The .pfx file, base64-encoded (`[Convert]::ToBase64String([IO.File]::ReadAllBytes('cert.pfx'))`) |
| `WINDOWS_CERTIFICATE_PASSWORD` | Its password |

The workflow decodes it into the runner's temporary folder. Hardware-token (EV) certificates cannot be used this way; use Azure Trusted Signing instead.

## Updates

The app checks GitHub Releases once a day when **Check for updates** is on (default) and installs only when the person chooses **Install and restart**. Every download is verified against the public key embedded in the app before it runs. Code: `crates/pulse-app/src/updates.rs`, `install_update` in `app.rs`.

- **Stable** reads `https://github.com/yomiade1/pulse/releases/latest/download/latest.json` (GitHub's latest release excludes pre-releases).
- **Beta** lists recent releases through the GitHub API and uses the `latest.json` of the newest published one, pre-releases included.
- Policy can turn updates off or pin the channel. A per-machine MSI install updates with the MSI (elevation prompt); organisations that deploy the MSI usually set `DisableUpdates`.

**Updater key (one time, by the owner).**

1. On your own machine: `npx @tauri-apps/cli signer generate -w pulse-updater.key` and choose a password. This writes `pulse-updater.key` (private) and `pulse-updater.key.pub` (public).
2. Add repository **secrets** `TAURI_SIGNING_PRIVATE_KEY` (the content of `pulse-updater.key`) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
3. Put the content of `pulse-updater.key.pub` in `crates/pulse-app/tauri.conf.json` at `plugins.updater.pubkey` and commit it (it is public), or set it as the repository **variable** `PULSE_UPDATER_PUBKEY`, which the release build embeds.
4. Keep the private key offline as well. Losing it means installed copies can no longer be updated automatically; leaking it lets someone who can also publish releases ship updates.

Without the key, release builds embed an empty public key: the app then says it cannot install updates, and the release has no `latest.json`.

## Release

`.github/workflows/release.yml` runs only when a tag `vX.Y.Z` or `vX.Y.Z-pre` is pushed, and checks the tag equals the workspace version. It builds both architectures (signed when possible), runs the install/upgrade/uninstall test on x64, generates SBOMs, and creates a **draft** release with: both installers per architecture and their `.sig` files, `latest.json` (when the updater key exists), the CLI per architecture, `SHA256SUMS.txt`, `sbom-cyclonedx.zip`, `pulse-policy-templates.zip` and `winget-manifests.zip`. A tag with a pre-release part makes a pre-release. Review the draft, then publish it; stable clients see it once it is published and not marked pre-release.

To release: bump `version` in `Cargo.toml` and `crates/pulse-app/ui/package.json`, update `CHANGELOG`/notes in `packaging/release/NOTES.md`, merge, then `git tag v1.0.0-rc.1 && git push origin v1.0.0-rc.1`.

## Group Policy

Templates: `packaging/policy/Pulse.admx` and `en-US/Pulse.adml` (copy to `%SystemRoot%\PolicyDefinitions` or the central store). Values live in `Software\Policies\Pulse` under HKLM (Computer Configuration) or HKCU (User Configuration); a computer value wins, and an explicit computer `0` is not overridden by a user value. Pulse re-reads policy every 30 seconds.

| Value | Type | Effect |
|---|---|---|
| `DisableIntegrations` | DWORD 1 | No local pipe; CLI and MCP cannot read data |
| `DisableCommandLineAccess` | DWORD 1 | No command lines or working folders read for integrations or project matching; inspector command lines always redacted |
| `DisableUpdates` | DWORD 1 | No update checks or installs |
| `UpdateChannel` | REG_SZ `stable`/`beta` | Channel pinned |
| `DisableAgentSessions` | DWORD 1 | AI agent session provider off |
| `DisableContainers` | DWORD 1 | Docker provider off |

Policy is applied on top of the saved settings and never written into `settings.json`, so lifting a policy restores the person's own choice. Settings shows each locked control as **Managed by your organization**; About & health lists the managed settings and any value Pulse did not understand. The headless `pulse-host` applies the same policy. Code: `crates/pulse-engine/src/policy.rs`.

## Supply chain

- `sbom` CI job and the release: CycloneDX 1.5 JSON for `pulse-app`, `pulse` (CLI) and `pulse-host` per Windows target (`cargo-cyclonedx` 0.5.10), and for the frontend's production npm packages (`npm sbom`).
- Actions are pinned by commit SHA; `cargo deny` and `npm audit` run in CI.

## Diagnostics bundle

About & health › **Save diagnostics** writes `pulse-diagnostics-<UTC>.zip` to Downloads: `about.json` (versions, Windows build, install state, health, policy, update state), `error.log` (and `.1`), `action-audit.jsonl` (and `.1`), `settings.json` with project folders and app-rule names replaced, and `desktop.json` without window positions. History, command-line logs, process names and command lines are never included. Code: `crates/pulse-app/src/diagnostics.rs`.
