"""What `python scripts/dev.py release` makes: the programs as a person gets them, and a look at whether they are that."""

import json
import os
import re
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
}
COMMAND = ["build", "--release", "--locked", "--no-default-features", "--package", OWN, "--package", f"{OWN}-core",
           *(word for program in PROGRAMS for word in ("--bin", program))]
WINDOWED = 2  # IMAGE_SUBSYSTEM_WINDOWS_GUI: Windows opens no console for it
# Each stands in a program that has what it belongs to.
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


def environment(root):
    flags = [f"--remap-path-prefix={home}={name}" for home, name in homes(root).items()]
    return {**os.environ, "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(flags)}


def subsystem(program):
    begins = struct.unpack_from("<I", program, 0x3C)[0]
    return struct.unpack_from("<H", program, begins + 24 + 68)[0]


def holds(program, text):
    """In either way that Windows programs write a text."""
    return any(text.lower().encode(way) in program for way in ("utf-8", "utf-16-le"))


def faults(program, root):
    """`program` is all that is in its file."""
    said = [] if subsystem(program) == WINDOWED else ["Windows opens a console for it"]
    lower = program.lower()  # only the letters of ASCII, so nothing moves
    said += [why for mark, why in FOR_DEVELOPMENT.items() if holds(lower, mark)]
    for home in homes(root):
        if any(holds(lower, each) for each in {home, home.replace("\\", "/")}):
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
