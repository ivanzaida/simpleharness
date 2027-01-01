"""The one way to build, check, test and drive simpleharness. Run it from anywhere inside a checkout or a worktree.

  python scripts/dev.py check           check licences, format, then lint every crate (no tests)
  python scripts/dev.py test [filter]   run the tests, or those whose name holds the filter
  python scripts/dev.py test --ci       run the ordinary tests and report what GitHub leaves out
  python scripts/dev.py test --agent claude|codex  run only that program's ignored tests with a local model
  python scripts/dev.py test --release [filter]  build the release, and give its programs to the tests that start them
  python scripts/dev.py release         build the programs as a person gets them into target/release, and look whether they are that
  python scripts/dev.py picture <filter>  the same, with those that hold nothing but a picture; what they show of the window goes into target/pictures
  python scripts/dev.py warm            build every dependency here, so that new worktrees can take them
  python scripts/dev.py seed            take built dependencies from another checkout (the others do it by themselves)
  python scripts/dev.py prove <agent>   let claude, codex or deepseek work through the real runner; `prove` alone tells more
  python scripts/dev.py prove computer <agent>  let it do ten tasks in real apps and write a table; it takes the mouse and the keyboard
  python scripts/dev.py run [fresh]     build the app and open its window, ready to be driven, with agents that only practise and a
                                        small project; everything is kept in target/practice, and `fresh` begins without all of it,
                                        with the project on the disk but not in the list
  python scripts/dev.py run again       open a window onto the runner that still works after the last one was closed; builds nothing
  python scripts/dev.py run handbook    build the handbook and open its window instead, ready to be driven as well
  python scripts/dev.py ui <tool> [json]  call one of lurq's tools on that window; no arguments lists them
  python scripts/dev.py stop            close that window, and end the agents that it has left behind
  python scripts/dev.py open            build the app and open it as a person uses it, with their agents and chats
  python scripts/dev.py handbook        build the handbook and open it: every shared component, to look at and to try
  python scripts/dev.py notice <chat> [away]  have Windows show a notice about the chat with this number, or take it away. Windows does
                                        that only once `open` has been there, and both from a terminal of the person

On a Mac it is `python3`, and there is no `prove computer` yet and no `notice`: only simpleharness.app can show one there.
"""

import base64
import concurrent.futures
import contextlib
import hashlib
import itertools
import json
import os
import re
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

import stacks

if sys.platform == "darwin":
    import on_mac as system
else:
    import on_windows as system

OWN = "simpleharness"  # every package of ours starts with this; their build results are never shared
MOST_LINES = 80
SILENCE = 120  # seconds
SILENT_TEST = 60  # so many seconds, and libtest says that a test still runs, but not if they run one at a time
BUILDS_AT_ONCE = 3  # one takes every core and up to 2 GB; more at once would only slow each other and the person down
# These wait for other programs most of the time: sixteen at once take five cores, and the others get what is left of a turn.
CORE_TESTS = "crates/core/tests/all/main.rs"
CORE_ITSELF = "crates/core/src/lib.rs"
PROVE = "crates/core/src/bin/prove/main.rs"
UI_TESTS = "crates/ui/tests/all/main.rs"
RELAY_TESTS = "crates/relay/tests/all/main.rs"
APP_TESTS = "crates/app/tests/all/main.rs"
WAITING_TESTS = {CORE_TESTS: "", APP_TESTS: "whole::"}
# Copying a database and sending 63 MiB through the runner compete with the other tests for disk and CPU.
FIRST_ON_GITHUB = {
    CORE_TESTS: "conversation::long::conversation_of_twenty_thousand_entries_is_copied_and_gone_back_in_at_once",
    APP_TESTS: "whole::waiting::whole_waiting_message_one_byte_too_long_stays_in_the_box",
}
# Tests with real windows, or that fail if something takes longer than it should. Each is a part of their names.
ALONE = {
    CORE_TESTS: (
        "hands_act::",
        "hands_look::",
        FIRST_ON_GITHUB[CORE_TESTS],
        "claude_code::meanwhile::claude_code_begins_no_turn_with_what_it_has_not_taken",
        "claude_code::search::claude_code_search_has_nothing_but_the_search_and_ends_with_it",
        "claude_code::claude_code_does_not_wait_for_its_version",
        "codex::calls::codex_calls_without_lines_wait_only_once",
        "codex::codex_is_stopped_when_it_uses_a_tool_that_is_not_ours",
        "codex::empty_pc_codex_ends_the_network_wait_and_can_answer_again",
        "codex::going_on::codex_does_not_begin_anew_where_it_should_go_on",
        "codex::search::codex_search_has_nothing_but_the_search_and_ends_with_it",
        "codex::search::empty_pc_codex_search_can_retry_after_a_network_wait",
        "commands::commands_and_whoever_waits_for_one_are_let_go_together_when_the_person_steers",
        "computer::shown::computer_ends_the_call_after_the_third_failure",
        "computer::tool::computer_does_not_hold_the_log_for_a_program_that_does_not_end",
        "conversation::conversation_loses_at_most_a_second_when_the_runner_is_killed",
        "room::looking_back::chat_history_searches_twenty_thousand_entries_within_half_a_second",
        "room::room_can_be_made_anew_after_a_program_was_killed",
        "runner::crashes::crash_that_is_being_sent_keeps_no_runner_and_is_still_there_afterwards",
        "runner::helpers::runner_gives_git_a_moment_after_a_stop_to_say_what_a_cut_off_helper_has_left",
        "runner::helpers::runner_stops_at_once_while_git_looks_at_what_a_helper_has_left",
        "runner::on_screen::runner_gives_the_mouse_to_nobody_before_the_hands_that_had_it_have_ended",
        "runner::programs::runner_ends_with_its_last_window_after_everything_was_stopped_whatever_is_planned",
        "runner::updates::update_look_keeps_no_runner_from_ending",
        "scripts::engine::script_has_no_list_so_long_that_the_engine_never_comes_back",
        "scripts::engine::script_that_goes_on_with_lists_of_numbers_is_ended_at_once",
        "scripts::engine::script_that_never_ends_is_ended_at_once",
        "server::server_drops_a_call_when_the_client_goes_away",
        "servers::pictures::servers_have_their_time_for_unpacking_images_too",
    ),
    CORE_ITSELF: (
        "clock::windows::tests::",
        "hands::act::person::system::",
        "hands::look::picture::system::",
        "hands::look::windows_tests::",
        "conversation::changes::disk::tests::changes_are_seen_beside_files_that_hang_again_and_again",
        "conversation::changes::disk::tests::changes_keep_the_last_view_when_reads_are_denied_or_hang",
        "tools::steered::",
    ),
    APP_TESTS: (
        "on_screen::whole::",
        "outside::outside_windows_11_says_that_it_rounds_a_window",
        FIRST_ON_GITHUB[APP_TESTS],
        "search::search_shows_what_each_letter_finds_at_once",
        "story::story_of_ten_thousand_entries",
    ),
    PROVE: (
        "computer::apps::tests::prove_computer_closes_what_it_has_opened_although_explorer_does_not_answer",
        "computer::apps::tests::prove_computer_knows_which_app_is_in_use_and_closes_what_it_has_opened",
    ),
    RELAY_TESTS: ("a_removed_device_that_goes_on_talking_does_not_keep_its_place",),
    UI_TESTS: ("command_menu::command_menu_is_not_opened_by_what_is_pasted",),
}
# Those of them that fail beside each other.
ONE_AT_A_TIME = {
    CORE_TESTS: ("hands_look::look_compares_two_looks",),
    CORE_ITSELF: (
        "hands::look::windows_tests::look_does_not_read_again_what_was_read_when_the_window_had_just_settled",
        "hands::look::windows_tests::look_reads_controls_at_most_three_times_per_click_even_without_a_reply",
    ),
}
AGENT_TESTS = {
    "claude": ("live_claude_code_", "live_changes_of_claude_code_"),
    "codex": ("live_codex_", "live_changes_of_codex_"),
}
NEED_CAPTURE = {
    CORE_ITSELF: ["hands::look::picture::tests::look_takes_what_a_window_has_given_to_be_drawn"],
    APP_TESTS: [
        "on_screen::whole::on_screen_is_drawn_over_the_windows_of_a_person",
        "on_screen::whole::on_screen_cursor_lies_above_the_menus_of_its_window",
        "on_screen::whole::on_screen_sign_can_be_pressed_and_dragged_and_takes_nothing_beside_it",
    ],
}
NEEDS_DRIVING = "on_screen::whole::"
ONLY_PICTURES = {"crates/handbook/tests/all/main.rs": "handbook_pages_have_their_pictures::"}
WAITING_AT_ONCE = 16
WITH_A_VALUE = {"--color", "--format", "--logfile", "--shuffle-seed", "--skip", "--test-threads", "-Z"}  # of the options of libtest
COMPUTING_AT_ONCE = max(2, os.cpu_count() // 2)
DEPS_KEY = "deps.key"
BUILDS = [f"build-{number}" for number in range(BUILDS_AT_ONCE)]


def git(*args, cwd=None):
    return subprocess.run(["git", *args], cwd=cwd, capture_output=True, text=True, encoding="utf-8", check=True).stdout


if sys.argv[1:] == ["hook"]:  # Claude Code calls this before a plain `cargo`, and says where that will run
    os.chdir(json.load(sys.stdin)["cwd"])

ROOT = Path(git("rev-parse", "--show-toplevel").strip()).resolve()
TARGET = ROOT / "target"
DEBUG = TARGET / "debug"
APP = TARGET / f"debug/{OWN}{system.EXE}"
HANDBOOK = TARGET / f"debug/{OWN}-handbook{system.EXE}"
APP_STATE = TARGET / "app.json"
PRACTICE = TARGET / "practice"
PRACTICE_DATA = PRACTICE / "data"
PRACTICE_RUNNER = TARGET / f"debug/{OWN}-practice{system.EXE}"


def deps_key(root):
    """With the same key in two checkouts, cargo rebuilds none of the dependencies."""
    said = hashlib.sha256()
    for path in [root / "Cargo.toml", root / ".cargo/config.toml", root / "rust-toolchain.toml", *sorted(root.glob("crates/*/Cargo.toml"))]:
        said.update(path.read_bytes().replace(b"\r\n", b"\n") if path.exists() else b"-")
    lock = (root / "Cargo.lock").read_text(encoding="utf-8") if (root / "Cargo.lock").exists() else ""
    said.update(lock.encode())
    return said.hexdigest()


def checkouts():
    """The main one first."""
    return [Path(line[9:]).resolve() for line in git("worktree", "list", "--porcelain", cwd=ROOT).splitlines() if line.startswith("worktree ")]


def is_ours(name):
    """The tests of each crate are a program `all`."""
    return re.match(rf"(lib)?{OWN}[-_.]|all-[0-9a-f]{{16}}(\.|$)", name) is not None


def share(pairs, link):
    def one(pair):
        source, to = pair
        try:
            system.share(source, to) if link else shutil.copy2(source, to)
        except FileExistsError:
            pass
        except OSError:
            shutil.copy2(source, to)

    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        list(pool.map(one, pairs))


def files_under(source, to, deeper=True):
    pairs = []
    to.mkdir(parents=True, exist_ok=True)
    with os.scandir(source) as entries:
        for entry in entries:
            if is_ours(entry.name):
                continue
            if entry.is_dir():
                pairs += files_under(entry.path, to / entry.name) if deeper else []
            else:
                pairs.append((entry.path, to / entry.name))
    return pairs


def has_right_ones(root, key):
    """A checkout that needs others by now may have built over those that its key was written for."""
    try:
        return (root / "target" / DEPS_KEY).read_text() == key == deps_key(root) and (root / "target/debug/deps").exists()
    except OSError:
        return False


def copy_dependencies(source, to):
    """Compiled files are hard links on Windows, for neither cargo nor rustc nor the linker in `.cargo/config.toml` writes into one in
    place. Cargo's records and rustc's lists of sources (`.d`) are copies, because those are written in place."""
    # First: a record exists only once what it records is complete, so a build in the other checkout hands over no half file.
    records = files_under(source / ".fingerprint", to / ".fingerprint")
    share(records, link=False)
    # What else is in it, folders too, belongs to a build that goes on there, and can be gone before it is copied.
    built = [pair for pair in files_under(source / "deps", to / "deps", deeper=False) if pair[0].endswith(system.OF_DEPENDENCIES)]
    outputs = files_under(source / "build", to / "build")
    share([pair for pair in built if pair[0].endswith(".d")], link=False)
    built = [pair for pair in built if not pair[0].endswith(".d")]
    share(built + [pair for pair in outputs if pair[0].endswith(system.COMPILED)], link=True)
    share([pair for pair in outputs if not pair[0].endswith(system.COMPILED)], link=False)


def comes_true(what):
    """A program that was just stopped is gone in a moment, and so is a virus scanner that looks into new files."""
    ends = time.time() + 5
    while not what():
        if time.time() > ends:
            return False
        time.sleep(0.1)
    return True


def runs_nothing():
    """A program can be moved while it runs, and then no longer finds what lay beside it."""
    return not any(system.running_in(folder) for folder in (DEBUG, DEBUG / "deps"))


def is_replaced(new, old):
    if DEBUG.exists() and not (comes_true(runs_nothing) and comes_true(lambda: system.is_moved(DEBUG, old))):
        return False
    if comes_true(lambda: system.is_moved(new, DEBUG)):
        return True
    if old.exists():
        comes_true(lambda: system.is_moved(old, DEBUG))
    return False


def take_dependencies(replaces):
    key, stamp = deps_key(ROOT), TARGET / DEPS_KEY
    if has_right_ones(ROOT, key):
        return
    if stamp.exists():
        stamp.write_text("")  # cargo can build over what it was written for. Removing it fails while somebody reads it
    others = [path for path in checkouts() if path != ROOT and (path / "target/debug/deps").exists()]
    right = next((path for path in others if has_right_ones(path, key)), None)
    if (DEBUG / "deps").exists() and not (right and replaces):
        return
    if not others:
        if checkouts()[0] != ROOT:
            print("seed: no checkout has built dependencies; run `warm` in the main one")
        return
    source = right or others[0]
    spare = TARGET / f"debug.{os.getpid()}-{time.time_ns()}"
    began = time.time()
    try:
        is_free = comes_true(runs_nothing)
        if is_free:
            copy_dependencies(source / "target/debug", spare / "new")
            if right and not has_right_ones(right, key):
                raise OSError("it has got others meanwhile")
            is_free = is_replaced(spare / "new", spare / "old")
    except OSError as error:
        print(f"seed: nothing could be taken from {source}: {error}")
        return
    if not DEBUG.exists():
        print(f"seed: something keeps the dependencies from being moved to target/debug, so cargo builds all of them. They lie in target/{spare.name} until the next command, with what was there before")
        return
    if not is_free:
        print("seed: something runs or builds in target/debug, so all of it stays, and cargo builds the dependencies that do not fit; `stop` closes the window")
        return
    if right:
        stamp.write_text(key)
    print(f"seed: dependencies taken from {source} in {time.time() - began:.1f} s")


seeded = None


def seed(replaces=True):
    """What is kept open leaves target/debug where it is until this program ends, for it may start what it has built there."""
    global seeded
    if seeded is not None:
        return
    folder = Path(git("rev-parse", "--absolute-git-dir", cwd=ROOT).strip())
    with open(folder / "seed.lock", "w") as place:
        while not system.is_locked(place):
            time.sleep(0.1)
        take_dependencies(replaces)
        seeded = [system.keeps_in_place(DEBUG)] if DEBUG.exists() else []
        # Also of one that was stopped. What is left when this program ends, the next one removes.
        if DEBUG.exists() and (replaced := list(TARGET.glob("debug.*"))):
            start(lambda: [remove(each) for each in replaced])


@contextlib.contextmanager
def turn(places=BUILDS, says=None):
    """A place is a locked file, the same for all worktrees."""
    folder = Path(git("rev-parse", "--path-format=absolute", "--git-common-dir", cwd=ROOT).strip())
    places = [open(folder / f"{place}.lock", "w") for place in places]
    began = time.time()
    try:
        while not any(system.is_locked(place) for place in places):
            if says:
                print(says, flush=True)
                says = None
            time.sleep(0.2)
        yield time.time() - began
    finally:
        for place in places:
            place.close()


def remove(folder):
    """Also what is only for reading, like the objects of a git repository. What cannot be removed stays."""

    def again(call, path, _):
        with contextlib.suppress(OSError):
            os.chmod(path, stat.S_IWRITE)
            call(path)

    shutil.rmtree(folder, **{"onexc" if sys.version_info >= (3, 12) else "onerror": again})


def remove_copied(folder, names):
    """Somebody can have moved the data of the app into it, and those are never ours to delete."""
    for name in names:
        with contextlib.suppress(OSError):
            (folder / name).unlink()
    with contextlib.suppress(OSError):
        folder.rmdir()


def own_folder(runs):
    """An earlier run can have had the same number, and something may still have a file of it open."""
    for more in itertools.count():
        folder = runs / f"{os.getpid()}-{more}"
        mine = open(f"{folder}.lock", "w")
        while not system.is_locked(mine):  # another run looks at this moment whether anybody holds it
            time.sleep(0.1)
        remove(folder)
        with contextlib.suppress(FileExistsError):
            folder.mkdir()
            return folder, mine
        mine.close()


@contextlib.contextmanager
def temporary_folder():
    """A test cannot always remove its own: something may still have a file open, or it was stopped. What a run could not
    remove, the next one does. A run that still goes on has its file locked."""
    runs = Path(tempfile.gettempdir()) / f"{OWN}-tests"
    runs.mkdir(exist_ok=True)
    folder, mine = own_folder(runs)
    with mine:
        for lock in runs.glob("*.lock"):
            with contextlib.suppress(OSError), open(lock, "r+") as other:
                if lock.stem != folder.name and system.is_locked(other):
                    remove(lock.with_suffix(""))
        try:
            yield dict.fromkeys(system.TEMPORARY, str(folder))
        finally:
            remove(folder)
    for lock in runs.glob("*.lock"):
        if not lock.with_suffix("").exists():
            with contextlib.suppress(OSError):  # it belongs to a run that begins just now
                system.remove_lock(lock)


class Tests:
    def __init__(self, name, built, filters, env, waits, apart=()):
        self.name, self.built, self.env, self.waits, self.apart = name, built, env, waits, apart
        self.program, self.filters = Path(built["executable"]), filters
        self.how = {"cwd": Path(built["manifest_path"]).parent, "env": env, "stdout": subprocess.PIPE, "stderr": subprocess.STDOUT, "text": True, "encoding": "utf-8", "errors": "replace"}
        self.at_once = WAITING_AT_ONCE if self.waits else COMPUTING_AT_ONCE
        self.left = self.running = self.last = None
        self.said, self.is_over, self.is_stuck = [], False, False
        self.names, self.alone = [], []

    def may_have_one(self):
        """Every part of a test's name stands in one of the sources, which rustc lists in a file beside the program."""
        if not self.filters or any(each.startswith("-") for each in self.filters):
            return True
        listed = self.program.with_suffix(".d").read_text(encoding="utf-8").splitlines()
        sources = [ROOT / line[:-1].replace("\\ ", " ") for line in listed if line.endswith(".rs:")]
        text = "\n".join(source.read_text(encoding="utf-8") for source in sources)
        return any(all(part in text for part in each.split("::")) for each in self.filters)

    def listed(self, *more):
        listed = subprocess.run([self.program, "--list", *more, *self.filters], **self.how)
        return re.findall(r"^(\S+): test$", listed.stdout, re.M)

    def count(self):
        try:
            self.names = self.listed()
            self.leave_out_those_alone()
        except OSError:  # it cannot be started, and `run` says why
            pass
        self.left = len(self.names)

    def leave_out_those_alone(self):
        apart = [name for name in self.names if any(part in name for part in self.apart)]
        if apart and not any("ignored" in each for each in self.filters):
            ignored = set(self.listed("--ignored"))
            self.alone = [name for name in apart if name not in ignored]
        else:
            self.alone = apart
        if self.alone:
            self.names = [name for name in self.names if name not in apart]
            skipped = apart if "--exact" in self.filters else self.apart
            self.filters = [*self.filters, *itertools.chain.from_iterable(("--skip", each) for each in skipped)]

    def options(self):
        given = iter(self.filters)
        for each in given:
            if each.startswith("-"):
                yield [each, next(given)] if each in WITH_A_VALUE else [each]

    def those_alone(self):
        # The names have followed `--skip` already, and libtest takes most options only once.
        kept = [option for option in self.options() if not re.match("--(exact$|skip)", option[0])]
        unhurried = [option for option in kept if not option[0].startswith("--test-threads")]
        beside = [name for name in self.alone if name not in ONE_AT_A_TIME.get(self.name, ())]
        single = [name for name in self.alone if name not in beside]
        return [
            Tests(self.name, self.built, ["--exact", *itertools.chain(*options), *names], self.env, waits=True)
            for options, names in [(kept, beside), ([["--test-threads=1"], *unhurried], single)]
            if names
        ]

    def run(self):
        own = [] if any(each.startswith("--test-threads") for each in self.filters) else [f"--test-threads={self.at_once}"]
        try:
            self.last = time.time()
            self.running = subprocess.Popen([self.program, *own, *self.filters], **self.how)
            for line in self.running.stdout:
                self.said.append(line.rstrip())
                self.last = time.time()
                self.left -= re.match(r"test \S+.* \.\.\. ", line) is not None
            self.running.wait()
        except OSError as error:
            self.said.append(f"It cannot be started: {error}")
        self.is_over = True

    def stops_if_stuck(self):
        """Also when it has ended itself, and something that it has started holds on to its output."""
        is_one_at_a_time = "--test-threads=1" in self.filters
        silence = SILENCE + SILENT_TEST * is_one_at_a_time
        if self.is_over or not self.running or time.time() - self.last < silence:
            return
        late = {line.split()[1] for line in self.said if "has been running for over" in line}
        ended = {line.split()[1] for line in self.said if re.match(r"test \S+ \.\.\. ", line)}
        stuck = sorted(late - ended)
        if not stuck and is_one_at_a_time:
            stuck = [name for name in self.names if name not in ended][:1]
        print(f"test: nothing has happened for {silence} s in {self.name}. These do not end: {', '.join(stuck) or 'nobody says which'}")
        for number, program in [(self.running.pid, self.program.name), *stacks.below(self.running.pid)]:
            if self.running.poll() is None and re.match(rf"\w+-[0-9a-f]{{16}}{re.escape(system.EXE)}$", program):
                print(f"Its threads that are not idle, in {program}:\n" + "\n".join(stacks.stacks(number)))
        system.end_with_all_below(self.running.pid)
        self.is_over = self.is_stuck = True

    def passed(self):
        return sum(int(count) for count in re.findall(r"^test result: \w+\. (\d+) passed", "\n".join(self.said), re.M))

    def failed(self):
        """A test can also end its whole program, even with 0, and then nothing is said of the others."""
        return self.is_stuck or not self.running or self.running.returncode != 0 or not any(line.startswith("test result: ok") for line in self.said)


def tests_of(built, filters, env, agent=None, ci=False):
    name = Path(built["target"]["src_path"]).relative_to(ROOT).as_posix()
    if agent:
        if name != CORE_TESTS:
            return []
        filters = ["--ignored", "--test-threads=2", *AGENT_TESTS[agent]]
    waiting = WAITING_TESTS.get(name)
    apart = () if ci else ALONE.get(name, ())
    if filters or waiting is None:
        return [Tests(name, built, filters, env, waits=waiting == "", apart=apart)]
    programs = []
    together = [waiting] if waiting else []
    if ci and name in FIRST_ON_GITHUB:
        programs.append(Tests(name, built, ["--exact", FIRST_ON_GITHUB[name]], env, waits=False))
        together.extend(["--skip", FIRST_ON_GITHUB[name]])
    programs.append(Tests(name, built, together, env, waits=True, apart=apart))
    # A program begins its tests in the order of their names: those that wait would come last, with nothing beside them.
    if waiting:
        programs.append(Tests(name, built, ["--skip", waiting], env, waits=False, apart=apart))
    return programs


def start(what):
    threading.Thread(target=what, daemon=True).start()


def run_tests(programs):
    # All at once, for Windows looks through a new program before it starts it, and that can take ten seconds.
    for each in programs:
        start(each.count)
    waiting = list(programs)
    while not all(each.is_over for each in programs):
        # The tests of a program that has few of them are long. The many short ones fill up what these leave.
        for each in sorted((each for each in waiting if each.left is not None), key=lambda each: each.left):
            computing = sum(min(other.left, other.at_once) for other in programs if not other.waits and not other.is_over and other not in waiting)
            if each.waits or computing <= COMPUTING_AT_ONCE // 2:
                waiting.remove(each)
                start(each.run)
        for each in programs:
            each.stops_if_stuck()
        time.sleep(0.05)


def show(said, most, dull=r"$"):
    useful = [line for line in said if line.strip() and not re.match(dull, line)]
    print("\n".join(useful[:most]))
    if most is not None and len(useful) > most:
        print(f"... {len(useful) - most} more lines")


def took(began, waited):
    return f"{time.time() - began:.1f} s" + (f" after waiting {waited:.0f} s for others" if waited > 2 else "")


def build(name, *args, began, waited, env=None):
    done = subprocess.run(["cargo", *args], cwd=ROOT, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace")
    said = done.stderr.splitlines()
    if done.returncode:
        show(said, MOST_LINES, r"\s*(Compiling|Checking|Finished|Running|Locking|Blocking) ")
        print(f"{name}: failed after {took(began, waited)}")
        sys.exit(1)
    outside = [line for line in said if re.match(r"\s*(Compiling|Checking) ", line) and OWN not in line]
    return done.stdout, f", built {len(outside)} dependencies" if outside else ""


def cargo(name, *args):
    seed()
    with turn() as waited:
        began = time.time()
        _, built = build(name, *args, began=began, waited=waited)
        print(f"{name}: ok, {took(began, waited)}{built}")


def check():
    import licences

    with concurrent.futures.ThreadPoolExecutor(1) as pool:
        checked = pool.submit(licences.run, check=True)
        subprocess.run(["cargo", "fmt", "--all"], cwd=ROOT, check=True, stderr=subprocess.DEVNULL)
        checked.result()
    cargo("lint", "clippy", "--workspace", "--all-targets", "--", "-D", "warnings")


def test_scripts(filters):
    if any(each.startswith("-") for each in filters):  # these are for the programs of cargo
        return 0
    named = itertools.chain.from_iterable(("-k", each) for each in filters)
    ran = subprocess.run([sys.executable, "-m", "unittest", "discover", "--start-directory", ROOT / "scripts", *named], capture_output=True, text=True, encoding="utf-8", errors="replace")
    many = int(re.search(r"^Ran (\d+) test", ran.stderr, re.M)[1])
    if many and ran.returncode:
        show(ran.stderr.splitlines(), MOST_LINES)
        sys.exit("test: a script does not do what it should")
    return many


def run_alone(programs):
    alone = [group for each in programs if each.alone for group in each.those_alone()]
    if not alone:
        return [], 0
    says = "test: another call runs its tests with real windows or a limit of time. Those of this one wait for it"
    with turn(["alone"], says) as waited:
        for each in alone:
            run_tests([each])
    return alone, waited


def for_github(programs):
    reported = set()
    for program in programs:
        # Starting 16 PowerShell processes alongside 16 whole-app tests starves the hosted machine.
        program.at_once = min(program.at_once, 4)
        if "--exact" in program.filters:
            continue
        for name in NEED_CAPTURE.get(program.name, ()):
            # The app runs in two parts. "whole::" also matches "on_screen::whole::".
            if name not in reported:
                print(f"test: skipped {name}: Windows Graphics Capture needs an interactive desktop")
                reported.add(name)
            program.filters = [*program.filters, "--skip", name]


def report_skipped(programs):
    # libtest prints the #[ignore] reasons. The agent tests get their own steps.
    for program in programs:
        for line in program.said:
            if match := re.fullmatch(r"test (\S+) \.\.\. ignored(?:, (.*))?", line):
                name, reason = match.groups()
                if program.name == CORE_TESTS and any(part in name for parts in AGENT_TESTS.values() for part in parts):
                    continue
                print(f"test: skipped {name}: {reason or 'marked ignored'}")


def faults(said):
    return re.findall(r"^---- (\S+) stdout ----\n(.*?)(?=^---- \S+ stdout ----$|^failures:$|\Z)", said, re.M | re.S)


def annotate(program):
    """The log of a run on GitHub needs a sign-in, and these lines beside the pull request do not."""
    for name, text in faults("\n".join(program.said)) or [(program.name, "\n".join(program.said[-30:]))]:
        # GitHub cuts a longer message off.
        text = text.strip()[:3500].replace("%", "%25").replace("\r", "%0D").replace("\n", "%0A")
        print(f"::error title={name.replace(':', '%3A')}::{text}")


def put_release_beside_the_tests():
    """The next command of cargo puts its own there again, for it links whatever it finds changed."""
    import release as made

    for program in made.PROGRAMS:
        place = DEBUG / f"{program}{system.EXE}"
        # Never written into: cargo has the same file in `deps`.
        place.unlink(missing_ok=True)
        shutil.copy2(TARGET / f"release/{program}{system.EXE}", place)


def without_driving(programs):
    for program in programs:
        if program.name == APP_TESTS:
            print(f"test: skipped {NEEDS_DRIVING}: only a program that can be driven stays off the monitors of the person")
            program.filters = [*program.filters, "--skip", NEEDS_DRIVING]


def without_pictures(programs):
    for program in programs:
        if program.name in ONLY_PICTURES:
            program.filters = [*program.filters, "--skip", ONLY_PICTURES[program.name]]


def test(*filters, variables=None):
    agent = None
    if filters[:1] == ("--agent",):
        if len(filters) != 2 or filters[1] not in AGENT_TESTS:
            sys.exit("test: use --agent claude or --agent codex")
        agent = filters[1]
        if not any(shutil.which(f"{agent}.{ext}") for ext in ("exe", "cmd")):
            sys.exit(f"test: {agent} was not found on PATH")
    ci = filters == ("--ci",)
    if ci:
        filters = ()
    of_release = filters[:1] == ("--release",)
    if of_release:
        if sys.platform == "darwin":
            sys.exit("test: --release is there only on Windows")
        filters = filters[1:]
    of_scripts = test_scripts(filters)
    if of_release:
        release()
    seed()
    # Always the whole workspace: with `-p`, cargo picks other features and builds the dependencies a second time.
    parts = ["--workspace", "--lib", "--bins", "--tests"]
    with temporary_folder() as folders:
        with turn() as waited:
            began = time.time()
            said, built = build("test", "test", *parts, "--no-run", "--message-format=json-render-diagnostics", began=began, waited=waited)
            # The window has 8 MB of stack, and so has a test that builds a page of it: without optimization 2 MB are not enough.
            env = {**os.environ, "RUST_MIN_STACK": str(8 << 20), **(variables or {}), **folders}
            made = [each for each in map(json.loads, said.splitlines()) if each.get("executable") and each["profile"]["test"]]
            programs = [each for one in made for each in tests_of(one, filters, env, agent, ci) if each.may_have_one()]
            if "SIMPLEHARNESS_PICTURES" not in env:
                without_pictures(programs)
            if of_release:
                put_release_beside_the_tests()
                without_driving(programs)
            if ci:
                for_github(programs)
                for each in programs:
                    if "--exact" in each.filters:
                        run_tests([each])
            run_tests([each for each in programs if not each.is_over])
        # Without the place of a build, for others can build while these wait for their turn.
        alone, longer = run_alone(programs)
        programs += alone
        began, waited = began + longer, waited + longer
        if ci:
            report_skipped(programs)
        failed = [each for each in programs if each.failed()]
        passed = of_scripts + sum(each.passed() for each in programs)
        for each in failed:
            code = each.running.returncode if each.running and not each.is_stuck else 101
            print(f"In {each.name}" + (f", which has ended with {code if code < 256 else hex(code)}:" if code != 101 else ":"))
            show(each.said, None if ci or agent else MOST_LINES // len(failed), r"test .* \.\.\. (ok|ignored.*)$|running \d+ tests?$|test result: ok")
            if os.environ.get("GITHUB_ACTIONS"):
                annotate(each)
        if failed:
            print(f"test: failed after {took(began, waited)}, {passed} passed")
            sys.exit(1)
        if agent and not passed:
            sys.exit(f"test: no ignored tests ran for {agent}")
        print(f"test: ok, {took(began, waited)}, {passed} passed{built}")
    if filters and not passed:
        sys.exit(f"test: no test has {' or '.join(filters)} in its name")


def release():
    import release as made

    if sys.platform == "darwin":
        sys.exit("release: on a Mac it is `python3 scripts/mac_app.py`")
    with turn() as waited:
        began = time.time()
        build("release", *made.COMMAND, began=began, waited=waited, env=made.environment(ROOT))
        made.look(ROOT, TARGET / "release")
        print(f"release: ok, {took(began, waited)}")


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
    seed(replaces=False)
    # The licences are those of the Windows app, whose crates a build on a Mac does not load.
    subprocess.run(["cargo", "fetch", "--locked"], cwd=ROOT, check=True)
    cargo("dependencies for lint", "clippy", "--workspace", "--all-targets")
    cargo("dependencies for build and test", "test", "--workspace", "--lib", "--bins", "--tests", "--no-run")
    cargo("app", "build", "--workspace")
    (TARGET / DEPS_KEY).write_text(deps_key(ROOT))


def prove(*args):
    cargo("build", "build", "--workspace")
    proving = subprocess.Popen([TARGET / f"debug/{OWN}-prove{system.EXE}", *args], cwd=ROOT)
    signal.signal(signal.SIGINT, lambda *_: None)  # Ctrl+C reaches it as well, and it ends its agent before it goes
    sys.exit(proving.wait())


def practising(program):
    """A test has some too, each with a folder of its own."""
    folder = os.path.normcase(PRACTICE_DATA)  # also after a move, for it lies there where the data are
    return [pid for pid, line in system.processes(program).items() if re.search(re.escape(folder) + r'(["\s]|$)', os.path.normcase(line))]


def practice_runners():
    return practising(PRACTICE_RUNNER)


def practice_data():
    try:
        return Path(json.loads((PRACTICE_DATA / "data-folder.json").read_text(encoding="utf-8"))["folder"])
    except FileNotFoundError:
        return PRACTICE_DATA


def end(pid):
    system.end(pid)
    print(f"stopped {pid}")


def follow_the_window():
    """After a move of the data its runner opens another one."""
    windows = system.processes(APP)
    if json.loads(APP_STATE.read_text())["pid"] in windows:
        return
    for pid in windows:
        found = system.OF_LURQ / f"{pid}.json"
        if found.exists():
            note_the_window(pid, found)


def is_listening(state):
    address = urllib.parse.urlsplit(state["url"])
    try:
        socket.create_connection((address.hostname, address.port), timeout=5).close()
    except OSError:
        return False
    return True


def note_the_window(pid, found):
    server = json.loads(found.read_text(encoding="utf-8"))
    APP_STATE.write_text(json.dumps({"pid": pid, "url": server["url"], "token": server["token"], "session": None}))


def stop():
    if APP_STATE.exists():
        follow_the_window()
        pid = json.loads(APP_STATE.read_text())["pid"]
        if any(pid in system.processes(window) for window in (APP, HANDBOOK)):  # a number can belong to another program by now
            end(pid)
        APP_STATE.unlink()
    for pid in practising(PRACTICE_RUNNER.with_name(f"{OWN}-remote{system.EXE}")):  # it would start another runner
        end(pid)
    for pid in practice_runners():  # what it has started ends with it
        end(pid)
    ends = time.time() + 10
    while left := practice_runners():
        if time.time() > ends:
            sys.exit(f"stop: the runner is still there, process {', '.join(map(str, left))}")
        time.sleep(0.1)


def practice_project():
    """One that is there already stays as it is."""
    project = PRACTICE / "ferry-times"
    done = subprocess.run([PRACTICE_RUNNER, "--project", project, practice_data()], stdin=subprocess.DEVNULL, capture_output=True, text=True, encoding="utf-8", errors="replace")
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


def begin_without(folder):
    if folder.exists():
        remove(folder)
    if folder.exists():
        sys.exit(f"run: a program still has something of {folder} open, so it cannot begin without it")


def run(kind=None):
    if kind not in (None, "fresh", "again", "handbook"):
        sys.exit(f"run: there is `run`, `run fresh`, `run again` and `run handbook`, and no `run {kind}`")
    if kind == "again":
        return run_again()
    stop()
    cargo("build", "build", "--workspace")
    if kind == "handbook":
        return drive(HANDBOOK)
    if kind == "fresh":
        begin_without(PRACTICE)
        practice_project()
        begin_without(PRACTICE_DATA)
    else:
        practice_project()
        (PRACTICE_DATA / "shown.txt").unlink(missing_ok=True)  # so that each address in it is one of this window
    drive_app()


def run_again():
    """Without a build, for the runner keeps its program from being written."""
    if system.processes(APP):
        sys.exit("run: the last window is still open, so there is nothing to come back to")
    if not practice_runners():
        sys.exit("run: the runner of the last window has ended; `run` starts another one with all that was kept")
    drive_app()


def drive_app():
    # With these the app keeps away from the person's own agents and chats.
    drive(APP, SIMPLEHARNESS_DATA=str(PRACTICE_DATA), SIMPLEHARNESS_RUNNER=str(PRACTICE_RUNNER))


def drive(program, **variables):
    log = open(TARGET / "app.log", "w", encoding="utf-8")
    # The program then starts lurq's MCP server and leaves the focus alone.
    env = {**os.environ, "SIMPLEHARNESS_DRIVEN": "1", **variables}
    window = subprocess.Popen([program], cwd=ROOT, env=env, stdout=log, stderr=log, stdin=subprocess.DEVNULL, **system.IN_A_GROUP)
    found = system.OF_LURQ / f"{window.pid}.json"
    ends = time.time() + 20
    while not found.exists():
        if window.poll() is not None or time.time() > ends:
            window.kill()
            print((TARGET / "app.log").read_text(encoding="utf-8", errors="replace")[-3000:])
            sys.exit("run: the window gave no address to drive it by; see above")
        time.sleep(0.1)
    note_the_window(window.pid, found)
    print(f"run: window open, process {window.pid}; look at it with `ui lurq_screenshot`, log in target/app.log")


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


def ask_in_session(state, method, params=None):
    if state["session"]:
        try:
            return ask(state, method, params)
        except urllib.error.HTTPError as error:
            if error.code != 404:  # the window forgets a session after some minutes, and has done nothing then
                raise
    state["session"] = None
    ask(state, "initialize", {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "dev", "version": "1"}})
    ask(state, "notifications/initialized", answer=False)
    APP_STATE.write_text(json.dumps(state))
    return ask(state, method, params)


def ui(tool=None, arguments="{}"):
    if not APP_STATE.exists():
        sys.exit("ui: no window; start it with `run`")
    if not is_listening(json.loads(APP_STATE.read_text())):
        follow_the_window()
    state = json.loads(APP_STATE.read_text())
    if not tool:
        for each in ask_in_session(state, "tools/list")["tools"]:
            print(f"{each['name']} {json.dumps(each['inputSchema'].get('properties', {}))[:300]}")
        return
    said = ask_in_session(state, "tools/call", {"name": tool, "arguments": json.loads(arguments)})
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


def open_copy(copies, *programs, symbol=None):
    """Starts a copy of the first of these programs, with the others beside it: one that stays open then keeps nobody from
    building. Gives the names of earlier copies that still run."""
    cargo("build", "build", "--workspace")
    copied = {f"{program}{system.EXE}" for program in programs} | {f"{programs[0]}.png"}
    still_run = []
    for earlier in copies.glob("*"):
        running = system.running_in(earlier)
        still_run += running
        if not running:
            remove_copied(earlier, copied)
    folder = copies / time.strftime("%Y-%m-%d-%H%M%S")
    folder.mkdir(parents=True)
    for program in programs:
        shutil.copy2(TARGET / f"debug/{program}{system.EXE}", folder)
    if symbol:  # Windows wants it as a picture beside the program, for the notices
        shutil.copy2(symbol, folder / f"{programs[0]}.png")
    # What a driven window is told is not for a person's.
    own = {name: value for name, value in os.environ.items() if not name.startswith("SIMPLEHARNESS_")}
    quiet = {"stdin": subprocess.DEVNULL, "stdout": subprocess.DEVNULL, "stderr": subprocess.DEVNULL}
    subprocess.Popen([folder / f"{programs[0]}{system.EXE}"], cwd=folder, env=own, **system.DETACHED, **quiet)
    return still_run


def open_app():
    programs = [OWN, *(f"{OWN}-{name}" for name in ("runner", "pdf", "hands", "remote"))]
    still_run = open_copy(TARGET / "open", *programs, symbol=ROOT / "designs/icon/256.png")
    print("open: the window is open")
    if f"{OWN}-runner" in still_run:
        print("open: the runner of an earlier copy still works, so this window uses that one. It ends once nothing runs and no window is open")


def open_handbook():
    open_copy(TARGET / "open-handbook", f"{OWN}-handbook")
    print("handbook: the window is open")


def notice(chat, *away):
    if sys.platform == "darwin":
        sys.exit("notice: macOS takes notices only from simpleharness.app, which `python3 scripts/mac_app.py` builds")
    cargo("build", "build", "--workspace", "--example", f"{OWN}-notice")
    sys.exit(subprocess.run([DEBUG / f"examples/{OWN}-notice{system.EXE}", chat, *away]).returncode)


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    commands = {"check": check, "test": test, "picture": picture, "warm": warm, "release": release, "prove": prove, "seed": seed, "hook": seed, "run": run, "ui": ui, "stop": stop, "open": open_app, "handbook": open_handbook, "notice": notice}
    if len(sys.argv) < 2 or sys.argv[1] not in commands:
        sys.exit(__doc__)
    commands[sys.argv[1]](*sys.argv[2:])
