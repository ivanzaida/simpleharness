import contextlib
import http.server
import io
import json
import re
import subprocess
import sys
import tempfile
import threading
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import dev
import stacks
from names import plain
from stacks_on_mac import threads_in


class Github(unittest.TestCase):
    def run_suite(self, *args, ignored=(), sources=(dev.CORE_TESTS, "crates/link/tests/all/main.rs")):
        def built(source):
            return json.dumps({
                "target": {"src_path": str(dev.ROOT / source)}, "manifest_path": "Cargo.toml",
                "executable": "all.exe", "profile": {"test": True},
            })

        def run(programs):
            if any("--exact" in program.filters for program in programs):
                self.assertEqual(len(programs), 1)
            for program in programs:
                program.running = mock.Mock(returncode=0)
                program.is_over = True
                if program.name == dev.CORE_TESTS and "--exact" not in program.filters:
                    program.said.extend(ignored)
                program.said.append("test result: ok. 1 passed")

        artifacts = "\n".join(map(built, sources))
        with (
            mock.patch.object(dev.shutil, "which", return_value="found.exe"),
            mock.patch.object(dev, "test_scripts", return_value=0),
            mock.patch.object(dev, "seed"),
            mock.patch.object(dev, "temporary_folder", return_value=contextlib.nullcontext({})),
            mock.patch.object(dev, "turn", return_value=contextlib.nullcontext(0)),
            mock.patch.object(dev, "build", return_value=(artifacts, "")) as self.built,
            mock.patch.object(dev.Tests, "may_have_one", return_value=True),
            mock.patch.object(dev, "run_tests", side_effect=run) as runner,
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            dev.test(*args)
        return [program for call in runner.call_args_list for program in call.args[0]], output.getvalue().splitlines()

    def test_only_ci_excludes_capture_from_both_parts_of_the_app(self):
        sources = ("crates/app/tests/all/main.rs", "crates/core/src/lib.rs")
        local, _ = self.run_suite(sources=sources)
        self.assertEqual([program.filters for program in local], [["whole::"], ["--skip", "whole::"], ()])
        programs, output = self.run_suite("--ci", sources=sources)
        self.assertEqual(len(programs), 4)
        self.assertEqual(programs[0].filters, ["--exact", dev.FIRST_ON_GITHUB[dev.APP_TESTS]])
        for program, ordinary in zip(programs[1:], local):
            skipped = dev.NEED_CAPTURE[program.name]
            separate = ["--skip", dev.FIRST_ON_GITHUB[dev.APP_TESTS]] if ordinary.waits else []
            self.assertEqual(program.filters, [*ordinary.filters, *separate, *(part for name in skipped for part in ("--skip", name))])
            for name in skipped:
                self.assertEqual(output.count(f"test: skipped {name}: Windows Graphics Capture needs an interactive desktop"), 1)
        self.assertEqual(sum("test: skipped" in line for line in output), 4)

    @unittest.skipIf(sys.platform == "darwin", "a release for a Mac is an app of its own")
    def test_release_runs_no_test_that_needs_to_drive_the_window(self):
        sources = ("crates/app/tests/all/main.rs", dev.CORE_TESTS)
        with mock.patch.object(dev, "release") as built, mock.patch.object(dev, "put_release_beside_the_tests") as put:
            programs, output = self.run_suite("--release", "whole::", sources=sources)
        built.assert_called_once()
        put.assert_called_once()
        self.assertNotIn("--release", self.built.call_args.args, "that takes all the memory of a PC")
        app = next(program for program in programs if program.name == dev.APP_TESTS)
        core = next(program for program in programs if program.name == dev.CORE_TESTS)
        self.assertEqual(app.filters, ["whole::", "--skip", "on_screen::whole::"])
        self.assertEqual(core.filters, ("whole::",))
        self.assertTrue(any(line.startswith("test: skipped on_screen::whole::") for line in output))

    @unittest.skipIf(sys.platform == "darwin", "a release for a Mac is an app of its own")
    def test_release_beside_the_tests_leaves_the_file_that_cargo_keeps(self):
        import release

        with tempfile.TemporaryDirectory() as folder, mock.patch.object(dev, "TARGET", Path(folder)), mock.patch.object(dev, "DEBUG", Path(folder) / "debug"):
            for part in ("debug/deps", "release"):
                (Path(folder) / part).mkdir(parents=True)
            for program in release.PROGRAMS:
                kept = Path(folder) / f"debug/deps/{program}.exe"
                kept.write_text("debug")
                dev.system.share(kept, Path(folder) / f"debug/{program}.exe")
                (Path(folder) / f"release/{program}.exe").write_text("release")
            dev.put_release_beside_the_tests()
            for program in release.PROGRAMS:
                self.assertEqual((Path(folder) / f"debug/{program}.exe").read_text(), "release")
                self.assertEqual((Path(folder) / f"debug/deps/{program}.exe").read_text(), "debug")

    def test_ci_can_show_a_panic_after_many_slow_test_notices(self):
        lines = ["a test is still running"] * dev.MOST_LINES + ["the assertion failed"]
        with contextlib.redirect_stdout(io.StringIO()) as output:
            dev.show(lines, None)
        self.assertIn("the assertion failed", output.getvalue())

    def test_every_fault_of_a_program_is_said_beside_the_pull_request(self):
        said = """running 3 tests
test a::one ... FAILED

failures:

---- a::one stdout ----
thread 'a::one' panicked at a.rs:1:
50% of it

---- a::two stdout ----
still not after 40s

failures:
    a::one
    a::two

test result: FAILED. 1 passed; 2 failed"""
        for lines, expected in [
            (said.splitlines(), [
                "::error title=a%3A%3Aone::thread 'a::one' panicked at a.rs:1:%0A50%25 of it",
                "::error title=a%3A%3Atwo::still not after 40s",
            ]),
            (["running 1 test", "memory allocation failed"], ["::error title=core::running 1 test%0Amemory allocation failed"]),
        ]:
            program = mock.Mock(said=lines)
            program.name = "core"
            with contextlib.redirect_stdout(io.StringIO()) as output:
                dev.annotate(program)
            self.assertEqual(output.getvalue().splitlines(), expected)

    def test_agent_filters_match_only_the_ignored_tests_of_that_program(self):
        core = dev.ROOT / dev.CORE_TESTS
        ignored = {}
        for path in core.parent.rglob("*.rs"):
            ignored.update({name: reason for reason, name in re.findall(
                r'#\[ignore = "([^"]+)"\]\s+(?:async )?fn (\w+)', path.read_text(encoding="utf-8"))})
        for agent, program in [("claude", "Claude Code"), ("codex", "Codex")]:
            with self.subTest(agent=agent):
                (tests,), _ = self.run_suite("--agent", agent)
                self.assertEqual(tests.name, dev.CORE_TESTS)
                self.assertIn("--ignored", tests.filters)
                selected = {name for name in ignored if any(part in name for part in tests.filters)}
                self.assertIn(f"live_changes_of_{program.lower().replace(' ', '_')}_name_its_steps", selected)
                self.assertEqual(selected, {name for name, reason in ignored.items() if reason == f"runs the installed {program}"})

    def test_missing_program_or_extra_filter_starts_nothing(self):
        with mock.patch.object(dev.shutil, "which", return_value=None), mock.patch.object(dev, "seed") as seed:
            with self.assertRaisesRegex(SystemExit, "codex was not found on PATH"):
                dev.test("--agent", "codex")
            for args in [(), ("deepseek",), ("claude", "live_")]:
                with self.assertRaisesRegex(SystemExit, "use --agent"):
                    dev.test("--agent", *args)
            seed.assert_not_called()

    def test_ci_reports_names_and_reasons_except_for_the_separate_agent_steps(self):
        programs, output = self.run_suite("--ci", ignored=[
            "test chat::live_deepseek ... ignored, needs a key",
            "test web::read ... ignored, needs a browser",
            "test server::wait ... ignored, takes ten minutes",
            "test hands::act ... ignored, takes the mouse",
            "test changes::live_changes_of_codex_name_its_steps ... ignored, runs the installed Codex",
            "test claude_code::search::live_claude_code_search ... ignored, runs the installed Claude Code",
        ])
        self.assertEqual([program.filters for program in programs], [
            ["--exact", dev.FIRST_ON_GITHUB[dev.CORE_TESTS]], ["--skip", dev.FIRST_ON_GITHUB[dev.CORE_TESTS]], (),
        ])
        self.assertEqual([line for line in output if line.startswith("test: skipped")], [
            "test: skipped chat::live_deepseek: needs a key",
            "test: skipped web::read: needs a browser",
            "test: skipped server::wait: takes ten minutes",
            "test: skipped hands::act: takes the mouse",
        ])


def is_there(file, path):
    """Follows the modules from the file of a crate to a module or a test."""
    text, folder = file.read_text(encoding="utf-8"), file.parent
    for at, name in enumerate(path):
        if at == len(path) - 1 and re.search(rf"^ *(async )?fn {name}\(", text, re.M):
            return True
        module = re.search(rf"^((?: *#\[.*\]\n)*) *(?:pub(?:\(\w+\))? )?mod {name}( \{{|;)", text, re.M)
        if not module:
            return False
        attributes, begins = module.groups()
        if begins != ";":
            text = text[module.end():]
            continue
        named = re.search(r'#\[(?:cfg_attr\(windows, )?path = "([^"]+)"', attributes)
        file = file.parent / named[1] if named else folder / f"{name}.rs"
        folder = file.with_suffix("")
        file = file if file.exists() else folder / "mod.rs"
        text = file.read_text(encoding="utf-8")
    return True


class Alone(unittest.TestCase):
    NAMES = ["door::opens", "hands_act::live::live_types", "hands_act::presses", "room::hands_act_alike", "steered::waits"]

    def counted(self, *filters):
        built = {"executable": "all.exe", "manifest_path": "Cargo.toml"}
        tests = dev.Tests("core", built, filters, {}, waits=True, apart=("hands_act::", "steered::waits"))

        def lists(command, **_):
            names = [name for name in self.NAMES if "live_" in name or "--ignored" not in command]
            named = [each for each in command[2:] if re.match(r"[a-z_:]+$", each) and each != "never"]
            return mock.Mock(stdout="".join(f"{name}: test\n" for name in names if not named or any(part in name for part in named)))

        with mock.patch.object(dev.subprocess, "run", side_effect=lists):
            tests.count()
        return tests

    def groups(self, tests):
        return [group.filters for group in tests.those_alone()]

    def test_group_is_left_out_of_the_others_and_runs_after_them(self):
        skipped = ["--skip", "hands_act::", "--skip", "steered::waits"]
        for filters, others, alone in [
            ((), ["door::opens", "room::hands_act_alike"], ["hands_act::presses", "steered::waits"]),
            (("steered", "door"), ["door::opens"], ["steered::waits"]),
            (("hands_act::presses",), [], ["hands_act::presses"]),
        ]:
            with self.subTest(filters):
                tests = self.counted(*filters)
                self.assertEqual((tests.names, tests.left, tests.alone), (others, len(others), alone))
                self.assertEqual(tests.filters, [*filters, *skipped])
                self.assertEqual(self.groups(tests), [["--exact", *alone]])

    def test_only_what_fails_beside_others_runs_one_at_a_time(self):
        with mock.patch.dict(dev.ONE_AT_A_TIME, {"core": ("steered::waits",)}):
            one_by_one = ["--exact", "--test-threads=1", "steered::waits"]
            self.assertEqual(self.groups(self.counted()), [["--exact", "hands_act::presses"], one_by_one])
            self.assertEqual(self.groups(self.counted("steered", "--test-threads=8")), [one_by_one])
        for source, names in dev.ONE_AT_A_TIME.items():
            for name in names:
                self.assertTrue(any(part in name for part in dev.ALONE[source]), name)

    def test_group_follows_the_options_of_libtest(self):
        tests = self.counted("--exact", "hands_act::presses", "--nocapture", "--test-threads", "4")
        self.assertEqual(tests.filters[-2:], ["--skip", "hands_act::presses"], "it is exact there too")
        self.assertEqual(self.groups(tests), [["--exact", "--nocapture", "--test-threads", "4", "hands_act::presses"]])
        ignored = self.counted("--ignored", "live_types")
        self.assertEqual(self.groups(ignored), [["--exact", "--ignored", "hands_act::live::live_types"]])
        for given, kept in [
            (["--color", "never"], ["--color", "never"]),
            (["--color=never", "-q"], ["--color=never", "-q"]),
            (["-Z", "unstable-options", "--format", "json"], ["-Z", "unstable-options", "--format", "json"]),
            (["--skip", "door", "--logfile", "a.txt", "--skip=room"], ["--logfile", "a.txt"]),
        ]:
            with self.subTest(given):
                self.assertEqual(self.groups(self.counted("hands_act::", *given)), [["--exact", *kept, "hands_act::presses"]])

    def test_call_without_a_test_of_a_group_waits_for_nobody(self):
        for filters in [("door",), ("live_types",)]:
            tests = self.counted(*filters)
            self.assertEqual((tests.alone, tests.filters), ([], filters))
            with mock.patch.object(dev, "turn") as turn:
                self.assertEqual(dev.run_alone([tests]), ([], 0))
            turn.assert_not_called()

    def test_second_call_waits_for_the_group_of_the_first_and_says_so(self):
        tests, ran = [self.counted("presses"), self.counted("steered")], []
        with (
            tempfile.TemporaryDirectory() as folder,
            mock.patch.object(dev, "git", return_value=folder),
            mock.patch.object(dev, "run_tests", side_effect=ran.append),
            contextlib.redirect_stdout(io.StringIO()) as output,
        ):
            with dev.turn(["alone"]), dev.turn():
                second = threading.Thread(target=dev.run_alone, args=[tests])
                second.start()
                self.assertTrue(dev.comes_true(output.getvalue))
                self.assertEqual(ran, [])
            second.join(10)
        self.assertEqual([len(some) for some in ran], [1, 1])
        self.assertEqual(output.getvalue().count("another call"), 1)

    def test_every_name_in_a_group_is_there(self):
        for source, parts in [*dev.ALONE.items(), *((source, [name]) for source, name in dev.FIRST_ON_GITHUB.items())]:
            for part in parts:
                with self.subTest(part):
                    self.assertTrue(is_there(dev.ROOT / source, part.strip(":").split("::")))
        self.assertFalse(is_there(dev.ROOT / dev.CORE_TESTS, ["rooms", "room_can_be_made_anew_after_a_program_was_killed"]))
        self.assertFalse(is_there(dev.ROOT / dev.CORE_TESTS, ["room_can_be_made_anew_after_a_program_was_killed"]))


class Answers(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        window, asked = self.server, json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if asked["method"] == "initialize":
            window.begun += 1
            window.known.add(str(window.begun))
            return self.answer(200, {"id": 1, "result": {}}, str(window.begun))
        if window.is_broken:
            return self.answer(500, {})
        if self.headers["Mcp-Session-Id"] not in window.known:
            return self.answer(404, {})
        if "id" in asked:
            window.pressed.append(asked["params"]["name"])
        self.answer(200, {"id": 1, "result": {"content": [{"type": "text", "text": "Done."}]}})

    def answer(self, status, said, session=None):
        self.send_response(status)
        if session:
            self.send_header("Mcp-Session-Id", session)
        self.end_headers()
        self.wfile.write(json.dumps(said).encode())

    def log_message(self, *_):
        pass


class Ui(unittest.TestCase):
    def setUp(self):
        with mock.patch("socket.getfqdn", return_value="localhost"):  # a Mac can look for that name for half a minute
            self.window = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Answers)
        self.window.known, self.window.begun, self.window.pressed, self.window.is_broken = set(), 0, [], False
        threading.Thread(target=self.window.serve_forever, daemon=True).start()
        self.addCleanup(self.window.server_close)
        self.addCleanup(self.window.shutdown)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        state = Path(folder.name) / "app.json"
        state.write_text(json.dumps({"pid": 1, "url": f"http://127.0.0.1:{self.window.server_port}/", "token": "t", "session": None}))
        patched = mock.patch.object(dev, "APP_STATE", state)
        patched.start()
        self.addCleanup(patched.stop)

    def press(self, what):
        with contextlib.redirect_stdout(io.StringIO()) as said:
            dev.ui(what)
        self.assertEqual(said.getvalue(), "Done.\n")

    def test_ui_begins_a_new_session_when_the_window_has_forgotten_the_old_one(self):
        self.press("one")
        self.press("two")
        self.assertEqual(self.window.begun, 1)
        self.window.known.clear()
        self.press("three")
        self.press("four")
        self.assertEqual(self.window.begun, 2)
        self.assertEqual(self.window.pressed, ["one", "two", "three", "four"])

    def test_ui_does_not_take_another_fault_for_a_forgotten_session(self):
        self.press("one")
        self.window.is_broken = True
        with self.assertRaises(urllib.error.HTTPError):
            dev.ui("two")
        self.assertEqual(self.window.begun, 1)


class Practice(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)
        self.data = self.folder / "practice/data"
        self.data.mkdir(parents=True)
        for name, value in (("PRACTICE_DATA", self.data), ("APP_STATE", self.folder / "app.json")):
            patched = mock.patch.object(dev, name, value)
            patched.start()
            self.addCleanup(patched.stop)

    def test_practice_data_are_found_where_they_were_moved(self):
        self.assertEqual(dev.practice_data(), self.data)
        moved = self.folder / "elsewhere"
        (self.data / "data-folder.json").write_text(json.dumps({"folder": str(moved)}), encoding="utf-8")
        self.assertEqual(dev.practice_data(), moved)

    def test_practice_runner_is_known_wherever_its_data_are(self):
        lines = {1: f'runner --home "{self.data}" "E:\\data"', 2: f"runner {self.data}", 3: f"runner {self.data}-of-a-test"}
        with mock.patch.object(dev.system, "processes", return_value=lines):
            self.assertEqual(dev.practice_runners(), [1, 2])

    def test_window_that_opened_again_is_the_one_to_drive(self):
        dev.APP_STATE.write_text(json.dumps({"pid": 1, "url": "old", "token": "t", "session": "s"}))
        (self.folder / "2.json").write_text(json.dumps({"url": "new", "token": "u"}))
        with mock.patch.object(dev.system, "OF_LURQ", self.folder):
            for there, url in (([1, 2], "old"), ([], "old"), ([2], "new")):
                with mock.patch.object(dev.system, "processes", return_value=dict.fromkeys(there, "")):
                    dev.follow_the_window()
                self.assertEqual(json.loads(dev.APP_STATE.read_text())["url"], url)


class Open(unittest.TestCase):
    def test_open_puts_all_that_the_program_needs_beside_it(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(dev, "TARGET", Path(folder)), mock.patch.object(dev, "cargo"):
            (Path(folder) / "debug").mkdir()
            programs = ("simpleharness", "simpleharness-runner", "simpleharness-pdf", "simpleharness-hands", "simpleharness-remote")
            for program in programs:
                (Path(folder) / f"debug/{program}{dev.system.EXE}").touch()
            with mock.patch.object(dev.subprocess, "Popen") as started, contextlib.redirect_stdout(io.StringIO()):
                dev.open_app()
            program = started.call_args.args[0][0]
            symbol = program.with_name("simpleharness.png").read_bytes()
            self.assertTrue(all(program.with_name(f"{other}{dev.system.EXE}").exists() for other in programs))
        self.assertEqual(symbol, (dev.ROOT / "designs/icon/256.png").read_bytes())

    def test_open_leaves_data_that_were_moved_into_an_earlier_copy(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(dev, "TARGET", Path(folder)), mock.patch.object(dev, "cargo"):
            programs = [f"{program}{dev.system.EXE}" for program in ("simpleharness", "simpleharness-runner", "simpleharness-pdf", "simpleharness-hands", "simpleharness-remote")]
            copies = Path(folder) / "open"
            kept = [copies / place / "simpleharness.db" for place in ("simpleharness/data", "with/data", "with/simpleharness/data")]
            for file in [*kept, *(Path(folder) / "debug" / program for program in programs)]:
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("chats")
            for copy in ("with", "without"):
                (copies / copy).mkdir(exist_ok=True)
                for program in [*programs, "simpleharness.png"]:
                    (copies / copy / program).touch()
            with mock.patch.object(dev.subprocess, "Popen"), contextlib.redirect_stdout(io.StringIO()):
                dev.open_app()
            self.assertEqual([file.read_text() for file in kept], ["chats"] * 3)
            self.assertFalse((copies / "without").exists())
            self.assertFalse(any((copies / "with" / program).exists() for program in programs))


class Stacks(unittest.TestCase):
    def test_names_are_as_somebody_has_written_them(self):
        self.assertEqual(plain("_ZN4lurq2ui5input9InputView7padding17h0123456789abcdefE"), "lurq::ui::input::InputView::padding")
        self.assertEqual(plain("lurq::app::Ctx::futures::_$u7b$$u7b$closure$u7d$$u7d$::h653fcecb1e4df8a8"), "lurq::app::Ctx::futures::{{closure}}")
        self.assertEqual(plain("_$LT$core..slice..Iter$LT$T$GT$$u20$as$u20$Iterator$GT$::any::h2b0bc1a3fb073094"), "<core::slice::Iter<T> as Iterator>::any")

    def test_thread_stands_where_it_was_most_of_the_time(self):
        said = """Call graph:
    781 Thread_1: Main Thread   DispatchQueue_<multiple>
    + 781 start  (in dyld) + 8  [0x1]
    +   781 main  (in all-1) + 36  [0x2]  main.rs:3
    +     700 waits  (in all-1) + 1  [0x3]
    +     ! 700 pause  (in libsystem_c.dylib) + 1  [0x4]
    +     81 works  (in all-1) + 1  [0x5]
    +       81 adds  (in all-1) + 1  [0x6]
    781 Thread_2
      781 thread_start  (in libsystem_pthread.dylib) + 8  [0x7]

Total number in stack (recursive counted multiple, when >=5):
"""
        self.assertEqual(threads_in(said), [("1", ["pause", "waits", "main  main.rs:3", "start"]), ("2", ["thread_start"])])


class InFolder(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name).resolve()


class Places(InFolder):
    def setUp(self):
        super().setUp()
        self.debug, self.old = self.folder / "debug", self.folder / "old"
        self.debug.mkdir()

    def test_dependencies_stay_where_they_are_while_somebody_uses_them(self):
        with dev.system.keeps_in_place(self.debug), dev.system.keeps_in_place(self.debug):
            self.assertFalse(dev.system.is_moved(self.debug, self.old))
        self.assertTrue(dev.system.is_moved(self.debug, self.old))
        self.assertTrue(self.old.exists() and not self.debug.exists())

    def test_dependencies_stay_where_they_are_while_cargo_builds(self):
        with open(self.debug / ".cargo-lock", "a") as building:
            self.assertTrue(dev.system.is_locked(building))
            self.assertFalse(dev.system.is_moved(self.debug, self.old))
        self.assertTrue(dev.system.is_moved(self.debug, self.old))

    def test_lock_is_only_for_one_and_stays_while_it_is_held(self):
        lock = self.folder / "1-0.lock"
        with open(lock, "w") as mine:
            self.assertTrue(dev.system.is_locked(mine))
            with open(lock, "r+") as other:
                self.assertFalse(dev.system.is_locked(other))
            with contextlib.suppress(PermissionError):
                dev.system.remove_lock(lock)
            self.assertTrue(lock.exists())
        dev.system.remove_lock(lock)
        self.assertFalse(lock.exists())

    def test_tests_of_a_crate_are_ours_and_no_dependency(self):
        ours = ["all-316bf2feeee8c0c8", "all-316bf2feeee8c0c8.exe", "all-316bf2feeee8c0c8.d", "libsimpleharness_core-1.rlib", "simpleharness-1"]
        self.assertEqual([name for name in ours if not dev.is_ours(name)], [])
        self.assertFalse(dev.is_ours("liballocator_api2-316bf2feeee8c0c8.rlib"))


@unittest.skipUnless(sys.platform == "darwin", "the programs of a Mac")
class Programs(InFolder):
    def setUp(self):
        super().setUp()
        self.program = self.folder / "waits"
        # A copy of one of the system's own is killed as soon as it begins.
        waits = "#include <unistd.h>\nint main() { return pause(); }"
        subprocess.run(["cc", "-x", "c", "-", "-o", self.program], input=waits, text=True, check=True)

    def begins(self, *command):
        begun = subprocess.Popen(command)
        self.addCleanup(begun.wait)
        self.addCleanup(begun.kill)
        return begun

    def test_program_is_known_by_its_file_until_it_is_ended(self):
        begun = self.begins(self.program, "60")
        self.assertTrue(dev.comes_true(lambda: dev.system.running_in(self.folder) == ["waits"]))
        self.assertEqual(dev.system.processes(self.program), {begun.pid: f"{self.program} 60"})
        dev.system.end(begun.pid)
        begun.wait(10)
        self.assertEqual(dev.system.processes(self.program), {})

    def test_program_ends_with_all_that_it_has_started(self):
        begun = self.begins("/bin/sh", "-c", f"'{self.program}' 60; true")
        self.assertTrue(dev.comes_true(lambda: dev.system.running_in(self.folder)))
        self.assertEqual([name for _, name in stacks.below(begun.pid)], ["waits"])
        dev.system.end_with_all_below(begun.pid)
        begun.wait(10)
        self.assertTrue(dev.comes_true(lambda: not dev.system.running_in(self.folder)))

    def test_stacks_say_where_a_program_stands_with_the_innermost_first(self):
        begun = self.begins(self.program, "60")
        self.assertTrue(dev.comes_true(lambda: dev.system.running_in(self.folder)))
        # One that is only just being loaded stands in several places at once.
        self.assertTrue(dev.comes_true(lambda: "pause" in "".join(stacks.stacks(begun.pid))))
        (said,) = stacks.stacks(begun.pid)
        lines = said.splitlines()
        self.assertRegex(lines[0], r"^Thread \w+:$")
        self.assertIn("pause", "".join(lines[1:3]))
        self.assertIn("start", lines[-1])

    def test_copy_takes_nothing_of_what_is_written_later(self):
        (self.folder / "one").write_text("before")
        dev.system.share(self.folder / "one", self.folder / "other")
        (self.folder / "one").write_text("after")
        self.assertEqual((self.folder / "other").read_text(), "before")
        with self.assertRaises(FileExistsError):
            dev.system.share(self.folder / "one", self.folder / "other")
