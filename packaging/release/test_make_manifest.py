"""python3 -m unittest packaging/release/test_make_manifest.py"""
import json
import pathlib
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import make_manifest  # noqa: E402


class ManifestTest(unittest.TestCase):
    def test_entries_per_architecture_and_installer(self):
        with tempfile.TemporaryDirectory() as d:
            folder = pathlib.Path(d)
            for name in ["Pulse_1.0.0-rc.1_x64-setup.exe", "Pulse_0.99.1_x64_en-US.msi", "Pulse_1.0.0-rc.1_arm64-setup.exe", "Pulse_0.99.1_arm64_en-US.msi"]:
                (folder / name).write_bytes(b"x")
                (folder / (name + ".sig")).write_text(f"sig-{name}\n")
            (folder / "pulse.exe").write_bytes(b"x")
            self.assertEqual(make_manifest.main(["--dir", d, "--tag", "v1.0.0-rc.1", "--repo", "o/r", "--date", "2026-11-28T00:00:00Z"]), 0)
            m = json.loads((folder / "latest.json").read_text())
            self.assertEqual(m["version"], "1.0.0-rc.1")
            self.assertEqual(sorted(m["platforms"]), ["windows-aarch64", "windows-aarch64-msi", "windows-aarch64-nsis", "windows-x86_64", "windows-x86_64-msi", "windows-x86_64-nsis"])
            self.assertEqual(m["platforms"]["windows-x86_64"]["url"], "https://github.com/o/r/releases/download/v1.0.0-rc.1/Pulse_1.0.0-rc.1_x64-setup.exe")
            self.assertEqual(m["platforms"]["windows-x86_64-msi"]["signature"], "sig-Pulse_0.99.1_x64_en-US.msi")

    def test_unsigned_or_bad_tag_fails(self):
        with tempfile.TemporaryDirectory() as d:
            (pathlib.Path(d) / "Pulse_1.0.0_x64-setup.exe").write_bytes(b"x")
            self.assertEqual(make_manifest.main(["--dir", d, "--tag", "v1.0.0", "--repo", "o/r"]), 1)
            self.assertEqual(make_manifest.main(["--dir", d, "--tag", "1.0.0", "--repo", "o/r"]), 2)


if __name__ == "__main__":
    unittest.main()
