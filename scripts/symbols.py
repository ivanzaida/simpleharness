"""Puts the PDBs of a release where the workflow takes them from: they turn the addresses of a crash into places in the code.

  python scripts/symbols.py    after `dev.py release`: writes target/symbols/*.pdb and target/symbols/ids.txt
"""
import shutil
import struct
import sys
import uuid
from pathlib import Path

import release

ROOT = Path(__file__).resolve().parent.parent
DEBUG, CODEVIEW = 6, 2  # number of the directory, IMAGE_DEBUG_TYPE_CODEVIEW
MSF = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0"


def named(program):
    """The PDB that belongs to a program, and the id by which GlitchTip finds it."""
    table, at = release.directory(program, DEBUG)
    size = struct.unpack_from("<I", program, release.headers(program) + 24 + 112 + 8 * DEBUG + 4)[0]
    for entry in range(at(table), at(table) + size, 28):
        kind, length, _, begins = struct.unpack_from("<4I", program, entry + 12)
        if kind == CODEVIEW and program[begins:begins + 4] == b"RSDS":
            age = struct.unpack_from("<I", program, begins + 20)[0]
            name = program[begins + 24:begins + length].split(b"\0")[0].decode("utf-8")
            return name, f"{uuid.UUID(bytes_le=program[begins + 4:begins + 20])}-{age:x}"
    raise ValueError("it names no PDB")


def main():
    made, to = ROOT / "target/release", ROOT / "target/symbols"
    shutil.rmtree(to, ignore_errors=True)
    to.mkdir(parents=True)
    ids = []
    for program in release.PROGRAMS:
        name, debug_id = named((made / f"{program}.exe").read_bytes())
        if Path(name).name != name:
            sys.exit(f"symbols: {program}.exe names a folder of this computer: {name}")
        with open(made / name, "rb") as file:
            if file.read(len(MSF)) != MSF:
                sys.exit(f"symbols: {name} is no PDB")
        shutil.copy2(made / name, to)
        ids.append(debug_id)
        print(f"{name}  {debug_id}  {(made / name).stat().st_size / (1 << 20):.1f} MB")
    (to / "ids.txt").write_text("".join(f"{each}\n" for each in ids), encoding="ascii", newline="\n")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit(__doc__)
    main()
