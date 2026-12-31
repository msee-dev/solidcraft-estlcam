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
    # What a joiner's board has, and what is easily overlooked in it.
    "board": [
        box(0, 0, 0, 160, 100, 18, body_name="Brett"),
        # A through hole under a counterbore.
        cylinder(20, 20, 12, 8, 6, **CUT),
        cylinder(20, 20, 0, 4, 18, **CUT),
        # A pocket whose chamfered rim goes down past its middle.
        box(40, 10, 14, 30, 20, 4, **CUT),
        ("solid.chamfer", {"edges": [[55, 10, 18], [55, 30, 18], [40, 20, 18], [70, 20, 18]], "distance": 2.5}),
        # One with a rounded floor.
        box(80, 10, 12, 30, 20, 6, **CUT),
        ("solid.fillet", {"edges": [[95, 10, 12], [95, 30, 12], [80, 20, 12], [110, 20, 12]], "radius": 2}),
        # One with a tapered island.
        box(40, 40, 10, 50, 40, 8, **CUT),
        cylinder(65, 60, 10, 6, 8, **JOIN),
        ("solid.chamfer", {"edges": [[71, 60, 18]], "distance": 5}),
        # Two through holes, one of them deburred on both sides.
        cylinder(20, 50, 0, 4, 18, **CUT),
        ("solid.chamfer", {"edges": [[24, 50, 18], [24, 50, 0]], "distance": 1}),
        cylinder(20, 75, 0, 4, 18, **CUT),
        cylinder(150, 90, 0, 3.5, 18, **CUT),
        # A narrow slot, and a pocket with a narrow channel and a nick.
        box(100, 50, 12, 45, 4, 6, **CUT),
        box(100, 62, 12, 20, 30, 6, **CUT),
        box(120, 75, 12, 25, 5, 6, **CUT),
        box(105, 92, 12, 2.5, 2.5, 6, **CUT),
        # A dowel hole in the edge.
        cylinder(130, 0, 9, 4, 20, axis=[0, 1, 0], **CUT),
    ],
    # A pocket with a channel hardly wider than the cutter.
    "keyhole": [
        box(0, 0, 0, 100, 60, 20, body_name="Kanal"),
        box(10, 10, 4, 40, 40, 16, **CUT),
        box(50, 26.85, 4, 40, 6.3, 16, **CUT),
    ],
    # A square pocket with a hole in its floor.
    "step": [
        box(0, 0, 0, 80, 60, 20, body_name="Stufe"),
        box(10, 10, 14, 40, 40, 6, **CUT),
        cylinder(30, 30, 0, 9, 14, **CUT),
        box(60, 10, 10, 12, 40, 10, **CUT),
    ],
    # A slope down to the outer side.
    "wedge": [
        box(0, 0, 0, 40, 30, 20, body_name="Keil"),
        ("solid.chamfer", {"edges": [[40, 15, 20]], "distance": 14}),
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
    # Inner corners of all kinds: in the outline a square one, a rounded one and a finger joint's,
    # a pocket open to the side, one with a square island that has a notch, and one with corners of 30, 60 and 90
    # degrees.
    "corners": [
        box(0, 0, 0, 140, 90, 12, body_name="Ecken"),
        box(100, 60, 0, 40, 30, 12, **CUT),
        box(0, 70, 0, 20, 20, 12, **CUT),
        ("solid.fillet", {"edges": [[20, 70, 6]], "radius": 2}),
        box(30, 0, 0, 16, 14, 12, **CUT),
        box(120, 20, 6, 20, 20, 6, **CUT),
        box(10, 24, 5, 50, 40, 7, **CUT),
        box(25, 36, 5, 20, 16, 7, **JOIN),
        box(36, 36, 5, 9, 8, 7, **CUT),
        ("sketch.create", {"plane": "XY", "offset": 12, "name": "Dreieck"}),
        ("sketch.line", {"points": [[70, 10], [104.641016, 10], [70, 30], [70, 10]]}),
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": -5, "operation": "cut"}),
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
for name, body in (("plate", "Platte"), ("chamfer", "Fase"), ("curved", "Griff"), ("board", "Brett"), ("keyhole", "Kanal"), ("step", "Stufe"), ("wedge", "Keil"), ("corners", "Ecken")):
    if only and name not in only:
        continue
    said = {}
    for command, params in (("document.inspect", {"timeline": False}), ("model.faces", {"body": body}), ("model.edges", {"body": body}),
                            ("inspect.holes", {"body": body}), ("model.mesh", {"body": body, "tolerance": 0.01})):
        done = subprocess.run([cli, "exec", "--in", out / f"{name}.sc", command, json.dumps(params)], capture_output=True, text=True, check=True)
        said[command] = json.loads(done.stdout)
    said["document.inspect"] = {"bodies": said["document.inspect"]["bodies"]}
    (answers / f"{name}.json").write_text(json.dumps(said, separators=(",", ":")) + "\n")
