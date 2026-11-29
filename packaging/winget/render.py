#!/usr/bin/env python3
"""Renders the draft winget manifests for a release folder: version, URLs and SHA-256 of the installers.

    python3 packaging/winget/render.py --dir dist --tag v1.0.0-rc.1 --repo owner/name --out dist/winget
"""
import argparse
import hashlib
import pathlib
import re
import sys

HERE = pathlib.Path(__file__).parent / "manifests"


def main(argv=None) -> int:
    p = argparse.ArgumentParser()
    p.add_argument("--dir", required=True)
    p.add_argument("--tag", required=True)
    p.add_argument("--repo", required=True)
    p.add_argument("--out", required=True)
    a = p.parse_args(argv)
    version = a.tag[1:]
    folder = pathlib.Path(a.dir)
    out = pathlib.Path(a.out)
    out.mkdir(parents=True, exist_ok=True)
    installers = {}
    for f in folder.iterdir():
        m = re.match(r"^Pulse_.+_(x64|arm64)(-setup\.exe|_[A-Za-z-]+\.msi)$", f.name)
        if m:
            kind = "nullsoft" if f.name.endswith(".exe") else "wix"
            installers[(m.group(1), kind)] = (f.name, hashlib.sha256(f.read_bytes()).hexdigest().upper())
    for src in HERE.glob("*.yaml"):
        text = src.read_text(encoding="utf-8").replace("PackageVersion: 1.0.0-rc.1", f"PackageVersion: {version}")
        blocks = text.split("  - Architecture: ")
        for i, block in enumerate(blocks[1:], start=1):
            arch = block.split("\n", 1)[0].strip()
            kind = re.search(r"InstallerType: (\w+)", block).group(1)
            if (arch, kind) not in installers:
                print(f"missing installer for {arch} {kind}", file=sys.stderr)
                return 1
            name, sha = installers[(arch, kind)]
            block = re.sub(r"InstallerUrl: .*", f"InstallerUrl: https://github.com/{a.repo}/releases/download/{a.tag}/{name}", block)
            block = re.sub(r"InstallerSha256: .*", f"InstallerSha256: {sha}", block)
            blocks[i] = block
        (out / src.name).write_text("  - Architecture: ".join(blocks), encoding="utf-8")
    print(f"winget manifests for {version} in {out}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
