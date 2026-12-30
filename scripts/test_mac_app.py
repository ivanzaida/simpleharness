import contextlib
import io
import plistlib
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

if sys.platform != "darwin":
    raise unittest.SkipTest("the app of a Mac")

import mac_app

OF_NOBODY = '  1) 0123456789ABCDEF0123456789ABCDEF01234567 "Apple Development: A Person (AAAAAAAAAA)"\n     1 valid identities found\n'
OF_A_DEVELOPER = '  2) 89ABCDEF0123456789ABCDEF0123456789ABCDEF "Developer ID Application: A Person (BBBBBBBBBB)"\n'


class MacApp(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name).resolve()
        quiet = contextlib.redirect_stdout(io.StringIO())
        quiet.__enter__()
        self.addCleanup(quiet.__exit__, None, None, None)

    def app(self, folder, says, identifier=mac_app.IDENTIFIER):
        contents = self.folder / folder / mac_app.APP / "Contents"
        contents.mkdir(parents=True)
        (contents / "Info.plist").write_bytes(plistlib.dumps({"CFBundleIdentifier": identifier}))
        (contents / "says").write_text(says)
        return contents.parent

    def says(self, folder):
        return (self.folder / folder / mac_app.APP / "Contents/says").read_text()

    def test_is_signed_by_name_only_with_what_others_trust(self):
        self.assertEqual(mac_app.signer(OF_NOBODY), ("-", None))
        identity, name = mac_app.signer(OF_NOBODY + OF_A_DEVELOPER)
        self.assertEqual((identity[:4], name), ("89AB", "Developer ID Application: A Person (BBBBBBBBBB)"))

    def test_lets_pages_come_without_encryption_but_nothing_else(self):
        self.assertEqual(mac_app.about()["NSAppTransportSecurity"], {"NSAllowsArbitraryLoadsInWebContent": True})

    def test_is_whole_signed_and_starts(self):
        programs = self.folder / "programs"
        programs.mkdir()
        for program in mac_app.PROGRAMS:
            source = f'#include <stdio.h>\nint main() {{ puts("{program}"); }}'
            subprocess.run(["cc", "-x", "c", "-", "-o", programs / program], input=source, text=True, check=True)
        app = self.folder / mac_app.APP
        mac_app.put_together(app, programs)
        with mock.patch.object(mac_app, "signer", return_value=("-", None)):
            mac_app.sign(app)
        for program in mac_app.PROGRAMS:
            self.assertEqual(subprocess.check_output([app / "Contents/MacOS" / program], text=True), f"{program}\n")
        about = plistlib.loads((app / "Contents/Info.plist").read_bytes())
        self.assertTrue((app / f"Contents/Resources/{about['CFBundleIconFile']}.icns").exists())
        self.assertRegex(about["CFBundleVersion"], r"^\d+\.\d+\.\d+$")
        self.assertEqual(about["CFBundleURLTypes"][0]["CFBundleURLSchemes"], ["simpleharness"])
        for program in mac_app.PROGRAMS:
            signed = subprocess.run(["codesign", "--display", "--verbose", app / "Contents/MacOS" / program], capture_output=True, text=True).stderr
            self.assertIn(f"Identifier={mac_app.IDENTIFIER}\n", signed)

        (app / "Contents/Resources/LICENSE").write_text("another")
        self.assertNotEqual(subprocess.run(["codesign", "--verify", "--strict", app], capture_output=True).returncode, 0)

    def packs(self, environment, notary):
        asked = []

        def tool(*command, **options):
            words = [str(word) for word in command]
            if words[0] in ("xcrun", "spctl"):
                asked.append(words)
                return notary(words)
            return "" if words[0] == "codesign" else real(*command, **options)

        real = mac_app.tool
        with mock.patch.object(mac_app, "tool", tool), mock.patch.object(mac_app, "PACKAGES", self.folder / "packages"):
            mac_app.package(self.app("built", "new"), "Developer ID Application: A Person", environment)
        return asked

    def packed(self):
        return list((self.folder / "packages").glob("*"))

    def test_is_packed_whole_and_says_so_if_apple_has_not_seen_it(self):
        says = io.StringIO()
        with contextlib.redirect_stdout(says):
            self.assertEqual(self.packs({}, None), [])
        self.assertIn("NOT NOTARIZED", says.getvalue())
        self.assertRegex(self.packed()[0].name, r"^simpleharness-\d+\.\d+\.\d+-(arm64|x86_64)\.zip$")
        subprocess.run(["ditto", "-x", "-k", self.packed()[0], self.folder / "unpacked"], check=True)
        self.assertEqual(self.says("unpacked"), "new")

    def test_is_packed_after_apple_has_looked_at_it(self):
        def notary(words):
            if "submit" in words:
                key = Path(words[words.index("--key") + 1])
                self.assertEqual((key.read_text(), key.stat().st_mode & 0o777), ("a key", 0o600))
            return '{"id": "1", "status": "Accepted"}'

        says = io.StringIO()
        with contextlib.redirect_stdout(says):
            asked = self.packs({"NOTARY_KEY": "a key", "NOTARY_KEY_ID": "B", "NOTARY_ISSUER": "C"}, notary)
        self.assertEqual([words[1:3] for words in asked[:2]], [["notarytool", "submit"], ["stapler", "staple"]])
        self.assertEqual(asked[2][0], "spctl")
        self.assertNotIn("a key", str(asked) + says.getvalue())
        self.assertNotIn("NOT NOTARIZED", says.getvalue())
        self.assertEqual(len(self.packed()), 1)

    def test_is_not_packed_if_apple_refuses_it_or_something_is_missing(self):
        told = {"NOTARY_KEY": "a key", "NOTARY_KEY_ID": "B", "NOTARY_ISSUER": "C"}
        refuses = lambda words: "no timestamp" if "log" in words else '{"id": "1", "status": "Invalid"}'
        with self.assertRaisesRegex(SystemExit, "Apple says Invalid(.|\n)*no timestamp"):
            self.packs(told, refuses)
        with self.assertRaisesRegex(SystemExit, "NOTARY_ISSUER is missing"):
            mac_app.package(self.folder, "A Person", {**told, "NOTARY_ISSUER": ""})
        with self.assertRaisesRegex(SystemExit, "Developer ID"):
            mac_app.package(self.folder, None, told)
        self.assertEqual(self.packed(), [])

    def test_replaces_only_itself(self):
        new = self.app("built", "new")
        mac_app.install(new, self.folder / "apps")
        self.assertEqual(self.says("apps"), "new")
        mac_app.install(self.app("newer", "newer"), self.folder / "apps")
        self.assertEqual(self.says("apps"), "newer")
        self.assertEqual([each.name for each in (self.folder / "apps").iterdir()], [mac_app.APP])

        self.app("others", "not ours", "com.example.other")
        with self.assertRaisesRegex(SystemExit, "is another app"):
            mac_app.install(new, self.folder / "others")
        self.assertEqual(self.says("others"), "not ours")

    def test_leaves_one_that_runs(self):
        new = self.app("built", "new")
        programs = self.app("apps", "old") / "Contents/MacOS"
        programs.mkdir()
        waits = "#include <unistd.h>\nint main() { return pause(); }"
        subprocess.run(["cc", "-x", "c", "-", "-o", programs / "simpleharness-runner"], input=waits, text=True, check=True)
        runner = subprocess.Popen([programs / "simpleharness-runner"])
        self.addCleanup(runner.wait)
        self.addCleanup(runner.kill)
        with self.assertRaisesRegex(SystemExit, "still running.*simpleharness-runner"):
            mac_app.install(new, self.folder / "apps")
        self.assertEqual(self.says("apps"), "old")


if __name__ == "__main__":
    unittest.main()
