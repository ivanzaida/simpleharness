import base64
import copy
import contextlib
import io
import json
import subprocess
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

import dev
import versions

FAILED = """running 2 tests
In crates/core/tests/all/main.rs:
failures:
---- codex::live_codex_cannot_write_by_itself stdout ----
thread 'x' panicked at codex.rs:1:
it wrote ```a file```
---- changes::live_changes_of_codex_name_its_steps stdout ----
no steps
failures:
    codex::live_codex_cannot_write_by_itself
    changes::live_changes_of_codex_name_its_steps
test: failed after 9.0 s, 38 passed
"""
RUN = "https://github.com/a/b/actions/runs/1"


class Github:
    def __init__(self, *issues):
        self.issues = [{"title": title, "by": by} for title, by in issues]
        self.versions, self.commits, self.made = None, [], {}

    def __call__(self, method, path, body=None):
        match method, path.split("?")[0]:
            case "GET", "git/ref/heads/versions":
                if not self.commits:
                    raise urllib.error.HTTPError(path, 404, "Not Found", None, None)
                return {"object": {"sha": self.commits[-1]}}
            case "GET", "contents/versions.json":
                assert path.endswith(f"?ref={self.commits[-1]}")
                return {"content": base64.encodebytes(self.versions.encode()).decode()}
            case "POST", "git/trees":
                self.made["tree"] = body["tree"][0]["content"]
                return {"sha": "tree"}
            case "POST", "git/commits":
                assert body["parents"] == self.commits[-1:]
                return {"sha": f"commit {len(self.commits) + 1}"}
            case ("POST", "git/refs") | ("PATCH", "git/refs/heads/versions"):
                assert (method == "POST") == (not self.commits)
                self.commits.append(body["sha"])
                self.versions = self.made["tree"]
                return {}
            case "GET", "issues":
                assert "state=all&creator=github-actions%5Bbot%5D" in path
                ours = [each for each in self.issues if each["by"] == "bot"]
                page = int(path.rsplit("=", 1)[1])
                return ours[100 * (page - 1) : 100 * page]
            case "POST", "issues":
                self.issues.append({**body, "by": "bot"})
                return {"html_url": "https://github.com/a/b/issues/1"}
        raise AssertionError((method, path))

    def night(self, *results):
        versions.record(results, RUN, self)
        return json.loads(self.versions)


def codex(version, outcome="success", log=""):
    return versions.result("codex", version, outcome, log)


class Versions(unittest.TestCase):
    def test_versions_that_pass_are_tried_in_the_order_of_their_numbers(self):
        github = Github()
        github.night(codex("0.200.0"))
        kept = github.night(codex("0.99.0"), versions.result("claude_code", "2.2.0", "success", ""))
        self.assertEqual(kept["codex"], {"tried": ["0.99.0", "0.164.0", "0.180.0", "0.200.0"], "breaks": {}})
        self.assertEqual(kept["claude_code"]["tried"], ["2.1.312", "2.2.0"])
        self.assertEqual(github.issues, [])

    def test_version_that_was_tried_makes_no_commit(self):
        github = Github()
        first = copy.deepcopy(versions.FIRST)
        self.assertEqual(github.night(codex("0.180.0")), first)
        github.night(codex("0.180.0"))
        self.assertEqual(len(github.commits), 1)
        self.assertEqual(versions.FIRST, first)

    def test_failure_opens_one_issue_however_many_nights_it_lasts(self):
        github = Github(("Codex 0.200.0 breaks our tests", "somebody"), *[(f"old {number}", "bot") for number in range(100)])
        before = len(github.issues)
        for _ in range(2):
            kept = github.night(codex("0.200.0", "failure", FAILED))
        self.assertEqual(kept["codex"]["breaks"], {"0.200.0": 'Fails our test "cannot write by itself" and 1 more'})
        self.assertNotIn("0.200.0", kept["codex"]["tried"])
        (opened,) = github.issues[before:]
        self.assertEqual(opened["title"], "Codex 0.200.0 breaks our tests")
        for part in [RUN, "- `codex::live_codex_cannot_write_by_itself`", "`changes::live_changes_of_codex_name_its_steps`",
                     "````\nthread 'x' panicked at codex.rs:1:\nit wrote ```a file```\n````", "```\nno steps\n```"]:
            self.assertIn(part, opened["body"])
        github.night(codex("0.201.0", "failure", FAILED))
        self.assertEqual(len(github.issues), before + 2)

    def test_version_moves_when_another_night_ends_otherwise(self):
        github = Github()
        kept = github.night(codex("0.180.0", "failure", FAILED))
        self.assertEqual((kept["codex"]["tried"], list(kept["codex"]["breaks"])), (["0.164.0"], ["0.180.0"]))
        kept = github.night(codex("0.180.0"))
        self.assertEqual(kept, versions.FIRST)

    def test_reason_that_a_person_wrote_stays_while_it_breaks(self):
        github = Github()
        kept = github.night(codex("0.200.0", "failure", FAILED))
        kept["codex"]["breaks"]["0.200.0"] = "Writes files past the approval"
        github.versions = json.dumps(kept)
        self.assertEqual(github.night(codex("0.200.0", "failure", FAILED)), kept)

    def test_tests_that_did_not_run_say_nothing_about_a_version(self):
        for outcome, log in [("failure", ""), ("failure", "error[E0425]\ntest: failed after 3.0 s"), ("cancelled", FAILED), ("skipped", "")]:
            self.assertIsNone(codex("0.200.0", outcome, log), (outcome, log))

    def test_tests_that_do_not_end_or_break_off_are_a_failure(self):
        ran = "In crates/core/tests/all/main.rs"
        stuck = "test: nothing has happened for 120 s in crates/core/tests/all/main.rs. These do not end: {}\n" + f"{ran}:\n"
        for log, failed, reason in [
            (stuck.format("codex::live_codex_a, codex::live_codex_b"), ["codex::live_codex_a", "codex::live_codex_b"], 'Fails our test "a" and 1 more'),
            (stuck.format("nobody says which"), [], "Our tests with it broke off"),
            (f"{ran}, which has ended with 0xc0000005:\nrunning", [], "Our tests with it broke off"),
        ]:
            tried = codex("0.200.0", "failure", log)
            self.assertEqual((tried["failed"], versions.reason(tried)), (failed, reason))
            self.assertIn("main.rs", versions.issue(tried, set(), RUN)["body"])

    def test_program_that_breaks_off_names_what_had_failed_in_words_one_can_read(self):
        name = "codex::live_codex_calls_us"
        program = mock.Mock(said=["running 40 tests", "test codex::live_codex_a ... ok", f"test {name} ... FAILED", "memory allocation failed"])
        program.name = dev.CORE_TESTS
        with contextlib.redirect_stdout(io.StringIO()) as output:
            print(f"In {program.name}, which has ended with 0xc0000409:")
            dev.show(program.said, None, r"test .* \.\.\. (ok|ignored.*)$")
            dev.annotate(program)
            print("test: failed after 9.0 s, 1 passed")
        self.assertIn("%0A", output.getvalue())
        tried = codex("0.200.0", "failure", output.getvalue())
        self.assertEqual((tried["failed"], versions.reason(tried)), ([name], 'Fails our test "calls us"'))
        body = versions.issue(tried, set(), RUN)["body"]
        self.assertIn(f"- `{name}`", body)
        self.assertIn("memory allocation failed\ntest: failed after", body)
        self.assertNotIn("%0A", body)
        self.assertNotIn("::error", body)

    def test_program_that_does_not_start_is_in_the_list_and_in_an_issue(self):
        ended = lambda code, said: mock.Mock(return_value=mock.Mock(returncode=code, stdout=said.encode()))
        with tempfile.TemporaryDirectory() as folder:
            missing = versions.why_it_does_not_start("codex", "0.200.0", folder)
            self.assertIn("0 files named codex.exe", missing)
            (Path(folder) / "bin").mkdir()
            (Path(folder) / "bin/codex.exe").write_bytes(b"no program")
            self.assertTrue(versions.why_it_does_not_start("codex", "0.200.0", folder))
            for run, expected in [
                (ended(3, "boom"), "ended with 3 and said: boom"),
                (ended(0, "Codex, the newest"), "said: Codex, the newest"),
                (ended(1, "codex-cli 0.200.0"), "ended with 1"),
                (mock.Mock(side_effect=subprocess.TimeoutExpired("codex", 120)), "did not end within 120 s"),
                (ended(0, "codex-cli 0.200.0"), None),
            ]:
                with mock.patch.object(versions.subprocess, "run", run), contextlib.redirect_stdout(io.StringIO()):
                    why = versions.why_it_does_not_start("codex", "0.200.0", folder)
                    if expected:
                        self.assertIn(expected, why)
                    else:
                        self.assertIsNone(why)
        github = Github()
        kept = github.night(codex("0.200.0", "failure", f"{versions.DOES_NOT_START}{missing}\n"))
        self.assertEqual(kept["codex"]["breaks"], {"0.200.0": "It does not start as it should"})
        self.assertIn(missing, github.issues[0]["body"])

    def test_very_much_that_was_said_fits_into_an_issue(self):
        many = "".join(f"---- codex::live_codex_{number} stdout ----\n{'x' * 9000}\n" for number in range(60))
        tried = codex("0.200.0", "failure", f"In crates/core/tests/all/main.rs:\n{many}")
        body = versions.issue(tried, set(), RUN)["body"]
        self.assertLess(len(body), 65536)
        self.assertIn("`codex::live_codex_59`", body)

    def test_what_is_no_version_is_refused(self):
        for version in ["", "latest", "1.2", "1.2.3-beta", "1.2.3\nx=y", None]:
            with self.assertRaises(ValueError):
                codex(version)
