import re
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

    def test_notice_heading_cannot_substitute_for_apache_terms(self):
        (self.folder / "LICENSE-MIT").write_bytes((licences.ROOT / "LICENSE").read_bytes())
        (self.folder / "NOTICE").write_text("Apache License Version 2.0")
        with self.assertRaisesRegex(SystemExit, "missing licence text.*Apache-2.0"):
            self.notices("MIT AND Apache-2.0")

    def test_inline_notices_are_linked_to_their_crates(self):
        index, *texts = re.split(r"\n\n\[\d+\]\n\n", licences.read(licences.OUTPUT))
        for crate, phrases in {
            "image": [
                "This software is based in part on the work of the Independent JPEG Group.",
                "1991-2014, Thomas G. Lane, Guido Vollbeding",
                "assumed by the product vendor.",
            ],
            "color_quant": [
                "NeuQuant Neural-Net Quantization Algorithm",
                "Copyright (c) 1994 Anthony Dekker",
                "that this copyright notice remain intact.",
            ],
            "cursor-icon": ["https://www.w3.org/TR/css-ui-3/#cursor", "END OF W3C SHORT NOTICE"],
            "winit": ["UI Events KeyboardEvent key Values", "END OF W3C SHORT NOTICE"],
            "futures-channel": ["Dmitry Vyukov", "Redistributions in binary form"],
        }.items():
            with self.subTest(crate=crate):
                row = next(line for line in index.splitlines() if line.startswith(crate + " "))
                notices = [texts[int(i) - 1] for i in re.findall(r"\[(\d+)\]", row)]
                for phrase in phrases:
                    self.assertTrue(any(phrase in text for text in notices), phrase)

    def test_changed_source_comment_requires_review(self):
        (self.folder / "src").mkdir()
        (self.folder / "src/lib.rs").write_text("/* changed terms */")
        with self.assertRaisesRegex(SystemExit, "changed notice in color_quant"):
            list(licences.inline_notices("color_quant", self.folder))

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
