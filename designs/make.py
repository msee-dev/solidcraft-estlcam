#!/usr/bin/env python3
"""Builds the test designs with solidcraft-cli: make.py <path to solidcraft-cli>

Writes package/solidcraft-cnc/tests/*.sc, which the test cases there open.
"""
import json
import math
import pathlib
import subprocess
import sys
import tempfile

root = pathlib.Path(__file__).parent.parent
out = root / "package/solidcraft-cnc/tests"


def box(x, y, z, l, w, h, **more):
    return ("solid.box", {"corner": [x, y, z], "length": l, "width": w, "height": h, **more})


def cylinder(x, y, z, r, h, **more):
    return ("solid.cylinder", {"base": [x, y, z], "radius": r, "height": h, **more})


CUT = {"operation": "cut"}
JOIN = {"operation": "join"}


def dovetail(at, wide, high, angle, length, operation, along="y"):
    """A prism along y or x, `wide` at its foot around `at`, whose sides lean inwards by `angle`."""
    x, y, z = at
    top = wide / 2 - high * math.tan(math.radians(angle))
    # The second axis of a sketch on XZ points down.
    across, up = (x, -1) if along == "y" else (y, 1)
    shape = [[across + side, up * level] for side, level in ((-wide / 2, z), (wide / 2, z), (top, z + high), (-top, z + high), (-wide / 2, z))]
    plane = "XZ" if along == "y" else "YZ"
    return [("sketch.create", {"plane": plane, "name": f"Grat {x} {y}"}), ("sketch.line", {"points": shape}), ("sketch.finish", {}),
            ("solid.extrude", {"distance": length, "operation": operation})]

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
    # What a program may leave: a screw hole's counterbore, a bore, a rebate around a cut-out, and a
    # rounded boss in a pocket.
    "leftover": [
        box(0, 0, 0, 160, 100, 18, body_name="Rest"),
        cylinder(15, 15, 0, 2.5, 18, **CUT),
        cylinder(15, 15, 13, 5, 5, **CUT),
        cylinder(45, 25, 6, 15, 12, **CUT),
        box(75, 10, 0, 40, 30, 18, **CUT),
        box(70, 5, 14, 50, 40, 4, **CUT),
        box(60, 55, 8, 90, 40, 10, **CUT),
        cylinder(105, 75, 8, 10, 10, **JOIN),
        ("solid.fillet", {"edges": [[115, 75, 18]], "radius": 5}),
    ],
    # Chamfered on both sides, with rounded corners, a hole and a slot chamfered below, and a hole
    # stepped below.
    "below": [
        box(0, 0, 0, 120, 80, 20, body_name="Beidseitig"),
        ("solid.fillet", {"edges": [[0, 0, 10], [120, 0, 10], [120, 80, 10], [0, 80, 10]], "radius": 10}),
        cylinder(30, 40, 0, 8, 20, **CUT),
        box(60, 30, 0, 30, 20, 20, **CUT),
        cylinder(105, 40, 0, 4, 20, **CUT),
        cylinder(105, 40, 0, 7, 5, **CUT),
        ("solid.chamfer", {"edges": [[60, 0, 0], [60, 0, 20], [38, 40, 0], [75, 30, 0], [75, 50, 0], [60, 40, 0], [90, 40, 0]], "distance": 1}),
    ],
    # Rounded below, at sharp corners.
    "rounded": [
        box(0, 0, 0, 120, 80, 20, body_name="Rund"),
        ("solid.fillet", {"edges": [[60, 0, 0], [60, 80, 0], [0, 40, 0], [120, 40, 0]], "radius": 3}),
    ],
    # Two boards crossing: no cross-section is as large as the whole. The upper one is round at one
    # end, and one of its sides leans outwards.
    "crossed": [
        box(0, 0, 0, 40, 120, 10, body_name="Kreuz"),
        box(-30, 40, 10, 100, 40, 10, **JOIN),
        ("solid.fillet", {"edges": [[-30, 40, 15], [-30, 80, 15]], "radius": 12}),
        ("solid.chamfer", {"edges": [[70, 60, 10]], "distance": 6}),
    ],
    # A foot narrower than what stands on it, with a groove around: undercuts for roughing.
    "stool": [
        box(10, 10, 0, 60, 40, 10, body_name="Hocker"),
        box(0, 0, 10, 80, 60, 10, **JOIN),
        box(20, 15, 20, 40, 30, 8, **JOIN),
        box(20, 15, 21, 40, 4, 3, **CUT),
    ],
    # More round holes than a fine mesh has triangles for.
    "holes": [
        box(0, 0, 0, 600, 400, 18, body_name="Lochplatte"),
        ("solid.fillet", {"edges": [[0, 0, 9], [600, 0, 9], [600, 400, 9], [0, 400, 9]], "radius": 20}),
        ("sketch.create", {"plane": "XY", "name": "Raster"}),
        *[("sketch.circle.center", {"center": [15 + 30 * i, 13 + 26.7 * j], "radius": 4}) for i in range(20) for j in range(15) if (i, j) not in ((0, 0), (19, 0), (0, 14), (19, 14))],
        *[("sketch.circle.center", {"center": [30 + 30 * i, 26.35 + 26.7 * j], "radius": 4}) for i in range(2, 4) for j in range(2, 4)],
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": 18, "operation": "cut", "all_profiles": True}),
        box(560, 100, 10, 40, 200, 8, **CUT),
    ],
    # Many round holes and a rounded upper edge: that one is read less finely.
    "edged": [
        box(0, 0, 0, 300, 300, 18, body_name="Randplatte"),
        ("solid.fillet", {"edges": [[150, 0, 18], [150, 300, 18], [0, 150, 18], [300, 150, 18]], "radius": 6}),
        ("sketch.create", {"plane": "XY", "name": "Raster"}),
        *[("sketch.circle.center", {"center": [17 + 38 * i, 17 + 38 * j], "radius": 4}) for i in range(8) for j in range(8)],
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": 18, "operation": "cut", "all_profiles": True}),
    ],
    # A joiner's plate: many chamfered holes, a chamfer around it over rounded corners, flat dowel
    # holes in an edge, and recesses that are open to the side: one half round, one less.
    "joinery": [
        box(0, 0, 0, 300, 240, 18, body_name="Platine"),
        ("solid.fillet", {"edges": [[0, 0, 9], [300, 0, 9], [300, 240, 9], [0, 240, 9]], "radius": 15}),
        ("sketch.create", {"plane": "XY", "name": "Raster"}),
        *[("sketch.circle.center", {"center": [25 + 27 * i, 25 + 27 * j], "radius": 4}) for i in range(9) for j in range(8)],
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": 18, "operation": "cut", "all_profiles": True}),
        ("solid.chamfer", {"edges": [[29 + 27 * i, 25 + 27 * j, 18] for i in range(9) for j in range(8)], "distance": 1}),
        *[cylinder(0, y, 9, d / 2, t, axis=[1, 0, 0], **CUT) for y, d, t in ((40, 5, 9), (90, 8, 15), (200, 8, 15))],
        cylinder(300, 90, 9, 20, 9, **CUT),
        cylinder(308, 180, 12, 24, 6, **CUT),
    ],
    # Slots in the outline and in a cut-out that are narrower than the cutter, and a pocket with
    # sharp corners.
    "slots": [
        box(0, 0, 2, 200, 110, 10, body_name="Kamm"),
        *[box(x, 0, 2, 5, 20, 10, **CUT) for x in (20, 40)],
        cylinder(40, 75, 2, 20, 10, **CUT),
        box(55, 73, 2, 25, 4, 10, **CUT),
        ("sketch.create", {"plane": "XY", "offset": 12, "name": "Dreieck"}),
        ("sketch.line", {"points": [[90, 10], [185, 10], [90, 95], [90, 10]]}),
        ("sketch.finish", {}),
        ("solid.extrude", {"distance": -6, "operation": "cut"}),
    ],
    # Upright holes that meet holes from the side: a bed bolt's barrel nut, one of them blind, a cam
    # fitting, a set screw and a crossing.
    "fittings": [
        box(0, 0, 0, 240, 100, 19, body_name="Beschlag"),
        cylinder(40, 40, 0, 5, 19, **CUT),
        cylinder(40, 0, 9.5, 3, 50, axis=[0, 1, 0], **CUT),
        cylinder(80, 40, 6, 5, 13, **CUT),
        cylinder(80, 0, 9.5, 3.5, 40, axis=[0, 1, 0], **CUT),
        cylinder(120, 34, 6, 7.5, 13, **CUT),
        cylinder(120, 0, 9.5, 4, 34, axis=[0, 1, 0], **CUT),
        cylinder(160, 50, 0, 10, 19, **CUT),
        cylinder(160, 0, 9.5, 2, 50, axis=[0, 1, 0], **CUT),
        cylinder(200, 50, 0, 2.5, 19, **CUT),
        cylinder(200, 0, 9.5, 4, 60, axis=[0, 1, 0], **CUT),
    ],
    # A round flange with a set screw.
    "flange": [
        cylinder(0, 0, 0, 40, 20, body_name="Flansch"),
        cylinder(0, 0, 0, 10, 20, **CUT),
        cylinder(0, 0, 10, 2.5, 45, axis=[1, 0, 0], **CUT),
    ],
    # A large plate with a small notch in its lower edge, and slots with round ends: one plain, one
    # chamfered below.
    "notch": [
        box(0, 0, 0, 500, 300, 18, body_name="Kerbe"),
        box(200, 0, 0, 8, 5, 6, **CUT),
        *[c for y in (100, 200) for c in (box(100, y - 6, 0, 40, 12, 18, **CUT), cylinder(100, y, 0, 6, 18, **CUT), cylinder(140, y, 0, 6, 18, **CUT))],
        ("solid.chamfer", {"edges": [[120, 94, 0]], "distance": 2}),
    ],
    # Chamfers at two levels.
    "levels": [
        box(0, 0, 0, 100, 60, 18, body_name="Ebenen"),
        cylinder(50, 30, 16, 12, 2, **CUT),
        cylinder(50, 30, 0, 6, 16, **CUT),
        ("solid.chamfer", {"edges": [[56, 30, 16]], "distance": 1}),
        ("solid.chamfer", {"edges": [[50, 0, 18], [50, 60, 18], [0, 30, 18], [100, 30, 18]], "distance": 3}),
    ],
    # What only cutters that widen below get to. A board with a sliding dovetail's groove through it, 20 wide
    # below and 12 deep at 15 degrees, a stopped one that is as wide as a 14 mm cutter, and a T-slot.
    "grooves": [
        box(0, 0, 0, 200, 120, 25, body_name="Gratnut"),
        *dovetail([40, 0, 13], 20, 12, 15, 120, "cut"),
        *dovetail([90, 0, 15], 14, 10, 15, 80, "cut"),
        box(140.7, 0, 9, 16.6, 120, 8, **CUT),
        box(145, 0, 17, 8, 120, 8, **CUT),
    ],
    # The batten for the first of them: a dovetailed tenon on shoulders, lying on its broad side.
    "batten": [
        box(0, 0, 0, 180, 40, 30, body_name="Gratleiste"),
        box(0, 0, 18, 180, 40, 12, **CUT),
        *dovetail([0, 20, 18], 20 - 24 * math.tan(math.radians(15)), 12, -15, 180, "join", along="x"),
    ],
    # A keyhole to hang something up by: in through the hole, then along under the face.
    "hanger": [
        box(0, 0, 0, 80, 60, 18, body_name="Aufhaenger"),
        cylinder(40, 15, 8, 7, 10, **CUT),
        box(37, 15, 8, 6, 25, 10, **CUT),
        cylinder(40, 40, 8, 3, 10, **CUT),
        box(33.5, 15, 8, 13, 25, 5, **CUT),
        cylinder(40, 40, 8, 6.5, 5, **CUT),
    ],
    # Components: one that was moved and turned, with another one in it, two more copies of it, and
    # one turned on its place, where its box stays the same.
    "components": [
        ("component.create", {"name": "Teil", "grounded": False}),
        box(0, 0, 0, 60, 40, 12, body_name="Winkel"),
        box(5, 5, 6, 20, 12, 6, **CUT),
        cylinder(50, 30, 0, 4, 12, **CUT),
        ("component.create", {"name": "Klotz", "grounded": False}),
        box(0, 50, 0, 20, 14, 12, body_name="Klotz"),
        box(2, 52, 8, 6, 6, 4, **CUT),
        ("component.activate", {"component": 0}),
        ("component.create", {"name": "Platz", "grounded": False}),
        box(-20, -100, 0, 40, 40, 12, body_name="Platz"),
        box(-15, -95, 6, 12, 8, 6, **CUT),
        ("component.activate", {"component": 0}),
        box(200, -100, 0, 20, 20, 12, body_name="Lose"),
        ("occurrence.move", {"occurrence": "Teil:1", "translate": [100, 20, 0]}),
        ("occurrence.move", {"occurrence": "Teil:1", "axis": [0, 0, 1], "angle": "30 deg", "origin": [100, 20, 0], "space": "world"}),
        ("component.capture_position", {}),
        ("occurrence.copy", {"component": "Teil", "translate": [0, 120, 0]}),
        ("occurrence.copy", {"component": "Teil", "translate": [120, 0, 0]}),
        ("occurrence.move", {"occurrence": "Teil:3", "axis": [0, 0, 1], "angle": "90 deg", "origin": [220, 20, 0], "space": "world"}),
        ("occurrence.move", {"occurrence": "Platz:1", "axis": [0, 0, 1], "angle": "90 deg", "origin": [0, -80, 0], "space": "world"}),
        ("component.capture_position", {}),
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
for name, body in (("plate", "Platte"), ("chamfer", "Fase"), ("curved", "Griff"), ("board", "Brett"), ("keyhole", "Kanal"), ("step", "Stufe"), ("wedge", "Keil"), ("corners", "Ecken"),
                   ("leftover", "Rest"), ("spline", "Freiform"), ("slots", "Kamm"), ("levels", "Ebenen")):
    if only and name not in only:
        continue
    said = {}
    for command, params in (("document.inspect", {"timeline": False}), ("model.faces", {"body": body}), ("model.edges", {"body": body}),
                            ("inspect.holes", {"body": body}), ("model.mesh", {"body": body, "tolerance": 0.01})):
        done = subprocess.run([cli, "exec", "--in", out / f"{name}.sc", command, json.dumps(params)], capture_output=True, text=True, check=True)
        said[command] = json.loads(done.stdout)
    said["document.inspect"] = {"bodies": said["document.inspect"]["bodies"]}
    (answers / f"{name}.json").write_text(json.dumps(said, separators=(",", ":")) + "\n")

# The same as a list of calls with their answers or errors, where a body takes several.
for name in ("below", "rounded", "crossed", "stool", "undercut", "holes", "edged", "joinery", "fittings", "flange", "notch", "grooves", "batten", "hanger", "components"):
    if only and name not in only:
        continue
    calls = []

    def ask(command, params):
        done = subprocess.run([cli, "exec", "--in", out / f"{name}.sc", command, json.dumps(params)], capture_output=True, text=True)
        calls.append({"command": command, "params": params, **({"error": done.stderr.strip()} if done.returncode else {"answer": json.loads(done.stdout)})})
        return done.returncode == 0

    ask("document.inspect", {"timeline": False})
    calls[0]["answer"] = {"bodies": calls[0]["answer"]["bodies"]}
    ask("component.list", {"compact": True, "bodies": True})
    for body in [b["name"] for b in calls[0]["answer"]["bodies"]]:
        for tolerance in (0.01, 0.03, 0.08, 0.15, 0.5, 2.0):
            if ask("model.mesh", {"body": body, "tolerance": tolerance}) or "budget" not in calls[-1]["error"]:
                break
        for command in ("model.faces", "model.edges", "inspect.holes"):
            ask(command, {"body": body})
    (answers / f"{name}.json").write_text(json.dumps(calls, separators=(",", ":")) + "\n")
