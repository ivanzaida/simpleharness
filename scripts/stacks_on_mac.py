import re
import subprocess
from pathlib import Path

from names import plain


def below(number):
    listed = subprocess.run(["ps", "-axo", "pid=,ppid=,comm="], capture_output=True, text=True, encoding="utf-8", errors="replace").stdout
    all_of_them = [(int(process), int(above), Path(name).name) for process, above, name in (line.split(None, 2) for line in listed.splitlines())]
    found = [(number, "")]
    for parent, _ in found:
        found += [(process, name) for process, above, name in all_of_them if above == parent and process != parent]
    return found[1:]


def threads(number):
    """The number of each thread, and its functions with the innermost first."""
    done = subprocess.run(["sample", str(number), "1", "-mayDie"], capture_output=True, text=True, encoding="utf-8", errors="replace")
    if "Call graph:" not in done.stdout:
        raise OSError(done.stderr.strip() or f"nobody says where process {number} stands")
    return threads_in(done.stdout)


def threads_in(said):
    """A thread that moved on meanwhile has several ways, and the one where it was most of the time comes first."""
    found, depth = [], 0
    for line in said.split("Call graph:")[1].split("Total number in stack")[0].splitlines():
        if begins := re.match(r"\s+\d+ Thread_(\w+)", line):
            found.append((begins[1], []))
            depth = 0
        elif found and (frame := re.match(r"([\s+!:|]*)\d+ (.+?)  \(in .+?\)(?:.*\]  (\S+:\d+))?", line)):
            depth = len(frame[1]) if len(frame[1]) > depth else float("inf")
            if depth < float("inf"):
                found[-1][1].insert(0, plain(frame[2])[:160] + (f"  {frame[3]}" if frame[3] else ""))
    return found
