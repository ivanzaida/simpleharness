import contextlib
import http.server
import io
import json
import re
import tempfile
import threading
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import dev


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
            mock.patch.object(dev, "build", return_value=(artifacts, "")),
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
        self.assertEqual(programs[0].filters, ["--exact", dev.ALONE[dev.APP_TESTS]])
        for program, ordinary in zip(programs[1:], local):
            skipped = dev.NEED_CAPTURE[program.name]
            separate = ["--skip", dev.ALONE[dev.APP_TESTS]] if ordinary.waits else []
            self.assertEqual(program.filters, [*ordinary.filters, *separate, *(part for name in skipped for part in ("--skip", name))])
            for name in skipped:
                self.assertEqual(output.count(f"test: skipped {name}: Windows Graphics Capture needs an interactive desktop"), 1)
        self.assertEqual(sum("test: skipped" in line for line in output), 4)

    def test_ci_can_show_a_panic_after_many_slow_test_notices(self):
        lines = ["a test is still running"] * dev.MOST_LINES + ["the assertion failed"]
        with contextlib.redirect_stdout(io.StringIO()) as output:
            dev.show(lines, None)
        self.assertIn("the assertion failed", output.getvalue())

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
            ["--exact", dev.ALONE[dev.CORE_TESTS]], ["--skip", dev.ALONE[dev.CORE_TESTS]], (),
        ])
        self.assertEqual([line for line in output if line.startswith("test: skipped")], [
            "test: skipped chat::live_deepseek: needs a key",
            "test: skipped web::read: needs a browser",
            "test: skipped server::wait: takes ten minutes",
            "test: skipped hands::act: takes the mouse",
        ])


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
                (Path(folder) / f"debug/{program}.exe").touch()
            with mock.patch.object(dev.subprocess, "Popen") as started, contextlib.redirect_stdout(io.StringIO()):
                dev.open_app()
            program = started.call_args.args[0][0]
            symbol = program.with_name("simpleharness.png").read_bytes()
        self.assertEqual(symbol, (dev.ROOT / "designs/icon/256.png").read_bytes())
