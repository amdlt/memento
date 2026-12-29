#!/usr/bin/env python3
import tempfile
import unittest
from pathlib import Path

from check_license_boundary import check_pure_mit


class PureMitBoundaryTests(unittest.TestCase):
    def test_clean_mit_tree_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LICENSE").write_text("MIT\n", encoding="utf-8")
            self.assertEqual(check_pure_mit(root), [])

    def test_enterprise_dir_or_license_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "LICENSE").write_text("MIT\n", encoding="utf-8")
            (root / "enterprise").mkdir()
            (root / "LICENSE.enterprise").write_text("Proprietary\n", encoding="utf-8")
            errors = check_pure_mit(root)
            self.assertEqual(len(errors), 2)


if __name__ == "__main__":
    unittest.main()
