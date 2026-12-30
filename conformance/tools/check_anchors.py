#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 David Leon
# SPDX-License-Identifier: GPL-3.0-or-later
"""Check that every conformance test cites only rule anchors that exist.

Reads `spec/anchors.txt` (one anchor per line, a tab, the defining file) and
every test sidecar `conformance/<dir>/<name>.toml`, and fails if a test cites
an anchor the specification does not define or cites none (spec chapter 17,
R17.3, anchor `conf-anchors`). With `--uncovered`, it also lists the anchors
that no test cites, optionally restricted to anchor prefixes, so authors can
see which rules still lack a test.

Usage:
    conformance/tools/check_anchors.py [--uncovered [PREFIX ...]]

Exit status: 0 when every citation resolves, 1 otherwise. Needs Python 3.11+
(tomllib); no third-party packages.
"""
import sys
import tomllib
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
ANCHORS = REPO / "spec" / "anchors.txt"
SUITE = REPO / "conformance"
# Directories under conformance/ that hold configuration, not tests.
NON_TEST_DIRS = {"points", "schema", "tools"}


def load_anchors(path: Path) -> set[str]:
    """Return the anchor names listed in anchors.txt, skipping comments."""
    names = set()
    for line in path.read_text(encoding="utf-8").splitlines():
        if line and not line.startswith("#"):
            names.add(line.split("\t", 1)[0])
    return names


def test_files(root: Path) -> list[Path]:
    """Return every test sidecar, sorted, so the report order is stable."""
    return sorted(
        p for p in root.glob("*/*.toml") if p.parent.name not in NON_TEST_DIRS
    )


def main(argv: list[str]) -> int:
    anchors = load_anchors(ANCHORS)
    cited: dict[str, list[str]] = {}
    problems = []
    files = test_files(SUITE)
    for path in files:
        rel = path.relative_to(REPO)
        with path.open("rb") as fh:
            test = tomllib.load(fh)
        spec = test.get("spec", [])
        if not spec:
            problems.append(f"{rel}: cites no anchor")
        for anchor in spec:
            if anchor in anchors:
                cited.setdefault(anchor, []).append(test.get("id", str(rel)))
            else:
                problems.append(f"{rel}: unknown anchor `{anchor}`")
    for line in problems:
        print(line)
    print(f"{len(files)} tests, {len(cited)} of {len(anchors)} anchors cited, "
          f"{len(problems)} problems")
    if argv and argv[0] == "--uncovered":
        prefixes = tuple(argv[1:])
        for anchor in sorted(anchors - cited.keys()):
            if not prefixes or anchor.startswith(prefixes):
                print(f"uncovered: {anchor}")
    return 1 if problems else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
