#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-3.0-or-later
# SPDX-FileCopyrightText: David Leon
"""Figure F8 (spec chapter 13, section 13.10): litmus shapes and their forbidden outcomes.

Writes f8-litmus.svg next to this script. Dependency-free: python3 f8-litmus.py
x, y are global words, initially 0; S = .dev; every thread is in its own WG.
Arrows: rf (blue, a read returns that write), fr (red dashed, the read returns an
older value than that write), sw (blue, labelled); program order runs downwards.
"""
from pathlib import Path

SHAPES = [
    ("MP", "forbidden: r0=1, r1=0  (sw case 1, A5)",
     [["st x,1", "st.release.S y,1"], ["ld.acquire.S r0,y", "ld r1,x"]],
     [("rf", (0, 1), (1, 0), "rf + sw"), ("fr", (1, 1), (0, 0), "fr")]),
    ("SB", "forbidden: r0=0, r1=0  (A4)",
     [["st.relaxed.S x,1", "fence.sc.S", "ld.relaxed.S r0,y"],
      ["st.relaxed.S y,1", "fence.sc.S", "ld.relaxed.S r1,x"]],
     [("fr", (0, 2), (1, 0), "fr"), ("fr", (1, 2), (0, 0), "fr")]),
    ("LB", "forbidden: r0=1, r1=1  (A3)",
     [["ld r0,x", "st y,1"], ["ld r1,y", "st x,1"]],
     [("rf", (0, 1), (1, 0), "rf"), ("rf", (1, 1), (0, 0), "rf")]),
    ("IRIW", "forbidden: r0=1, r1=0, r2=1, r3=0  (A4)",
     [["ld.relaxed.S r0,x", "fence.sc.S", "ld.relaxed.S r1,y"],
      ["st.relaxed.S x,1"], ["st.relaxed.S y,1"],
      ["ld.relaxed.S r2,y", "fence.sc.S", "ld.relaxed.S r3,x"]],
     [("rf", (1, 0), (0, 0), "rf"), ("rf", (2, 0), (3, 0), "rf"),
      ("fr", (0, 2), (2, 0), "fr"), ("fr", (3, 2), (1, 0), "fr")]),
    ("WRC", "forbidden: r0=1, r1=1, r2=0  (cumulativity)",
     [["st.relaxed.S x,1"], ["ld.relaxed.S r0,x", "st.release.S y,1"],
      ["ld.acquire.S r1,y", "ld r2,x"]],
     [("rf", (0, 0), (1, 0), "rf (obs)"), ("rf", (1, 1), (2, 0), "rf + sw"),
      ("fr", (2, 1), (0, 0), "fr")]),
    ("CoRR", "forbidden: r0=1, r1=0  (A1)",
     [["st.relaxed.S x,1"], ["ld.relaxed.S r0,x", "ld r1,x"]],
     [("rf", (0, 0), (1, 0), "rf"), ("fr", (1, 1), (0, 0), "fr")]),
]

# Display order of the threads when it differs from T0, T1, ...
NAMES = {"IRIW": [2, 0, 1, 3]}

COL_W, ROW_H, BOX_W, BOX_H = 220, 46, 136, 24
PANEL_PAD, TITLE_H, CAPTION_H = 14, 22, 26


def panel(x0, y0, shape):
    name, verdict, threads, edges = shape
    rows = max(len(t) for t in threads)
    w = PANEL_PAD * 2 + COL_W * len(threads)
    h = TITLE_H + rows * ROW_H + CAPTION_H + PANEL_PAD
    out = [f'<rect x="{x0}" y="{y0}" width="{w}" height="{h}" fill="none" stroke="#444"/>',
           f'<text x="{x0 + PANEL_PAD}" y="{y0 + 16}" font-weight="bold">{name}</text>']

    def box(t, i):
        return (x0 + PANEL_PAD + t * COL_W + (COL_W - BOX_W) / 2,
                y0 + TITLE_H + i * ROW_H + 8)

    for t, instrs in enumerate(threads):
        bx, _ = box(t, 0)
        tname = NAMES.get(name, list(range(len(threads))))[t]
        out.append(f'<text x="{bx + BOX_W / 2}" y="{y0 + TITLE_H + 4}" text-anchor="middle" '
                   f'font-size="10" fill="#555">T{tname}</text>')
        for i, ins in enumerate(instrs):
            x, y = box(t, i)
            out.append(f'<rect x="{x}" y="{y}" width="{BOX_W}" height="{BOX_H}" rx="5" '
                       f'fill="#fafafa" stroke="#222"/>')
            out.append(f'<text x="{x + BOX_W / 2}" y="{y + 16}" text-anchor="middle" '
                       f'font-family="Courier, monospace" font-size="11">{ins}</text>')
            if i:
                out.append(f'<line x1="{x + BOX_W / 2}" y1="{y - ROW_H + BOX_H}" x2="{x + BOX_W / 2}" '
                           f'y2="{y}" stroke="#222" marker-end="url(#po)"/>')
    for kind, (ts, isrc), (td, idst), label in edges:
        sx, sy = box(ts, isrc)
        dx, dy = box(td, idst)
        x1 = sx + (BOX_W if td > ts else 0)
        x2 = dx + (0 if td > ts else BOX_W)
        y1, y2 = sy + BOX_H / 2, dy + BOX_H / 2
        if td == ts:
            continue
        colour, dash = ("#1f4fd1", "") if kind == "rf" else ("#c62828", ' stroke-dasharray="5,3"')
        out.append(f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{colour}"{dash} '
                   f'marker-end="url(#{kind})"/>')
        lx, ly = x1 + 0.3 * (x2 - x1), y1 + 0.3 * (y2 - y1)  # near the source, so labels of crossing arrows do not collide
        out.append(f'<text x="{lx}" y="{ly - 4}" text-anchor="middle" '
                   f'font-size="10" fill="{colour}">{label}</text>')
    out.append(f'<text x="{x0 + PANEL_PAD}" y="{y0 + h - PANEL_PAD}" font-size="11">{verdict}</text>')
    return out, w, h


def main():
    body, x, y, row_h, width = [], 10, 10, 0, 0
    layout = [SHAPES[0:3], SHAPES[3:6]]
    for row in layout:
        x, row_h = 10, 0
        for s in row:
            parts, w, h = panel(x, y, s)
            body += parts
            x += w + 12
            row_h = max(row_h, h)
        width = max(width, x)
        y += row_h + 12
    height = y + 24
    caption = ("F8. Litmus shapes of chapter 13 (S = .dev, threads in different WGs). "
               "Each panel states the outcome the OpenXIMX memory model forbids.")
    markers = "".join(
        f'<marker id="{k}" markerWidth="8" markerHeight="8" refX="7" refY="3" orient="auto">'
        f'<path d="M0,0 L7,3 L0,6 z" fill="{c}"/></marker>'
        for k, c in (("po", "#222"), ("rf", "#1f4fd1"), ("fr", "#c62828")))
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
           f'font-family="Helvetica, Arial, sans-serif" font-size="12">'
           f'<defs>{markers}</defs><rect width="100%" height="100%" fill="white"/>'
           + "".join(body)
           + f'<text x="10" y="{height - 8}" font-size="11">{caption}</text></svg>\n')
    Path(__file__).with_suffix(".svg").write_text(svg)


if __name__ == "__main__":
    main()
