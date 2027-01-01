import contextlib
import functools
import itertools
import os
import re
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
# What follows the colon is only looked at, for the letter of the next drive can stand at its end. They begin with the
# colon and not the letter because that is much faster to search for.
ABSOLUTE = {
    "utf-8": re.compile(rb""":(?<=([A-Za-z]):)(?=((?:\\{1,2}|/)[^\0-\x1f<>:"|?*\\/][^\0-\x1f<>:"|?*]{0,400}))"""),
    "utf-16-le": re.compile(rb""":\0(?<=([A-Za-z])\0:\0)(?=((?:(?:\\\0){1,2}|/\0)(?:[^\0-\x1f<>:"|?*\\/]\0|[\s\S][^\0])(?:[^\0-\x1f<>:"|?*]\0|[\s\S][^\0]){0,400}))"""),
}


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


def layout(pdb):
    if not pdb.startswith(MSF):
        raise ValueError("it is no PDB")
    block, _, _, size, _, listed = struct.unpack_from("<6I", pdb, len(MSF))

    def blocks(length):
        return -(-length // block)

    directory = joined(pdb, block, struct.unpack_from(f"<{blocks(size)}I", pdb, listed * block), size)
    count = struct.unpack_from("<I", directory)[0]
    sizes = [0 if each == GONE else each for each in struct.unpack_from(f"<{count}I", directory, 4)]
    place, laid = 4 + 4 * count, []
    for each in sizes:
        laid.append((struct.unpack_from(f"<{blocks(each)}I", directory, place), each))
        place += 4 * blocks(each)
    return block, laid


def joined(pdb, block, numbers, length):
    return b"".join(pdb[number * block:(number + 1) * block] for number in numbers)[:length]


def streams(pdb):
    block, laid = layout(pdb)
    return [joined(pdb, block, numbers, length) for numbers, length in laid]


is_folder = functools.lru_cache(maxsize=None)(os.path.isdir)


def longest_folder(path):
    found = ""
    for part in re.finditer(r"[^\\/]+", path[2:]):
        begins, ends = part.start() + 2, part.end() + 2
        if found or part[0].strip(". "):
            if is_folder(path[:ends]):
                found = path[:ends]
                continue
        # In a command more words follow a folder.
        cuts = [begins + cut.start() for cut in re.finditer(r"[ ,;']", part[0]) if part[0][:cut.start()].strip(". ")]
        found = next((path[:cut] for cut in reversed(cuts) if is_folder(path[:cut])), found)
        break
    # Four bytes such as `D:\a` also come about by chance in what is no text.
    return "" if len(found) <= 4 and found == path else found


def folders(held):
    for way, absolute in ABSOLUTE.items():
        for path in absolute.finditer(held):
            if found := longest_folder(f"{path[1].decode()}:{path[2].decode(way, 'replace')}"):
                yield path.start(1), found, way


def fitted(name, taken, way):
    length = len(taken) // len("_".encode(way))
    return name[:length].ljust(length, "_").encode(way)


def in_place_of_homes(held, root):
    lower = held.lower()
    for home, name in release.homes(root).items():
        for shown, way in itertools.product(release.spellings(home), ("utf-8", "utf-16-le")):
            wanted = shown.encode(way).lower()
            instead = fitted(name, wanted, way)
            begins = lower.find(wanted)
            while begins >= 0:
                yield begins, instead
                begins = lower.find(wanted, begins + len(wanted))


def in_place_of_others(held):
    for begins, folder, way in folders(held):
        yield begins, fitted("computer", folder.encode(way), way)


def without_folders(pdb, root):
    # Each gets something of the same length in its place, for a PDB finds everything by where it lies.
    block, laid = layout(pdb)
    made = bytearray(pdb)
    whole = range(-(-len(pdb) // block))
    # A library of Microsoft names its files from `..\..`, and the linker makes that a folder above the checkout.
    for in_place in (functools.partial(in_place_of_homes, root=root), in_place_of_others):
        for numbers, length in [*laid, (whole, len(pdb))]:
            for begins, instead in in_place(joined(made, block, numbers, length)):
                for at, byte in enumerate(instead, begins):
                    made[numbers[at // block] * block + at % block] = byte
    return bytes(made)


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
    named = [home for home in release.homes(root) if any(release.names(each, home) for each in lower)]
    # Each home is found as a folder as well, and is said once.
    named = named or dict.fromkeys(folder for each in (pdb, *held) for _, folder, _ in folders(each))
    return said + [f"it names {each}" for each in named]


def gather(made, to, root):
    shutil.rmtree(to, ignore_errors=True)
    found, wrong = [], []
    for program in release.PROGRAMS:
        name, wanted = named((made / f"{program}.exe").read_bytes())
        if Path(name).name != name:
            sys.exit(f"symbols: {program}.exe names a folder of this computer: {name}")
        pdb = (made / name).read_bytes()
        with contextlib.suppress(IndexError, struct.error, ValueError):  # `faults` says what is wrong with it
            pdb = without_folders(pdb, root)
        wrong += [f"{name}: {why}" for why in faults(pdb, wanted, root)]
        found.append((name, wanted, pdb))
        print(f"{name}  {wanted}  {len(pdb) / (1 << 20):.1f} MB")
    if wrong:
        sys.exit("symbols: these cannot be handed on:\n" + "\n".join(wrong))
    to.mkdir(parents=True)
    for name, _, pdb in found:
        (to / name).write_bytes(pdb)
    (to / "ids.txt").write_text("".join(f"{each}\n" for _, each, _ in found), encoding="ascii", newline="\n")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit("python scripts/symbols.py    after `dev.py release`: writes target/symbols/*.pdb and target/symbols/ids.txt")
    gather(ROOT / "target/release", ROOT / "target/symbols", ROOT)
