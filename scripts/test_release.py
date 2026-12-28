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


def program(subsystem=release.WINDOWED, holds=b"", at_start=(), delayed=()):
    head = bytearray(0x400)
    struct.pack_into("<I", head, 0x3C, 0x80)
    struct.pack_into("<HH", head, 0x80 + 6, 1, 0)
    struct.pack_into("<H", head, 0x80 + 20, 240)
    struct.pack_into("<H", head, 0x80 + 24 + 68, subsystem)
    struct.pack_into("<4I", head, 0x80 + 24 + 240 + 8, 0x1000, 0x5000, 0x1000, len(head))
    section = bytearray(0x1000)
    names = 0x800
    for (number, step, name), table, needed in ((release.IMPORTS, 0x100, at_start), (release.DELAYED_IMPORTS, 0x400, delayed)):
        if needed:
            struct.pack_into("<I", head, 0x80 + 24 + 112 + 8 * number, 0x5000 + table)
        for each, dll in enumerate(needed):
            struct.pack_into("<I", section, table + step * each + name, 0x5000 + names)
            section[names:names + len(dll)] = dll.encode()
            names += len(dll) + 1
    return bytes(head + section) + holds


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

    def test_dll_of_the_c_runtime_is_a_fault_also_when_it_is_needed_only_later(self):
        usual = ("KERNEL32.dll", "api-ms-win-core-synch-l1-2-0.dll")
        self.assertEqual(release.faults(program(at_start=usual, delayed=("dxgi.dll",)), ROOT), [])
        for name in ("VCRUNTIME140.dll", "vcruntime140_1.dll", "MSVCP140.dll", "ucrtbase.dll", "api-ms-win-crt-heap-l1-1-0.dll"):
            with self.subTest(name=name):
                self.assertEqual(release.faults(program(at_start=(*usual, name)), ROOT), [f"it needs {name}"])
                self.assertEqual(release.faults(program(at_start=usual, delayed=("dxgi.dll", name)), ROOT), [f"it needs {name}"])

    def test_runtime_that_python_itself_needs_is_found(self):
        self.assertIn("vcruntime140.dll", [name.lower() for name in release.dlls(Path(sys.executable).read_bytes())])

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
