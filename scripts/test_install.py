import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
LICENCES = ("LICENSE", "THIRD-PARTY-LICENCES.txt")
INSTALL = r"""
function cargo { $global:LASTEXITCODE = 0 }
function Get-Process {}
class Shortcut {
    [string] $TargetPath
    [string] $WorkingDirectory
    [Shortcut] CreateShortcut([string] $path) { return $this }
    [void] Save() {}
}
function New-Object { return [Shortcut]::new() }
try { & .\scripts\install.ps1 -Folder apps }
catch { Write-Output $_.Exception.Message; exit 1 }
"""


class Install(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory(dir=ROOT)
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.installed = self.root / "apps/simpleharness"
        (self.root / "scripts").mkdir()
        shutil.copyfile(ROOT / "scripts/install.ps1", self.root / "scripts/install.ps1")
        (self.root / "designs/icon").mkdir(parents=True)
        (self.root / "designs/icon/256.png").write_bytes(b"icon")
        release = self.root / "target/release"
        release.mkdir(parents=True)
        for suffix in ("", "-runner", "-pdf", "-hands"):
            (release / f"simpleharness{suffix}.exe").write_bytes(b"program")
        for name in LICENCES:
            shutil.copyfile(ROOT / name, self.root / name)

    def install(self):
        return subprocess.run(
            ["powershell", "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", INSTALL],
            cwd=self.root, capture_output=True, text=True,
        )

    def test_fresh_and_updated_licences_match_the_checkout(self):
        for state in ("fresh", "update"):
            with self.subTest(state=state):
                if state == "update":
                    for name in LICENCES:
                        (self.installed / name).write_bytes(b"outdated")
                result = self.install()
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                for name in LICENCES:
                    self.assertEqual((self.installed / name).read_bytes(), (ROOT / name).read_bytes())

    def test_missing_licence_stops_before_touching_the_installation(self):
        for name in LICENCES:
            with self.subTest(name=name):
                (self.root / name).unlink()
                result = self.install()
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(f"Missing source file: {self.root / name}", result.stdout)
                self.assertFalse(self.installed.exists())
                shutil.copyfile(ROOT / name, self.root / name)

    def test_missing_notices_leave_existing_program_and_backup_untouched(self):
        self.installed.mkdir(parents=True)
        program = self.installed / "simpleharness.exe"
        backup = self.installed / "simpleharness.exe.old"
        program.write_bytes(b"installed")
        backup.write_bytes(b"backup")
        (self.root / "THIRD-PARTY-LICENCES.txt").unlink()
        result = self.install()
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("THIRD-PARTY-LICENCES.txt", result.stdout)
        self.assertEqual(program.read_bytes(), b"installed")
        self.assertEqual(backup.read_bytes(), b"backup")
