import json
import msvcrt
import os
import subprocess
from pathlib import Path

EXE = ".exe"
TEMPORARY = ("TEMP", "TMP")
OF_DEPENDENCIES = (".d", ".rmeta", ".rlib", ".lib", ".exp", ".pdb", ".dll")
COMPILED = (".exe", ".pdb", ".lib", ".rlib", ".rmeta", ".dll")
OF_LURQ = Path(os.environ["LOCALAPPDATA"]) / "lurq/mcp"
IN_A_GROUP = {"creationflags": subprocess.CREATE_NEW_PROCESS_GROUP}
DETACHED = {"creationflags": subprocess.DETACHED_PROCESS}

share = os.link


def is_locked(place):
    """Locks the file for us, unless somebody else has. Windows unlocks it when its holder ends, however that happens."""
    try:
        msvcrt.locking(place.fileno(), msvcrt.LK_NBLCK, 1)
        return True
    except OSError:
        return False


def remove_lock(lock):
    """Fails while somebody has it open."""
    lock.unlink()


def keeps_in_place(folder):
    return open(folder / ".cargo-lock", "a")


def is_moved(folder, to):
    """Windows moves no folder in which a file is open, as cargo and `seed` have one."""
    try:
        folder.rename(to)
        return True
    except PermissionError:
        return False


def is_running(program):
    """Windows lets nobody write into a program that runs."""
    try:
        open(program, "r+b").close()
        return False
    except PermissionError:
        return True


def running_in(folder):
    return [program.stem for program in folder.glob("*.exe") if is_running(program)]


def processes(program):
    """It is the file that counts: other checkouts have programs of the same name, and so has the person."""
    asked = f"Get-CimInstance Win32_Process -Filter \"Name='{program.name}'\" | Select-Object ProcessId, ExecutablePath, CommandLine | ConvertTo-Json"
    asked = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; " + asked
    said = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", asked], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    found = json.loads(said or "[]")
    found = found if isinstance(found, list) else [found]  # one alone comes without the list
    # Windows does not say the file of a program that is another user's.
    return {each["ProcessId"]: each["CommandLine"] or "" for each in found if os.path.normcase(each["ExecutablePath"] or "") == os.path.normcase(program)}


def end(pid):
    subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)


def end_with_all_below(pid):
    subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True)
