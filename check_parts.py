#!/usr/bin/env python3
"""Runs the plugin on the test designs and cuts its programs in software.

check_parts.py <path to solidcraft-cli>   (needs numpy, and ./build.sh and designs/make.py first)

The parts are written down here a second time, as heights over X and Y with the zero at the
front left of the top face.
"""
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

import numpy as np

from check_gcode import cut, moves

root = pathlib.Path(__file__).parent
package = root / "package/solidcraft-cnc"
cli = pathlib.Path(sys.argv[1]).resolve()
FUEL = json.loads((package / "plugin.json").read_text())["runtime"]["limits"]["fuel"]


def rounded(x, y, x0, y0, x1, y1, r):
    dx = np.maximum(np.maximum(x0 + r - x, x - x1 + r), 0)
    dy = np.maximum(np.maximum(y0 + r - y, y - y1 + r), 0)
    return (x >= x0) & (x <= x1) & (y >= y0) & (y <= y1) & (np.hypot(dx, dy) <= r)


def disc(x, y, cx, cy, r):
    return np.hypot(x - cx, y - cy) <= r


def plate(x, y):
    z = np.zeros_like(x)
    z[x >= 105] = -4
    z[rounded(x, y, 10, 10, 60, 50, 5) & ~disc(x, y, 35, 30, 6)] = -8
    z[disc(x, y, 35, 65, 7)] = -5
    z[disc(x, y, 53, 65, 3)] = -9
    for hole in ((15, 65, 4), (35, 65, 3.5), (80, 45, 20)):
        z[disc(x, y, *hole)] = -18
    z[~rounded(x, y, 0, 0, 120, 80, 10)] = -18
    return z


def upright(x, y):
    z = np.zeros_like(x)
    z[rounded(x, y, 10, 10, 40, 30, 0)] = -4
    z[~rounded(x, y, 0, 0, 60, 40, 0)] = -10
    return z


def two(x, y):
    z = np.zeros_like(x)
    z[disc(x, y, 80, 15, 5)] = -12
    z[~(rounded(x, y, 0, 0, 40, 30, 0) | rounded(x, y, 60, 0, 100, 30, 0))] = -12
    return z


def boxes(x0, y0, x1, y1):
    return [(x0, y0), (x0, y1), (x1, y0), (x1, y1)]


def keyhole(x, y):
    z = np.zeros_like(x)
    z[rounded(x, y, 10, 10, 50, 50, 0) | rounded(x, y, 50, 26.85, 90, 33.15, 0)] = -16
    z[~rounded(x, y, 0, 0, 100, 60, 0)] = -20
    return z


def step(x, y):
    z = np.zeros_like(x)
    z[rounded(x, y, 10, 10, 50, 50, 0)] = -6
    z[rounded(x, y, 60, 10, 72, 50, 0)] = -10
    z[disc(x, y, 30, 30, 9) | ~rounded(x, y, 0, 0, 80, 60, 0)] = -20
    return z


def corners(x, y):
    z = np.zeros_like(x)
    z[rounded(x, y, 120, 20, 141, 40, 0)] = -6
    z[rounded(x, y, 10, 24, 60, 64, 0) & ~(rounded(x, y, 25, 36, 45, 52, 0) & ~rounded(x, y, 36, 36, 45, 44, 0))] = -7
    z[(x >= 70) & (y >= 10) & ((x - 70) / 34.641016 + (y - 10) / 20 <= 1)] = -5
    notch = rounded(x, y, 30, -1, 46, 14, 0) | rounded(x, y, 100, 60, 141, 91, 0) | rounded(x, y, -1, 70, 20, 91, 0)
    # Its corner is rounded with 2 mm.
    notch &= ~((x > 18) & (y < 72) & (x <= 20) & (y >= 70) & (np.hypot(x - 18, y - 72) > 2))
    z[notch | ~rounded(x, y, 0, 0, 140, 90, 0)] = -12
    return z


# Inner corners that are freed: nothing may stand in them, and beside them the walls are cut.
FREED = [(10, 24), (60, 24), (60, 64), (10, 64), (36, 44), (120, 20), (120, 40), (70, 10), (70, 30), (104.64, 10), (100, 60), (20, 70), (30, 14), (46, 14)]

# Sharp corners of pockets, where a round cutter leaves something.
CORNERS = {
    upright: boxes(10, 10, 40, 30),
    keyhole: boxes(10, 10, 50, 50) + boxes(50, 26.85, 90, 33.15),
    step: boxes(10, 10, 50, 50) + boxes(60, 10, 72, 50),
}

GENTLE = "Schonend (adaptiv)"
MILL = {"tool": "1", "step_down": 3}
SMALL = {"tool": "20", "step_down": 1.5}
LONG = {"number": 20, "name": "Schaft 3 lang", "kind": "Schaftfräser", "diameter": 3, "flute_length": 20, "shank": 3, "reach": 25}
CUTOUT = {**MILL, "tabs": 0}
RELIEF = {"relief": "Alle Innenecken", "relief_min": 25}
SLUG = [(80, 45, 20)]
BIG_WALL = [{"type": "face", "point": [105, 52, 6]}]
WALL = [{"type": "face", "point": [15, 37, 15]}, {"type": "face", "point": [115, 45, 16]}, {"type": "face", "point": [43.5, 72, 10]}, {"type": "face", "point": [47, 72, 17]}, {"type": "face", "point": [61, 72, 15]}]

# name, design, setup, operations, size, part, loose pieces (x, y, radius), smallest cutter
jobs = [
    ("plate D6", "plate", {}, [("pocket", MILL), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("plate finished", "plate", {"stock_top": 1.5}, [("face", MILL), ("pocket", {**MILL, "work": "Schruppen und schlichten"}), ("contour", {**CUTOUT, "work": "Schruppen und schlichten", "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", {**CUTOUT, "work": "Schruppen und schlichten"})], (120, 80, 18), plate, SLUG, 6),
    ("plate D3 conventional", "plate", {}, [("pocket", {**SMALL, "direction": "Gegenlauf"}), ("contour", {**SMALL, "tabs": 0, "direction": "Gegenlauf", "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", {**SMALL, "tabs": 0, "direction": "Gegenlauf"})], (120, 80, 18), plate, SLUG, 3),
    ("plate drilled", "plate", {}, [("drill", {"tool": "9"}), ("pocket", {**MILL, "picks": WALL}), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("plate centre", "plate", {"zero": "Modell Mitte", "zero_z": "Unterseite"}, [("pocket", MILL), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("plate roughed and finished", "plate", {}, [("rough", {**MILL, "wall_stock": 0.3, "floor_stock": 0}), ("pocket", {**MILL, "tool": "1"}), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("plate adaptive", "plate", {}, [("pocket", {"way": GENTLE, "tool": "1"}), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("plate rest", "plate", {}, [("rough", {"way": GENTLE, "tool": "3", "wall_stock": 0.3, "floor_stock": 0}), ("pocket", {"tool": "1", "rest": True}), ("contour", {**CUTOUT, "rest": True, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", {**CUTOUT, "rest": True})], (120, 80, 18), plate, SLUG, 6),
    ("plate two cutters", "plate", {"stock_top": 1.5, "change": "M00", "change_z": 30}, [("face", {"tool": "3"}), ("pocket", MILL), ("drill", {"tool": "9"}), ("contour", {**CUTOUT, "what": "Ausgewählte Konturen", "picks": BIG_WALL}), ("contour", CUTOUT)], (120, 80, 18), plate, SLUG, 6),
    ("upright +X", "upright", {"side": "+X"}, [("pocket", SMALL), ("contour", {**SMALL, "tabs": 0})], (60, 40, 10), upright, [], 3),
    ("channel finished", "keyhole", {}, [("pocket", {**MILL, "work": "Schruppen und schlichten"}), ("contour", {**CUTOUT, "lead_in": "Gerade", "lead_out": "Bogen", "overlap": 2})], (100, 60, 20), keyhole, [], 6),
    ("step upright entry", "step", {"feed_unit": "mm/s"}, [("pocket", {**MILL, "entry": "Senkrecht", "lead_in": "Bogen"}), ("contour", {**CUTOUT, "entry": "Senkrecht"})], (80, 60, 20), step, [], 6),
    ("step two cutters", "step", {}, [("pocket", {"tool": "3", "work": "Nur schruppen"}), ("pocket", {**MILL, "work": "Nur schlichten", "finish_passes": 2}), ("contour", CUTOUT)], (80, 60, 20), step, [], 6),
    ("corners freed", "corners", {"out1": "Beim Fräsen"}, [("pocket", {**MILL, **RELIEF, "work": "Schruppen und schlichten"}), ("contour", {**CUTOUT, **RELIEF, "out2": "An"})], (140, 90, 12), corners, [], 6),
    ("corners freed adaptive", "corners", {"out2": "Beim Fräsen"}, [("pocket", {"way": GENTLE, "tool": "20", **RELIEF, "out2": "Aus"}), ("contour", {**SMALL, **RELIEF, "tabs": 0, "work": "Schruppen und schlichten"})], (140, 90, 12), corners, [], 3),
    ("two parts", "two", {}, [("pocket", MILL), ("contour", CUTOUT)], (100, 30, 12), two, [], 6),
]


def check(job):
    try:
        return measure(job)
    except (AssertionError, RuntimeError) as e:
        return job[0], str(e)[:600], None, 0


def measure(job):
    name, design, setup, operations, size, part, slugs, d = job
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "out").mkdir()
        zipped = str(next((root / "dist").glob("*.zip")))
        # The tool library is the user's: keep it out of the real one.
        home = {**os.environ, "HOME": str(folder), "XDG_CONFIG_HOME": str(folder / "c"), "XDG_DATA_HOME": str(folder / "d")}
        base = [cli, "--plugins-dir", folder / "plugins", "--keep-plugin-approvals", "exec"]

        def run(command, args, *more):
            done = subprocess.run([*base, *more, command, json.dumps(args)], capture_output=True, text=True, env=home)
            assert done.returncode == 0, f"{name}: {done.stdout}{done.stderr}"
            return json.loads(done.stdout)

        seen = run("plugin.install", {"path": zipped, "dry_run": True})
        folders = [{"name": n, "path": str(folder / "out"), "read": n != "gcode", "write": True} for n in ("gcode", "werkzeuge")]
        run("plugin.install", {"path": zipped, "approval": seen["approval"], "archive": seen["archive"], "approve": {"folders": folders, "fuel": FUEL}})
        work = folder / "work.sc"
        shutil.copy(package / f"tests/{design}.sc", work)
        own = {k: v for k, v in setup.items() if k in ("feed_unit", "change", "change_z", "out1", "out2")}
        wcs = {"zero": "Modell links vorne", "zero_z": "Modell Oberseite", **{k: v for k, v in setup.items() if k not in own}}
        # Without "more" the app leaves out what the forms have folded away.
        for entry, params in [("tool", LONG), ("machine", own), ("setup", wcs), *operations, ("post", {"file": "t"})]:
            args = {"path": str(folder / "plugins/solidcraft-cnc"), "entry": entry, "approval": seen["approval"], "params": params if entry == "machine" else {**params, "more": True}}
            answer = run("plugin.run", args, "--in", work, "--save", work)
            done, usage = answer["result"], answer["usage"]
            if usage["running_ms"] > 10_000 or usage["fuel_consumed"] > 5e10:
                print(f"{name}, {entry}: {usage['running_ms']} ms, {usage['fuel_consumed'] / 1e9:.0f}G fuel")
            if done.get("warnings"):
                print(f"{name}, {entry}: {done['warnings']}")
        # A long program comes in several files.
        files = sorted((folder / "out").glob("t*.nc"), key=lambda f: [int(n) for n in re.findall(r"\d+", f.name)])
        assert all(f.stat().st_size < 2**20 for f in files)
        text = "".join(f.read_text("ascii") for f in files)
        # Each of them has to end with the spindle and the outputs off.
        assert all([any(moves(f.read_text("ascii"))), *moves(f.read_text("ascii"))] for f in files)
        keep = root / "dist/programs"
        keep.mkdir(exist_ok=True)
        (keep / f"{name.replace(' ', '-')}.nc").write_text(text, "ascii")
    cell = 0.2
    shift = np.array([size[0] / 2, size[1] / 2, size[2]]) if setup.get("zero") == "Modell Mitte" else np.zeros(3)
    box = [-1 - shift[0], -1 - shift[1], size[0] + 1 - shift[0], size[1] + 1 - shift[1]]
    x, y, got = cut(text, box, shift[2] + setup.get("stock_top", 0), shift[2] - size[2], cell)
    gx, gy = np.meshgrid(x + shift[0], y + shift[1])
    got -= shift[2]
    want = part(gx, gy)
    # Away from walls: every point within 0.3 mm has the same height.
    even = np.ones_like(want, bool)
    for a in np.linspace(0, 2 * np.pi, 16, endpoint=False):
        even &= part(gx + 0.3 * np.cos(a), gy + 0.3 * np.sin(a)) == want
    cut_into = even & (got < want - 0.02)
    if part is corners:
        # On to the corner's bisector, and as far as the cutter is wide; along 30 degrees that is further.
        for cx, cy in FREED:
            cut_into &= ~disc(gx, gy, cx, cy, d * (2 if cx > 104 else 1) * (1.45 if cx > 104 else 1.1))
    left = even & (got > want + 0.02)
    for cx, cy, r in slugs:
        left &= ~disc(gx, gy, cx, cy, r + 0.3 - d)
    for cx, cy in CORNERS.get(part, []):
        left &= ~disc(gx, gy, cx, cy, d / 2)
    if part in (upright, two, plate, keyhole, step, corners):
        # Waste between and beside the parts, out of the cutter's reach.
        near = np.zeros_like(left)
        for a in np.linspace(0, 2 * np.pi, 48, endpoint=False):
            for k in (0.5, 1.0):
                near |= part(gx + k * (d - 0.3) * np.cos(a), gy + k * (d - 0.3) * np.sin(a)) > -size[2]
        left &= near | (want > -size[2])
    return name, int(cut_into.sum()), int(left.sum()), len(text.splitlines())


with ThreadPoolExecutor(3) as pool:
    bad = 0
    for name, cut_into, left, lines in pool.map(check, [j for j in jobs if not sys.argv[2:] or j[0] in sys.argv[2:]]):
        if left is None:
            print(f"{name}: FAILED: {cut_into}", flush=True)
            bad += 1
            continue
        print(f"{name}: {lines} lines, {cut_into} cells cut too deep, {left} left standing")
        bad += cut_into + left
sys.exit(bad > 0)
