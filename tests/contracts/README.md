# Pulse IPC and MCP contract fixtures

These files describe what a Pulse host must answer, independent of the language it is written in. The C# host (0.2.1) is checked against them in two ways, and any replacement host (the Rust engine) must pass the same checks before it can replace the C# one.

| File | What it fixes |
|---|---|
| `envelope.schema.json` | The reply envelope: `Version`, `Operation`, `Data`, `Error` and the closed list of error codes |
| `defs.schema.json` | Shared shapes: `Metric`, `ProcessRow`, `AppRow`, timestamps, GUIDs, string-encoded ticks, the "warming up" and "disabled" placeholders |
| `operations/<name>.json` | One file per entry in `Ipc.Operations`: title, description, MCP exposure, the argument table, and the JSON Schema of `Data` on success |
| `errors.json` | Error codes with their meaning and order of checks, plus request lines to replay with the expected code |
| `mcp/tools-list.json` | The exact `result` of the MCP `tools/list` call |
| `mcp/cases.json` | stdio MCP requests and the expected reply (result fields, JSON-RPC error code, or no reply) |

## Wire format

- Transport: the per-user named pipe `\\.\pipe\PulseWindows-<user SID>`, one UTF-8 JSON request line and one reply line per connection. Requests are limited to 64 KiB, replies to 4 MiB.
- Request: `{"Version":2,"Operation":"<name>","Arguments":{...}}`. `Arguments` is optional or null. No other top-level fields.
- Property names are case-sensitive and are exactly as in the schemas: records use PascalCase (`Cpu`, `PrivateBytes`), a few summary objects use camelCase (`stale`, `rows`, `total`). Do not normalise them.
- Every property listed in a schema is always present. Unknown values are `null`, never `0` or omitted.
- Process identity is `Pid` plus `Created`. `Created` is UTC ticks (100 ns since 0001-01-01) as a **decimal string**, because it exceeds 2^53. The same applies to `Created` in ports, projects and `can-quit`. Other 64-bit values that are not identities (`UserTicks`, byte counts, history `At` in Unix milliseconds) are JSON numbers.
- Timestamps are ISO 8601 with an offset, for example `2026-01-01T01:00:01+00:00` or `...Z`.

## Schema dialect

The schemas use a small subset of JSON Schema 2020-12 so that any validator reads them the same way:

`$schema`, `$id`, `$defs`, `$ref`, `$comment`, `title`, `description`, `type` (string or array), `enum`, `const`, `pattern`, `minimum`, `properties`, `required`, `additionalProperties` (`false` or a schema), `items`, `oneOf`, `anyOf`.

`$ref` values are either `#/$defs/<name>` (same file) or `../defs.schema.json#/$defs/<name>` (relative to the referring file). Objects set `additionalProperties: false`, so an added field fails validation just like a removed or retyped one. The C# validator (`tests/Shared/Contracts.cs`) rejects any keyword outside this list.

## Validating a host that is not the C# one

1. **Static data shapes.** For each operation, send a valid request and validate the reply line against `envelope.schema.json`; if `Error` is null, validate `Data` against `operations/<Operation>.json` at JSON pointer `/data`. Use any 2020-12 validator that can resolve relative `$ref` to local files (for Rust, the `jsonschema` crate with a file retriever). Cover the populated state and the placeholder states (`warming up`, `disabled`, `connecting`) where the fixture has a `oneOf`.
2. **Operation table.** Compare the host's operation list, titles, descriptions, MCP flags and argument specs with the non-`data` fields of `operations/*.json`. Names, bounds, patterns and defaults must match exactly.
3. **Error cases.** For each entry in `errors.json` `cases`, put the host in the stated `state` (integrations on or off, a snapshot collected or not, detailed process access), send `request` (substitute `{selfPid}` and `{selfCreated}` with a process in the current snapshot), and check that the reply's `Error.Code` equals `expect` (`ok` means success with a valid `Data`). `messageContains` must appear in `Error.Message`. Cases marked `"transport": "in-process only"` cannot be reached over the pipe since 0.2.1 (see below).
4. **MCP.** Start the stdio server (`Pulse.Cli --mcp` today), write each `mcp/cases.json` request as one line and compare the reply: `resultFile` must equal the named file exactly, `result` lists fields (dotted paths) that must equal the given values, `error` is the JSON-RPC error code, `noReply` means nothing is written. `host` says whether a Pulse host must be running (`running`), must not be reachable (`absent`), or does not matter (`none`).

Numbers, strings and live values are not compared, only shapes. Behavioural parity of values (CPU within tolerance and so on) is a separate side-by-side check in phase 2.

### How the C# host is checked

- `tests/Pulse.UnitTests` (any OS): checks the operation table against the fixtures, validates replies produced by `Ipc.Answer` from synthetic snapshots for every operation and every placeholder state, replays all `errors.json` cases in-process, replays the `host: none` MCP cases, and checks that the validator detects added, removed and retyped fields.
- `tests/Pulse.Tests` (Windows): starts a real `MonitorHost`, queries every operation over the pipe and validates each reply, replays the pipe-reachable `errors.json` cases, and runs the `running` and `absent` MCP cases.

### Changing the contract

The non-`data` parts of `operations/*.json` and `mcp/tools-list.json` are generated from `Ipc.Operations`:

```
dotnet tests/Pulse.UnitTests/bin/Release/net10.0-windows/Pulse.UnitTests.dll --write-contracts
```

Run it only when a change is intended, edit the `data` schemas by hand, and add an entry below. CI fails on any unrecorded difference.

## Changes from 0.2.0

| Version | Change | Reason |
|---|---|---|
| 0.2.1 | `AppRow` gains `CpuUnavailable` (integer) and `CpuPartial` (boolean). `Cpu` is now the sum of members that have a reading and is null only when none has one (before: null when any member lacked one). Affects `top` rows and `snapshot.Apps`. | B3 |
| 0.2.1 | `history` `apps[]` gains `CpuPartialSeconds` (number): the part of `CpuObservedSeconds` where some member processes had no reading, so `AverageCpu` is a lower bound for that share. Per-app hours are written once a minute, so the newest minute may not be in `apps` yet. | B3, B8 |
| 0.2.1 | The pipe exists only while integrations are enabled. With integrations off, a client now fails to connect (the CLI exits with code 3; MCP returns a tool result with `isError: true`) instead of receiving `disabled`. A client must send its request within 2 seconds of connecting. | S4 |
