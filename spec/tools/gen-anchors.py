#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
"""Regenerate spec/anchors.txt and check the specification's cross-references.

An anchor is written `{#name}` after a rule's label (chapter 0, R0.1). This
tool lists every anchor with its chapter file, and fails (exit 1) on:

  * an anchor defined twice;
  * a backticked reference to an anchor with a known prefix (`sync-B-2`,
    `mm-race`, ...) that names no defined anchor;
  * a paragraph containing a BCP 14 requirement keyword (MUST, MUST NOT,
    SHALL) with no anchor (a table row or list item inherits the anchor of
    the rule that precedes it in the same section);
  * a rule number `Rc.n` that is defined twice, or whose definitions are not
    numbered 1, 2, 3, ... in document order within its chapter; an inserted
    rule `Rc.na` (added after publication to avoid renumbering) must follow `Rc.n`;
  * a reference `Rc.n` (or `R-A.n`, `R-B.n`) to an undefined rule;
  * a section reference `chapter c §c.x[.y]`, or a bare `§c.x[.y]` inside
    chapter c, to a heading that does not exist;
  * a backticked `examples/spec/...ximx` or `figures/...` path that does not exist.

Run from the repository root:  python3 spec/tools/gen-anchors.py [--check]
With --check it does not rewrite anchors.txt and also fails if it is stale.
"""
import glob
import os
import re
import sys

SPEC = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
REPO = os.path.join(SPEC, "..")
ANCHOR = re.compile(r"\{#([A-Za-z0-9][A-Za-z0-9._-]*)\}")
PREFIXES = ("front", "modes", "prog-model", "state", "num", "fmt", "text", "enc", "cf",
            "tangled", "sync", "mm", "prog", "mig", "ver", "conf", "app-a", "mat")
ANCHOR_REF = re.compile(r"`((?:%s)-[A-Za-z0-9._-]+)`" % "|".join(re.escape(p) for p in PREFIXES))
KEYWORD = re.compile(r"\b(MUST|SHALL)\b")
RULE_DEF = re.compile(r"\*\*(R(?:\d+\.\d+[a-z]?|-[AB]\.\d+))\*\* \{#")
RULE_REF = re.compile(r"(?<![A-Za-z0-9.\-])(R(?:\d+\.\d+[a-z]?|-[AB]\.\d+))(?![0-9A-Za-z])")
CHAPTER_SECTION = re.compile(r"[Cc]hapter (\d+),? (?:§|R\d+\.\d+, §)(\d+(?:\.\d+)+)")
BARE_SECTION = re.compile(r"§(\d+(?:\.\d+)+)")
# Text just before a § that marks a reference into another document.
EXTERNAL = re.compile(r"(PNG|SPIR-V|PTX|DESIGN|CUDA|OpenCL|SYCL|Edition|754|\.md|Std|[Cc]hapter|v\d|version|ISA|guide|Vulkan|HSA|C\+\+|LLVM|whitepaper|RISC-V|FORMAT)[^§]{0,40}$")
PATH_REF = re.compile(r"`((?:examples/spec|figures)/[^`*<>]+)`")
HEADING = re.compile(r"^#{2,4} (\d+(?:\.\d+)+) ")


def spec_files():
    return sorted(f for f in glob.glob(os.path.join(SPEC, "*.md")) if os.path.basename(f) != "README.md")


def chapter_of(path):
    m = re.match(r"(\d\d)-", os.path.basename(path))
    return int(m.group(1)) if m else None


def read(path):
    with open(path, encoding="utf-8") as fh:
        return fh.read()


def main():
    check = "--check" in sys.argv
    defined, errors, anchor_refs, rule_refs = {}, [], [], []
    rules, headings = {}, {}
    texts = {p: read(p) for p in spec_files()}
    for path, text in texts.items():
        ch = chapter_of(path)
        if ch is not None:
            headings[ch] = {m.group(1) for m in (HEADING.match(l) for l in text.splitlines()) if m}
    for path, text in texts.items():
        name, ch = os.path.basename(path), chapter_of(path)
        in_code = block_anchor = section_anchor = False
        numbers = []
        for lineno, line in enumerate(text.splitlines(), 1):
            where = f"{name}:{lineno}"
            if line.startswith("```"):
                in_code = not in_code
                continue
            if in_code:
                continue
            if line.startswith("#"):
                section_anchor = False
            if not line.strip() or line.startswith("#"):
                block_anchor = False
            plain = re.sub(r"`[^`]*`", "", line)
            anchors = ANCHOR.findall(plain)
            for a in anchors:
                if a in defined:
                    errors.append(f"{where}: anchor {a} also defined at {defined[a]}")
                defined[a] = where
            if anchors:
                block_anchor = section_anchor = True
            for r in ANCHOR_REF.findall(line):
                anchor_refs.append((r, where))
            for rule in RULE_DEF.findall(line):
                if rule in rules:
                    errors.append(f"{where}: rule {rule} also defined at {rules[rule]}")
                rules[rule] = where
                if re.match(r"R\d+\.\d+$", rule):
                    numbers.append((int(rule.split(".")[1]), where))
                elif re.match(r"R\d+\.\d+[a-z]$", rule):
                    # An inserted rule (R8.2a) must follow its base rule.
                    base = int(rule.split(".")[1][:-1])
                    if not numbers or numbers[-1][0] != base:
                        errors.append(f"{where}: inserted rule {rule} does not follow R*.{base}")
            for rule in RULE_REF.findall(plain):
                rule_refs.append((rule, where))
            for c, sec in CHAPTER_SECTION.findall(plain):
                c = int(c)
                if not sec.startswith(f"{c}.") or sec not in headings.get(c, set()):
                    errors.append(f"{where}: chapter {c} has no section §{sec}")
            if ch is not None:
                for m in BARE_SECTION.finditer(plain):
                    sec = m.group(1)
                    if EXTERNAL.search(plain[max(0, m.start() - 40):m.start()]):
                        continue
                    if sec.split(".")[0] == str(ch) and sec not in headings.get(ch, set()):
                        errors.append(f"{where}: no section §{sec} in this chapter")
            for p in PATH_REF.findall(line):
                base = REPO if p.startswith("examples") else SPEC
                if not os.path.exists(os.path.join(base, p)):
                    errors.append(f"{where}: missing file {p}")
            if KEYWORD.search(plain) and not anchors and not block_anchor and "BCP 14" not in line:
                item = re.match(r"^\s*(\||- |\d+\. )", line)
                if not (item and section_anchor):
                    errors.append(f"{where}: requirement keyword without an anchor")
        for i, (n, where) in enumerate(numbers, 1):
            if n != i:
                errors.append(f"{where}: rule number {n} out of order (expected {i})")
                break
    for r, where in anchor_refs:
        if r not in defined:
            errors.append(f"{where}: reference to undefined anchor {r}")
    for r, where in rule_refs:
        if r not in rules:
            errors.append(f"{where}: reference to undefined rule {r}")
    lines = [f"{a}\t{loc.split(':')[0]}" for a, loc in sorted(defined.items(), key=lambda kv: kv[1])]
    out = ("# Every rule anchor of the specification and the file that defines it.\n"
           "# Generated by spec/tools/gen-anchors.py; do not edit by hand.\n" + "\n".join(lines) + "\n")
    target = os.path.join(SPEC, "anchors.txt")
    if check:
        if not os.path.exists(target) or read(target) != out:
            errors.append("anchors.txt is stale: run python3 spec/tools/gen-anchors.py")
    else:
        with open(target, "w", encoding="utf-8") as fh:
            fh.write(out)
    for e in errors:
        print(e)
    print(f"{len(defined)} anchors, {len(rules)} rules, {len(anchor_refs) + len(rule_refs)} references, "
          f"{len(errors)} problems")
    sys.exit(1 if errors else 0)


if __name__ == "__main__":
    main()
