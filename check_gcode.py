#!/usr/bin/env python3
"""Cuts a program in software and compares the sheet with a part given as a function.

This reads only the .nc text, so it does not share any code with the plugin.
Units: mm, zero as in the program.
"""
import math
import re

ALLOWED = {"M00", "G00", "G01", "G02", "G03", "M03", "M05", "M06", "M08", "M09", "M10", "M11"}


def moves(text):
    """Yields (tool diameter, rapid, points) for each movement, arcs as short chords."""
    at, diameter, spinning, aloft, on = [0.0, 0.0, 1e3], None, False, 0.0, set()
    for number, line in enumerate(text.splitlines(), 1):
        code = re.sub(r"\(.*?\)", "", line).split()
        if not code:
            continue
        assert code[0] in ALLOWED, f"line {number}: {line}"
        assert sum(w[0] in "GM" for w in code) == 1, f"line {number}: {line}"
        if code[0] in ("M03", "M05"):
            spinning = code[0] == "M03"
        if code[0] in ("M08", "M09", "M10", "M11"):
            assert len(code) == 1, f"line {number}: {line}"
        if code[0] in ("M08", "M10"):
            assert spinning, f"line {number}: an output on while the spindle stands: {line}"
            assert code[0] not in on, f"line {number}: on already: {line}"
            on.add(code[0])
        if code[0] in ("M09", "M11"):
            on.remove({"M09": "M08", "M11": "M10"}[code[0]])
        if code[0] == "M05":
            assert not on, f"line {number}: outputs still on: {on}"
        if code[0] in ("M00", "M06"):
            assert not spinning, f"line {number}: the spindle turns: {line}"
            assert at[2] > 0, f"line {number}: a change at Z{at[2]}: {line}"
            aloft = at[2]  # until the tool is over the workpiece again
            diameter = float(re.search(r" D([\d.]+)\)", line).group(1))
        if code[0][0] == "M":
            continue
        word = {w[0]: float(w[1:]) for w in code[1:]}
        to = [word.get(axis, old) for axis, old in zip("XYZ", at)]
        assert code[0] == "G00" or spinning, f"line {number}: the spindle stands: {line}"
        assert to[2] >= aloft, f"line {number}: down where the tool was changed: {line}"
        if "X" in word:
            aloft = -math.inf
        points = [tuple(at), tuple(to)]
        if code[0] in ("G02", "G03"):
            assert "R" not in word, f"line {number}: {line}"
            cx, cy = at[0] + word["I"], at[1] + word["J"]
            r = math.hypot(at[0] - cx, at[1] - cy)
            assert abs(r - math.hypot(to[0] - cx, to[1] - cy)) < 0.003, f"line {number}: {line}"
            a = math.atan2(at[1] - cy, at[0] - cx)
            b = math.atan2(to[1] - cy, to[0] - cx)
            sweep = (b - a) % math.tau if code[0] == "G03" else -((a - b) % math.tau)
            assert abs(sweep) < math.pi + 0.01, f"line {number}: more than half a circle: {line}"
            n = max(2, math.ceil(abs(sweep) * math.sqrt(r / 0.02)))
            points = [(cx + r * math.cos(a + sweep * i / n), cy + r * math.sin(a + sweep * i / n), at[2] + (to[2] - at[2]) * i / n) for i in range(n)]
            points.append(tuple(to))
        elif code[0] == "G01":
            assert word.get("F", 0) > 0, f"line {number}: no feed: {line}"
        yield diameter, code[0] == "G00", points
        at = to
    assert not spinning and not on, f"the program ends with the spindle or {on} still on"


def cut(text, box, top, bottom, cell):
    """The sheet's heights after the program, and the cell centres. Needs numpy."""
    import numpy as np
    x = np.arange(box[0] + cell / 2, box[2], cell)
    y = np.arange(box[1] + cell / 2, box[3], cell)
    height = np.full((len(y), len(x)), float(top))
    for diameter, rapid, points in moves(text):
        for a, b in zip(points, points[1:]):
            if min(a[2], b[2]) >= top:
                continue
            r = diameter / 2
            assert not rapid or (a[0], a[1]) == (b[0], b[1]), f"rapid move through the sheet: {a} {b}"
            if rapid:
                if b[2] < a[2]:
                    gx, gy = np.meshgrid(x, y)
                    under = height[np.hypot(gx - a[0], gy - a[1]) <= max(r - 1.5 * cell, cell)]
                    assert under.max(initial=-np.inf) <= b[2] + 0.05, f"rapid move down into the sheet: {a} {b}"
                continue
            i0, i1 = np.searchsorted(x, [min(a[0], b[0]) - r, max(a[0], b[0]) + r])
            j0, j1 = np.searchsorted(y, [min(a[1], b[1]) - r, max(a[1], b[1]) + r])
            if i0 == i1 or j0 == j1:
                continue
            gx, gy = np.meshgrid(x[i0:i1], y[j0:j1])
            dx, dy = b[0] - a[0], b[1] - a[1]
            l2 = dx * dx + dy * dy
            t = np.zeros_like(gx) if l2 < 1e-12 else np.clip(((gx - a[0]) * dx + (gy - a[1]) * dy) / l2, 0, 1)
            near = np.hypot(gx - a[0] - t * dx, gy - a[1] - t * dy) <= r
            z = b[2] if l2 < 1e-12 else a[2] + (b[2] - a[2]) * t
            part = height[j0:j1, i0:i1]
            np.minimum(part, np.where(near, z, np.inf), out=part)
    return x, y, np.maximum(height, bottom)
