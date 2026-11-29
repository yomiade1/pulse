# Releasing Pulse

The owner's one-time launch steps are in [LAUNCH.md](LAUNCH.md). This document describes how signing, updates and the release workflow work.

## Versions

The version is set in two places: `version` in the root `Cargo.toml` (workspace) and `crates/pulse-app/ui/package.json`. The release workflow refuses a tag that does not match `Cargo.toml`.

MSI product versions cannot carry a pre-release label. While the version is a pre-release, `bundle.windows.wix.version` in `crates/pulse-app/tauri.conf.json` overrides the MSI version (`0.99.1` for `1.0.0-rc.1`, which sorts before `1.0.0`). Remove the override for a stable version so the MSI takes the product version. Never change the MSI upgrade code (`6c1d4f0e-5d2b-4a6f-9b1e-7a3c2e9d4f10` in `packaging/wix/pulse.wxs`).

## Code signing

CI and the release workflow sign only when signing secrets exist; without them every artifact is unsigned and nothing fails. `packaging/sign/Sign-File.ps1` is Tauri's `signCommand` (app, CLI, NSIS setup and uninstaller, MSI) and also signs the standalone CLI. Add secrets under **Settings › Secrets and variables › Actions**. If both kinds are present, Azure is used.

**Azure Trusted Signing** (recommended):

| Secret | Value |
|---|---|
| `AZURE_TENANT_ID` | Directory (tenant) ID of the app registration |
| `AZURE_CLIENT_ID` | Application (client) ID |
| `AZURE_CLIENT_SECRET` | A client secret of that app registration |
| `AZURE_SIGNING_ENDPOINT` | The account's region endpoint, for example `https://eus.codesigning.azure.net` |
| `AZURE_SIGNING_ACCOUNT` | Trusted Signing account name |
| `AZURE_SIGNING_PROFILE` | Certificate profile name |

Give the app registration the **Trusted Signing Certificate Profile Signer** role on the certificate profile. The workflows install `Microsoft.Trusted.Signing.Client` 1.0.95 for the `signtool /dlib` plug-in.

**A code-signing certificate file (.pfx):**

| Secret | Value |
|---|---|
| `WINDOWS_CERTIFICATE` | The .pfx file, base64-encoded (`[Convert]::ToBase64String([IO.File]::ReadAllBytes('cert.pfx'))`) |
| `WINDOWS_CERTIFICATE_PASSWORD` | Its password |

Hardware-token (EV) certificates cannot be used this way; use Azure Trusted Signing instead.

## Updater key

Updates are verified with a minisign key pair. Create it once, on a trusted machine:

1. `npx @tauri-apps/cli signer generate -w pulse-updater.key` and choose a password. This writes `pulse-updater.key` (private) and `pulse-updater.key.pub` (public).
2. Add repository **secrets** `TAURI_SIGNING_PRIVATE_KEY` (the content of `pulse-updater.key`) and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`.
3. Put the content of `pulse-updater.key.pub` in `crates/pulse-app/tauri.conf.json` at `plugins.updater.pubkey` and commit it, or set it as the repository **variable** `PULSE_UPDATER_PUBKEY`, which the release build embeds.
4. Keep an offline copy of the private key. Losing it means installed copies can no longer update automatically; leaking it lets anyone who can also publish releases ship updates.

Without the key, release builds embed an empty public key: the app says it cannot install updates, and the release has no `latest.json`.

The app reads `https://github.com/yomiade1/pulse/releases/latest/download/latest.json` on the Stable channel; on Beta it lists recent releases through the GitHub API and uses the newest published one, pre-releases included. Code: `crates/pulse-app/src/updates.rs`.

## Release workflow

`.github/workflows/release.yml` runs only when a tag `vX.Y.Z` or `vX.Y.Z-label` is pushed. It builds both architectures (signed when possible), runs the install, upgrade and uninstall test on x64, generates SBOMs, and creates a **draft** GitHub release containing:

- both installers per architecture and their `.sig` files, and `latest.json` (when the updater key exists);
- the CLI per architecture (`pulse-x64.exe`, `pulse-arm64.exe`);
- `SHA256SUMS.txt`, `sbom-cyclonedx.zip`, `pulse-policy-templates.zip` and `winget-manifests.zip`.

A tag with a pre-release label makes a pre-release. The release notes come from `packaging/release/NOTES.md`. Review the draft, then publish it; Stable clients see it once it is published and not marked as a pre-release.

To release:

1. Update `version` in `Cargo.toml` and `crates/pulse-app/ui/package.json` (and run `cargo update -w` so `Cargo.lock` follows).
2. Add the release to `CHANGELOG.md` and update `packaging/release/NOTES.md`.
3. Merge to `main` with CI green.
4. `git tag vX.Y.Z && git push origin vX.Y.Z`, then review and publish the draft release.

## winget

`packaging/winget` holds a draft multi-file manifest. The release workflow renders it with the real download URLs and hashes (`render.py`) and attaches it as `winget-manifests.zip`. See `packaging/winget/README.md` before submitting to `microsoft/winget-pkgs`.

## Supply chain

- Workflow actions are pinned by commit SHA; Dependabot proposes updates weekly.
- `cargo deny` (licences, advisories, bans, sources) and `npm audit` run in CI.
- The `sbom` job and each release produce CycloneDX 1.5 JSON for `pulse-app`, `pulse` and `pulse-host` per Windows target (`cargo-cyclonedx`) and for the frontend's production npm packages (`npm sbom`).
