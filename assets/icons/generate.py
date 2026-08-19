#!/usr/bin/env python3
"""Generates peck's icon set (node N7).

One silhouette everywhere: a solid mouse pointer whose tip sits at the
common centre of two click-ripple rings. Small sizes re-thicken strokes
and collapse the rings (DESIGN.md, Icon) instead of scaling the 64 px
drawing down.

Writes SVG sources next to this script and renders hicolor PNGs with
rsvg-convert. Run from assets/icons/:  python3 generate.py
"""

import pathlib
import subprocess

HERE = pathlib.Path(__file__).parent

# Lucide-style solid pointer, 24-unit space, tip at (3, 3).
POINTER = "M3 3l7.07 16.97 2.51-7.39 7.39-2.51L3 3z"

IDLE = {"outer": "#3a434c", "inner": "#4b555f", "fill": "#e7eaee", "edge": "#1a1e23"}
ACTIVE = {"outer": "#2fd4e4", "inner": "#2fd4e4", "fill": "#f7fafc", "edge": "#0e3a40"}


def pointer(cx, scale, stroke_w, fill, edge):
    tx = cx - 3 * scale
    return (
        f'<path d="{POINTER}" transform="translate({tx:g} {tx:g}) scale({scale:g})" '
        f'fill="{fill}" stroke="{edge}" stroke-width="{stroke_w:g}" '
        'stroke-linejoin="round"/>'
    )


def svg(size, body):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}" '
        f'viewBox="0 0 {size} {size}">\n' + "\n".join(body) + "\n</svg>\n"
    )


def ring(c, r, width, colour, opacity=None):
    extra = f' opacity="{opacity:g}"' if opacity is not None else ""
    return (
        f'<circle cx="{c}" cy="{c}" r="{r:g}" fill="none" '
        f'stroke="{colour}" stroke-width="{width:g}"{extra}/>'
    )


def two_ring_icon(size, c, geometry, colours):
    inner_r, inner_w, outer_r, outer_w, scale, edge_w, outer_op = geometry
    return svg(
        size,
        [
            ring(c, outer_r, outer_w, colours["outer"], outer_op),
            ring(c, inner_r, inner_w, colours["inner"]),
            pointer(c, scale, edge_w, colours["fill"], colours["edge"]),
        ],
    )


def collapsed_icon(colours):
    """16 px: one thick ring plus a faint halo, strokes re-thickened."""
    return svg(
        16,
        [
            ring(6, 6.3, 1.4, colours["outer"], 0.5),
            ring(6, 4, 2.5, colours["inner"]),
            pointer(6, 0.55, 1.8, colours["fill"], colours["edge"]),
        ],
    )


def symbolic_icon():
    """Single-colour variant; panels recolour #bebebe to their foreground."""
    grey = {"outer": "#bebebe", "inner": "#bebebe"}
    return svg(
        16,
        [
            ring(6, 6.3, 1.4, grey["outer"], 0.4),
            ring(6, 4, 2.5, grey["inner"]),
            f'<path d="{POINTER}" transform="translate(4.35 4.35) scale(0.55)" '
            'fill="#bebebe"/>',
        ],
    )


#              inner_r  inner_w  outer_r  outer_w  scale  edge_w  outer_op
GEOMETRY = {
    64: (9, 3.5, 15.5, 3.0, 1.9, 1.1, 0.85),
    32: (5, 2.6, 8.5, 2.2, 1.05, 1.5, 0.85),
    24: (3.8, 2.2, 6.5, 1.8, 0.8, 1.5, 0.85),
}
CENTRES = {64: 24, 32: 12, 24: 9}


def main():
    variants = {"peck": IDLE, "peck-active": ACTIVE}
    for name, colours in variants.items():
        for size, geometry in GEOMETRY.items():
            (HERE / f"src/{name}-{size}.svg").write_text(
                two_ring_icon(size, CENTRES[size], geometry, colours)
            )
        (HERE / f"src/{name}-16.svg").write_text(collapsed_icon(colours))

    scalable = HERE / "hicolor/scalable/apps"
    scalable.mkdir(parents=True, exist_ok=True)
    (scalable / "peck.svg").write_text((HERE / "src/peck-64.svg").read_text())
    (scalable / "peck-active.svg").write_text((HERE / "src/peck-active-64.svg").read_text())

    symbolic = HERE / "hicolor/symbolic/apps"
    symbolic.mkdir(parents=True, exist_ok=True)
    (symbolic / "peck-symbolic.svg").write_text(symbolic_icon())

    for name in variants:
        for size in (16, 24, 32, 64):
            out = HERE / f"hicolor/{size}x{size}/apps"
            out.mkdir(parents=True, exist_ok=True)
            subprocess.run(
                [
                    "rsvg-convert",
                    "-w", str(size),
                    "-h", str(size),
                    str(HERE / f"src/{name}-{size}.svg"),
                    "-o", str(out / f"{name}.png"),
                ],
                check=True,
            )
    print("icons generated")


if __name__ == "__main__":
    (HERE / "src").mkdir(exist_ok=True)
    main()
