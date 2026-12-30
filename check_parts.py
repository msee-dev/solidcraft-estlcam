#!/usr/bin/env python3
"""Runs the plugin on the test designs and cuts its programs in software.

check_parts.py <path to solidcraft-cli>   (needs numpy, and ./build.sh and designs/make.py first)

The parts are written down here a second time, as heights over X and Y with the zero at the
front left of the top face.
"""
import json
import pathlib
import shutil
import subprocess
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

import numpy as np

from check_gcode import cut

root = pathlib.Path(__file__).parent
package = root / "package/estlcam-gcode"
cli = pathlib.Path(sys.argv[1]).resolve()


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


# name, design, params, size, part, loose pieces (x, y, radius)
SLUG = [(80, 45, 20)]
jobs = [
    ("plate D6", "plate", {"diameter": 6, "tabs": 0}, (120, 80, 18), plate, SLUG),
    ("plate D3.175 conventional", "plate", {"diameter": 3.175, "tabs": 0, "direction": "Gegenlauf", "step_down": 1.5}, (120, 80, 18), plate, SLUG),
    ("plate drilled", "plate", {"diameter": 6, "tabs": 0, "holes": "Bohren", "drill_max": 8}, (120, 80, 18), plate, SLUG),
    ("plate D5 centre", "plate", {"diameter": 5, "tabs": 0, "zero": "Mitte", "zero_z": "Unterseite Material"}, (120, 80, 18), plate, SLUG),
    ("upright +X", "upright", {"diameter": 4, "tabs": 0, "side": "+X"}, (60, 40, 10), upright, []),
    ("two parts", "two", {"diameter": 6, "tabs": 0}, (100, 30, 12), two, []),
]


def check(job):
    name, design, params, size, part, slugs = job
    with tempfile.TemporaryDirectory() as folder:
        folder = pathlib.Path(folder)
        (folder / "out").mkdir()
        zipped = str(next((root / "dist").glob("*.zip")))
        base = [cli, "--plugins-dir", folder / "plugins", "--keep-plugin-approvals", "exec"]

        def run(command, args, *more):
            done = subprocess.run([*base, *more, command, json.dumps(args)], capture_output=True, text=True)
            assert done.returncode == 0, f"{name}: {done.stdout}{done.stderr}"
            return json.loads(done.stdout)

        seen = run("plugin.install", {"path": zipped, "dry_run": True})
        folders = [{"name": "gcode", "path": str(folder / "out"), "read": False, "write": True}]
        run("plugin.install", {"path": zipped, "approval": seen["approval"], "archive": seen["archive"], "approve": {"folders": folders}})
        run("estlcam-gcode.gcode", {"approval": seen["approval"], "params": {**params, "file": "t"}}, "--in", package / f"tests/{design}.sc")
        text = (folder / "out/t.nc").read_text("ascii")
        keep = root / "dist/programs"
        keep.mkdir(exist_ok=True)
        shutil.copy(folder / "out/t.nc", keep / f"{name.replace(' ', '-')}.nc")
    d, cell = params["diameter"], 0.2
    shift = np.array([size[0] / 2, size[1] / 2, size[2]]) if params.get("zero") == "Mitte" else np.zeros(3)
    box = [-1 - shift[0], -1 - shift[1], size[0] + 1 - shift[0], size[1] + 1 - shift[1]]
    x, y, got = cut(text, box, shift[2], shift[2] - size[2], cell)
    gx, gy = np.meshgrid(x + shift[0], y + shift[1])
    got -= shift[2]
    want = part(gx, gy)
    # Away from walls: every point within 0.3 mm has the same height.
    even = np.ones_like(want, bool)
    for a in np.linspace(0, 2 * np.pi, 16, endpoint=False):
        even &= part(gx + 0.3 * np.cos(a), gy + 0.3 * np.sin(a)) == want
    cut_into = even & (got < want - 0.02)
    left = even & (got > want + 0.02)
    for cx, cy, r in slugs:
        left &= ~disc(gx, gy, cx, cy, r + 0.3 - d)
    for c in range(4 if part is upright else 0):
        # A round cutter leaves the pocket's sharp corners.
        left &= ~disc(gx, gy, (10, 40)[c % 2], (10, 30)[c // 2], d / 2)
    if part in (upright, two, plate):
        # Waste between and beside the parts, out of the cutter's reach.
        near = np.zeros_like(left)
        for a in np.linspace(0, 2 * np.pi, 48, endpoint=False):
            for k in (0.5, 1.0):
                near |= part(gx + k * (d - 0.3) * np.cos(a), gy + k * (d - 0.3) * np.sin(a)) > -size[2]
        left &= near | (want > -size[2])
    return name, int(cut_into.sum()), int(left.sum()), len(text.splitlines())


with ThreadPoolExecutor(3) as pool:
    bad = 0
    for name, cut_into, left, lines in pool.map(check, jobs):
        print(f"{name}: {lines} lines, {cut_into} cells cut too deep, {left} left standing")
        bad += cut_into + left
sys.exit(bad > 0)
