#!/usr/bin/env bash
# CycloneDX JSON bills of materials: one per shipped Rust binary crate (app, CLI, host) for the Windows targets, and
# one for the frontend's production npm dependencies (bundled into the app). Usage: packaging/sbom.sh <out-dir>
set -euo pipefail
out="${1:-artifacts/sbom}"
root="$(cd "$(dirname "$0")/.." && pwd)"
mkdir -p "$out"
out="$(cd "$out" && pwd)"
cargo install cargo-cyclonedx --version 0.5.10 --locked --quiet
cd "$root"
for target in x86_64-pc-windows-msvc aarch64-pc-windows-msvc; do
  cargo cyclonedx --format json --spec-version 1.5 --target "$target" --override-filename "pulse-$target.cdx" >/dev/null
  for crate in pulse-app pulse-cli pulse-host; do
    mv "crates/$crate/pulse-$target.cdx.json" "$out/$crate-$target.cdx.json"
  done
  # Library and test-tooling crates are not shipped on their own.
  rm -f crates/*/"pulse-$target.cdx.json"
done
cd crates/pulse-app/ui
npm ci --ignore-scripts --no-audit --no-fund >/dev/null
npm sbom --sbom-format cyclonedx --omit dev > "$out/pulse-app-ui-npm.cdx.json"
ls -l "$out"
