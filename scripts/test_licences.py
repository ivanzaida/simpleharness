import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

import licences


class Licences(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def notices(self, expression):
        package = {"name": "sample", "version": "1.0", "manifest_path": self.folder / "Cargo.toml", "license": expression}
        return licences.notices(package, {})

    def test_unknown_even_as_an_alternative(self):
        for expression in (None, "GPL-2.0-only", "MIT OR New-1.0"):
            with self.subTest(expression=expression), self.assertRaisesRegex(SystemExit, "unknown licence for sample"):
                self.notices(expression)

    def test_both_sides_of_and_need_text(self):
        (self.folder / "LICENSE-MIT").write_bytes((licences.ROOT / "LICENSE").read_bytes())
        self.notices("MIT/Apache-2.0")
        with self.assertRaisesRegex(SystemExit, "missing licence text.*Unicode-3.0"):
            self.notices("(MIT OR Apache-2.0) AND Unicode-3.0")

    def test_check_never_repairs_a_stale_copy(self):
        output = self.folder / "licences.txt"
        with patch.object(licences, "OUTPUT", output), patch.object(licences, "generate", return_value="new"):
            for old in (None, b"old"):
                if old:
                    output.write_bytes(old)
                with self.assertRaisesRegex(SystemExit, "out of date"):
                    licences.run(check=True)
                self.assertEqual(output.read_bytes() if output.exists() else None, old)
            licences.run(check=False)
            licences.run(check=True)
            self.assertEqual(output.read_bytes(), b"new")
