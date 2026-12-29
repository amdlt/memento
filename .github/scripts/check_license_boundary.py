#!/usr/bin/env python3
"""Verify that the repository remains 100% pure MIT with no proprietary enterprise/ layer."""

from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[2]


def check_pure_mit(root: Path = ROOT) -> list[str]:
    errors: list[str] = []
    if (root / "enterprise").exists():
        errors.append("enterprise/ directory must not exist in the pure-MIT fork")
    if (root / "LICENSE.enterprise").exists():
        errors.append("LICENSE.enterprise must not exist in the pure-MIT fork")
    if not (root / "LICENSE").is_file():
        errors.append("MIT LICENSE file must exist at repository root")
    return errors


def main() -> int:
    errors = check_pure_mit()
    for err in errors:
        print(err, file=sys.stderr)
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
