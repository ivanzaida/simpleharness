import contextlib
import io
import struct
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import release

ROOT = Path(__file__).resolve().parents[1]


def program(subsystem=release.WINDOWED, holds=b""):
    head = bytearray(0x200)
    struct.pack_into("<I", head, 0x3C, 0x80)
    struct.pack_into("<H", head, 0x80 + 24 + 68, subsystem)
    return bytes(head) + holds


@unittest.skipUnless(sys.platform == "win32", "a release for a Mac is an app of its own")
class Release(unittest.TestCase):
    def test_program_as_a_person_gets_it_has_no_fault(self):
        self.assertEqual(release.faults(program(holds=b"cargo\\registry\\src\\lurq-0.90.0\\src\\app.rs"), ROOT), [])

    def test_console_is_a_fault(self):
        self.assertEqual(release.faults(program(subsystem=3), ROOT), ["Windows opens a console for it"])

    def test_what_serves_development_is_found_in_either_way_of_writing(self):
        for mark, why in release.FOR_DEVELOPMENT.items():
            for way in ("utf-8", "utf-16-le"):
                with self.subTest(mark=mark, way=way):
                    self.assertEqual(release.faults(program(holds=b"." + mark.encode(way)), ROOT), [why])

    def test_folder_of_whoever_builds_is_found_in_any_case_and_with_any_slash(self):
        for shown in (str(ROOT).upper(), str(ROOT).replace("\\", "/")):
            with self.subTest(shown=shown):
                self.assertEqual(release.faults(program(holds=shown.encode()), ROOT), [f"it names {ROOT}"])

    def test_wrong_properties_and_faults_end_the_build(self):
        shown = [{"FileDescription": text, "ProductName": "simpleharness", "FileVersion": release.version(ROOT), "ProductVersion": release.version(ROOT)}
                 for text in release.PROGRAMS.values()]
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()):
            for name in release.PROGRAMS:
                (Path(folder) / f"{name}.exe").write_bytes(program())
            with self.assertRaisesRegex(SystemExit, "simpleharness-pdf.exe: its properties are"):
                release.look(ROOT, Path(folder))
            with mock.patch.object(release, "properties", return_value=shown):
                release.look(ROOT, Path(folder))
                (Path(folder) / "simpleharness-hands.exe").write_bytes(program(subsystem=3))
                with self.assertRaisesRegex(SystemExit, "simpleharness-hands.exe: Windows opens a console"):
                    release.look(ROOT, Path(folder))

    def test_programs_are_those_that_are_installed(self):
        installed = (ROOT / "scripts/install.ps1").read_text(encoding="utf-8")
        line = next(line for line in installed.splitlines() if line.startswith("$programs"))
        self.assertEqual([name.strip(" '") for name in line.split("=")[1].split(",")], list(release.PROGRAMS))
