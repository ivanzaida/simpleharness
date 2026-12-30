import contextlib
import ctypes
import fcntl
import os
import signal
import subprocess
from pathlib import Path

import stacks

EXE = ""
TEMPORARY = ("TMPDIR",)
OF_DEPENDENCIES = (".d", ".rmeta", ".rlib", ".dylib", ".a", ".o")
COMPILED = (".rmeta", ".rlib", ".dylib", ".a", ".o")
OF_LURQ = Path.home() / "Library/Application Support/lurq/mcp"
IN_A_GROUP = DETACHED = {"start_new_session": True}


def share(source, to):
    """A copy that takes no room until one of the two is written, so neither can spoil the other."""
    system = ctypes.CDLL(None, use_errno=True)
    if system.clonefile(os.fsencode(source), os.fsencode(to), 0):
        number = ctypes.get_errno()
        raise OSError(number, os.strerror(number), os.fspath(to))


def is_locked(place, how=fcntl.LOCK_EX):
    """Locks the file for us, unless somebody else has. The system unlocks it when its holder ends, however that happens."""
    try:
        fcntl.flock(place, how | fcntl.LOCK_NB)
        return True
    except BlockingIOError:
        return False


def remove_lock(lock):
    with open(lock, "r+") as place:
        if is_locked(place):
            lock.unlink()


def keeps_in_place(folder):
    """Not cargo's own lock: the cargo that we start would wait for us."""
    place = open(folder / ".in-use", "a")
    is_locked(place, fcntl.LOCK_SH)
    return place


def is_moved(folder, to):
    """The system would move it under everybody's hands."""
    with contextlib.ExitStack() as held:
        for name in (".in-use", ".cargo-lock"):
            if not (folder / name).exists():
                continue
            place = open(folder / name, "a")
            held.callback(place.close)
            if not is_locked(place):
                return False
        folder.rename(to)
        return True


def programs():
    system, path = ctypes.CDLL("/usr/lib/libproc.dylib"), ctypes.create_string_buffer(4096)
    pids = (ctypes.c_int * (system.proc_listallpids(None, 0) + 100))()
    many = system.proc_listallpids(pids, ctypes.sizeof(pids))
    # It says nothing of a program that is another user's.
    return {pid: Path(os.fsdecode(path.value)) for pid in pids[:many] if system.proc_pidpath(pid, path, len(path)) > 0}


def running_in(folder):
    return [program.name for program in programs().values() if program.parent == folder]


def processes(program):
    """It is the file that counts: other checkouts have programs of the same name, and so has the person."""
    asked = ["ps", "-ww", "-o", "command=", "-p"]
    return {pid: subprocess.run([*asked, str(pid)], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout.rstrip("\n") for pid, path in programs().items() if path == program}


def end(pid):
    with contextlib.suppress(ProcessLookupError):
        os.kill(pid, signal.SIGKILL)


def end_with_all_below(pid):
    for each in [pid, *(below for below, _ in stacks.below(pid))]:
        end(each)
