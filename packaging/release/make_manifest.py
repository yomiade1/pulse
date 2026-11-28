#!/usr/bin/env python3
"""Writes latest.json for the Tauri updater from the installers and their .sig files in a release folder.

    python3 packaging/release/make_manifest.py --dir dist --tag v1.0.0-rc.1 --repo owner/name [--notes-file notes.md]

Each Windows architecture gets three entries: `windows-<arch>` (the NSIS setup, used by older clients), and
`windows-<arch>-nsis` / `windows-<arch>-msi`, which the updater picks by how Pulse was installed. An installer without
a .sig file is left out; with no signed installer at all the script fails, because an unsigned manifest cannot be used.
"""
import argparse
import datetime
import json
import pathlib
import re
import sys

ARCHES = {"x64": "x86_64", "arm64": "aarch64"}


def entries(folder: pathlib.Path, base_url: str) -> dict:
    platforms = {}
    for file in sorted(folder.iterdir()):
        m = re.match(r"^Pulse_.+_(x64|arm64)(-setup\.exe|_[A-Za-z-]+\.msi)$", file.name)
        if not m:
            continue
        sig = file.with_name(file.name + ".sig")
        if not sig.exists():
            continue
        arch = ARCHES[m.group(1)]
        kind = "nsis" if file.name.endswith("-setup.exe") else "msi"
        entry = {"signature": sig.read_text(encoding="utf-8").strip(), "url": f"{base_url}/{file.name}"}
        platforms[f"windows-{arch}-{kind}"] = entry
        if kind == "nsis":
            platforms[f"windows-{arch}"] = entry
    return platforms


def main(argv=None) -> int:
    p = argparse.ArgumentParser()
    p.add_argument("--dir", required=True)
    p.add_argument("--tag", required=True)
    p.add_argument("--repo", required=True)
    p.add_argument("--notes-file")
    p.add_argument("--date", help="RFC 3339 publication date (default: now)")
    a = p.parse_args(argv)
    if not re.match(r"^v\d+\.\d+\.\d+(-[0-9A-Za-z.]+)?$", a.tag):
        print(f"not a version tag: {a.tag}", file=sys.stderr)
        return 2
    folder = pathlib.Path(a.dir)
    base = f"https://github.com/{a.repo}/releases/download/{a.tag}"
    platforms = entries(folder, base)
    if not platforms:
        print("no signed installers (.sig files) found; latest.json not written", file=sys.stderr)
        return 1
    notes = pathlib.Path(a.notes_file).read_text(encoding="utf-8") if a.notes_file else f"Pulse {a.tag[1:]}"
    date = a.date or datetime.datetime.now(datetime.timezone.utc).replace(microsecond=0).isoformat().replace("+00:00", "Z")
    manifest = {"version": a.tag[1:], "notes": notes, "pub_date": date, "platforms": platforms}
    (folder / "latest.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(f"latest.json: {', '.join(sorted(platforms))}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
