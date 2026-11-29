//! Checks or rewrites the generated parts of `tests/contracts` from the Rust operation table.
//!
//! Usage: pulse-fixtures [--check | --write]
//!
//! `--check` (the default) exits with 1 and lists the files that differ. `--write` rewrites them; run it only
//! when a contract change is intended, and record the change in `tests/contracts/README.md`.

use pulse_conformance::fixtures;
use pulse_conformance::schema::find_root;

fn main() {
    let write = match std::env::args().nth(1).as_deref() {
        None | Some("--check") => false,
        Some("--write") => true,
        Some(other) => {
            eprintln!("unknown option {other}; usage: pulse-fixtures [--check | --write]");
            std::process::exit(2);
        }
    };
    let root = find_root();
    let result = if write {
        fixtures::generate(&root).and_then(|files| {
            for f in files {
                std::fs::write(&f.path, f.contents)
                    .map_err(|e| format!("{}: {e}", f.path.display()))?;
            }
            println!("Contract fixtures written to {}", root.display());
            Ok(())
        })
    } else {
        fixtures::drift(&root).map(|stale| {
            if stale.is_empty() {
                println!("Contract fixtures match the operation table.");
            } else {
                eprintln!(
                    "These fixtures differ from the operation table. If the change is intended, run \
                     `cargo run -p pulse-conformance --bin pulse-fixtures -- --write` and record it in \
                     tests/contracts/README.md:"
                );
                for p in stale {
                    eprintln!("  {}", p.display());
                }
                std::process::exit(1);
            }
        })
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
