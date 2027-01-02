#!/usr/bin/env python3
"""Draws the plugin's icons into package/solidcraft-cnc/icons.

They follow SolidCraft's crates/look/icons/STYLE_GUIDE.md: 64 x 64 with the drawing in the middle and at
most 58 wide or high, 30 degree projection with the top lightest and the right darkest, outlines 2.55 and
actions 4.25 wide, and only the palette's source colours, which the host turns into those of its theme.
Grey is the part, blue is what is machined and the path of the cutter.
"""
import math
import pathlib
import re

OUT = pathlib.Path(__file__).resolve().parent.parent / "package/solidcraft-cnc/icons"
INK, P1, P2, P3 = "#34465b", "#e2e8ef", "#b8c3cf", "#8e9faf"
A1, A2, A3, GAP = "#b9ddf8", "#328bd3", "#236ead", "#ffffff"
LINE, ACTION = 2.55, 4.25


def num(v):
    return f"{v:.2f}".rstrip("0").rstrip(".").replace("-0", "0") if abs(v) < 0.005 else f"{v:.2f}".rstrip("0").rstrip(".")


def path(points, closed=True):
    return "M" + "L".join(f"{num(x)} {num(y)}" for x, y in points) + ("Z" if closed else "")


def smooth(points):
    """A curve through the points, as cubic Beziers with matching tangents."""
    out = "M%s %s" % tuple(map(num, points[0]))
    for k in range(len(points) - 1):
        before, a, b, after = points[max(k - 1, 0)], points[k], points[k + 1], points[min(k + 2, len(points) - 1)]
        c = [(a[n] + (b[n] - before[n]) / 6, b[n] - (after[n] - a[n]) / 6, b[n]) for n in (0, 1)]
        out += "C" + " ".join(f"{num(x)} {num(y)}" for x, y in zip(*c))
    return out


class Icon:
    def __init__(self, title, scale=1.25, x=32, y=32, plain=False):
        self.plain = plain  # one colour, with gaps for lines
        self.title, self.scale, self.x, self.y, self.body = title, scale, x, y, []
        self.box = [99, 99, -99, -99]

    def cover(self, x, y, pen=0.0):
        self.box = [min(self.box[0], x - pen), min(self.box[1], y - pen), max(self.box[2], x + pen), max(self.box[3], y + pen)]

    def at(self, x, y, z=0):
        """A point of the part on the picture: x to the right front, y to the left front, z up."""
        s = self.scale
        return self.x + (x - y) * math.sqrt(3) / 2 * s, self.y + (x + y) / 2 * s - z * s

    def draw(self, d, fill="none", stroke=None, width=LINE):
        if self.plain:
            fill, stroke, width = (INK, INK, width) if fill != "none" else (fill, GAP, 4.5)
        pen = f' stroke="{stroke}" stroke-width="{width}" stroke-linejoin="round" stroke-linecap="round"' if stroke else ""
        self.body.append((d, f'fill="{fill}"{pen}'))
        for c, rest in re.findall("([MLCA])([^MLCAZ]*)", d):
            v = [float(t) for t in rest.split()]
            for x, y in zip(v[-2:-1] if c == "A" else v[::2], v[-1:] if c == "A" else v[1::2]):
                self.cover(x, y, width / 2 if stroke else 0)

    def face(self, points, fill):
        self.draw(path([self.at(*p) for p in points]), fill, INK)

    def block(self, x0, y0, z0, x1, y1, z1, top=P1, left=P2, right=P3):
        self.face([(x0, y1, z0), (x1, y1, z0), (x1, y1, z1), (x0, y1, z1)], left)
        self.face([(x1, y0, z0), (x1, y1, z0), (x1, y1, z1), (x1, y0, z1)], right)
        self.face([(x0, y0, z1), (x1, y0, z1), (x1, y1, z1), (x0, y1, z1)], top)

    def way(self, points, curved=False):
        """A cutter's path over the part."""
        points = [self.at(*p) for p in points]
        self.draw(smooth(points) if curved else path(points, False), "none", A3, ACTION)

    def arrow(self, a, b, head=9.0):
        """A straight arrow between two points of the picture; the head meets the shaft at its base."""
        l = math.dist(a, b)
        ux, uy = (b[0] - a[0]) / l, (b[1] - a[1]) / l
        neck = (b[0] - ux * head, b[1] - uy * head)
        self.draw(path([a, (neck[0] + ux, neck[1] + uy)], False), "none", A3, ACTION)
        side = head * 0.55
        self.draw(path([b, (neck[0] - uy * side, neck[1] + ux * side), (neck[0] + uy * side, neck[1] - ux * side)]), A3)

    def mill(self, x, tip, top, r, kind="end", flutes=None):
        """A cutter seen from the side: grey shank, blue cutting edges."""
        flutes = flutes if flutes is not None else (tip - top) * 0.55
        edge = tip - flutes
        self.cover(x, tip, LINE / 2)
        shank = min(r, 6.5) if kind in ("face", "v", "spot", "dovetail", "tslot") else r
        self.draw(path([(x - shank, top), (x + shank, top), (x + shank, edge), (x - shank, edge)]), P2, INK)
        if kind == "end":
            shape = path([(x - r, edge), (x + r, edge), (x + r, tip), (x - r, tip)])
        elif kind == "bull":
            c = r * 0.55
            shape = f"M{num(x - r)} {num(edge)}L{num(x + r)} {num(edge)}L{num(x + r)} {num(tip - c)}A{num(c)} {num(c)} 0 0 1 {num(x + r - c)} {num(tip)}L{num(x - r + c)} {num(tip)}A{num(c)} {num(c)} 0 0 1 {num(x - r)} {num(tip - c)}Z"
        elif kind == "ball":
            shape = f"M{num(x - r)} {num(edge)}L{num(x + r)} {num(edge)}L{num(x + r)} {num(tip - r)}A{num(r)} {num(r)} 0 0 1 {num(x - r)} {num(tip - r)}Z"
        elif kind in ("dovetail", "tslot"):
            upper = r if kind == "tslot" else r * 0.55
            shape = path([(x - upper, edge), (x + upper, edge), (x + r, tip), (x - r, tip)])
        elif kind == "face":
            shape = path([(x - r * 0.75, edge), (x + r * 0.75, edge), (x + r, tip), (x - r, tip)])
        else:  # pointed: v, engraver, drill, spot
            rise = {"v": r, "engraver": flutes, "drill": r * 0.6, "spot": r}[kind]
            shape = path([(x - r, edge), (x + r, edge), (x + r, tip - rise), (x, tip), (x - r, tip - rise)] if rise < flutes else [(x - r, edge), (x + r, edge), (x, tip)])
        self.draw(shape, A2, INK)
        if kind in ("end", "bull", "ball", "drill") and flutes > 14:
            low = tip - {"ball": r, "drill": r * 0.6}.get(kind, 2)
            n = 3 if kind == "drill" else 2
            step = (low - edge) / n
            for i in range(n):
                self.draw(path([(x - r, edge + step * (i + 1)), (x + r, edge + step * i)], False), "none", INK, LINE)
        elif kind == "face":
            self.draw(path([(x - r * 0.3, edge), (x - r * 0.4, tip)], False), "none", INK)
            self.draw(path([(x + r * 0.3, edge), (x + r * 0.4, tip)], False), "none", INK)
        if self.plain:  # the neck, cut through from side to side
            box = self.box[:]
            self.draw(path([(x - r - 3, edge), (x + r + 3, edge)], False), "none", INK)
            self.box = box

    def save(self, name):
        x0, y0, x1, y1 = self.box
        assert max(x1 - x0, y1 - y0) <= 58.01, f"{name} is {x1 - x0:.1f} x {y1 - y0:.1f}"
        dx, dy = 32 - (x0 + x1) / 2, 32 - (y0 + y1) / 2

        def moved(found):
            c, v = found[1], [float(t) for t in found[2].split()]
            first = 5 if c == "A" else 0
            for k in range(first, len(v), 2):
                v[k], v[k + 1] = v[k] + dx, v[k + 1] + dy
            return c + " ".join(map(num, v))

        body = [f'  <path d="{re.sub("([MLCA])([^MLCAZ]*)", moved, d)}" {paint}/>' for d, paint in self.body]
        OUT.mkdir(parents=True, exist_ok=True)
        text = "\n".join(['<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">', f"  <title>{self.title}</title>", *body, "</svg>", ""])
        (OUT / f"{name}.svg").write_text(text, encoding="utf-8")


def ellipse(cx, cy, rx, ry):
    return f"M{num(cx - rx)} {num(cy)}A{num(rx)} {num(ry)} 0 1 0 {num(cx + rx)} {num(cy)}A{num(rx)} {num(ry)} 0 1 0 {num(cx - rx)} {num(cy)}Z"


def curve(f, a, b, n=60):
    return [f(a + (b - a) * i / n) for i in range(n + 1)]


def recess(i, a, z, low, top=A2):
    """An open box in a level face, seen from above: its two far walls and its floor."""
    i.draw(path([i.at(-a, -a, z), i.at(a, -a, z), i.at(a, a, z), i.at(-a, a, z)]), top, INK)
    i.draw(path([i.at(-a, -a, z), i.at(a, -a, z), i.at(a, -a + low, z), i.at(-a + low, -a + low, z)]), A1, INK)
    i.draw(path([i.at(-a, -a, z), i.at(-a, a, z), i.at(-a + low, a, z), i.at(-a + low, -a + low, z)]), A3, INK)


# The whole part at once: a step, a pocket, and the cutter over it.
i = Icon("Teil fräsen", scale=1.2)
i.block(-13, -13, 0, 13, 13, 4, top=P2)
i.block(-10, -10, 4, 10, 10, 10, top=A1, left=A2, right=A3)
recess(i, 6, 10, 4)
c = i.at(1, 1, 7)
i.mill(c[0], c[1], c[1] - 31, 6)
i.save("part")

# Setup: the stock with the three axes of its zero.
i = Icon("Rohteil und Nullpunkt")
i.block(-12, -12, 0, 12, 12, 5)
zero = i.at(0, 0, 5)
for end in ((18, 0, 5), (0, 18, 5), (0, 0, 24)):
    i.arrow(zero, i.at(*end))
i.save("setup")

# Facing: a wide cutter on the top face.
i = Icon("Oberfläche fräsen")
i.block(-12, -12, 0, 12, 12, 5, top=A1)
c = i.at(0, 0, 5)
i.mill(32, c[1] + 4, c[1] - 27, 15, "face", 12)
i.save("face")

# Pocket: a recess with a blue floor.
i = Icon("Tasche fräsen")
i.block(-12, -12, 0, 12, 12, 13)
recess(i, 7.8, 13, 6)
i.save("pocket")

# Contour: the path around the part.
i = Icon("Ausschneiden", scale=1.15)
r = 13
i.way([(-r, r, 0), (-r, -r, 0), (r, -r, 0)])
i.block(-7.5, -7.5, 0, 7.5, 7.5, 13)
i.way([(r, -r, 0), (r, r, 0), (-r, r, 0)])
i.arrow(i.at(r, r, 0), i.at(-4, r, 0), 10)
i.save("contour")

# Undercut: a sliding dovetail's groove, widest at its floor.
i = Icon("Grat- und T-Nut")
b, h, a, w, low = 12, 14, 3.5, 8, 5
i.face([(-b, b, 0), (b, b, 0), (b, b, h), (a, b, h), (w, b, low), (-w, b, low), (-a, b, h), (-b, b, h)], P2)
i.face([(b, -b, 0), (b, b, 0), (b, b, h), (b, -b, h)], P3)
i.face([(-w, b, low), (w, b, low), (a, b, h), (-a, b, h)], A2)
i.face([(-b, -b, h), (b, -b, h), (b, b, h), (-b, b, h)], P1)
i.face([(-a, -b, h), (a, -b, h), (a, b, h), (-a, b, h)], A1)
i.save("undercut")

# Chamfer: the edges around the top face.
i = Icon("Kante anfasen")
b, t, z0, z1 = 12, 6.5, 9, 14.5
i.face([(-b, b, 0), (b, b, 0), (b, b, z0), (-b, b, z0)], P2)
i.face([(b, -b, 0), (b, b, 0), (b, b, z0), (b, -b, z0)], P3)
i.face([(-b, -b, z0), (b, -b, z0), (t, -t, z1), (-t, -t, z1)], A1)
i.face([(-b, -b, z0), (-b, b, z0), (-t, t, z1), (-t, -t, z1)], A1)
i.face([(-b, b, z0), (b, b, z0), (t, t, z1), (-t, t, z1)], A2)
i.face([(b, -b, z0), (b, b, z0), (t, t, z1), (t, -t, z1)], A3)
i.face([(-t, -t, z1), (t, -t, z1), (t, t, z1), (-t, t, z1)], P1)
i.save("chamfer")

# Drilling: a twist drill over its hole.
i = Icon("Löcher bohren")
i.block(-12, -12, 0, 12, 12, 5)
c = i.at(0, 0, 5)
i.draw(ellipse(c[0], c[1], 11, 6.35), A3, INK)
i.mill(32, c[1] + 2, c[1] - 32, 6, "drill", 25)
i.save("drill")

# Roughing: steps of equal height.
i = Icon("Form grob fräsen")
for k, half in enumerate((12, 8, 4)):
    i.block(-half, -half, 7 * k, half, half, 7 * k + 7, top=A2)
i.save("rough")

# Parallel finishing: lines side by side over a curved face.
i = Icon("Form fein fräsen")
arch = lambda y, a=0.0, b=math.pi: curve(lambda t: (-12 * math.cos(t), y, 5 + 12 * math.sin(t)), a, b, 12)
SEEN = math.pi / 4  # further back the face turns away
front, over, back = arch(12), arch(12, SEEN), arch(-12, SEEN)
line = lambda points: smooth([i.at(*p) for p in points])
i.draw("M%s %sL" % tuple(map(num, i.at(-12, 12, 0))) + line(front)[1:] + "L%s %sZ" % tuple(map(num, i.at(12, 12, 0))), P2, INK)
i.draw(line(over) + "L" + line(back[::-1])[1:] + "Z", P1, INK)
i.face([(12, -12, 0), (12, 12, 0), (12, 12, 5), (12, -12, 5)], P3)
for y in (-6.5, 0.5, 7.5):
    i.way(arch(y, SEEN + 0.25, math.pi - 0.05), True)
i.save("parallel")

# What is left: a thin cutter in the corner of a pocket.
i = Icon("Reste fräsen")
i.block(-12, -12, 0, 12, 12, 8)
recess(i, 9, 8, 3, top=P1)
i.face([(-1, 9, 8), (9, 9, 8), (9, -1, 8)], A2)
c = i.at(5.5, 5.5, 8)
i.mill(c[0], c[1], c[1] - 36, 4.5)
i.save("finish")

# The machine: a table under a gantry with the spindle.
i = Icon("Meine Maschine")
i.draw(path([(5, 46), (59, 46), (59, 58), (5, 58)]), P2, INK)
for x in (9, 47):
    i.draw(path([(x, 14), (x + 8, 14), (x + 8, 46), (x, 46)]), P3, INK)
i.draw(path([(5, 6), (59, 6), (59, 18), (5, 18)]), P1, INK)
i.draw(path([(23, 11), (41, 11), (41, 29), (23, 29)]), A2, INK)
i.draw(path([(29, 29), (35, 29), (35, 38), (32, 41), (29, 38)]), A1, INK)
i.save("machine")

# Simulation: a cutter in the stock, and play.
i = Icon("Ansehen", scale=1.05, x=26)
i.block(-12, -12, 0, 12, 12, 6, top=A1)
c = i.at(0, 0, 6)
i.mill(c[0] - 3, c[1] + 2, c[1] - 30, 6.5)
play = path([(38, 24), (57, 35.5), (38, 47)])
i.draw(play, GAP, GAP, LINE + 2.4)
i.draw(play, A2, INK)
i.save("simulate")

# Post processor: a program that goes out to the machine.
i = Icon("Programm speichern")
i.draw(path([(9, 5), (32, 5), (44, 17), (44, 59), (9, 59)]), P1, INK)
i.draw(path([(32, 5), (32, 17), (44, 17)]), P2, INK)
for y, x in ((25, 35), (35, 24), (45, 24)):
    i.draw(path([(17, y), (x, y)], False), "none", INK)
i.draw(path([(31, 35), (45, 35), (45, 28), (59, 40), (45, 52), (45, 45), (31, 45)]), GAP, GAP, LINE + 2.4)
i.draw(path([(31, 35), (45, 35), (45, 28), (59, 40), (45, 52), (45, 45), (31, 45)]), A2, INK)
i.save("post")

# Assigning: another cutter for a path.
i = Icon("Fräser tauschen")
i.mill(16, 59, 5, 9)
i.arrow((33, 22), (60, 22), 10)
i.arrow((58, 42), (31, 42), 10)
i.save("assign")

# The library: cutters side by side.
i = Icon("Meine Fräser")
i.mill(11.5, 59, 5, 7)
i.mill(32, 59, 5, 7, "ball")
i.mill(52.5, 59, 5, 7, "engraver", 24)
i.save("tools")

# The catalogue: a book with a cutter on its cover.
i = Icon("Katalog")
i.draw(path([(9, 5), (55, 5), (55, 59), (9, 59)]), P1, INK)
i.draw(path([(9, 5), (20, 5), (20, 59), (9, 59)]), A2, INK)
i.mill(38, 51, 13, 6.5)
i.save("catalog")

# A cutter of one's own, and its cutting data.
i = Icon("Eigener Fräser")
i.mill(20, 59, 5, 10)
i.draw(ellipse(40, 45, 14, 14), GAP, GAP, 2.4)
i.draw(ellipse(40, 45, 14, 14), A3)
i.cover(54, 59)
i.draw(path([(40, 38), (40, 52)], False), "none", GAP, ACTION)
i.draw(path([(33, 45), (47, 45)], False), "none", GAP, ACTION)
i.save("tool")
i = Icon("Materialwerte")
i.mill(16, 59, 5, 9)
for y, x in ((15, 40), (32, 52), (49, 43)):
    i.draw(path([(34, y), (59, y)], False), "none", INK)
    i.draw(ellipse(x, y, 5, 5), A2, INK)
i.save("tool-data")

# Moving a row up or down.
for name, title, s in (("up", "Hoch", 1), ("down", "Runter", -1)):
    i = Icon(title)
    i.draw(path([(x, 32 + s * y) for x, y in ((32, -25), (54, -2), (41, -2), (41, 25), (23, 25), (23, -2), (10, -2))]), A2, INK)
    i.save(name)

# The kinds of cutter for the list in the tool's form, which the host draws in one colour.
KINDS = {"end": ("Schaftfräser", 10, None), "bull": ("Torusfräser", 10, None), "ball": ("Kugelfräser", 10, None), "v": ("V-Fräser", 20, 32),
         "engraver": ("Gravierstichel", 9, 26), "face": ("Planfräser", 25, 18), "drill": ("Bohrer", 8, 40), "spot": ("Zentrierbohrer", 9, 22),
         "dovetail": ("Schwalbenschwanzfräser", 17, 24), "tslot": ("T-Nutfräser", 20, 14)}
for kind, (title, r, flutes) in KINDS.items():
    i = Icon(title, plain=True)
    i.mill(32, 59, 5, r, kind, flutes)
    i.save(f"kind-{kind}")
