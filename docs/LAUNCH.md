# Launching 1.0

Steps for the repository owner, in order. Details for each are in [RELEASE.md](RELEASE.md).

## 1. Decisions

- [ ] **Licence.** Choose one and add `LICENSE` at the repository root. Then update `License:` in `packaging/winget/manifests/Pulse.Pulse.locale.en-US.yaml` (currently `Proprietary`), `copyright` in `crates/pulse-app/tauri.conf.json` (currently `Pulse contributors`), the website footer and FAQ in `marketing/index.html`, and add `license` to `[workspace.package]` in `Cargo.toml`.
- [ ] **Price and download link.** The website's **Get Pulse** button shows a "downloads open with 1.0" notice and the FAQ says pricing will be published. Replace both (`marketing/index.html`, `marketing/script.js`).
- [ ] **Publisher name.** `bundle.publisher` in `crates/pulse-app/tauri.conf.json` and `Publisher:` in the winget locale manifest are both the placeholder `Pulse`. Use the name on the signing certificate.
- [ ] **winget identifier.** `Pulse.Pulse` is a placeholder (`Publisher.Package`). Rename the three files in `packaging/winget/manifests` and change `PackageIdentifier` in each (`render.py` picks up any `*.yaml` there).
- [ ] **App identity (AUMID).** `identifier` in `tauri.conf.json` and `APP_ID` in `crates/pulse-app/src/toast.rs` are `app.pulse.windows`. Change both together, before 1.0, if you want a reverse-DNS name you own (for example `com.<yourdomain>.pulse`). Changing it after release orphans existing notification registrations and the WebView data folder.

## 2. Secrets and keys

- [ ] **Code signing.** Add either the Azure Trusted Signing secrets `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT`, `AZURE_SIGNING_PROFILE`, or a certificate file as `WINDOWS_CERTIFICATE` and `WINDOWS_CERTIFICATE_PASSWORD`.
- [ ] **Updater key.** Generate the key pair (`npx @tauri-apps/cli signer generate -w pulse-updater.key`) and add secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`. Keep an offline copy of the private key.
- [ ] **Updater public key.** Put the content of `pulse-updater.key.pub` in `plugins.updater.pubkey` in `crates/pulse-app/tauri.conf.json` and commit it, or set the repository variable `PULSE_UPDATER_PUBKEY`.
- [ ] Push any commit and check that the `app-windows` CI job reports signed installers.

## 3. Version 1.0.0

- [ ] Remove `bundle.windows.wix.version` (`0.99.1`) from `crates/pulse-app/tauri.conf.json` so the MSI takes the product version.
- [ ] Set `version = "1.0.0"` in `Cargo.toml` and `"version": "1.0.0"` in `crates/pulse-app/ui/package.json`; run `cargo update -w` and `npm install --package-lock-only` in `crates/pulse-app/ui` so the lock files follow.
- [ ] Add a `1.0.0` entry to `CHANGELOG.md` and update `packaging/release/NOTES.md`.
- [ ] Merge to `main` with every CI job green.

## 4. Manual checks on real hardware

CI cannot do these; run them on the signed release candidate built from the final commit (the `Pulse-Windows-x64` and `Pulse-Windows-arm64` CI artifacts):

- [ ] Narrator and NVDA: navigation rail, tables, inspector, end-process confirmation, settings, the close explanation, the flyout.
- [ ] Windows high-contrast themes (Aquatic, Desert) on a real display.
- [ ] Tray icon: left-click toggles the flyout, it sits next to the clock on a bottom, top and side taskbar, Escape closes it, right-click menu.
- [ ] Two monitors with different scaling (100% and 150% or 200%): window placement is remembered per monitor; the flyout opens on the monitor with the cursor.
- [ ] A Windows notification appears for an alert and **Open** goes to the right view (installed build).
- [ ] A standard, non-elevated account: install with the per-user setup, sign-in start after signing out and in, `pulse status`, `awake` reports that it needs elevation.
- [ ] An ARM64 device: install, open every view, CLI and MCP.
- [ ] Docker Desktop running containers, an audio device (volume per app), Bluetooth devices.
- [ ] Group Policy: apply each setting from the ADMX templates with the policy editor and check Settings shows **Managed by your organization**.
- [ ] Upgrade a real 0.2.1 installation and check settings and history are kept.
- [ ] Updates: install 1.0.0-rc.1, publish the next build as a pre-release on the Beta channel, and update through **Install and restart**.

## 5. Release

- [ ] `git tag v1.0.0 && git push origin v1.0.0`.
- [ ] Wait for `.github/workflows/release.yml`; review the draft release (installers, `.sig` files, `latest.json`, CLI, `SHA256SUMS.txt`, SBOMs, policy templates, winget manifests) and the notes.
- [ ] Publish the release. Stable clients see it within a day.
- [ ] Submit the rendered manifests from `winget-manifests.zip` to `microsoft/winget-pkgs` after `winget validate` and a test install on a clean machine.
- [ ] Publish the website (`marketing/`) wherever it will be hosted.
