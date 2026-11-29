# winget manifest (draft, not submitted)

`manifests/` holds a draft multi-file manifest (schema 1.10) for `Pulse.Pulse` 1.0.0-rc.1 with the per-user NSIS setup
and the per-machine MSI. The release workflow renders a copy with the real download URLs and SHA-256 hashes
(`render.py`) and attaches it to the draft release as `winget-manifests.zip`.

Before submitting to `microsoft/winget-pkgs`:

1. Choose the final package identifier (`Publisher.Package`) and publisher name; both are placeholders here.
2. Ship signed installers (winget accepts unsigned ones, but SmartScreen and many organisations do not).
3. Release candidates are not normally accepted into the community repository; submit from the first stable release.
4. Validate with `winget validate <folder>` and test with `winget install --manifest <folder>` on a clean machine.
