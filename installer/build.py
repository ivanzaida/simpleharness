"""Builds the installer from the programs that `python scripts/dev.py release` has made.

  python installer/build.py    writes target/installer/simpleharness-<version>-x64.msi

It installs nothing. It needs WiX 5: dotnet tool install --global wix --version 5.0.2
"""
import os
import re
import shutil
import struct
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent
sys.path.insert(0, str(ROOT / "scripts"))

import release  # noqa: E402

OTHERS = {"simpleharness.png": "designs/icon/256.png", "LICENSE": "LICENSE", "THIRD-PARTY-LICENCES.txt": "THIRD-PARTY-LICENCES.txt"}
NAMES = [*(f"{program}.exe" for program in release.PROGRAMS), *OTHERS]
WIX = "5.0.2"


def run(*command, **more):
    done = subprocess.run([str(each) for each in command], capture_output=True, text=True, encoding="utf-8", errors="replace", **more)
    if done.returncode:
        sys.exit(f"installer: {Path(command[0]).name} failed:\n{done.stdout}{done.stderr}")
    return done.stdout


def icon():
    pictures = sorted((struct.unpack_from(">I", png, 16)[0], png) for png in (file.read_bytes() for file in (ROOT / "designs/icon").glob("*.png")))
    head, begins = struct.pack("<3H", 0, 1, len(pictures)), 6 + 16 * len(pictures)
    for side, png in pictures:
        # A byte has no room for 256, which is written as 0.
        head += struct.pack("<4B2H2I", side % 256, side % 256, 0, 0, 1, 32, len(png), begins)
        begins += len(png)
    return head + b"".join(png for _, png in pictures)


def actions(work):
    made = work / "actions.dll"
    # A PC with nothing on it does not have the C runtime of Visual Studio.
    run("rustc", "--edition=2024", "--crate-type=cdylib", "--target=x86_64-pc-windows-msvc", "-Dwarnings", "-Copt-level=s", "-Cpanic=abort",
        "-Cstrip=symbols", "-Ctarget-feature=+crt-static", "-Clinker=rust-lld.exe", f"--remap-path-prefix={ROOT}=simpleharness", "-o", made,
        HERE / "actions.rs", cwd=ROOT)
    return made


def package(files, version, to):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        sys.exit(f"installer: Windows Installer compares three numbers, and {version} is not that")
    wix = shutil.which("wix") or sys.exit(f"installer: WiX is missing: dotnet tool install --global wix --version {WIX}")
    found = run(wix, "--version").strip()
    if found.split("+")[0] != WIX:
        sys.exit(f"installer: this needs WiX {WIX}, and here is {found}")
    work = to.parent / f"{to.stem}.work"
    work.mkdir(parents=True, exist_ok=True)
    (work / "simpleharness.ico").write_bytes(icon())
    told = {"Version": version, "Files": files, "Names": ";".join(NAMES), "Icon": work / "simpleharness.ico", "Actions": actions(work)}
    run(wix, "build", "-arch", "x64", *(word for name, value in told.items() for word in ("-d", f"{name}={value}")),
        "-intermediatefolder", work, "-pdbtype", "none", "-o", to, HERE / "simpleharness.wxs")
    shutil.rmtree(work)


def main():
    made = ROOT / "target/release"
    release.look(ROOT, made)
    version, to = release.version(ROOT), ROOT / "target/installer"
    files = to / "files"
    shutil.rmtree(files, ignore_errors=True)
    files.mkdir(parents=True)
    for program in release.PROGRAMS:
        shutil.copy2(made / f"{program}.exe", files)
    for name, source in OTHERS.items():
        shutil.copy2(ROOT / source, files / name)
    msi = to / f"simpleharness-{version}-x64.msi"
    package(files, version, msi)
    print(f"{os.path.relpath(msi)}  {msi.stat().st_size / (1 << 20):.1f} MB")


if __name__ == "__main__":
    if len(sys.argv) > 1:
        sys.exit(__doc__)
    main()
