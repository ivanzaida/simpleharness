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
