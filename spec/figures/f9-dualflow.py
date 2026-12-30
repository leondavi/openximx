#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
"""Figure F9 (spec chapter 15, section 15.4): a DualFlow split and merge of one SG.

Writes f9-dualflow.svg next to this script. Dependency-free: python3 f9-dualflow.py
The kernel is examples/spec/15-thin-collective.ximx. Time runs left to right.
"""
from pathlib import Path

W, H = 1060, 330
ROW_SIMT, ROW_SCALAR = 110, 210
BAR_H = 40

# (row y, x start, x end, fill, text lines)
SEGMENTS = [
    (ROW_SIMT, 30, 300, "#dbe7fb", ["SIMT group: lanes 0-31", "... cmp.ge.u32 p0, r1, 4", "@p0 bra.thin SKIP"]),
    (ROW_SIMT, 400, 700, "#eeeeee", ["SIMT group: lanes 4-31", "at SKIP (reconvergence point):", "wait for the merge"]),
    (ROW_SCALAR, 400, 700, "#fde3c8", ["scalar lanes 0-3, one instance (R11.1):", "sgreduce.add.u32 r3, r1  -> 6", "then reach SKIP"]),
    (ROW_SIMT, 800, 1030, "#dbe7fb", ["SIMT group: lanes 0-31", "SKIP: st.global.u32 [r4], r3"]),
]

EVENTS = [  # (x, label lines, colour)
    (350, ["split", "split cycles", "+ state copy if registers move:", "ceil((4*R_live + 1) / bytes per cycle)"], "#c62828"),
    (750, ["merge", "merge cycles", "(same PC: R15.7)"], "#2e7d32"),
]


def text_block(x, y, lines, size=12, anchor="middle", weight="normal", colour="#111"):
    out = []
    for i, line in enumerate(lines):
        out.append(f'<text x="{x}" y="{y + i * (size + 3)}" font-size="{size}" text-anchor="{anchor}" '
                   f'font-weight="{weight if i == 0 else "normal"}" fill="{colour}">{line}</text>')
    return out


def main():
    body = ['<rect width="100%" height="100%" fill="white"/>']
    body += text_block(20, 30, ["F9. A DualFlow split and merge of one SG (chapter 15 §15.4)"], 14, "start", "bold")
    body.append(f'<line x1="30" y1="290" x2="1030" y2="290" stroke="#444" marker-end="url(#arrow)"/>')
    body += text_block(1030, 306, ["time"], 11, "end")
    for label, y in (("SIMT path", ROW_SIMT), ("scalar path", ROW_SCALAR)):
        body += text_block(30, y - 8, [label], 11, "start", "bold", "#555")
    for y, x0, x1, fill, lines in SEGMENTS:
        body.append(f'<rect x="{x0}" y="{y}" width="{x1 - x0}" height="{BAR_H + 12}" rx="6" fill="{fill}" stroke="#333"/>')
        body += text_block((x0 + x1) / 2, y + 16, lines, 11)
    for x, lines, colour in EVENTS:
        body.append(f'<line x1="{x}" y1="70" x2="{x}" y2="275" stroke="{colour}" stroke-width="2" stroke-dasharray="6,3"/>')
        body += text_block(x, 270 if colour == "#2e7d32" else 60, lines[:1], 12, "middle", "bold", colour)
    body += text_block(350, 278, ["split: split cycles (+ state copy)"], 10, "middle", "normal", "#c62828")
    body += text_block(750, 60, ["merge: merge cycles; lanes at the same PC"], 10, "middle", "normal", "#2e7d32")
    # Lanes 0-3 move to the scalar path and back.
    body.append(f'<path d="M300,{ROW_SIMT + 40} C350,{ROW_SIMT + 40} 350,{ROW_SCALAR + 26} 400,{ROW_SCALAR + 26}" '
                f'fill="none" stroke="#c62828" stroke-width="1.5" marker-end="url(#red)"/>')
    body.append(f'<path d="M700,{ROW_SCALAR + 26} C750,{ROW_SCALAR + 26} 750,{ROW_SIMT + 40} 800,{ROW_SIMT + 40}" '
                f'fill="none" stroke="#2e7d32" stroke-width="1.5" marker-end="url(#green)"/>')
    body.append(f'<line x1="300" y1="{ROW_SIMT + 20}" x2="400" y2="{ROW_SIMT + 20}" stroke="#333" marker-end="url(#arrow)"/>')
    body.append(f'<line x1="700" y1="{ROW_SIMT + 20}" x2="800" y2="{ROW_SIMT + 20}" stroke="#333" marker-end="url(#arrow)"/>')
    body += text_block(530, 320, ["A migration is not a synchronization event (R15.3); identity, barrier membership and "
                                  "pending collectives stay with each thread (R15.4)."], 10)
    markers = "".join(
        f'<marker id="{k}" markerWidth="8" markerHeight="8" refX="7" refY="3" orient="auto">'
        f'<path d="M0,0 L7,3 L0,6 z" fill="{c}"/></marker>'
        for k, c in (("arrow", "#333"), ("red", "#c62828"), ("green", "#2e7d32")))
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H + 10}" '
           f'font-family="Helvetica, Arial, sans-serif"><defs>{markers}</defs>' + "".join(body) + "</svg>\n")
    Path(__file__).with_suffix(".svg").write_text(svg)


if __name__ == "__main__":
    main()
