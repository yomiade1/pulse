# Security policy

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub: open the repository's **Security** tab and choose **Report a vulnerability** (a private security advisory). Do not open a public issue.

Include what you found, how to reproduce it, the Pulse version (About & health) and your Windows version. We aim to acknowledge reports within a week and will keep you informed while a fix is prepared. Once a fixed release is published we credit reporters who want to be named.

## Supported versions

Security fixes are released for the latest stable version. Pulse checks for updates daily unless updates are turned off by you or by policy.

## Scope

Of particular interest:

- The local named pipe (`\\.\pipe\PulseWindows-<SID>`): access by other users or remote clients, or reading data while integrations are off.
- The process-action guard ([docs/KILL-GUARD.md](docs/KILL-GUARD.md)): ending a process it should protect, or ending anything without confirmation.
- Command-line handling: secrets that redaction misses, reads that are not logged, or command lines reaching the CLI or MCP without permission.
- Text from other programs reaching the interface, terminal or MCP clients without being cleaned.
- The updater: installing a package not signed with the release key.
- The installers and the upgrade from 0.2.1.
