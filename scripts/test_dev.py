import contextlib
import http.server
import io
import json
import tempfile
import threading
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import dev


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
    def test_open_puts_all_that_the_program_needs_beside_it(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(dev, "TARGET", Path(folder)), mock.patch.object(dev, "cargo"):
            (Path(folder) / "debug").mkdir()
            programs = ("simpleharness", "simpleharness-runner", "simpleharness-pdf", "simpleharness-hands")
            for program in programs:
                (Path(folder) / f"debug/{program}.exe").touch()
            with mock.patch.object(dev.subprocess, "Popen") as started, contextlib.redirect_stdout(io.StringIO()):
                dev.open_app()
            program = started.call_args.args[0][0]
            symbol = program.with_name("simpleharness.png").read_bytes()
            self.assertTrue(all(program.with_name(f"{other}.exe").exists() for other in programs))
        self.assertEqual(symbol, (dev.ROOT / "designs/icon/256.png").read_bytes())
