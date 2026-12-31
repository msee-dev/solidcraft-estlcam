#!/usr/bin/env python3
"""Builds the test designs with solidcraft-cli: make.py <path to solidcraft-cli>

Writes package/estlcam-cam/tests/*.sc, which the test cases there open.
"""
import json
import pathlib
import subprocess
import sys
import tempfile

root = pathlib.Path(__file__).parent.parent
out = root / "package/estlcam-cam/tests"


def box(x, y, z, l, w, h, **more):
    return ("solid.box", {"corner": [x, y, z], "length": l, "width": w, "height": h, **more})


def cylinder(x, y, z, r, h, **more):
    return ("solid.cylinder", {"base": [x, y, z], "radius": r, "height": h, **more})


CUT = {"operation": "cut"}
JOIN = {"operation": "join"}

designs = {
    # 120 x 80 x 18 from (5, 7, 2): rounded corners, a pocket with an island, a stepped hole, a
    # small and a big cut-out, a step along the right side, and a blind drilled hole.
    "plate": [
        box(5, 7, 2, 120, 80, 18, body_name="Platte"),
        ("solid.fillet", {"edges": [[5, 7, 11], [125, 7, 11], [125, 87, 11], [5, 87, 11]], "radius": 10}),
        box(15, 17, 12, 50, 40, 8, **CUT),
        ("solid.fillet", {"edges": [[15, 17, 16], [65, 17, 16], [65, 57, 16], [15, 57, 16]], "radius": 5}),
        cylinder(40, 37, 12, 6, 8, **JOIN),
        cylinder(20, 72, 2, 4, 18, **CUT),
        cylinder(40, 72, 2, 3.5, 18, **CUT),
        cylinder(40, 72, 15, 7, 5, **CUT),
        cylinder(85, 52, 2, 20, 18, **CUT),
        box(110, 7, 16, 15, 80, 4, **CUT),
        ("solid.hole", {"position": [58, 72, 20], "diameter": 6, "depth": 9, "tip_angle": 118}),
    ],
    # The same kind of part standing up: the spindle comes from +X.
    "upright": [
        box(0, 0, 0, 10, 60, 40, body_name="Wange"),
        box(6, 10, 10, 4, 30, 20, **CUT),
    ],
    # Two parts from one sheet.
    "two": [
        box(0, 0, 0, 40, 30, 12, body_name="Links"),
        box(60, 0, 0, 40, 30, 12, body_name="Rechts"),
        cylinder(80, 15, 0, 5, 12, targets="Rechts", **CUT),
    ],
    # A free-form outline.
    "spline": [
        ("sketch.create", {"plane": "XY", "name": "Form"}),
        ("sketch.spline.fit_point", {"points": [[0, 0], [40, -10], [80, 5], [70, 45], [30, 55], [-5, 35], [0, 0]]}),
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": 12, "body_name": "Freiform"}),
    ],
    "chamfer": [
        box(0, 0, 0, 50, 30, 12, body_name="Fase"),
        ("solid.chamfer", {"edges": [[25, 0, 12]], "distance": 2}),
    ],
    # Rounded all over the top, for 3D operations.
    "curved": [
        box(0, 0, 0, 90, 60, 24, body_name="Griff"),
        ("solid.fillet", {"edges": [[0, 0, 12], [90, 0, 12], [0, 60, 12], [90, 60, 12]], "radius": 18}),
        ("solid.fillet", {"edges": [[45, 0, 24]], "radius": 12}),
    ],
    # A groove in the side that no cut from above reaches.
    "undercut": [
        box(0, 0, 0, 50, 30, 12, body_name="Nut"),
        box(0, 0, 4, 50, 5, 4, **CUT),
    ],
    # A sharp inner corner and a slot narrower than the cutter.
    "narrow": [
        box(0, 0, 0, 60, 40, 12, body_name="Schlitz"),
        box(10, 10, 6, 40, 4, 6, **CUT),
    ],
}

cli = pathlib.Path(sys.argv[1]).resolve()
only = sys.argv[2:]
for name, commands in designs.items():
    if only and name not in only:
        continue
    with tempfile.NamedTemporaryFile("w", suffix=".json") as f:
        json.dump({"commands": [{"command": c, "params": p} for c, p in commands]}, f)
        f.flush()
        done = subprocess.run([cli, "run", f.name, "--save", out / f"{name}.sc", "--quiet"], capture_output=True, text=True)
        print(name, "ok" if done.returncode == 0 else done.stdout + done.stderr)

# What SolidCraft answers about two of them, for the plugin's own tests.
answers = root / "plugin/tests/answers"
answers.mkdir(exist_ok=True)
for name, body in (("plate", "Platte"), ("chamfer", "Fase"), ("curved", "Griff")):
    if only and name not in only:
        continue
    said = {}
    for command, params in (("document.inspect", {"timeline": False}), ("model.faces", {"body": body}), ("model.edges", {"body": body}),
                            ("inspect.holes", {"body": body}), ("model.mesh", {"body": body, "tolerance": 0.01})):
        done = subprocess.run([cli, "exec", "--in", out / f"{name}.sc", command, json.dumps(params)], capture_output=True, text=True, check=True)
        said[command] = json.loads(done.stdout)
    said["document.inspect"] = {"bodies": said["document.inspect"]["bodies"]}
    (answers / f"{name}.json").write_text(json.dumps(said, separators=(",", ":")) + "\n")
