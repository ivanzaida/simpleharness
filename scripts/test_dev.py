import contextlib
import http.server
import io
import json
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


class Open(unittest.TestCase):
    def test_open_puts_the_symbol_of_the_notices_beside_the_program(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(dev, "TARGET", Path(folder)), mock.patch.object(dev, "cargo"):
            (Path(folder) / "debug").mkdir()
            for program in ("simpleharness", "simpleharness-runner", "simpleharness-pdf"):
                (Path(folder) / f"debug/{program}{dev.system.EXE}").touch()
            with mock.patch.object(dev.subprocess, "Popen") as started, contextlib.redirect_stdout(io.StringIO()):
                dev.open_app()
            program = started.call_args.args[0][0]
            symbol = program.with_name("simpleharness.png").read_bytes()
        self.assertEqual(symbol, (dev.ROOT / "designs/icon/256.png").read_bytes())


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
