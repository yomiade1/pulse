# Process action guard

Pulse can ask a process to close (graceful) or terminate it (force). Both go through the same guard. The rules live in `Actions.Evaluate` (pure) and `Actions.Precheck`; `Actions.Observe` gathers the facts on Windows. Any host that offers process actions, including the Rust engine, must give the same verdict and the same reasons, in the same order, for the same facts.

Tests: `tests/Pulse.UnitTests/KillGuardTests.cs` (each rule alone, all rules together, confirmation rules) and `tests/Pulse.Tests/Program.cs` (live: self is blocked, a disposable same-user child is offered and can be force-ended only with its exact name, reused identity is refused).

## Assessment rules

A request names a process instance by PID and creation time (`Created`, UTC ticks as a decimal string). Every rule that fails adds its reason and the verdict is `blocked`; a fact that cannot be determined counts as failing (fail closed). If no rule fails the verdict is `human_review` with one reason explaining that unsaved work and child processes are unknown.

| # | Rule | Fact checked | Blocked reason |
|---|---|---|---|
| 1 | PID reuse | Live start time differs from the requested `Created` | `PID now identifies a different process instance` |
| 2 | Self and system | PID is the monitor's own PID, or PID ≤ 4 (Idle, System) | `The monitor and system processes are protected` |
| 3 | Critical | `IsProcessCritical` reports true | `Windows critical process` |
| 3a | Critical unknown | `IsProcessCritical` fails | `Critical-process status is unknown` |
| 4 | Windows directory | Executable path is under `%WINDIR%\` (case-insensitive, directory boundary) | `Windows system executables are protected` |
| 4a | Executable denied | Reading the main module is refused | `Executable access denied` |
| 4b | Executable unknown | No main module path | `Executable identity unavailable` |
| 5 | Other user | Token owner SID is not the current user's, or cannot be read | `Other-user or unresolved process owner` |
| 6 | Service host | PID hosts a running Win32 service | `Windows service process; manage it through Services` |
| 6a | Service unknown | Service list cannot be read | `Cannot establish whether this process hosts a Windows service` |
| 7 | Requesting ancestry | The instance is the monitor or one of its ancestors (walked by parent PID with creation-time ordering) | `The monitor's requesting process ancestry is protected` |
| 7a | Ancestry unverified | A parent PID cannot be read | `Requesting ancestry cannot be verified` |
| 7b | Ancestry uninspectable | Walking the ancestry fails | `Requesting ancestry cannot be inspected` |

Reasons appear in the table order. When the process has exited or cannot be opened at all, the verdict is `blocked` with `Process exited or cannot be inspected: …`.

Offered actions: `ForceAvailable` is true only when not blocked; `GracefulAvailable` additionally needs a main window.

## Execution rules

`Actions.Execute` runs these before it touches any process, then re-assesses the live instance and refuses if the verdict is `blocked`.

| # | Rule | Refusal message |
|---|---|---|
| 8 | Human confirmation is mandatory for every action; there is no non-interactive bypass | `Human confirmation is required; noninteractive bypass is not supported` |
| 9 | Force needs the exact process name typed by the person (ordinal, case-sensitive, no trimming) | `Type the exact process name to confirm force termination` |

Force ends only the verified instance, never its descendants. Each attempt and result is appended to `action-audit.jsonl` in the data directory (rotated at 1 MiB; not tamper-evident, see S6).

## Not exposed to integrations

`can-quit` (assessment only) is a CLI operation and is not an MCP tool. No IPC, CLI or MCP operation can execute an action; only the desktop can, after confirmation.

## Ending a process tree (1.0, desktop only)

The inspector offers **End process tree…** for a process that has descendants. Parent links come from each process's recorded parent PID and are kept only when the parent is in the same snapshot and was created no later than the child (a reused PID names a newer process, so it cannot be the parent). Rules, in order (`tree::plan`, `Engine::execute_tree`):

| # | Rule | Refusal |
|---|---|---|
| 10 | Human confirmation and the **root's** exact name typed (rules 8 and 9, applied to the root) | as rules 8 and 9 |
| 11 | Every member, the root included, is assessed on its live instance (rules 1–7); any `blocked` member refuses the whole request, naming each protected member and its reasons | `Nothing was ended. <name> (PID n) is protected: <reasons> …` |
| 12 | At most 256 processes per request | `This tree has more than 256 processes; end it from its own tools.` |

When every member passes, members are ended children first and the root last, each through the single-process `execute` (force), which assesses the live instance again and writes its own audit entry. The result reports how many were ended and names any that were not. The confirmation is the same component as for one process (`ConfirmEnd.svelte`) and lists the members. No IPC, CLI or MCP operation can end a tree, or show the tree's assessment.

Tests: `tree::tests` (links and ordering, children-first order, a protected member or a reused PID blocks the whole tree, the root's exact name is required, size limit).
