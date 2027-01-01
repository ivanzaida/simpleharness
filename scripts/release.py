import ctypes
import json
import os
import re
import shlex
import struct
import subprocess
import sys
from pathlib import Path

OWN = "simpleharness"
PROGRAMS = {
    OWN: "simpleharness",
    f"{OWN}-runner": "Runs the agents of simpleharness",
    f"{OWN}-pdf": "Reads PDF files for simpleharness",
    f"{OWN}-hands": "Uses other programs for the agents of simpleharness",
    f"{OWN}-remote": "Connects your other devices to simpleharness",
}
COMMAND = ["build", "--release", "--locked", "--no-default-features", "--package", OWN, "--package", f"{OWN}-core",
           *(word for program in PROGRAMS for word in ("--bin", program))]
WINDOWED = 2  # IMAGE_SUBSYSTEM_WINDOWS_GUI
IMPORTS, DELAYED_IMPORTS = (1, 20, 12), (13, 32, 4)  # number of the directory, size of an entry, where in it the name of the DLL is
# What Windows has of it counts as well: with that a program would have two runtimes, its own and this one.
C_RUNTIME = re.compile(r"(vcruntime|msvcp|msvcr|concrt|vccorlib|vcomp|mfc|ucrtbase|api-ms-win-crt-).*\.dll", re.I)
FOR_DEVELOPMENT = {
    "SIMPLEHARNESS_DRIVEN": "it can be driven",
    "lurq_screenshot": "it has the MCP server of lurq",
    "ferry-times": "it has the project to practise with",
    "timetable.md": "it has the agents to practise with",
}


def version(root):
    return re.search(r'^version = "(.+?)"$', (root / "Cargo.toml").read_text(encoding="utf-8"), re.M)[1]


def homes(root):
    """Of the computer that builds: a panic names the file it happened in, and a dependency lies in one of these."""
    rustup = os.environ.get("RUSTUP_HOME", Path.home() / ".rustup")
    return {str(root): "simpleharness", str(Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))): "cargo", str(Path(rustup)): "rustup"}


def short(folder):
    """`C:\\Users\\kim\\CARGO~1`, as some build scripts name a folder. Itself if it has no such name."""
    room = ctypes.create_unicode_buffer(32768)
    return room.value if ctypes.windll.kernel32.GetShortPathNameW(folder, room, len(room)) else folder


def environment(root):
    # A PC with nothing on it does not have the C runtime of Visual Studio. The crates that build C go by this flag too.
    flags = ["-Ctarget-feature=+crt-static", *(f"--remap-path-prefix={home}={name}" for home, name in homes(root).items())]
    # The C in some dependencies names its files as well.
    named = dict.fromkeys(each for home in homes(root) for each in (home, short(home)))
    in_c = " ".join(shlex.quote(f"/d1trimfile:{each}") for each in named)
    # The lines go into the PDB beside each program, which nobody gets, and none into the program.
    return {**os.environ, "CARGO_PROFILE_RELEASE_DEBUG": "line-tables-only", "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags), "CC_SHELL_ESCAPED_FLAGS": "1", "CFLAGS": in_c, "CXXFLAGS": in_c}


def subsystem(program):
    return struct.unpack_from("<H", program, headers(program) + 24 + 68)[0]


def headers(program):
    return struct.unpack_from("<I", program, 0x3C)[0]


def directory(program, number):
    head = headers(program)
    sections, size = struct.unpack_from("<H", program, head + 6)[0], struct.unpack_from("<H", program, head + 20)[0]
    laid = [struct.unpack_from("<4I", program, head + 24 + size + 40 * number + 8) for number in range(sections)]

    def at(address):
        for _, begins, length, place in laid:
            if begins <= address < begins + length:
                return address - begins + place
        raise ValueError(f"nothing of the file is at {address:#x}")

    return struct.unpack_from("<I", program, head + 24 + 112 + 8 * number)[0], at


def dlls(program):
    named = []
    for number, step, name in (IMPORTS, DELAYED_IMPORTS):
        table, at = directory(program, number)
        entry = at(table) if table else None
        while entry is not None and (address := struct.unpack_from("<I", program, entry + name)[0]):
            begins = at(address)
            named.append(program[begins:program.index(b"\0", begins)].decode("ascii"))
            entry += step
    return named


def of_the_c_runtime(program):
    return [f"it needs {name}" for name in dlls(program) if C_RUNTIME.fullmatch(name)]


def holds(program, text):
    return any(text.lower().encode(way) in program for way in ("utf-8", "utf-16-le"))


def spellings(home):
    return {each for name in (home, short(home)) for each in (name, name.replace("\\", "/"))}


def names(lower, home):
    return any(holds(lower, each) for each in spellings(home))


def faults(program, root):
    said = [] if subsystem(program) == WINDOWED else ["Windows opens a console for it"]
    said += of_the_c_runtime(program)
    lower = program.lower()  # only the letters of ASCII, so nothing moves
    said += [why for mark, why in FOR_DEVELOPMENT.items() if holds(lower, mark)]
    for home in homes(root):
        if names(lower, home):
            said.append(f"it names {home}")
    return said


def properties(files):
    listed = ", ".join("'" + str(file).replace("'", "''") + "'" for file in files)
    asked = f"[Console]::OutputEncoding = [Text.Encoding]::UTF8; ConvertTo-Json @(Get-Item -LiteralPath {listed} | ForEach-Object {{ $_.VersionInfo | Select-Object FileDescription, ProductName, FileVersion, ProductVersion }})"
    said = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", asked], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    return json.loads(said)


def look(root, folder):
    files = [folder / f"{program}.exe" for program in PROGRAMS]
    wrong = []
    for file, shown, description in zip(files, properties(files), PROGRAMS.values()):
        wanted = {"FileDescription": description, "ProductName": OWN, "FileVersion": version(root), "ProductVersion": version(root)}
        if shown != wanted:
            wrong.append(f"{file.name}: its properties are {shown}")
        wrong += [f"{file.name}: {why}" for why in faults(file.read_bytes(), root)]
        print(f"{file}  {file.stat().st_size / (1 << 20):.1f} MB")
    if wrong:
        sys.exit("release: these are not as a person should get them:\n" + "\n".join(wrong))
