#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
"""Figure F5 of the OpenXIMX specification (chapter 10): the eight worked CFGs.

Reads examples/spec/10-cfg*.ximx, builds the instruction-level CFG of spec
chapter 10 (R10.1, exit rules E1 and E2), computes every conditional branch's
reconvergence point (R10.2: the immediate post-dominator, or none), and also
the plain-IPDOM answer without the exit rules, for comparison. It prints the
table used in spec §10.5 and writes f5-cfgs.dot; run `dot -Tsvg f5-cfgs.dot -o
f5-cfgs.svg` to render it (`make -C spec/figures` does both).

Only the subset of the text form that the worked examples use is parsed:
one instruction per line, `LABEL:` lines, `@p`/`@!p` guards, `//` comments,
directive lines (skipped) and the implicit final `exit` of R7.2.
Dependency-free (Python 3.8+).
"""
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
EXAMPLES = os.path.join(HERE, "..", "..", "examples", "spec")
EXIT = "X"  # the virtual exit node


def parse(path):
    """Return (name, instrs, labels): instrs is a list of dicts with keys text,
    line (1-based source line), guarded, op and target; labels maps a label
    to its pc. Applies R7.2: an unguarded `exit` is appended when the last
    instruction is not an unguarded `exit` or `bra`, and labels at the end of
    the kernel name it."""
    name, instrs, labels = None, [], {}
    for lineno, raw in enumerate(open(path, encoding="utf-8"), 1):
        line = raw.split("//")[0].strip()
        if not line:
            continue
        if line.startswith(".kernel"):
            name = line.split()[1]
            continue
        if line.startswith("."):
            continue
        m = re.match(r"^([A-Za-z0-9_.$]+):$", line)
        if m:
            labels[m.group(1)] = len(instrs)
            continue
        guarded = line.startswith("@")
        body = line.split(None, 1)[1] if guarded else line
        op = body.split()[0].split(".")[0]
        target = body.split()[1] if op == "bra" else None
        instrs.append(dict(text=line, line=lineno, guarded=guarded, op=op, target=target))
    last = instrs[-1] if instrs else None
    if last is None or last["guarded"] or last["op"] not in ("exit", "bra"):
        instrs.append(dict(text="exit   (implicit, R7.2)", line=None, guarded=False, op="exit", target=None))
    for ins in instrs:
        if ins["target"] is not None:
            ins["tpc"] = labels[ins["target"]]
    return name, instrs, labels


def successors(instrs, exit_rules):
    """R10.1. With exit_rules=False: plain CFG where a guarded exit also
    reaches the virtual exit and a guarded bra keeps both edges."""
    n = len(instrs)
    succ = []
    for pc, ins in enumerate(instrs):
        nxt = pc + 1 if pc + 1 < n else EXIT
        if ins["op"] == "exit":
            if not ins["guarded"]:
                s = [EXIT]
            else:
                s = [nxt] if exit_rules else [nxt, EXIT]
        elif ins["op"] == "bra":
            t = ins["tpc"]
            if not ins["guarded"]:
                s = [t]
            elif exit_rules and instrs[t]["op"] == "exit" and not instrs[t]["guarded"]:
                s = [nxt]  # E1
            else:
                s = [nxt, t]  # fall-through first, then target (R10.7 order)
        else:
            s = [nxt]
        succ.append(s)
    return succ


def postdominators(succ):
    """Iterative data-flow: pdom(v) = {v} ∪ ⋂ pdom(s) over successors s."""
    nodes = list(range(len(succ)))
    full = set(nodes) | {EXIT}
    pdom = {v: set(full) for v in nodes}
    pdom[EXIT] = {EXIT}
    changed = True
    while changed:
        changed = False
        for v in reversed(nodes):
            new = set(full)
            for s in succ[v]:
                new &= pdom[s]
            new |= {v}
            if new != pdom[v]:
                pdom[v], changed = new, True
    return pdom


def ipdom(v, pdom):
    """The strict post-dominator of v that every other strict one post-dominates."""
    strict = pdom[v] - {v}
    for c in strict:
        if all(d in pdom[c] for d in strict):
            return c
    return EXIT


def branches(instrs, exit_rules):
    """Reconvergence points (R10.2) of the conditional branches: every guarded
    `bra` (also one that E1 leaves with a single edge), and, in the plain CFG
    only, every guarded `exit`, which there has two successors."""
    succ = successors(instrs, exit_rules)
    pdom = postdominators(succ)
    out = {}
    for pc, ins in enumerate(instrs):
        if ins["guarded"] and (ins["op"] == "bra" or len(set(succ[pc])) == 2):
            r = ipdom(pc, pdom)
            out[pc] = None if r == EXIT else r
    return out, succ


def fmt(r):
    return "none" if r is None else f"pc {r}"


def main():
    files = sorted(glob.glob(os.path.join(EXAMPLES, "10-cfg*.ximx")))
    if not files:
        sys.exit("no examples/spec/10-cfg*.ximx found")
    dot = ["digraph F5 {", '  graph [rankdir=TB, fontname="Helvetica", fontsize=11, newrank=true, '
           'label="Figure F5. The eight worked CFGs of chapter 10: solid edges are the CFG of R10.1; '
           'dashed red edges are removed by exit rules E1/E2; a blue label marks each branch\'s '
           'reconvergence point.", labelloc=b];',
           '  node [shape=box, fontname="Courier", fontsize=9, height=0.2];',
           '  edge [arrowsize=0.6];']
    print("kernel, branch, reconvergence point with E1/E2, plain IPDOM")
    for k, path in enumerate(files):
        name, instrs, _ = parse(path)
        rp, succ = branches(instrs, True)
        rp_plain, succ_plain = branches(instrs, False)
        for pc in sorted(set(rp) | set(rp_plain)):
            a = fmt(rp.get(pc)) if pc in rp else "not a branch"
            b = fmt(rp_plain.get(pc)) if pc in rp_plain else "not a branch"
            rl = rp.get(pc)
            at_line = instrs[rl]["line"] if rl is not None else None
            print(f"{name:28s} {('pc ' + str(pc)):>7s} (line {instrs[pc]['line']})  {a:>10s} (line {at_line})  {b:>11s}")
        dot.append(f'  subgraph cluster_{k} {{ label="{k + 1}. {name}"; fontname="Helvetica"; fontsize=10;')
        targets = {}
        for pc, r in rp.items():
            if r is not None:
                targets.setdefault(r, []).append(pc)
        for pc, ins in enumerate(instrs):
            extra = ""
            if pc in targets:
                extra = ', color=blue, fontcolor=blue, xlabel="rp of ' + ", ".join(f"pc {b}" for b in targets[pc]) + '"'
            text = ins["text"].replace('"', '\\"')
            dot.append(f'    n{k}_{pc} [label="{pc}: {text}"{extra}];')
        dot.append(f'    n{k}_X [label="exit", shape=ellipse];')
        for pc in range(len(instrs)):
            kept = set(succ[pc])
            for s in succ_plain[pc]:
                dst = f"n{k}_X" if s == EXIT else f"n{k}_{s}"
                style = "" if s in kept else " [style=dashed, color=red]"
                dot.append(f"    n{k}_{pc} -> {dst}{style};")
        dot.append("  }")
    dot.append("}")
    with open(os.path.join(HERE, "f5-cfgs.dot"), "w", encoding="utf-8") as fh:
        fh.write("\n".join(dot) + "\n")


if __name__ == "__main__":
    main()
