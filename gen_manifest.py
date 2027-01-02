#!/usr/bin/env python3
"""Writes package/solidcraft-cnc/plugin.json and plugin/ui.json, the same panel declarations for the
component. Form defaults must match plugin/src/job.rs. designs/icons.py draws the icons."""
import json
import pathlib
import re

root = pathlib.Path(__file__).parent
version = re.search(r'^version = "(.+)"', (root / "plugin/Cargo.toml").read_text(), re.M).group(1)


class Form:
    """The fields of one dialog, in order, under folding headings."""

    def __init__(self):
        self.fields, self.head, self.hidden = {}, None, False

    def section(self, name, is_open=True):
        self.head = (name, is_open)
        return self

    def more(self):
        """What follows is only there with a switch on; without it the plugin's own defaults hold."""
        self.switch("more", "Mehr Einstellungen", "Ohne Haken gelten für alles Weitere die Vorgaben", False)
        self.hidden = True
        return self

    def add(self, key, title, description, only=None, **schema):
        extra = {}
        if self.head:
            extra["x-solidcraft-section"] = self.head[0]
            if not self.head[1]:
                extra["x-solidcraft-section-open"] = False
            self.head = None
        conditions = [{"field": "more", "eq": True}] if self.hidden else []
        if isinstance(only, dict):
            conditions.append(only)
        elif only:
            conditions.append({"field": only[0], "in" if isinstance(only[1], list) else "eq": only[1]})
        if conditions:
            extra["x-solidcraft-visible-when"] = conditions[0] if len(conditions) == 1 else {"all": conditions}
        self.fields[key] = {**schema, "title": title, "description": description, **extra}
        return self

    def number(self, key, title, description, default, low, high, unit=None, whole=False, **more):
        unit = {"unit": unit} if unit else {}
        kind = "integer" if whole else "number"
        return self.add(key, title, description, type=kind, default=default, minimum=low, maximum=high, **unit, **more)

    def choice(self, key, title, description, *options, **more):
        return self.add(key, title, description, type="string", enum=list(options), default=options[0], **more)

    def pictured(self, key, title, description, options, **more):
        """A choice whose options have an icon: {option: icon}."""
        options = [{"const": o, "title": o, "x-solidcraft-icon": f"icons/{i}.svg"} for o, i in options.items()]
        return self.add(key, title, description, type="string", oneOf=options, default=options[0]["const"], **more)

    def switch(self, key, title, description, default, **more):
        return self.add(key, title, description, type="boolean", default=default, **more)

    def string(self, key, title, description, **more):
        return self.add(key, title, description, type="string", default="", **more)

    def pick(self, key, title, description, *accept, most=None, **more):
        limit = {"maxItems": most} if most else {}
        return self.add(key, title, description, type="array", **limit, **more, **{"x-solidcraft-selection": {"version": 1, "accept": list(accept)}})

    def hooked(self, key, title, description):
        return self.add(key, title, description, type="string", **{"x-solidcraft-choices": "hook"})

    def schema(self, submit):
        return {"type": "object", "x-solidcraft-field-order": "declared", "x-solidcraft-sections": "collapsible",
                "x-solidcraft-submit-label": submit, "properties": self.fields}


OUTPUTS = [(1, "M08 schaltet ein, M09 aus"), (2, "M10 schaltet ein, M11 aus")]


TOOL = "Automatisch nimmt den größten deiner Fräser, der nichts stehen lässt"


def operation(over=True, down=True, main=None):
    """`main` adds what the form shows at once besides the tool."""
    f = Form().string("op", "Kennung", "Vom Plugin gesetzt").hooked("tool", "Fräser", TOOL)
    if main:
        main(f)
    f.hooked("setup", "Setup", "Wozu der Schritt gehört").more()
    f.string("name", "Name", "Leer: wie der Knopf")
    f.section("Schnittwerte (0 = vom Fräser)", False)
    f.number("rpm", "Drehzahl", "U/min. 0: Wert des Fräsers", 0, 0, 100000, whole=True)
    f.number("feed", "Vorschub", "mm/min. 0: Wert des Fräsers", 0, 0, 50000)
    f.number("plunge", "Eintauchvorschub", "mm/min nach unten. 0: Wert des Fräsers", 0, 0, 50000)
    if down:
        f.number("step_down", "Zustellung", "Größte Tiefe je Durchgang. 0: Wert des Fräsers, bei Schonend das Dreifache", 0, 0, 200, "mm")
    if over:
        plain = {"only": ("way", PLAIN)} if over == "way" else {}
        f.number("step_over", "Bahnabstand", "Prozent des Durchmessers. 0: Wert des Fräsers", 0, 0, 90, **plain)
    return f


def outputs(f):
    f.section("Ausgänge", False)
    for k, words in OUTPUTS:
        f.choice(f"out{k}", f"Ausgang {k}", f"{words}. Während dieses Schritts", "Wie bei der Maschine", "An", "Aus")
    return f


PLAIN, GENTLE = "Normal", "Schonend (adaptiv)"


def clearing(f, fine=False):
    """The way of clearing, which a pocket and a rough form share."""
    f.section("Räumen", False).choice("way", "Art", "Schonend hält die Schnittbreite klein und fräst dafür tiefer", PLAIN, GENTLE)
    f.number("load", "Schnittbreite", "Höchstens, in Prozent des Durchmessers", 15, 2, 45, only=("way", GENTLE))
    if fine:
        f.number("fine_down", "Feine Zustellung", "Stufen an Schrägen, von unten nach oben. 0: Zustellung des Fräsers", 0, 0, 200, "mm", only=("way", GENTLE))
    return f


def rest(f):
    return f.switch("rest", "Nur, was noch steht", "Lässt Bahnen weg, wo frühere Schritte schon alles abgetragen haben", False)


def direction(f):
    return f.choice("direction", "Fräsrichtung", "Für eine rechtsdrehende Spindel", "Gleichlauf", "Gegenlauf")


def finishing(f, **only):
    both, rough, finish = "Schruppen und schlichten", "Nur schruppen", "Nur schlichten"
    f.section("Schruppen und Schlichten", False).choice("work", "Bearbeitung", "Nur schruppen und Nur schlichten: für zwei Schritte mit verschiedenen Fräsern", "Direkt auf Maß", both, rough, finish, **only)
    f.number("finish_stock", "Schlichtaufmaß", "Was ein Schlichtgang an der Wand abnimmt", 0.3, 0.01, 5, "mm", only=("work", [both, rough, finish]))
    f.number("finish_passes", "Schlichtgänge", "Bahnen nacheinander zur Wand hin", 1, 1, 10, whole=True, only=("work", [both, rough, finish]))
    f.number("finish_down", "Schlichtzustellung", "Tiefe je Schlichtgang. 0: volle Tiefe in einem Zug", 0, 0, 200, "mm", only=("work", [both, finish]))
    return f.number("finish_feed", "Schlichtvorschub", "mm/min. 0: wie beim Schruppen", 0, 0, 50000, only=("work", [both, finish]))


def offset(f):
    return f.number("offset", "Manueller Versatz", "Verschiebt die Bahn: positiv vom Teil weg, negativ ins Teil hinein, etwa für Passungen", 0, -5, 5, "mm")


def relief(f):
    f.section("Innenecken freifräsen", False).choice("relief", "Freifräsen", "Fährt an der Ecke schräg hinaus, bis ein scharfkantiges Gegenstück passt", "Keine", "Alle Innenecken", "Gewählte Ecken")
    f.number("relief_min", "Kleinster Winkel", "Der Ecke, in Grad", 45, 20, 170, only=("relief", "Alle Innenecken"))
    f.number("relief_max", "Größter Winkel", "Der Ecke, in Grad", 135, 20, 170, only=("relief", "Alle Innenecken"))
    return f.pick("relief_at", "Ecken", "Senkrechte Kante oder Punkt der Ecke", "vertex", "edge", only=("relief", "Gewählte Ecken"))


def entering(f, **only):
    f.section("Eintauchen", False).choice("entry", "Art", "Senkrecht nur mit einem Fräser, der über die Mitte schneidet", "Rampe", "Senkrecht", **only)
    sloped = {"any": [{"field": "way", "eq": GENTLE}, {"field": "entry", "eq": "Rampe"}]} if only else ("entry", "Rampe")
    return f.number("ramp", "Rampenwinkel", "In Grad; flacher schont den Fräser", 3, 0.5, 45, only=sloped)


def leads(f, contour=False):
    f.section("An- und Abfahrt", False)
    if contour:
        f.pick("starts", "Startpunkt", "Punkt, Kante oder Wand an der Kontur, je Kontur einer. Leer: Mitte der längsten Seite", "vertex", "edge", "face")
    auto = "Automatisch: beim Schlichten ein Bogen" + (", beim Schruppen direkt auf der Kontur" if contour else "")
    for key, name, end in (("lead_in", "Anfahrt", "Beginn"), ("lead_out", "Abfahrt", "Ende")):
        f.choice(key, name, auto, "Automatisch", "Bogen", "Gerade", "Punkt", "Keine")
        f.number(f"{key}_size", f"{name}: Radius oder Länge", "Kürzer, wo kein Platz ist", 3, 0.1, 100, "mm", only=(key, ["Bogen", "Gerade"]))
        f.number(f"{key}_angle", f"{name}: Winkel", "Bogen: überstrichener Winkel. Gerade: zur Wand, 0 tangential, 90 senkrecht", 90, 0, 90, only=(key, ["Bogen", "Gerade"]))
        f.pick(f"{key}_at", f"{name}: Punkt", f"{end} der geraden {name}", "vertex", most=1, only=(key, "Punkt"))
    f.number("overlap", "Überlappung", "Wie weit die Bahn über ihren Anfang hinausläuft", 0, 0, 50, "mm")
    return f.number("lead", "Automatischer Radius", "Bogen beim Schlichten; kleiner, wo kein Platz ist", 1, 0, 50, "mm")


MATERIALS = ["Weichholz", "Hartholz", "MDF / Multiplex", "Kunststoff (POM, PE)", "Acrylglas", "Aluminium", "Messing", "GFK / CFK"]
TOOLS_OWN = "Werte des Werkzeugs"
KINDS = {"Schaftfräser": "kind-end", "Torusfräser": "kind-bull", "Kugelfräser": "kind-ball", "V-Fräser": "kind-v", "Gravierstichel": "kind-engraver",
         "Planfräser": "kind-face", "Bohrer": "kind-drill", "Zentrierbohrer": "kind-spot",
         "Schwalbenschwanzfräser": "kind-dovetail", "T-Nutfräser": "kind-tslot"}


def sheet(f):
    f.number("stock_side", "Rand ringsum", "Wie weit das Rohteil auf jeder Seite über das Teil hinausgeht", 5, 0, 500, "mm")
    return f.number("stock_top", "Oben abtragen", "Um wie viel das Rohteil dicker ist als das Teil. 0: gleich dick", 0, 0, 200, "mm")


PARTS, SIDE = "Zu fräsende Körper aus einer Platte. Leer: alle sichtbaren", "Richtung im Modell, die zur Spindel zeigt"
SIDES = ["+Z", "-Z", "+X", "-X", "+Y", "-Y"]

part = Form().choice("material", "Material", "Bestimmt Drehzahl und Vorschub", *MATERIALS, TOOLS_OWN)
sheet(part).choice("origin", "Nullpunkt", "Wo an der Maschine X, Y und Z auf null gesetzt werden: am Rohteil vorne links oder in seiner Mitte, auf seiner Oberseite oder auf der Fläche, auf der es liegt. Das ist die Opferplatte, nie der Maschinentisch",
                   "Vorne links, Oberseite", "Vorne links, Unterseite", "Mitte, Oberseite", "Mitte, Unterseite")
part.hooked("tool", "Fräser", "Womit gefräst wird").hooked("setup", "Plan", "Ob ein früherer Plan ersetzt wird").more()
part.number("tabs", "Haltestege", "Je Kontur. Sie halten das Teil im Rohteil, bis man sie durchtrennt. 0: keine", 4, 0, 50, whole=True)
part.choice("side", "Oben ist", SIDE, *SIDES).pick("parts", "Körper", PARTS, "body").string("name", "Name", "Leer: fortlaufend. Auch Vorgabe für den Dateinamen")

setup = Form().string("op", "Kennung", "Vom Plugin gesetzt").choice("material", "Material", "Wählt die Schnittwerte der Fräser", TOOLS_OWN, *MATERIALS)
sheet(setup).choice("zero", "Nullpunkt XY", "Lage des Nullpunkts", "Rohteil links vorne", "Modell links vorne", "Modell Mitte", "Modellursprung")
setup.choice("zero_z", "Nullpunkt Z", "Höhe des Nullpunkts", "Rohteil Oberseite", "Modell Oberseite", "Unterseite").more()
setup.choice("side", "Oben ist", SIDE, *SIDES).pick("parts", "Körper", PARTS, "body").string("name", "Name", "Leer: fortlaufend. Auch Vorgabe für den Dateinamen")
setup.number("safe", "Sicherheitshöhe", "Über dem Rohteil, etwa über hohen Spannmitteln. 0: wie unter \"Meine Maschine\"", 0, 0, 200, "mm")

machine = Form().choice("feed_unit", "Vorschubeinheit", "Muss zu Estlcam passen: Einstellungen, Vorschubeinheit für CNC-Programme. Falsch heißt 60-mal zu schnell oder zu langsam", "mm/min", "mm/s")
machine.choice("change", "Werkzeugwechsel", "M06: Estlcam leitet den Wechsel ein. M00: Das Programm hält nur an", "M06", "M00")
machine.number("rpm_min", "Kleinste Drehzahl", "U/min, die die Spindel sicher durchzieht. Langsamere Werkzeuge laufen dann so, der Vorschub wächst mit. 0: keine Angabe", 0, 0, 100000, whole=True)
machine.number("rpm_max", "Größte Drehzahl", "U/min. Schnellere Werkzeuge laufen dann so, der Vorschub sinkt mit. 0: keine Angabe", 0, 0, 100000, whole=True)
machine.section("Mehr Einstellungen", False).number("safe", "Sicherheitshöhe", "Über dem Rohteil, für Eilgänge", 5, 0.5, 200, "mm")
machine.number("change_z", "Wechselhöhe", "Über dem Rohteil, vor und nach dem Wechsel. Höher als ein Längensensor. 0: Sicherheitshöhe", 0, 0, 500, "mm")
for k, words in OUTPUTS:
    machine.choice(f"out{k}", f"Ausgang {k}", f"{words}. Etwa für Absaugung oder Kühlung; jeder Schritt kann abweichen", "Aus", "Beim Fräsen")

face = direction(operation().section("Durchgänge", False))
face.number("floor_stock", "Aufmaß Boden", "Bleibt über der Oberseite stehen", 0, 0, 20, "mm")
outputs(entering(face))

pocket = operation(over="way", main=lambda f: rest(f.pick("picks", "Taschen", "Böden, Wände oder Kanten im Modell anklicken. Leer: alle Taschen und kleinen Durchbrüche", "face", "edge")))
finishing(clearing(pocket), only=("way", PLAIN))
direction(pocket.section("Durchgänge", False))
pocket.number("wall_stock", "Aufmaß Wand", "Bleibt an den Wänden stehen", 0, 0, 20, "mm")
offset(pocket)
pocket.number("floor_stock", "Aufmaß Boden", "Bleibt am Boden stehen", 0, 0, 20, "mm")
pocket.number("through", "Durchfrästiefe", "Bei Durchbrüchen unter das Teil", 0.2, 0, 10, "mm")
relief(pocket)
entering(pocket, only=("way", PLAIN))
outputs(leads(pocket))


def cutting_out(f):
    f.choice("what", "Was", "Ausschnitte zuerst, die Außenkontur zuletzt", "Alles", "Nur außen", "Nur Ausschnitte", "Ausgewählte Konturen")
    f.pick("picks", "Konturen", "Wände oder untere Kanten im Modell anklicken", "face", "edge", only=("what", "Ausgewählte Konturen"))
    f.number("tabs", "Haltestege", "Je Kontur, gleichmäßig verteilt. Sie halten das Teil im Rohteil. 0: keine", 4, 0, 50, whole=True)
    f.number("tab_height", "Steghöhe", "Über der Unterseite", 2, 0.1, 100, "mm")


contour = operation(over=False, main=cutting_out)
contour.section("Haltestege", False).pick("tab_spots", "Stellen", "Punkte, Kanten oder Wände anklicken, wo Stege stehen sollen. Ersetzt an dieser Kontur die Anzahl", "vertex", "edge", "face")
contour.number("tab_width", "Stegbreite", "Stehenbleibende Breite", 6, 0.5, 100, "mm")
finishing(contour)
direction(contour.section("Durchgänge", False))
rest(contour)
contour.number("wall_stock", "Aufmaß Wand", "Bleibt an der Wand stehen", 0, 0, 20, "mm")
offset(contour)
contour.number("through", "Durchfrästiefe", "Unter das Teil", 0.2, 0, 10, "mm")
relief(contour)
entering(contour)
outputs(leads(contour, contour=True))


def drilling(f):
    f.pick("picks", "Löcher", "Lochwände oder Kanten im Modell anklicken. Leer: alle Löcher mit dem Durchmesser des Bohrers", "face", "edge")
    f.choice("mode", "Art", "Zentrieren bohrt nur an", "Bohren", "Zentrieren")


drill = operation(over=False, down=False, main=drilling).section("Bohrtiefe", False)
drill.number("peck", "Spanbruchtiefe", "Danach fährt der Bohrer zum Entspanen auf", 5, 0.1, 200, "mm", only=("mode", "Bohren"))
drill.section("Bohrtiefe", False).number("spot_depth", "Zentriertiefe", "Unter die Oberseite", 1, 0.1, 20, "mm", only=("mode", "Zentrieren"))
drill.number("through", "Durchbohrtiefe", "Unter das Teil, zuzüglich Bohrerspitze", 0.2, 0, 10, "mm", only=("mode", "Bohren"))
outputs(drill)

chamfer = operation(over=False, down=False, main=lambda f: f.pick("picks", "Kanten", "Fasenflächen oder ihre Kanten im Modell anklicken. Leer: alle Fasen und Senkungen", "face", "edge"))
direction(chamfer.section("Durchgänge", False))
chamfer.number("tip", "Spitzenüberstand", "Wie weit die Spitze unter der Fase läuft", 0.5, 0, 20, "mm")
outputs(chamfer)



def under_the_rim(f):
    f.pick("picks", "Nuten", "Boden oder schräge Wand im Modell anklicken, auch neben dem Grat einer Leiste. Leer: alle, zu denen der Fräser passt", "face", "edge")
    offset(f)


undercut = operation(down=False, main=under_the_rim)
direction(undercut.section("Durchgänge", False))
outputs(undercut)

rough = operation(over="way", main=lambda f: f.choice("area", "Bereich", "Ganzes Rohteil räumt auch rings um das Teil", "Ganzes Rohteil", "Nur über dem Modell"))
clearing(rough, fine=True)
direction(rough.section("Durchgänge", False))
rough.number("bottom", "Unterkante verschieben", "Gegenüber der tiefsten Tasche oder Schräge; negativ: tiefer", 0, -500, 500, "mm")
rough.switch("rest", "Nur, was noch steht", "Lässt Bahnen weg, wo frühere Schritte schon alles abgetragen haben", False, only=("way", PLAIN))
rough.number("wall_stock", "Aufmaß Wand", "Bleibt seitlich stehen", 0.5, 0, 20, "mm")
rough.number("floor_stock", "Aufmaß Boden", "Bleibt nach oben stehen", 0.3, 0, 20, "mm")
outputs(entering(rough, only=("way", PLAIN)))

parallel = operation(down=False, main=lambda f: f.choice("area", "Bereich", "Wo fein gefräst wird", "Geneigte Flächen", "Ganzes Modell"))
rest(parallel.section("Durchgänge", False))
parallel.number("angle", "Bahnwinkel", "Gegen die X-Achse, in Grad", 0, -180, 180)
parallel.number("floor_stock", "Aufmaß", "Bleibt nach oben stehen", 0, 0, 20, "mm")
outputs(parallel)


def data(f):
    f.number("rpm", "Drehzahl", "U/min", 18000, 1, 100000, whole=True)
    f.number("feed", "Vorschub", "mm/min", 1000, 1, 50000).number("plunge", "Eintauchvorschub", "mm/min nach unten, beim Bohrer der Bohrvorschub", 200, 1, 50000)
    f.number("step_down", "Zustellung", "Größte Tiefe je Durchgang", 1, 0.01, 200, "mm")
    return f.number("step_over", "Bahnabstand", "Prozent des Durchmessers", 40, 1, 90)


POINTED, UNDER = ["V-Fräser", "Gravierstichel", "Zentrierbohrer"], ["Schwalbenschwanzfräser", "T-Nutfräser"]
tool = Form().string("old", "Kennung", "Vom Plugin gesetzt").number("number", "Nummer", "T-Nummer im Programm, wie an der Maschine", 1, 1, 999, whole=True)
tool.pictured("kind", "Typ", "Form der Schneide", KINDS)
tool.number("diameter", "Durchmesser", "Größter Schneidendurchmesser", 6, 0.1, 100, "mm")
tool.number("corner", "Eckenradius", "Radius an der Stirn", 0.5, 0, 50, "mm", only=("kind", "Torusfräser"))
tool.number("angle", "Spitzenwinkel", "Ganzer Winkel in Grad", 90, 5, 175, only=("kind", POINTED))
tool.number("tip", "Spitzenbreite", "Durchmesser der flachen Spitze. 0: spitz", 0, 0, 50, "mm", only=("kind", POINTED))
tool.number("side", "Flankenwinkel", "Wie weit eine Seite zur Achse geneigt ist, in Grad", 15, 1, 60, only=("kind", "Schwalbenschwanzfräser"))
tool.number("neck", "Halsdurchmesser", "Dickste Stelle über der Schneide, so weit sie in die Nut kommt. Beim Schwalbenschwanzfräser heißt 0: so dick wie die Schneide oben", 0, 0, 100, "mm", only=("kind", UNDER))
tool.number("flutes", "Schneiden", "Anzahl", 2, 1, 20, whole=True)
# It makes the form of some.
tool.number("flute_length", "Schneidenlänge", "Wie hoch der Fräser schneidet", 20, 0.1, 1000, "mm", only={"any": [{"field": "more", "eq": True}, {"field": "kind", "in": UNDER}]})
tool.switch("more", "Mehr Einstellungen", "Ohne Haken gelten übliche Längen und vorsichtige Schnittwerte", False).hidden = True
tool.string("name", "Name", "Leer: der Typ")
tool.section("Maße").number("shank", "Schaftdurchmesser", "Über der Schneide; wird gegen das Teil geprüft", 6, 0.1, 100, "mm")
tool.number("reach", "Ausspannlänge", "Von der Spitze bis zur Spannzange", 25, 0.1, 1000, "mm")
data(tool.section("Schnittwerte ohne Materialwahl", False))
tool.section("Angaben", False).string("maker", "Hersteller", "Freier Text").string("article", "Artikelnummer", "Freier Text").string("note", "Bemerkung", "Freier Text")

tool_data = Form().hooked("tool", "Fräser", "Aus \"Meine Fräser\"").choice("material", "Material", "Wofür die Werte gelten", *MATERIALS)
data(tool_data)
tool_file = Form().choice("what", "Was", "Die Datei werkzeuge.csv im freigegebenen Ordner. Beim Laden ersetzt sie Werkzeuge mit gleicher Nummer, die anderen bleiben", "Liste speichern", "Liste laden")
catalog = Form().pictured("kind", "Typ", "Form der Schneide", KINDS)
catalog.hooked("size", "Größe", "Schnittwerte sind vorsichtig gerechnete Startwerte, keine Herstellerangaben")

simulate = Form().hooked("setup", "Setup", "Was gezeigt wird")
simulate.choice("show", "Anzeige", "Das fertige Teil, Orange steht noch, Rot ist zu tief gefräst. Oder alle Bahnen mit einer Farbe je Fräser", "Werkstück", "Fräsbahnen nach Werkzeug")
simulate.number("progress", "Fortschritt", "Anteil der Laufzeit in Prozent", 100, 0, 100)
simulate.choice("place", "Lage", "Am Teil verdeckt das Werkstück das Modell", "Neben dem Teil", "Am Teil", only=("show", "Werkstück"))

assign = Form().string("rows", "Auswahl", "Vom Plugin gesetzt").hooked("which", "Schritte", "Welche den anderen Fräser bekommen")
assign.hooked("tool", "Neuer Fräser", "Automatisch nimmt je Schritt den größten, der nichts stehen lässt")

post = Form().hooked("setup", "Setup", "Was gespeichert wird").string("file", "Dateiname", "Ohne Endung. Leer: Name des Setups, bei \"Setup 1\" mit dem Namen des Entwurfs davor")
post.choice("split", "Dateien", "Je Werkzeug eine Datei braucht keinen Werkzeugwechsel im Programm", "Eine Datei", "Je Werkzeug eine Datei").more()
post.switch("replace", "Vorhandene ersetzen", "Auch Dateien, die ein anderer Entwurf oder ein anderes Setup geschrieben hat", False)
post.switch("sheet", "Einrichteblatt", "Schreibt zusätzlich eine HTML-Seite mit Werkzeugen, Zeiten und Nullpunkt", True)


# Actions that show another entry's icon, and those with one of the host's own.
SAME = {"catalog-open": "catalog", "tool-data-open": "tool-data", "assign-open": "assign"}
HOST = {"edit": "edit", "copy": "copy", "delete": "delete", "toggle": "suppress", "recalc": "refresh", "catalog-open": "library", "tool-file": "export"}


def picture(name):
    """The entry's own icon in the package, or None."""
    path = f"icons/{SAME.get(name, name)}.svg"
    return path if (root / "package/solidcraft-cnc" / path).exists() else None


def entry(name, title, form=None, submit="OK", effect="edit", preview=True, hook=False, job=False):
    schema = form.schema(submit) if form else {"type": "object", "properties": {}}
    schema = {**schema, "title": title}
    if picture(name):
        schema["x-solidcraft-icon"] = picture(name)
    if form and not preview:
        schema["x-solidcraft-preview"] = False
    e = {"name": name, "effect": effect, "input_schema": schema}
    if hook:
        e["dialog_hook"] = True
    if job:
        e["job"] = True  # up to ten minutes, with a bar and a way to cancel
    if not form:
        schema["x-solidcraft-dialog"] = False  # nothing to ask: the button runs it at once
    e["slots"] = []
    return e


def button(label, name):
    return {"label": label, "icon": HOST.get(name) or picture(name), "entry": name}


def panel(name, title, zones, buttons, bind, columns, edit, select="single"):
    table = {"bind": bind, "row_id": "id", "columns": [{"key": k, "label": l, "unit": None} for k, l in columns],
             "select": select, "on_select": None, "on_edit": edit}
    nodes = [{"widget": {"group": list(range(1, len(buttons) + 2))}}]
    nodes += [{"widget": {"toolbar": b}} for b in buttons] + [{"widget": {"table": table}}]
    return {"id": name, "title": title, "zones": zones, "layout": {"root": 0, "nodes": nodes}}


browser = panel(
    "browser", "Arbeitsschritte", ["left", "right", "bottom"],
    # Short rows: a side column is 250 points wide at first and does not wrap them.
    [[button("Bearbeiten", "edit"), button("Löschen", "delete")],
     [button("Ein / Aus", "toggle"), button("Neu berechnen", "recalc")],
     [button("Hoch", "up"), button("Runter", "down")],
     [button("Duplizieren", "copy"), button("Reste fräsen", "finish")],
     [button("Fräser tauschen", "assign-open")]],
    "/ops", [("name", "Schritt"), ("info", "Fräser, Zeit, Hinweise")], "edit", "multi")
library = panel(
    "tools", "Meine Fräser", ["bottom", "right", "left"],
    [[button("Habe ich / nicht", "toggle"), button("Neu", "tool"), button("Aus Katalog", "catalog-open"), button("Bearbeiten", "edit"), button("Materialwerte", "tool-data-open"),
      button("Duplizieren", "copy"), button("Löschen", "delete"), button("CSV-Datei", "tool-file"), button("Meine Maschine", "machine")]],
    "/tools", [("have", "Habe ich"), ("number", "Nr."), ("name", "Name"), ("kind", "Typ"), ("diameter", "Ø mm"), ("flutes", "Z"), ("flute_length", "Schneide"), ("rpm", "U/min"), ("feed", "Vorschub"),
               ("plunge", "Eintauchen"), ("step_down", "Zustellung"), ("used", "Verwendet in")], "edit")
browser["default_height"] = 480
# "enter" shows the browser and "refresh" closes both on the way out: they belong to this workspace alone.
browser["initially_visible"] = library["initially_visible"] = False
ui = {
    "ui_version": 1,
    "panels": [browser, library],
    "workspaces": [{
        "id": "cam", "name": "Fertigen", "icon": "ws_design", "applies_to": ["part", "assembly"],
        "ribbon": [
            {"name": "Fräsen", "groups": [
                {"name": "Teil", "entries": ["part", "simulate", "post"]},
                {"name": "Fräser", "entries": ["tools"]}]},
            {"name": "Profi", "groups": [
                {"name": "Rohteil", "entries": ["setup"]},
                {"name": "Fräsen", "entries": ["face", "pocket", "contour", "undercut", "chamfer"]},
                {"name": "Bohren", "entries": ["drill"]},
                {"name": "3D-Form", "entries": ["rough", "parallel"]},
                {"name": "Nacharbeiten", "entries": ["finish", "assign"]},
                {"name": "Einrichten", "entries": ["machine", "catalog", "tool", "tool-file"]}]}],
        "panels": [["left", ["browser"]]], "builtin_panels": ["browser"], "on_enter": "enter", "on_exit": "refresh"}],
}

forms = [("part", "Teil fräsen", part), ("setup", "Rohteil und Nullpunkt", setup), ("face", "Oberfläche fräsen", face), ("pocket", "Tasche fräsen", pocket), ("contour", "Ausschneiden", contour),
         ("undercut", "Grat- und T-Nut", undercut), ("chamfer", "Kante anfasen", chamfer), ("drill", "Löcher bohren", drill), ("rough", "Form grob fräsen", rough), ("parallel", "Form fein fräsen", parallel), ("simulate", "Ansehen", simulate)]
entries = [entry(n, t, f, hook=True) for n, t, f in forms]
entries += [entry("post", "Programm speichern", post, "Speichern", preview=False, hook=True, job=True), entry("machine", "Meine Maschine", machine, "Speichern", preview=False, hook=True, job=True),
            entry("tool", "Eigener Fräser", tool, "Speichern", preview=False, hook=True), entry("assign", "Fräser tauschen", assign, "Tauschen", preview=False, hook=True),
            entry("catalog", "Aus dem Katalog", catalog, "Übernehmen", preview=False, hook=True), entry("tool-data", "Schnittwerte je Material", tool_data, "Speichern", preview=False, hook=True),
            entry("tool-file", "Fräserliste als CSV-Datei", tool_file, preview=False)]
actions = [("catalog-open", "Aus Katalog ..."), ("tool-data-open", "Materialwerte ..."), ("assign-open", "Fräser tauschen ..."),
           ("tools", "Meine Fräser"), ("finish", "Reste fräsen"), ("edit", "Bearbeiten"), ("copy", "Duplizieren"),
           ("delete", "Löschen"), ("up", "Nach oben"), ("down", "Nach unten"), ("toggle", "Ein / Aus"), ("recalc", "Neu berechnen")]
entries += [entry(n, t, job=n in ("recalc", "finish")) for n, t in actions] + [entry("refresh", "Arbeitsschritte auffrischen", effect="read"), entry("enter", "Arbeitsbereich öffnen", effect="read")]
# A panel's button says which panel it is in, and a form with a hook takes only what its schema allows.
for shown in ("machine", "tool"):
    next(e for e in entries if e["name"] == shown)["input_schema"]["additionalProperties"] = True
# The host tells a workspace's hook which workspace it is.
for hook in entries[-2:]:
    hook["input_schema"]["properties"]["workspace"] = {"type": "string", "title": "Arbeitsbereich"}

manifest = {
    "id": "solidcraft-cnc",
    "name": "CNC für SolidCraft",
    "version": version,
    "description": "CNC-Fräsen mit Estlcam: Teil fräsen, ansehen, Programm speichern. Mit einem Knopf oder Schritt für Schritt.",
    "min_host_version": "0.78.0",
    "updates": {"github": "msee-dev/solidcraft-cnc"},
    "capabilities": ["commands@0.2", "design@0.1", "dialog@0.1", "forms@0.1", "storage@0.1", "ui@0.1", "user-storage@0.1"],
    "runtime": {
        "module": "plugin.wasm",
        "data_format": 1,
        "entries": entries,
        "listeners": [{"entry": "refresh", "on": ["design.changed"]}],
        "commands": ["plugin.preview", "document.inspect", "model.mesh", "model.faces", "model.edges", "inspect.holes", "component.list", "timeline.add",
                     "appearance.assign", "view.fit", "storage.get", "storage.set"],
        "limits": {"deadline_ms": 30000, "fuel": 8000000000000, "memory_mib": 128},
        "permissions": {"files": [{"name": "gcode", "write": True}, {"name": "werkzeuge", "read": True, "write": True}], "clock": True},
        "ui": ui,
    },
}
(root / "package/solidcraft-cnc/plugin.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
(root / "plugin/ui.json").write_text(json.dumps(ui, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
