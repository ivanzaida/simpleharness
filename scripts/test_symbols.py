import contextlib
import io
import struct
import sys
import tempfile
import unittest
from pathlib import Path

import release
import symbols
from test_release import ROOT, program

ID = "03020100-0504-0706-0809-0a0b0c0d0e0f-1a"
BLOCK = 512


def with_pdb(name, kind=2):
    made = bytearray(program())
    entry, record = 0x5000 + 0x900, 0x400 + 0x940
    struct.pack_into("<II", made, 0x80 + 24 + 112 + 48, entry, 28)
    held = b"RSDS" + bytes(range(16)) + struct.pack("<I", 0x1A) + name + b"\0"
    struct.pack_into("<12x4I", made, 0x400 + 0x900, kind, len(held), 0, record)
    made[record:record + len(held)] = held
    return bytes(made)


def pdb(holds=b"", guid=bytes(range(16)), age=0x1A):
    info = struct.pack("<3I", 20000404, 0, 1) + guid
    dbi = struct.pack("<iII", -1, 19990903, age)
    # Its blocks lie in the file from the last to the first.
    streams = [b"", info, b"", dbi, holds]
    blocks, numbers = [b"\0" * BLOCK] * 4, []
    for each in streams:
        pieces = [each[at:at + BLOCK].ljust(BLOCK, b"\0") for at in range(0, len(each), BLOCK)]
        numbers.append([len(blocks) + len(pieces) - 1 - at for at in range(len(pieces))])
        blocks += reversed(pieces)
    sizes = [len(each) for each in streams]
    sizes[2] = symbols.GONE
    directory = struct.pack(f"<{1 + len(sizes)}I", len(sizes), *sizes) + b"".join(struct.pack("<I", at) for each in numbers for at in each)
    listed = struct.pack("<I", len(blocks) + 1).ljust(BLOCK, b"\0")
    blocks += [listed, directory.ljust(BLOCK, b"\0")]
    blocks[0] = (symbols.MSF + struct.pack("<6I", BLOCK, 1, len(blocks), len(directory), 0, len(blocks) - 2)).ljust(BLOCK, b"\0")
    return b"".join(blocks)


class Symbols(unittest.TestCase):
    def test_pdb_is_known_by_the_id_that_a_crash_names(self):
        self.assertEqual(symbols.named(with_pdb(b"simpleharness.pdb")), ("simpleharness.pdb", ID))

    def test_program_without_a_pdb_is_a_fault(self):
        with self.assertRaises(ValueError):
            symbols.named(with_pdb(b"simpleharness.pdb", kind=16))


@unittest.skipUnless(sys.platform == "win32", "a release for a Mac has no PDB")
class Pdb(unittest.TestCase):
    def test_pdb_of_the_program_has_no_fault(self):
        self.assertEqual(symbols.faults(pdb(b"simpleharness\\crates\\app\\src\\main.rs"), ID, ROOT), [])

    def test_pdb_of_another_build_is_a_fault(self):
        for other in (pdb(guid=bytes(16)), pdb(age=0x1B)):
            [why] = symbols.faults(other, ID, ROOT)
            self.assertIn("it belongs to another program", why)

    def test_file_that_is_no_pdb_is_a_fault(self):
        for broken in (b"", symbols.MSF, pdb()[:BLOCK]):
            [why] = symbols.faults(broken, ID, ROOT)
            self.assertIn("it cannot be read", why)

    def test_folder_of_whoever_builds_is_found_also_where_a_block_ends(self):
        for way in ("utf-8", "utf-16-le"):
            for shown in (str(ROOT).upper(), str(ROOT).replace("\\", "/")):
                with self.subTest(way=way, shown=shown):
                    held = pdb(b"." * (BLOCK - 9) + shown.encode(way))
                    self.assertNotIn(shown.encode(way), held)
                    self.assertEqual(symbols.faults(held, ID, ROOT), [f"it names {ROOT}"])

    def test_folder_of_whoever_builds_is_taken_out_and_nothing_moves(self):
        # No folder is at the second, so only its name can give it away. One byte of its 佁 is an A in UTF-16.
        for root in (ROOT, Path("Q:\\开发\\Übung 佁\\Acme")):
            for way in ("utf-8", "utf-16-le"):
                for shown in (str(root).upper(), str(root).replace("\\", "/")):
                    with self.subTest(way=way, shown=shown):
                        begins, ends = b"." * (BLOCK - 9), "\\src\\main.rs".encode(way) * 90
                        held = pdb(begins + shown.encode(way) + ends)
                        made = symbols.without_folders(held, root)
                        self.assertEqual(symbols.faults(made, ID, root), [])
                        length = len(shown.encode(way)) // len("_".encode(way))
                        instead = "simpleharness"[:length].ljust(length, "_").encode(way)
                        before, after = symbols.streams(held), symbols.streams(made)
                        self.assertEqual(after, [*before[:4], begins + instead + ends])

    def test_any_folder_of_whoever_builds_is_found_and_taken_out(self):
        with tempfile.TemporaryDirectory(prefix="Jürgen builds ") as above:
            checkout = Path(above) / "checkout"
            checkout.mkdir()
            for shown in (above, above.upper(), above.replace("\\", "/"), above.replace("\\", "\\\\")):
                for before, after in (("\0", "\\edge_embedded_browser\\client\\win\\loader_override.cc\0"), ("cl -I", " -LQ:\\none"), ("Q:\\none ", "\0")):
                    for way in ("utf-8", "utf-16-le"):
                        with self.subTest(shown=shown, before=before, way=way):
                            begins = b"." * (BLOCK - 20) + before.encode(way)
                            held = pdb(begins + shown.encode(way) + after.encode(way))
                            self.assertIn(f"it names {shown}", symbols.faults(held, ID, checkout))
                            made = symbols.without_folders(held, checkout)
                            self.assertEqual(symbols.faults(made, ID, checkout), [])
                            length = len(shown.encode(way)) // len("_".encode(way))
                            instead = "computer".ljust(length, "_").encode(way)
                            self.assertEqual(symbols.streams(made)[4], begins + instead + after.encode(way))

    def test_folder_of_another_computer_stays(self):
        with tempfile.TemporaryDirectory() as folder:
            gone = f"{Path(folder).anchor}no-folder-of-this-computer\\crt\\new_scalar.obj"
        for holds in (gone.encode(), gone.encode("utf-16-le"), b"C:\\. C:\\.. https://crates.io"):
            with self.subTest(holds=holds):
                held = pdb(holds)
                self.assertEqual(symbols.faults(held, ID, ROOT), [])
                self.assertEqual(symbols.without_folders(held, ROOT), held)

    def test_pdbs_are_gathered_only_if_none_has_a_fault(self):
        with tempfile.TemporaryDirectory() as folder, contextlib.redirect_stdout(io.StringIO()):
            made, to = Path(folder) / "made", Path(folder) / "symbols"
            made.mkdir()
            for name in release.PROGRAMS:
                (made / f"{name}.exe").write_bytes(with_pdb(f"{name}.pdb".encode()))
                (made / f"{name}.pdb").write_bytes(pdb())
            symbols.gather(made, to, ROOT)
            self.assertEqual((to / "ids.txt").read_text().split(), [ID] * len(release.PROGRAMS))
            self.assertEqual(len(list(to.glob("*.pdb"))), len(release.PROGRAMS))

            (made / "simpleharness.pdb").write_bytes(pdb(str(ROOT).encode()))
            symbols.gather(made, to, ROOT)
            self.assertEqual(symbols.faults((to / "simpleharness.pdb").read_bytes(), ID, ROOT), [])

            for wrong in (pdb(age=1), b"MZ"):
                (made / "simpleharness-pdf.pdb").write_bytes(wrong)
                with self.assertRaisesRegex(SystemExit, "simpleharness-pdf.pdb: it"):
                    symbols.gather(made, to, ROOT)
                self.assertFalse(to.exists())


if __name__ == "__main__":
    unittest.main()
