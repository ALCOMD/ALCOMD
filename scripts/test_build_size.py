"""Regression checks for non-blocking build size reports."""
import io
import json
import os
import sys
import tempfile
import tomllib
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from unittest.mock import patch

import report_build_size as report


class BuildSizeTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.cache = self.root / "sizes.json"
        with (report.ROOT / "alcomd.product.toml").open("rb") as file:
            names = tomllib.load(file)["binaries"]
        suffix = ".exe" if sys.platform == "win32" else ""
        self.files = [self.root / (names[role] + suffix) for role in report.ROLES]
        for binary in self.files:
            binary.write_bytes(b"x" * 100)
        (self.root / ("tool" + suffix)).write_bytes(b"excluded")
        self.enterContext(patch.dict(os.environ, {
            "GITHUB_STEP_SUMMARY": str(self.root / "summary"),
            "GITHUB_OUTPUT": str(self.root / "output"),
            "FIXTURE_BYTES": "300",
            "GITHUB_SHA": "a" * 40,
        }))

    def run_report(self):
        args = ["report", "--release-dir", str(self.root), "--baseline", str(self.cache),
                "--output", str(self.cache)]
        with patch.object(sys, "argv", args), redirect_stdout(io.StringIO()) as output:
            report.main()
        return output.getvalue()

    def test_first_run_and_growth(self):
        self.assertIn("No matching baseline", self.run_report())
        first = json.loads(self.cache.read_text())
        self.assertEqual(report.rows(first)[report.TOTAL], 400)
        self.assertEqual((self.root / "output").read_text(), "complete=true\n")
        self.files[0].write_bytes(b"x" * 105)
        self.files[1].write_bytes(b"x" * 95)
        result = self.run_report()
        self.assertIn("::notice", result)
        self.assertIn("+5.00%", result)
        self.assertIn("-5.00%", result)
        self.assertIn("+5.00%", (self.root / "summary").read_text())
        self.assertNotIn("::notice", self.run_report())

    def test_absolute_threshold_catches_small_percentage_growth(self):
        self.files[0].write_bytes(b"x" * (12 * report.MIB))
        self.run_report()
        with self.files[0].open("ab") as file:
            file.write(b"x" * (report.MIB // 2))
        self.assertIn("::notice", self.run_report())

    def test_invalid_or_different_baseline(self):
        current = report.measure(self.root)
        self.cache.write_text("bad json")
        self.assertIsNone(report.reference(self.cache, current))
        for bad in [{"platform": "another"}, {"commit": "bad\ncommit"},
                    {"programs": dict.fromkeys(current["programs"], 0)},
                    {"programs": {}}, {"programs": dict.fromkeys(current["programs"], True)}]:
            self.cache.write_text(json.dumps({**current, **bad}))
            self.assertIsNone(report.reference(self.cache, current))

    def test_missing_package_keeps_program_comparison_and_baseline(self):
        self.run_report()
        initial = self.cache.read_bytes()
        (self.root / "output").write_text("")
        os.environ["FIXTURE_BYTES"] = ""
        result = self.run_report()
        self.assertIn("+0.00%", result)
        self.assertIn("unavailable", result)
        self.assertEqual(initial, self.cache.read_bytes())
        self.assertEqual((self.root / "output").read_text(), "")

    def test_package_formats_do_not_mix(self):
        self.run_report()
        package = self.root / "fixture.msi"
        package.write_bytes(b"x" * 500)
        current = report.measure(self.root, package)
        previous = report.reference(self.cache, current)
        self.assertNotIn("package", previous)
        self.assertEqual(report.summarize(current, previous)[1], [])

    def test_missing_or_empty_binary_prevents_partial_total(self):
        self.files[-1].write_bytes(b"")
        with self.assertRaises(ValueError):
            self.run_report()
        self.files[-1].unlink()
        with self.assertRaises(ValueError):
            self.run_report()
        self.assertFalse(self.cache.exists())


if __name__ == "__main__":
    unittest.main()
