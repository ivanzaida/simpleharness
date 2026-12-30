import shutil
import struct
import sys
import uuid
from pathlib import Path

import release

ROOT = Path(__file__).resolve().parent.parent
DEBUG, CODEVIEW = 6, 2  # number of the directory, IMAGE_DEBUG_TYPE_CODEVIEW
MSF = b"Microsoft C/C++ MSF 7.00\r\n\x1aDS\0\0\0"
INFO, DBI = 1, 3  # numbers of streams
GONE = 0xFFFFFFFF


def debug_id(guid, age):
    return f"{uuid.UUID(bytes_le=guid)}-{age:x}"


def named(program):
    table, at = release.directory(program, DEBUG)
    size = struct.unpack_from("<I", program, release.headers(program) + 24 + 112 + 8 * DEBUG + 4)[0]
    for entry in range(at(table), at(table) + size, 28):
        kind, length, _, begins = struct.unpack_from("<4I", program, entry + 12)
        if kind == CODEVIEW and program[begins:begins + 4] == b"RSDS":
            age = struct.unpack_from("<I", program, begins + 20)[0]
            name = program[begins + 24:begins + length].split(b"\0")[0].decode("utf-8")
            return name, debug_id(program[begins + 4:begins + 20], age)
    raise ValueError("it names no PDB")


def streams(pdb):
    if not pdb.startswith(MSF):
        raise ValueError("it is no PDB")
    block, _, _, size, _, listed = struct.unpack_from("<6I", pdb, len(MSF))

    def joined(numbers, length):
        return b"".join(pdb[number * block:(number + 1) * block] for number in numbers)[:length]

    def blocks(length):
        return -(-length // block)

    directory = joined(struct.unpack_from(f"<{blocks(size)}I", pdb, listed * block), size)
    count = struct.unpack_from("<I", directory)[0]
    sizes = [0 if each == GONE else each for each in struct.unpack_from(f"<{count}I", directory, 4)]
    place, made = 4 + 4 * count, []
    for each in sizes:
        made.append(joined(struct.unpack_from(f"<{blocks(each)}I", directory, place), each))
        place += 4 * blocks(each)
    return made


def faults(pdb, wanted, root):
    try:
        held = streams(pdb)
        # The age in INFO can be raised by tools that add to a PDB. The one in DBI stays that of the program.
        found = debug_id(held[INFO][12:28], struct.unpack_from("<I", held[DBI], 8)[0])
    except (IndexError, struct.error, ValueError) as error:
        return [f"it cannot be read: {error}"]
    said = [] if found == wanted else [f"it belongs to another program: {found} and not {wanted}"]
    # A text can lie in two blocks that are far apart, and what is in no stream any more is still in the file.
    lower = [each.lower() for each in (pdb, *held)]
    return said + [f"it names {home}" for home in release.homes(root) if any(release.names(each, home) for each in lower)]


def gather(made, to, root):
    shutil.rmtree(to, ignore_errors=True)
    found, wrong = [], []
    for program in release.PROGRAMS:
        name, wanted = named((made / f"{program}.exe").read_bytes())
        if Path(name).name != name:
            sys.exit(f"symbols: {program}.exe names a folder of this computer: {name}")
        pdb = (made / name).read_bytes()
        wrong += [f"{name}: {why}" for why in faults(pdb, wanted, root)]
        found.append((name, wanted))
        print(f"{name}  {wanted}  {len(pdb) / (1 << 20):.1f} MB")
    if wrong:
        sys.exit("symbols: these cannot be handed on:\n" + "\n".join(wrong))
    to.mkdir(parents=True)
    for name, _ in found:
        shutil.copy2(made / name, to)
    (to / "ids.txt").write_text("".join(f"{each}\n" for _, each in found), encoding="ascii", newline="\n")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit("python scripts/symbols.py    after `dev.py release`: writes target/symbols/*.pdb and target/symbols/ids.txt")
    gather(ROOT / "target/release", ROOT / "target/symbols", ROOT)
