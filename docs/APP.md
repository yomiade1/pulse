# Desktop app (phase 3)

`crates/pulse-app` is the Pulse desktop app: a Tauri 2 shell around the Rust engine, with the interface from `design/prototype/index.html` rebuilt in Svelte 5. It replaces the WPF desktop (`src/Pulse.Desktop`), which is no longer released.

## Architecture

```
pulse-app.exe (one process)
├─ pulse-engine::Engine          sampling, history, ports, discovery threads (unchanged from phase 2)
├─ pulse-ipc pipe server         only while integrations are on (serve_while_enabled)
├─ event forwarder thread        engine events → series buffer, tray tooltip, page events
├─ tray icon + menu              always present
├─ main window (WebView2)        created on open, destroyed on close
└─ flyout window (WebView2)      created on tray click, destroyed when it loses focus
```

- **Engine in-process.** `app::start_engine` takes `platform::acquire_instance_lock()` (the 0.2.1 mutex `Local\PulseWindows-<SID>`), creates the engine, subscribes before `start()`, and runs `pulse_ipc::pipe::serve_while_enabled` on its own thread. If another Pulse (the headless `pulse-host` or the 0.2.1 desktop) holds the lock, the engine does not start; the window explains why and offers **Try again**.
- **Single instance.** `tauri-plugin-single-instance` is registered first. A second launch hands its arguments to the running copy and exits: no arguments bring the window forward (creating it if needed), `--background` does nothing, `--quit` quits, `--view=<id>` opens a view.
- **Bridge.** One typed surface (`ui/src/lib/bridge.ts` ↔ `src/app.rs`):
  - Commands for queries and actions: `bootstrap`, `health_report`, `insights`, `history`, `export_history`, `inspect`, `assess`, `end_process`, `configure`, `set_startup`, `audio_sessions`, `set_audio`, `bluetooth_devices`, `wake_report`, `pick_project_folder`, `reveal_path`, `open_data_folder`, `open_main`, `flyout_ready`, `hide_flyout`, `close_to_tray`, `quit_app`, `retry_engine`. Every command that touches the system runs on the blocking pool, never on the UI thread.
  - Events pushed by the engine: `pulse://snapshot`, `health`, `alert`, `notice`, `settings`, `ports`, `projects`, `containers`, `agents`; plus `navigate` and `close-requested` from the shell. Nothing is serialised while no window exists.
  - Engine records cross the bridge unchanged in their contract shape (PascalCase, `null` for unknown). App-only records (`Bootstrap`, `SeriesPoint`, `HealthReport`, `StartupState`) are camelCase and defined in `src/bridge.rs`.
  - `bootstrap` gives a new window everything for its first frame, including the last two minutes of samples (`Series`, 120 points kept in Rust while hidden), so a reopened window shows charts at once.
- **In-place updates (B1).** Large records are Svelte `$state.raw` replaced per sample; views derive values and render with keyed `{#each}` blocks, so a sample changes text nodes and two `d` attributes per chart. The Playwright test `samples update existing elements…` marks elements and checks they are still connected after four samples.
- **Settings.** `configure` validates a partial change (`bridge::apply_patch`), saves it through `Engine::configure` (which keeps `.bak`) and returns the new settings, or a message per field for inline display. Window placement and whether the close explanation was shown live in `desktop.json` so `settings.json` stays in the 0.2.1 format.
- **Ending a process.** `end_process` calls `Engine::execute(row, force, human_confirmed = true, confirmation)`, which re-assesses the live instance through the kill guard. The page offers only what `assess` allows. The confirmation is one component (`ui/src/components/ConfirmEnd.svelte`) with two styles; the style comes from `CONFIRM_STYLE` in `src/app.rs`:
  - `typed` (default, the 0.2.1 safety level): graceful close needs one confirmation; force needs the exact process name typed, inline in the inspector.
  - `two-step` (the prototype's design): graceful as above; force needs a second explicit button press. The engine still receives the name.
- **Command line (S3).** Read only when the person presses **Show command line**, through `Engine::inspect(..., arguments = true, "desktop")`, so it is redacted when **Hide secrets in command lines** is on and each read is logged to `command-line-access.jsonl`.

### Windows and tray

| Behaviour | Where |
|---|---|
| Closing the main window destroys it and its webview; the engine and tray stay. `RunEvent::ExitRequested` without an exit code is prevented. | `window_event`, `run` |
| First close: the close is prevented and the page shows one explanation with **Close to the notification area**, **Quit Pulse** and **Keep the window open** (U8). | `CloseSheet.svelte`, `close_to_tray` |
| Placement is recorded per monitor on move/resize and saved on close and quit; on open it is restored on the same monitor and clamped to its work area, else a default that fits the work area (B11). | `placement.rs` |
| Tray left-click toggles the flyout. A click that arrives within 350 ms after the flyout closed on losing focus is the click that caused it and is ignored (B5). | `flyout::Toggle` |
| The flyout is created hidden, reports its content height (`flyout_ready`), and only then is sized, placed by the tray icon inside the work area of the monitor under the cursor, and shown (B5, U9). Borderless, no scroll bar, Escape closes it. | `flyout::position`, `Flyout.svelte` |
| Right-click menu: **Open Pulse**, **Quit Pulse**. Tooltip: CPU and memory. | `build_tray` |
| The native title bar follows the Pulse theme. | `apply_theme` |
| Sign-in: `HKCU\…\Run` value `PulseWindows` = `"<exe>" --background`. If the value points at another program (for example the 0.2.1 desktop), Settings says so and turning the option on replaces it. | `startup.rs`, `registry.rs` |

## Frontend

`crates/pulse-app/ui`: Vite 8, Svelte 5 (runes) and TypeScript; no CSS framework.

**Why Svelte 5.** It compiles to direct DOM updates without a virtual DOM, which suits a page that changes a few hundred text nodes every second or two, and keeps the bundle small (about 90 kB of script before gzip, plus fonts). Keyed blocks give the in-place updates B1 needs without hand-written diffing like the prototype's.

- **Design tokens** (`src/styles/tokens.css`): light, dark (the Dark setting, or System when Windows is dark) and `forced-colors` (Windows high contrast) rules at the end of `app.css`. `tests/unit/contrast.test.ts` reads the token file and checks every text/background pair at 4.5:1 or more in both themes (U3).
- **Fonts** are bundled from `@fontsource` (Inter, JetBrains Mono; OFL). On Windows the system Segoe UI Variable and Cascadia Mono come first. No request leaves the machine.
- **CSP** (`tauri.conf.json`): `default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src ipc: http://ipc.localhost; object-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'`. No inline styles or scripts: dynamic values use CSSOM (`style:` directives), and the Playwright suite serves the build with the same header and fails on any violation.
- **Components**: navigation rail with groups and `aria-current`, tiles, sparkline and chart (right-aligned, stable scales, `role="img"` with a text summary), one `DataTable` (sortable headers with `aria-sort`, filter, roving focus with arrow keys, Enter/Space activates, order pauses while pointed at or focused), docked inspector, inline end-process confirmation, toasts in one polite live region (de-duplicated, at most three), switch, segmented control, command palette (Ctrl+K), close explanation, flyout.
- **Views**: Overview, Apps & processes, CPU (per core), Memory, GPU, Storage (all volumes), Network (adapters, virtual ones labelled and excluded from totals), Ports, Projects, Containers (opt-in), AI agents (opt-in), Devices & power (audio applies while dragging, Bluetooth, battery, wake requests), History (24 h / 7 d / 30 d, CSV export to Downloads), Settings (instant apply, inline validation), About & health (diagnostics).
- **Only real data.** Every value comes from the engine. Absent hardware is hidden (GPU leaves the navigation and the overview when there is no reading; battery panels appear only with a battery) and its view explains why using the metric's own status (B7). Values the engine does not provide (CPU model and speed, uptime, GPU memory and temperature, per-app GPU, cached memory, alert thresholds) are not shown, and the thresholds are described as the engine's fixed values.

## Tests

| Suite | Runs on | What |
|---|---|---|
| `cargo test -p pulse-app` | any OS | placement and clamping, flyout toggle and position, settings validation, series, CSV, sign-in value, launch options, and the recording check below |
| `npm test` (Vitest) | any OS | formatting, scales and geometry, table sort/filter/pause logic, colour contrast of every token pair |
| `npx playwright test` | Linux CI | the frontend built with `--mode mock` and served with the app's CSP; see below |
| `tests/app/Smoke-App.ps1` | Windows CI | the real app: window, engine sampling over the pipe, screenshot, CPU and memory open and hidden, `--quit` |

**Recorded bridge.** `ui/tests/fixtures/recording.json` (generated by `make-recording.mjs`) holds a bootstrap, twelve snapshots and the other records. It is example data, not a capture from a real PC. `recording_tests::ui_recording_matches_the_contracts` validates every engine record in it against `tests/contracts` with the conformance validator and parses it into the engine's types; `ui_recording_uses_the_bridge_field_names` checks the app records have exactly the fields Rust serialises. The mock (`ui/src/lib/mock/bridge-mock.ts`) replays it, keeps settings in memory and records every command call for assertions. Query options: `?manual` (tests advance samples with `window.__pulseMock.tick()`), `?scenario=desktop` (no GPU reading, no battery), `?scenario=blocked`.

**Playwright** (`ui/tests/e2e`): screenshot baselines (light, dark, forced colours × 100/150/200% of a 1440×900 window, a 400 px window, five more views and the flyout per theme; Linux Chromium with the bundled fonts, so Windows font rendering is not covered by them); axe-core on every view, the inspector with a confirmation, the palette, the close explanation, the flyout, the absent-GPU and blocked states and the narrow menu, in light and dark, with zero serious or critical violations; keyboard-only walkthroughs (navigation, rows and inspector, typed force confirmation, graceful confirmation, protected processes, command line on request, palette, settings, close explanation, focus kept across samples); behaviour checks (B1 in-place updates, paused ordering, B7, B14, CSP, toasts, blocked engine, opt-in empty states, no horizontal scroll at 400 px and at 200%, narrow menu, CSV export toast, flyout height before showing).

Not covered by automation: screen readers (Narrator, NVDA), real high-contrast themes on Windows (only Chromium's forced-colors emulation), touch, multi-monitor placement and the tray flyout's position on a real taskbar (only the placement maths is unit-tested), WebView2 rendering at 150/200% on Windows (only the 100% window screenshot from the smoke test).

## Findings: how each is addressed

| Finding | In the app | Checked by |
|---|---|---|
| B1 rebuilt every sample | Keyed, in-place updates; views mount once per navigation; resize does not re-render. | Playwright: element identity across samples; focus kept on a row across samples |
| B4 inspector not keyboard-reachable | Rows are focusable (roving tab stop), Enter/Space open the inspector, arrows move, Escape closes and returns focus; header clicks never open it. | Playwright keyboard walkthrough |
| B5 tray click cannot close the flyout | `flyout::Toggle` ignores the click that caused the blur; the flyout is placed before it is shown; a starting state is shown until the first sample. | Unit tests; flyout height test. Real tray clicks not automated |
| B6 dark mode unreadable | Every control is styled from tokens in both themes; native title bar follows the theme; no native dialogs except the Windows folder picker. | Screenshots in dark; axe contrast in dark |
| B7 GPU message contradicts the reading | GPU text derives from `Gpu.Status`; no reading → hidden from navigation and overview, explained on its page. | Playwright `absent hardware…` |
| B11 window size, position, second launch | Default fits the work area; placement per monitor, clamped; second launch focuses the running window. | Unit tests (placement); smoke test (`--quit` through the single-instance path). Multi-monitor not tested |
| B14 squashed, spike-distorted charts | Right-aligned series of 60 slots, fixed 0–100% for percentages, `StableScale` for rates (grows at once, shrinks after 15 quiet samples); network and disk draw both directions. | Unit tests; Playwright chart test |
| B15 fixed sizes clip text | Content sizes its containers; one scroll region (`main`); tables scroll horizontally inside their panel; bars drop below 520 px; inspector stacks fields. | Playwright: no page overflow at 400 px and at 200%; narrow screenshots |
| U1 fifteen equal pills | Grouped rail (Monitor / Developer / System) with `aria-current`, absent hardware hidden, menu button below 860 px. | Keyboard and narrow tests; screenshots |
| U2 sections as plain text | Ports, Projects, Containers, History and per-core CPU are tables or structured lists with sort, filter and row actions. | Screenshots; axe |
| U3 contrast | Token pairs ≥ 4.5:1 in both themes; status never by colour alone (chips carry words and icons). | Contrast unit test; axe |
| U4 diagnostics in the status line | Status line says Live / Limited / Not monitoring; diagnostics are in About & health. | Screenshots |
| U5 modal message boxes, Save button | Toasts and inline messages; settings apply instantly with inline field errors. | Keyboard settings test (no dialog appears); toast test |
| U6 static inspector windows | One docked inspector with live values; details read once; app view lists its processes. | Keyboard and screenshot tests |
| U7 manual refresh for sound and Bluetooth | Load when Devices opens, refresh while open (3 s audio, 15 s Bluetooth); volume applies while dragging (coalesced to one call per 60 ms). | Not tested against real devices |
| U8 silent close to tray | One-time explanation on first close with Quit; Quit also in the tray menu and flyout. | Keyboard close-explanation test; smoke test hides to tray |
| U9 flyout is a tool window | Borderless, sized to content, compact rows, no scroll bar. | Flyout screenshots (page only); real window shape seen only in Windows CI if captured |

## 1.0 features (session 4)

| Feature | In the app | Engine / contract | Tests |
|---|---|---|---|
| Configurable alerts | Settings › Alerts: CPU and memory thresholds and durations, free space for every volume with per-volume overrides, per-app CPU/memory rules, quiet period. Alerts become Windows notifications with an **Open** button (to the matching view) when an installer registered the app identity (`toast.rs`), otherwise in-app toasts; the Alerts switch gates both; **Needs attention** always lists current problems. | `settings::AlertRules` (optional, defaults are the 0.2.1 rules), `thresholds.rs`; `insights` texts follow the rules | `thresholds::tests`, `bridge::tests`, `features.spec.ts` (alert rules) |
| History | Drag across a History chart to zoom (or **Zoom in/out**, **Earlier/Later**, **Reset** from the keyboard); the apps table follows the shown span; Enter on an app shows its hourly CPU. | Schema 4: minute and hour roll-ups, raw readings kept 24 h; `history_range`, `app_history` (app-only) | `history::tests` (incl. the real schema 3 fixture), `history.test.ts`, `features.spec.ts` |
| Port safety | Firewall column, exposure counted from the firewall verdict (Overview and Ports), selected-port actions: **Copy address**, **Open http://localhost:<port>** (TCP), **Inspect process**. | `firewall.rs` + `INetFwPolicy2` read without elevation; `ports` rows gain optional `Firewall` | `firewall::tests`, `ports.test.ts`, `features.spec.ts` |
| Process tree | Apps & processes › **Tree**; inspector **End process tree…** (root's name typed, members listed; any protected member refuses the whole tree and is named). | `tree.rs`, `Engine::{process_tree, assess_tree, execute_tree}`; desktop only (docs/KILL-GUARD.md rules 10–12) | `tree::tests`, `tree.test.ts`, `features.spec.ts` |
| Projects by working folder | Settings › Projects › **Also match by working folder** (opt-in, managed by command-line policy). | `projects::read_with`: working folder (PEB), executable, arguments, then verified parent; logged per pass | `projects::tests` |
| Agents and containers | AI agents: Running / Idle / Not running chips. Containers: CPU, memory, Compose project/service and a Compose summary. | `agents::classify`; `containers.rs`; `containers` rows gain optional fields | `agents::state_tests`, `containers::tests`, `features.spec.ts` |
| CLI | — | Terminal tables, JSON when piped or `--json`; `pulse completion powershell` | `human::tests`, `completion::tests`, Windows CI TabExpansion2 check |
| Updates, policy, support | Settings › Updates (channel, check, install); controls fixed by policy show **Managed by your organization**; About & health lists managed settings and saves a diagnostics zip. | `updates.rs`, `policy.rs`, `diagnostics.rs`; see docs/RELEASE.md | unit tests; `features.spec.ts` |
| Polish | Space before units in tiles ("28.1 GB free"); in windows up to 820 px tall the rail is compact and Settings/About are pinned below the scrolling groups. | — | `features.spec.ts` (958×701 rail screenshot, tile text) |

## Deferred

- Per-process GPU and network use; suspend/resume and priority actions.
- A toast clicked after Pulse has quit does not start Pulse (no COM activator is registered); Pulse normally keeps running in the tray.
- Screen-reader passes with Narrator and NVDA (manual; not possible in CI).
