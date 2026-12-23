"""The one way to build, check, test and drive simpleharness. Run it from anywhere inside a checkout or a worktree.

  python scripts/dev.py check           format, then lint every crate (no tests)
  python scripts/dev.py test [filter]   run the tests, or those whose name holds the filter
  python scripts/dev.py picture <filter>  the same, and what they show of the window is written into target/pictures
  python scripts/dev.py warm            build every dependency here, so that new worktrees can take them
  python scripts/dev.py seed            take built dependencies from another checkout (the others do it by themselves)
  python scripts/dev.py prove <agent>   let claude, codex or deepseek work through the real runner; `prove` alone tells more
  python scripts/dev.py run [fresh]     build the app and open its window, ready to be driven, with agents that only practise and a
                                        small project; everything is kept in target/practice, and `fresh` begins without all of it
  python scripts/dev.py ui <tool> [json]  call one of lurq's tools on that window; no arguments lists them
  python scripts/dev.py stop            close that window, and end the agents that it has left behind
  python scripts/dev.py open            build the app and open it as a person uses it, with their agents and chats
  python scripts/dev.py handbook        build the handbook and open it: every shared component, to look at and to try
"""

import base64
import concurrent.futures
import contextlib
import hashlib
import json
import msvcrt
import os
import re
import shutil
import signal
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
from pathlib import Path

import stacks

OWN = "simpleharness"  # every package of ours starts with this; their build results are never shared
MOST_LINES = 80
SILENCE = 120  # seconds without a word from the tests, after which they do not end by themselves
BUILDS_AT_ONCE = 3  # one takes every core and up to 2 GB; more at once would only slow each other and the person down
DEPS_KEY = "deps.key"


def git(*args, cwd=None):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, encoding="utf-8", check=True).stdout


if sys.argv[1:] == ["hook"]:  # Claude Code calls this before a plain `cargo`, and says where that will run
    os.chdir(json.load(sys.stdin)["cwd"])

ROOT = Path(git("rev-parse", "--show-toplevel").strip()).resolve()
TARGET = ROOT / "target"
APP_STATE = TARGET / "app.json"
PRACTICE = TARGET / "practice"
PRACTICE_DATA = PRACTICE / "data"
PRACTICE_RUNNER = TARGET / f"debug/{OWN}-practice.exe"


# --- Sharing built dependencies ---


def deps_key(root):
    """What the built dependencies follow from: with the same key in two checkouts, cargo rebuilds none of them."""
    said = hashlib.sha256()
    for path in [root / "Cargo.toml", root / ".cargo/config.toml", root / "rust-toolchain.toml", *sorted(root.glob("crates/*/Cargo.toml"))]:
        said.update(path.read_bytes().replace(b"\r\n", b"\n") if path.exists() else b"-")
    lock = (root / "Cargo.lock").read_text(encoding="utf-8") if (root / "Cargo.lock").exists() else ""
    said.update(lock.encode())
    return said.hexdigest()


def checkouts():
    """Every checkout of this repository, the main one first."""
    return [Path(line[9:]).resolve() for line in git("worktree", "list", "--porcelain", cwd=ROOT).splitlines() if line.startswith("worktree ")]


def is_ours(name):
    return re.match(rf"(lib)?{OWN}[-_.]", name) is not None


def share(pairs, link):
    def one(pair):
        source, to = pair
        try:
            os.link(source, to) if link else shutil.copy2(source, to)
        except FileExistsError:
            pass
        except OSError:
            shutil.copy2(source, to)

    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        list(pool.map(one, pairs))


def files_under(source, to):
    """The files of a folder of cargo's, without what is ours, with where each goes. Makes the folders."""
    pairs = []
    to.mkdir(parents=True, exist_ok=True)
    with os.scandir(source) as entries:
        for entry in entries:
            if is_ours(entry.name):
                continue
            if entry.is_dir():
                pairs += files_under(entry.path, to / entry.name)
            else:
                pairs.append((entry.path, to / entry.name))
    return pairs


def seed():
    """Fills an empty `target` with the dependencies another checkout has built.

    Compiled files are hard links: they take no time and no space, and neither cargo nor rustc writes into one in place.
    Cargo's records and rustc's lists of sources (`.d`) are copies, because those are written in place. The records are
    copied first: a record exists only once what it records is complete, so a build running in the other checkout cannot
    hand over half a file.
    """
    to = TARGET / "debug"
    if to.exists():
        return
    key = deps_key(ROOT)
    others = [path for path in checkouts() if path != ROOT and (path / "target/debug/deps").exists()]
    if not others:
        if checkouts()[0] != ROOT:
            print("seed: no checkout has built dependencies; run `warm` in the main one")
        return

    def rank(path):
        stamp = path / "target" / DEPS_KEY
        return stamp.exists() and stamp.read_text() == key

    source = next((path for path in others if rank(path)), others[0]) / "target/debug"
    began = time.time()
    partial = TARGET / "debug.partial"
    shutil.rmtree(partial, ignore_errors=True)
    records = files_under(source / ".fingerprint", partial / ".fingerprint")
    share(records, link=False)
    built = files_under(source / "deps", partial / "deps")
    # Only a test of ours is an .exe here. The linker does write into that in place, so sharing it would change it there too.
    tests = {Path(path).stem for path, _ in built if path.endswith(".exe")}
    built = [pair for pair in built if Path(pair[0]).stem not in tests]
    outputs = files_under(source / "build", partial / "build")
    share([pair for pair in built if pair[0].endswith(".d")], link=False)
    built = [pair for pair in built if not pair[0].endswith(".d")]
    share(built + [pair for pair in outputs if pair[0].endswith((".exe", ".pdb", ".lib", ".rlib", ".rmeta", ".dll"))], link=True)
    share([pair for pair in outputs if not pair[0].endswith((".exe", ".pdb", ".lib", ".rlib", ".rmeta", ".dll"))], link=False)
    partial.rename(to)
    print(f"seed: dependencies taken from {source.parents[1]} in {time.time() - began:.1f} s")


# --- Building ---


def is_locked(place):
    """Locks the file for us, unless somebody else has."""
    try:
        msvcrt.locking(place.fileno(), msvcrt.LK_NBLCK, 1)
        return True
    except OSError:
        return False


@contextlib.contextmanager
def turn():
    """Waits until fewer than BUILDS_AT_ONCE builds run on this computer, in whichever checkout, and gives the seconds waited.

    A place is a locked file. Windows unlocks it when its holder ends, however that happens.
    """
    folder = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir", cwd=ROOT).strip())
    places = [open(folder / f"build-{number}.lock", "w") for number in range(BUILDS_AT_ONCE)]
    began = time.time()
    try:
        while not any(is_locked(place) for place in places):
            time.sleep(0.2)
        yield time.time() - began
    finally:
        for place in places:
            place.close()


def remove(folder):
    """Removes what can be removed, also what is only for reading, like the objects of a git repository."""

    def again(call, path, _):
        with contextlib.suppress(OSError):
            os.chmod(path, stat.S_IWRITE)
            call(path)

    shutil.rmtree(folder, onexc=again)


@contextlib.contextmanager
def temporary_folder():
    """A folder for all that one run of the tests leaves behind, and gives the variables that lead programs there.

    A test cannot always remove its own: something may still have a file open, or it was stopped. What a run could not
    remove, the next one does. A run that still goes on has its file locked.
    """
    runs = Path(tempfile.gettempdir()) / f"{OWN}-tests"
    runs.mkdir(exist_ok=True)
    folder = runs / str(os.getpid())
    with open(f"{folder}.lock", "w") as mine:
        while not is_locked(mine):  # another run looks at this moment whether anybody holds it
            time.sleep(0.1)
        for lock in runs.glob("*.lock"):
            with contextlib.suppress(OSError), open(lock, "r+") as other:
                if lock.stem != folder.name and is_locked(other):
                    remove(lock.with_suffix(""))
        remove(folder)  # of an earlier run that had the same number
        folder.mkdir()
        try:
            yield {"TEMP": str(folder), "TMP": str(folder)}
        finally:
            remove(folder)
    for lock in runs.glob("*.lock"):
        if not lock.with_suffix("").exists():
            with contextlib.suppress(OSError):  # it belongs to a run that begins just now
                lock.unlink()


def heard(args, env):
    """Runs cargo to its end, and gives how it ended and the lines that it has said. Tests that do not end are stopped."""
    running = subprocess.Popen(["cargo", *args], cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, encoding="utf-8", errors="replace")
    said, last = [], time.time()

    def listen():
        nonlocal last
        for line in running.stdout:
            said.append(line.rstrip())
            last = time.time()

    listening = threading.Thread(target=listen, daemon=True)
    listening.start()
    while listening.is_alive():
        listening.join(1)
        # Once the first test runs, nothing is built any more.
        if time.time() - last > SILENCE and any(line.startswith("running ") for line in said):
            say_where_it_stands(running.pid, said)
            subprocess.run(["taskkill", "/PID", str(running.pid), "/T", "/F"], capture_output=True)
            listening.join(10)
            return 1, []
    return running.wait(), said


def say_where_it_stands(cargo, said):
    late = {line.split()[1] for line in said if "has been running for over" in line}
    ended = {line.split()[1] for line in said if re.match(r"test \S+ \.\.\. ", line)}
    print(f"test: nothing has happened for {SILENCE} s. These do not end: {', '.join(sorted(late - ended)) or 'nobody says which'}")
    for number, program in stacks.below(cargo):
        if re.match(r"\w+-[0-9a-f]{16}\.exe$", program):
            print(f"Its threads that are not idle, in {program}:\n" + "\n".join(stacks.stacks(number)))


def cargo(name, *args, variables=None):
    """Runs cargo and says one line, or the start of what went wrong."""
    seed()
    with turn() as waited:
        began = time.time()
        code, said = heard(args, {**os.environ, **(variables or {})})
        took = f"{time.time() - began:.1f} s" + (f" after waiting {waited:.0f} s for other builds" if waited > 2 else "")
    said = [line for line in said if line.strip()]
    outside = [line for line in said if re.match(r"\s*(Compiling|Checking) ", line) and OWN not in line]
    if code:
        useful = [line for line in said if not re.match(r"\s*(Compiling|Checking|Finished|Running|Locking|Blocking) |test .* \.\.\. (ok|ignored.*)$|running \d+ tests?$|test result: ok", line)]
        print("\n".join(useful[:MOST_LINES]))
        if len(useful) > MOST_LINES:
            print(f"... {len(useful) - MOST_LINES} more lines")
        print(f"{name}: failed after {took}")
        sys.exit(1)
    results = [int(count) for count in re.findall(r"test result: ok\. (\d+) passed", "\n".join(said))]
    passed = sum(results)
    print(f"{name}: ok, {took}" + (f", {passed} passed" if results else "") + (f", built {len(outside)} dependencies" if outside else ""))
    return passed


def check():
    subprocess.run(["cargo", "fmt", "--all"], cwd=ROOT, check=True, stderr=subprocess.DEVNULL)
    cargo("lint", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings")


def test(*filters, variables=None):
    # The window has 8 MB of stack, and so has a test that builds a page of it: without optimization 2 MB are not enough.
    variables = {"RUST_MIN_STACK": str(8 << 20), **(variables or {})}
    # Always the whole workspace: with `-p`, cargo picks other features and builds the dependencies a second time.
    with temporary_folder() as folders:
        passed = cargo("test", "test", "--workspace", "--lib", "--bins", "--tests", "--no-fail-fast", "--", *filters, variables=variables | folders)
    if filters and not passed:
        sys.exit(f"test: no test has {' or '.join(filters)} in its name")


def picture(*filters):
    folder = TARGET / "pictures"
    folder.mkdir(parents=True, exist_ok=True)
    began = time.time()
    try:
        test(*filters, variables={"SIMPLEHARNESS_PICTURES": str(folder)})
    finally:  # also of a test that failed: then they are wanted most
        for written in sorted(folder.glob("*.png")):
            if written.stat().st_mtime >= began:
                print(written)


def warm():
    cargo("dependencies for lint", "clippy", "--workspace", "--all-targets")
    cargo("dependencies for build and test", "test", "--workspace", "--lib", "--bins", "--tests", "--no-run")
    cargo("app", "build", "--workspace")
    (TARGET / DEPS_KEY).write_text(deps_key(ROOT))


def prove(*args):
    cargo("build", "build", "--workspace")
    proving = subprocess.Popen([TARGET / f"debug/{OWN}-prove.exe", *args], cwd=ROOT)
    signal.signal(signal.SIGINT, lambda *_: None)  # Ctrl+C reaches it as well, and it ends its agent before it goes
    sys.exit(proving.wait())


# --- Driving the window ---


def processes(program):
    """The number and the command line of each process of this program. It is the file that counts: other checkouts have
    programs of the same name, and so has the person."""
    asked = f"Get-CimInstance Win32_Process -Filter \"Name='{program.name}'\" | Select-Object ProcessId, ExecutablePath, CommandLine | ConvertTo-Json"
    asked = "[Console]::OutputEncoding = [Text.Encoding]::UTF8; " + asked
    said = subprocess.run(["powershell", "-NoProfile", "-NonInteractive", "-Command", asked], capture_output=True, text=True, encoding="utf-8", check=True).stdout
    found = json.loads(said or "[]")
    found = found if isinstance(found, list) else [found]  # one alone comes without the list
    # Windows does not say the file of a program that is another user's.
    return {each["ProcessId"]: each["CommandLine"] or "" for each in found if os.path.normcase(each["ExecutablePath"] or "") == os.path.normcase(program)}


def practice_runners():
    """Those that work with the folder of `run`. A test has some too, each with a folder of its own."""
    folder = os.path.normcase(PRACTICE_DATA)
    return [pid for pid, line in processes(PRACTICE_RUNNER).items() if os.path.normcase(line).rstrip('" ').endswith(folder)]


def end(pid):
    subprocess.run(["taskkill", "/PID", str(pid), "/F"], capture_output=True)
    print(f"stopped {pid}")


def stop():
    if APP_STATE.exists():
        pid = json.loads(APP_STATE.read_text())["pid"]
        if pid in processes(TARGET / f"debug/{OWN}.exe"):  # a number can belong to another program by now
            end(pid)
        APP_STATE.unlink()
    for pid in practice_runners():  # what it has started ends with it
        end(pid)
    ends = time.time() + 10
    while left := practice_runners():
        if time.time() > ends:
            sys.exit(f"stop: the runner is still there, process {', '.join(map(str, left))}")
        time.sleep(0.1)


def practice_project():
    """A small project in a git repository, which the runner knows. One that is there already stays as it is."""
    project = PRACTICE / "ferry-times"
    done = subprocess.run([PRACTICE_RUNNER, "--project", project, PRACTICE_DATA], stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8", errors="replace")
    if done.returncode:
        sys.exit(f"run: {done.stderr.strip()}")
    if (project / ".git").exists():
        return
    # Without anything of the person's own git: no name, no key to sign with, no hooks.
    env = {name: value for name, value in os.environ.items() if not name.startswith("GIT_")}
    env |= {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
    who = ["-c", "user.name=Practice", "-c", "user.email=practice@example.invalid", "-c", "core.autocrlf=false"]
    for command in [["init", "--initial-branch", "main"], ["add", "."], ["commit", "--message", "Read the timetables of the ferries"]]:
        subprocess.run(["git", *who, *command], cwd=project, env=env, check=True, capture_output=True)


def run(kind=None):
    if kind not in (None, "fresh"):
        sys.exit(f"run: there is `run` and `run fresh`, and no `run {kind}`")
    stop()
    cargo("build", "build", "--workspace")
    if kind == "fresh":
        if PRACTICE.exists():
            remove(PRACTICE)
        if PRACTICE.exists():
            sys.exit(f"run: a program still has something of {PRACTICE} open, so it cannot begin without it")
    else:
        practice_project()
        (PRACTICE_DATA / "shown.txt").unlink(missing_ok=True)  # so that each address in it is one of this window
    log = open(TARGET / "app.log", "w", encoding="utf-8")
    # The app then starts lurq's MCP server, leaves the focus alone and keeps away from the person's own agents and chats.
    env = {**os.environ, "SIMPLEHARNESS_DRIVEN": "1", "SIMPLEHARNESS_DATA": str(PRACTICE_DATA), "SIMPLEHARNESS_RUNNER": str(PRACTICE_RUNNER)}
    app = subprocess.Popen([TARGET / f"debug/{OWN}.exe"], cwd=ROOT, env=env, stdout=log, stderr=log, stdin=subprocess.DEVNULL, creationflags=getattr(subprocess, "CREATE_NEW_PROCESS_GROUP", 0))
    found = Path(os.environ["LOCALAPPDATA"]) / "lurq/mcp" / f"{app.pid}.json"
    ends = time.time() + 20
    while not found.exists():
        if app.poll() is not None or time.time() > ends:
            app.kill()
            print((TARGET / "app.log").read_text(encoding="utf-8", errors="replace")[-3000:])
            sys.exit("run: the app gave no address to drive it by; see above")
        time.sleep(0.1)
    server = json.loads(found.read_text(encoding="utf-8"))
    APP_STATE.write_text(json.dumps({"pid": app.pid, "url": server["url"], "token": server["token"], "session": None}))
    print(f"run: window open, process {app.pid}; look at it with `ui lurq_screenshot`, log in target/app.log")


def ask(state, method, params=None, answer=True):
    body = {"jsonrpc": "2.0", "method": method, "params": params or {}}
    if answer:
        body["id"] = 1
    headers = {"Authorization": f"Bearer {state['token']}", "Content-Type": "application/json", "Accept": "application/json, text/event-stream"}
    if state["session"]:
        headers["Mcp-Session-Id"] = state["session"]
    with urllib.request.urlopen(urllib.request.Request(state["url"], json.dumps(body).encode(), headers), timeout=60) as reply:
        state["session"] = reply.headers.get("Mcp-Session-Id") or state["session"]
        if not answer:
            return None
        for line in reply:
            text = line.decode("utf-8").strip().removeprefix("data:").strip()
            if text.startswith("{") and "id" in (said := json.loads(text)):
                if "error" in said:
                    sys.exit(f"ui: {said['error']['message']}")
                return said["result"]
    sys.exit("ui: no answer")


def ui(tool=None, arguments="{}"):
    if not APP_STATE.exists():
        sys.exit("ui: no window; start it with `run`")
    state = json.loads(APP_STATE.read_text())
    if not state["session"]:
        ask(state, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "dev", "version": "1"}})
        ask(state, "notifications/initialized", answer=False)
        APP_STATE.write_text(json.dumps(state))
    if not tool:
        for each in ask(state, "tools/list")["tools"]:
            print(f"{each['name']} {json.dumps(each['inputSchema'].get('properties', {}))[:300]}")
        return
    said = ask(state, "tools/call", {"name": tool, "arguments": json.loads(arguments)})
    for part in said["content"]:
        if part["type"] == "image":
            shots = TARGET / "shots"
            shots.mkdir(exist_ok=True)
            shot = shots / f"{time.strftime('%H%M%S')}-{len(list(shots.iterdir()))}.png"
            shot.write_bytes(base64.b64decode(part["data"]))
            print(shot)
        else:
            print(part.get("text", part))
    if said.get("isError"):
        sys.exit(1)


# --- For a person ---


def is_running(program):
    """Windows lets nobody write into a program that runs."""
    try:
        open(program, "r+b").close()
        return False
    except PermissionError:
        return True


def open_copy(copies, *programs):
    """Starts a copy of the first of these programs, with the others beside it: one that stays open then keeps nobody from
    building. Gives the names of earlier copies that still run."""
    cargo("build", "build", "--workspace")
    still_run = []
    for earlier in copies.glob("*"):
        running = [program.stem for program in earlier.glob("*.exe") if is_running(program)]
        still_run += running
        if not running:
            remove(earlier)
    folder = copies / time.strftime("%Y-%m-%d-%H%M%S")
    folder.mkdir(parents=True)
    for program in programs:
        shutil.copy2(TARGET / f"debug/{program}.exe", folder)
    # What a driven window is told is not for a person's.
    own = {name: value for name, value in os.environ.items() if not name.startswith("SIMPLEHARNESS_")}
    quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    subprocess.Popen([folder / f"{programs[0]}.exe"], cwd=folder, env=own, creationflags=subprocess.DETACHED_PROCESS, **quiet)
    return still_run


def open_app():
    still_run = open_copy(TARGET / "open", OWN, f"{OWN}-runner", f"{OWN}-pdf")
    print("open: the window is open")
    if f"{OWN}-runner" in still_run:
        print("open: the runner of an earlier copy still works, so this window uses that one. It ends once nothing runs and no window is open")


def open_handbook():
    open_copy(TARGET / "open-handbook", f"{OWN}-handbook")
    print("handbook: the window is open")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    commands = {"check": check, "test": test, "picture": picture, "warm": warm, "prove": prove, "seed": seed, "hook": seed, "run": run, "ui": ui, "stop": stop, "open": open_app, "handbook": open_handbook}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        sys.exit(__doc__)
    commands[sys.argv[1]](*sys.argv[2:])
