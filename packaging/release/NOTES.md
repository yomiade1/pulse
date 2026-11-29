Pulse for Windows 10 (1809) and later, x64 and ARM64.

**Which file?**

- `Pulse_<version>_<arch>-setup.exe`: installs for you only, no administrator rights needed. Recommended.
- `Pulse_<msi-version>_<arch>_en-US.msi`: installs for every user of the PC (administrator rights; silent with `msiexec /i <file> /qn ALLUSERS=1`).
- `pulse-<arch>.exe`: the command-line tool on its own (also included in both installers).

Upgrading from Pulse 0.2.1 keeps your settings and history; the old copy is removed the first time the new version starts.

Checksums are in `SHA256SUMS.txt`. Group Policy templates are in `pulse-policy-templates.zip`; bills of materials (CycloneDX) in `sbom-cyclonedx.zip`.
