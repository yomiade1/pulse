# CLI and MCP reference

`pulse.exe` is installed next to the app (`%LOCALAPPDATA%\Pulse` for a per-user install, `%ProgramFiles%\Pulse` for the MSI). It reads from the running Pulse app over a per-user named pipe, so first turn on **Settings › Command line and MCP access**. The pipe exists only while that setting is on, and accepts only your Windows account.

## Commands

| Command | Options | Returns |
|---|---|---|
| `status` | | Compact summary: metrics, counts, the five busiest apps, `stale` flag and collector `health` |
| `snapshot` | | The full collector record (large) |
| `top` | `--limit N` (1–1000, default 25), `--filter TEXT` | Apps ranked by CPU |
| `processes` | `--limit N` (default 200), `--filter TEXT` | Process instances |
| `ports` | `--limit N`, `--filter TEXT` | TCP listeners and UDP bindings with owner and firewall verdict |
| `history` | `--hours N` (1–720, default 24) | Stored system history and per-app usage |
| `projects`, `agents`, `containers` | | Opt-in inventories (empty or `disabled` until turned on in Settings) |
| `battery`, `insights` | | Battery state; current problems in plain language |
| `awake` | | Wake requests (`powercfg /requests`); needs an elevated terminal, otherwise `requires_elevation` |
| `process` | `--pid PID --created TICKS [--arguments]` | Details for one process instance |
| `can-quit` | `--pid PID --created TICKS` | The guard's assessment of ending that instance (nothing is ended) |
| `version` | | Product and protocol version (answered without the app) |
| `completion powershell` | | A PowerShell tab-completion script |

`--filter` is a case-insensitive substring of the app or process name or executable path. `--created` is the process's `Created` value from `processes`: UTC ticks (100 ns since 0001-01-01) as a decimal string, so the 64-bit identity survives JSON clients. `--arguments` returns the command line and needs **Include process command lines** as well; command lines are redacted unless **Hide secrets in command lines** is off, and every read is logged.

Options are given as `--name value` or `--name=value` (use the second form for values starting with `--`). Unknown options, extra positional arguments and repeated options are rejected.

### Output

- On a terminal: aligned tables.
- Piped, redirected or with `--json`: the reply line exactly as the app sent it, `{"Version":2,"Operation":…,"Data":…,"Error":…}`.
- `--csv` (`top`, `processes`, `ports`): CSV with fields quoted and spreadsheet formula prefixes neutralised.
- `--watch`: refresh every 2 seconds until Ctrl+C.

Lists report how many rows there were in total and how many were left out.

```powershell
pulse top --limit 10 --csv > apps.csv
pulse ports --filter 5432
pulse status --watch
pulse processes --filter node --json | ConvertFrom-Json
pulse completion powershell | Out-String | Invoke-Expression   # add to $PROFILE to keep it
```

### Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | The MCP server stopped because of an I/O error |
| 2 | Usage error (unknown command or option, invalid value), or Pulse answered with an error (the reply's `Error.Code`, for example `warming_up` or `source_failed`) |
| 3 | Pulse could not be reached: the app is not running, or CLI and MCP access is off |

## MCP

`pulse.exe --mcp` is a stdio MCP server (protocol `2025-06-18`, `2025-03-26` or `2024-11-05`). Example client configuration:

```json
{
  "mcpServers": {
    "pulse": { "command": "C:\\Users\\<you>\\AppData\\Local\\Pulse\\pulse.exe", "args": ["--mcp"] }
  }
}
```

It exposes 13 tools: `status`, `top`, `processes`, `ports`, `projects`, `agents`, `containers`, `battery`, `history`, `insights`, `awake`, `version` and `process`. Every tool is annotated `readOnlyHint: true` and `destructiveHint: false`; tool results contain only the data, without the IPC envelope, to keep context small. Tool input schemas are generated from the same operation table that validates IPC requests (`crates/pulse-ipc/src/spec.rs`), and the exact `tools/list` result is fixed in `tests/contracts/mcp/tools-list.json`.

Text fields (process names, paths, window titles, command lines, agent metadata) come from other programs on the PC. Pulse strips control and invisible formatting characters and caps their length, and the tool descriptions tell the client to treat them as untrusted data.

If the app is not running or access is off, tool calls return a result with `isError: true` rather than failing the session.

## Protocol

Other clients can speak the pipe protocol directly: one UTF-8 JSON request line per connection to `\\.\pipe\PulseWindows-<user SID>`, sent within 2 seconds of connecting, and one reply line back. The request and reply shapes, error codes and their order are specified in [tests/contracts](../tests/contracts/README.md). Update the CLI and the app together when the protocol version changes.
