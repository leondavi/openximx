<!--
SPDX-License-Identifier: GPL-3.0-or-later
SPDX-FileCopyrightText: David Leon
-->

# The OpenXIMX logo

<p>
  <img src="openximx-mark.svg" alt="The OpenXIMX mark" width="96">
  &nbsp;&nbsp;
  <img src="openximx-favicon.svg" alt="The OpenXIMX favicon" width="48">
</p>

## The idea

The mark joins the two letters of **OX** into one symbol: an X passes
through an O, and the ring steps aside where the X crosses it. The O is
the leaf-green ring and the X is the brighter spring green. The outline
is a plain circle, so the mark works as an avatar, a badge or an app icon.

It also says what OpenXIMX is about: threads that cross between the
execution modes (SIMT, ITS, MIMD) of one ISA. That meaning is secondary.
The mark is meant to read first as O and X.

## Construction

The mark is drawn on a 96-unit grid centred on (48, 48). It has two
shapes, both drawn with strokes of the same width:

| Element | Geometry |
|---|---|
| O | a ring of radius 31 and width 10 (from radius 26 to 36) |
| X | the two diagonals of the grid, width 10, trimmed to the circle of radius 36 |
| cut | the ring is removed within 10 units of each diagonal, which leaves 5 units of clearance on each side of the X |
| silhouette | a circle of radius 36 (72 units across), with 12 units of margin to the edge of the grid |

The ring and the X have the same width, so the four ring segments and
the four arms of the X carry equal weight. Trimming the X at the outer
circle keeps the outline round, with no arm ends sticking out. In the
files, the cut is an SVG mask and the trim is a clip path. Their ids are
prefixed (`oxm-`, `oxl-`, `oxf-`) so that several inlined copies do not
clash on one page.

**The favicon** is drawn larger and heavier so that it holds up at 16
pixels. The ring has radius 31 and width 13, the X has width 13, the
clearance is 5, and the X is trimmed at radius 37.5. The mark sits in
the bright greens on a dark tile (`#0D1117`, corner radius 20), so it
reads on both light and dark tab bars.

**The wordmark** is drawn as monoline strokes, so it needs no font and
looks the same everywhere. It has a cap height of 24 units, an x-height
of 17, a descender to 53 and a stroke width of 4, with round caps and
joins. "Open" is set in green and "XIMX" in the strong neutral. In the
logo (a 258 × 64 grid), the mark is scaled to 0.6, so its circle is
43.2 units across. The mark is centred on the wordmark's cap height
(y = 32), and the wordmark starts at x = 61.

## Files

| File | Use |
|---|---|
| [`openximx-logo.svg`](openximx-logo.svg) | the mark and the wordmark; follows the reader's light or dark colour scheme (`prefers-color-scheme`) |
| [`openximx-logo-on-light.svg`](openximx-logo-on-light.svg) | the logo for light backgrounds |
| [`openximx-logo-on-dark.svg`](openximx-logo-on-dark.svg) | the logo for dark backgrounds |
| [`openximx-logo-mono.svg`](openximx-logo-mono.svg) | the logo in one colour (`currentColor`) |
| [`openximx-mark.svg`](openximx-mark.svg) | the mark alone, square; follows the colour scheme |
| [`openximx-mark-mono.svg`](openximx-mark-mono.svg) | the mark in one colour (`currentColor`) |
| [`openximx-favicon.svg`](openximx-favicon.svg) | the heavier mark on a dark tile, for 16 and 32 pixels |
| [`png/`](png/) | exports: the mark at 512, 256, 64, 32 and 16 px; the favicon at 32 and 16 px and as `openximx-favicon.ico`; the logo at 1136 px wide on light and on dark |

The one-colour files draw in `currentColor`. That is black when the file
is used as an image, and the colour of the surrounding text when the SVG
is inlined. The PNG exports of the mark use the light-background colours.

On GitHub, a `<picture>` element picks the variant that matches the
reader's theme:

```html
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="assets/logo/openximx-logo-on-dark.svg">
  <img alt="OpenXIMX" src="assets/logo/openximx-logo-on-light.svg" width="360">
</picture>
```

## Colours

There are two greens, Leaf for the O and Spring for the X, plus a
neutral pair. The two greens are too light to use on white (Leaf
`#8DC63F` has 2.0:1 against white, Spring `#2EE865` 1.6:1). They are
used as they are on dark backgrounds, and darkened in the same hue for
light backgrounds.

| Name | Hex | Contrast | Used for |
|---|---|---|---|
| Leaf | `#8DC63F` | 9.27:1 on `#0D1117` | the O on dark; "Open" on dark; the O of the favicon |
| Spring | `#2EE865` | 11.58:1 on `#0D1117` | the X on dark; the X of the favicon |
| Leaf Deep | `#5A9A2C` | 3.45:1 on white | the O on light |
| Spring Deep | `#12A03E` | 3.43:1 on white | the X on light |
| Forest | `#0E8030` | 5.06:1 on white | "Open" on light |
| Ink | `#0F172A` | 17.85:1 on white | "XIMX" on light |
| Mist | `#E6EDF3` | 16.02:1 on `#0D1117` | "XIMX" on dark |
| Tile | `#0D1117` | (Leaf 9.27:1, Spring 11.58:1 on it) | the favicon tile |

Every colour of the mark has a contrast ratio of at least 3:1, the WCAG
2.1 level for graphics, against white or against GitHub's dark
background `#0D1117`, as its column says. The wordmark text meets the
WCAG AA level for text, 4.5:1. On Chrome's dark tab bar (`#202124`),
the favicon greens have 7.88:1 (Leaf) and 9.85:1 (Spring).

Leaf Deep and Spring Deep have the same lightness. They differ only in
hue, so the O and the X are told apart by the 5-unit gaps between them,
not by their colours. That is why the mark keeps its shape in greyscale
and for colour-blind readers.

## Size and clear space

- Keep a clear space on every side of at least a quarter of the mark's
  diameter: 18 units of the 96-unit grid. For the logo, keep a quarter of
  its height (16 units of its 64-unit grid).
- Use the mark at 24 px or more, and the logo at 120 px wide or more.
  Below 24 px, use the favicon. Its heavier strokes and tile stay legible
  at 16 px.

## Please do not

- recolour the O and the X with other colours, or swap them; for one
  colour, use the `-mono` files;
- close the gaps between the ring and the X, or change the stroke widths;
- stretch, slant or outline the mark, or add shadows or effects; the
  mark is symmetric, so rotating it by 90° changes nothing, and it
  should not be rotated by any other angle;
- set the wordmark in another typeface;
- use the light-background greens on dark backgrounds, or the bright
  greens on white, where they fall below 3:1;
- put the colour logo on a busy image or on a background with too little
  contrast; use the one-colour version there;
- combine the logo with another logo into a new mark, or use it in a way
  that suggests endorsement by the project.

## Licence

The logo files are part of the repository and carry its licence,
GPL-3.0-or-later (see [LICENSE](../../LICENSE)). The requests above are
guidelines for keeping the project's identity recognisable; they are not
additional licence terms.

The PNG and ICO files were exported from the SVG files with `rsvg-convert`
(librsvg) and ImageMagick:

```sh
for s in 512 256 64 32 16; do
  rsvg-convert -w $s -h $s openximx-mark.svg -o png/openximx-mark-$s.png
done
for s in 32 16; do
  rsvg-convert -w $s -h $s openximx-favicon.svg -o png/openximx-favicon-$s.png
done
magick png/openximx-favicon-16.png png/openximx-favicon-32.png png/openximx-favicon.ico
rsvg-convert -w 1136 openximx-logo-on-light.svg -o png/openximx-logo-on-light.png
rsvg-convert -w 1136 openximx-logo-on-dark.svg -o png/openximx-logo-on-dark.png
```
