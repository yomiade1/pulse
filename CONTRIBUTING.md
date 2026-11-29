# Contributing

## Setup

- Windows 10 or 11 with the Visual Studio C++ build tools (for the app and Win32 code); Linux works for the portable crates and the frontend.
- The Rust toolchain pinned in `rust-toolchain.toml` (rustup installs it on first use).
- Node.js 22 for `crates/pulse-app/ui`.

```powershell
cd crates\pulse-app\ui; npm ci; npm run build; cd ..\..\..
cargo build -p pulse-app -p pulse-cli
```

`npm run build:mock && npm run preview:mock` in `crates/pulse-app/ui` serves the interface in a browser with recorded example data, which is the quickest way to work on views.

## Before opening a pull request

```
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cd crates/pulse-app/ui && npm run check && npm test && npx playwright test
```

[docs/TESTING.md](docs/TESTING.md) lists every suite, including the Windows-only ones that CI runs for you.

- **Contract changes.** The IPC and MCP contract is fixed by `tests/contracts`. If you change the operation table (`crates/pulse-ipc/src/spec.rs`) or a reply shape, regenerate with `cargo run -p pulse-conformance --bin pulse-fixtures -- --write`, edit the hand-written `data` schemas, and add a row to the change table in `tests/contracts/README.md`.
- **Screenshots.** Interface changes may need new Playwright baselines; they are rendered on the Linux CI runner (see docs/TESTING.md).
- **Recorded bridge.** If engine records change, regenerate `crates/pulse-app/ui/tests/fixtures/recording.json` with `node tests/fixtures/make-recording.mjs` in `crates/pulse-app/ui`.
- **Privacy.** New data sources start off, read only what they need, and never store command lines or prompts. Anything read from another program is treated as untrusted text.
- **Dependencies.** New crates must pass `cargo deny check`; pin GitHub Actions by commit SHA.

## Commit messages

[Conventional Commits](https://www.conventionalcommits.org/): `type(scope): summary` in the imperative or present tense, at most about 72 characters, with a body that explains why when it is not obvious.

Types: `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore`. Scopes are areas such as `engine`, `ipc`, `cli`, `app`, `ui`, `ports`, `history`, `installer`, `contracts`.

```
fix(ports): show the firewall verdict once per port
feat(cli): print aligned tables on a terminal
```

Keep commits small and focused; a pull request should leave CI green.
