import struct
import unittest

import symbols
from test_release import program


def with_pdb(name, kind=2):
    made = bytearray(program())
    entry, record = 0x5000 + 0x900, 0x400 + 0x940
    struct.pack_into("<II", made, 0x80 + 24 + 112 + 48, entry, 28)
    held = b"RSDS" + bytes(range(16)) + struct.pack("<I", 0x1A) + name + b"\0"
    struct.pack_into("<12x4I", made, 0x400 + 0x900, kind, len(held), 0, record)
    made[record:record + len(held)] = held
    return bytes(made)


class Symbols(unittest.TestCase):
    def test_pdb_is_known_by_the_id_that_a_crash_names(self):
        self.assertEqual(symbols.named(with_pdb(b"simpleharness.pdb")),
                         ("simpleharness.pdb", "03020100-0504-0706-0809-0a0b0c0d0e0f-1a"))

    def test_program_without_a_pdb_is_a_fault(self):
        with self.assertRaises(ValueError):
            symbols.named(with_pdb(b"simpleharness.pdb", kind=16))


if __name__ == "__main__":
    unittest.main()
