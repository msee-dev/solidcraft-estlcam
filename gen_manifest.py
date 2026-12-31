#!/usr/bin/env python3
"""Writes package/estlcam-cam/plugin.json and plugin/ui.json, the same panel declarations for the
component. Form defaults must match plugin/src/job.rs. designs/icons.py draws the icons."""
import json
import pathlib
import re

root = pathlib.Path(__file__).parent
version = re.search(r'^version = "(.+)"', (root / "plugin/Cargo.toml").read_text(), re.M).group(1)


class Form:
    """The fields of one dialog, in order, under folding headings."""

    def __init__(self):
        self.fields, self.head = {}, None

    def section(self, name, is_open=True):
        self.head = (name, is_open)
        return self

    def add(self, key, title, description, only=None, **schema):
        extra = {}
        if self.head:
            extra["x-solidcraft-section"] = self.head[0]
            if not self.head[1]:
                extra["x-solidcraft-section-open"] = False
            self.head = None
        if only:
            extra["x-solidcraft-visible-when"] = {"field": only[0], "in" if isinstance(only[1], list) else "eq": only[1]}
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


def operation(over=True, down=True):
    f = Form().section("Werkzeug").string("op", "Kennung", "Vom Plugin gesetzt").hooked("tool", "Werkzeug", "Aus der Werkzeugbibliothek")
    f.hooked("setup", "Setup", "Wozu die Operation gehört")
    f.string("name", "Name", "Leer: Name der Operation")
    f.section("Schnittwerte (0 = vom Werkzeug)", False)
    f.number("rpm", "Drehzahl", "U/min. 0: Wert des Werkzeugs", 0, 0, 100000, whole=True)
    f.number("feed", "Vorschub", "mm/min. 0: Wert des Werkzeugs", 0, 0, 50000)
    f.number("plunge", "Eintauchvorschub", "mm/min nach unten. 0: Wert des Werkzeugs", 0, 0, 50000)
    if down:
        f.number("step_down", "Zustellung", "Größte Tiefe je Durchgang. 0: Wert des Werkzeugs, bei Adaptiv das Dreifache", 0, 0, 200, "mm")
    if over:
        f.number("step_over", "Bahnabstand", "Prozent des Durchmessers. 0: Wert des Werkzeugs", 0, 0, 90)
    f.section("Ausgänge", False)
    for k, words in OUTPUTS:
        f.choice(f"out{k}", f"Ausgang {k}", f"{words}. Während dieser Operation", "Wie im Setup", "An", "Aus")
    return f


REST = "Lässt Bahnen weg, wo frühere Operationen des Setups schon alles abgetragen haben"


def rest(f):
    return f.switch("rest", "Nur Restmaterial", REST, False)


def adaptive(f):
    direction(f.section("Durchgänge"))
    f.number("load", "Optimale Last", "Größte Schnittbreite in Prozent des Durchmessers", 15, 2, 45)
    return f


def direction(f):
    return f.choice("direction", "Fräsrichtung", "Für eine rechtsdrehende Spindel", "Gleichlauf", "Gegenlauf")


def finishing(f):
    both, rough, finish = "Schruppen und schlichten", "Nur schruppen", "Nur schlichten"
    f.section("Schruppen und Schlichten").choice("work", "Bearbeitung", "Nur schruppen und Nur schlichten: für zwei Operationen mit verschiedenen Fräsern", "Direkt auf Maß", both, rough, finish)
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


def entering(f):
    f.section("Eintauchen").choice("entry", "Art", "Senkrecht nur mit einem Fräser, der über die Mitte schneidet", "Rampe", "Senkrecht")
    return f.number("ramp", "Rampenwinkel", "In Grad; flacher schont den Fräser", 3, 0.5, 45, only=("entry", "Rampe"))


def helix(f):
    return f.section("Eintauchen", False).number("ramp", "Rampenwinkel", "Der Helix beim Eintauchen, in Grad", 3, 0.5, 45)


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


setup = Form().section("Setup").string("op", "Kennung", "Vom Plugin gesetzt").pick("parts", "Modell", "Zu fräsende Körper aus einer Platte. Leer: alle sichtbaren", "body")
setup.string("name", "Name", "Leer: fortlaufend. Auch Vorgabe für den Dateinamen")
setup.choice("side", "Z-Achse", "Modellrichtung, die zur Spindel zeigt", "+Z", "-Z", "+X", "-X", "+Y", "-Y")
setup.section("Rohteil").number("stock_side", "Aufmaß seitlich", "Rings um das Modell", 5, 0, 500, "mm")
setup.number("stock_top", "Aufmaß oben", "Über dem Modell; entfernt eine Operation \"Planfräsen\"", 0, 0, 200, "mm")
setup.section("Werkstücknullpunkt").choice("zero", "XY", "Lage des Nullpunkts", "Rohteil links vorne", "Modell links vorne", "Modell Mitte", "Modellursprung")
setup.choice("zero_z", "Z", "Höhe des Nullpunkts", "Rohteil Oberseite", "Modell Oberseite", "Unterseite")
setup.section("Höhen").number("safe", "Sicherheitshöhe", "Über dem Rohteil, für Eilgänge", 5, 0.5, 200, "mm")
setup.section("Werkzeugwechsel").choice("change", "Befehl", "M06: Estlcam leitet den Wechsel ein. M00: Das Programm hält nur an", "M06", "M00")
setup.number("change_z", "Wechselhöhe", "Über dem Rohteil, vor und nach dem Wechsel. Höher als ein Längensensor. 0: Sicherheitshöhe", 0, 0, 500, "mm")

face = direction(operation().section("Durchgänge"))
face.number("floor_stock", "Aufmaß Boden", "Bleibt über der Modelloberseite stehen", 0, 0, 20, "mm")
entering(face)

pocket = operation().section("Geometrie").pick("picks", "Taschen", "Böden, Wände oder Kanten. Leer: alle Taschen und kleinen Durchbrüche", "face", "edge")
adaptive2d = operation(over=False).section("Geometrie").pick("picks", "Taschen", "Böden, Wände oder Kanten. Leer: alle Taschen und kleinen Durchbrüche", "face", "edge")
adaptive(adaptive2d)
adaptive2d.number("wall_stock", "Aufmaß Wand", "Bleibt an den Wänden stehen", 0, 0, 20, "mm")
offset(adaptive2d)
adaptive2d.number("floor_stock", "Aufmaß Boden", "Bleibt am Boden stehen", 0, 0, 20, "mm")
adaptive2d.number("through", "Durchfrästiefe", "Bei Durchbrüchen unter das Teil", 0.2, 0, 10, "mm")
relief(adaptive2d)
helix(adaptive2d)
leads(adaptive2d)

rest(pocket)
finishing(pocket)
direction(pocket.section("Durchgänge"))
pocket.number("wall_stock", "Aufmaß Wand", "Bleibt an den Wänden stehen", 0, 0, 20, "mm")
offset(pocket)
pocket.number("floor_stock", "Aufmaß Boden", "Bleibt am Boden stehen", 0, 0, 20, "mm")
pocket.number("through", "Durchfrästiefe", "Bei Durchbrüchen unter das Teil", 0.2, 0, 10, "mm")
relief(pocket)
entering(pocket)
leads(pocket)

contour = operation(over=False).section("Geometrie").pick("picks", "Konturen", "Wände oder untere Kanten. Leer: Außenkontur", "face", "edge")
rest(contour)
finishing(contour)
direction(contour.section("Durchgänge"))
contour.number("wall_stock", "Aufmaß Wand", "Bleibt an der Wand stehen", 0, 0, 20, "mm")
offset(contour)
contour.number("through", "Durchfrästiefe", "Unter das Teil", 0.2, 0, 10, "mm")
relief(contour)
contour.section("Anbindungen (Haltestege)").number("tabs", "Anzahl", "Je Kontur, gleichmäßig verteilt. 0: keine", 4, 0, 50, whole=True)
contour.pick("tab_spots", "Stellen", "Punkte, Kanten oder Wände anklicken, wo Stege stehen sollen. Ersetzt an dieser Kontur die Anzahl", "vertex", "edge", "face")
contour.number("tab_width", "Breite", "Stehenbleibende Breite", 6, 0.5, 100, "mm")
contour.number("tab_height", "Höhe", "Über der Unterseite", 2, 0.1, 100, "mm")
entering(contour)
leads(contour, contour=True)

drill = operation(over=False, down=False).section("Geometrie").pick("picks", "Löcher", "Lochwände oder Kanten. Leer: alle Löcher mit dem Durchmesser des Bohrers", "face", "edge")
drill.section("Zyklus").choice("mode", "Art", "Zentrieren bohrt nur an", "Bohren", "Zentrieren")
drill.number("peck", "Spanbruchtiefe", "Danach fährt der Bohrer zum Entspanen auf", 5, 0.1, 200, "mm", only=("mode", "Bohren"))
drill.number("through", "Durchbohrtiefe", "Unter das Teil, zuzüglich Bohrerspitze", 0.2, 0, 10, "mm", only=("mode", "Bohren"))
drill.number("spot_depth", "Zentriertiefe", "Unter die Oberseite", 1, 0.1, 20, "mm", only=("mode", "Zentrieren"))

chamfer = operation(over=False, down=False).section("Geometrie").pick("picks", "Fasen", "Fasenflächen oder ihre Kanten. Leer: alle Fasen und Senkungen", "face", "edge")
direction(chamfer.section("Durchgänge"))
chamfer.number("tip", "Spitzenüberstand", "Wie weit die Spitze unter der Fase läuft", 0.5, 0, 20, "mm")

rough = operation().section("Geometrie").choice("area", "Bereich", "Rohteil räumt auch rings um das Teil", "Ganzes Rohteil", "Nur über dem Modell")
rough.number("bottom", "Unterkante verschieben", "Gegenüber der tiefsten Tasche oder Schräge; negativ: tiefer", 0, -500, 500, "mm")
rest(rough)
direction(rough.section("Durchgänge"))
rough.number("wall_stock", "Aufmaß Wand", "Bleibt seitlich stehen", 0.5, 0, 20, "mm")
rough.number("floor_stock", "Aufmaß Boden", "Bleibt nach oben stehen", 0.3, 0, 20, "mm")
entering(rough)

adaptive3d = operation(over=False).section("Geometrie").choice("area", "Bereich", "Rohteil räumt auch rings um das Teil", "Ganzes Rohteil", "Nur über dem Modell")
adaptive3d.number("bottom", "Unterkante verschieben", "Gegenüber der tiefsten Tasche oder Schräge; negativ: tiefer", 0, -500, 500, "mm")
adaptive(adaptive3d)
adaptive3d.number("fine_down", "Feine Zustellung", "Stufen an Schrägen, von unten nach oben. 0: Zustellung des Werkzeugs", 0, 0, 200, "mm")
adaptive3d.number("wall_stock", "Aufmaß Wand", "Bleibt seitlich stehen", 0.5, 0, 20, "mm")
adaptive3d.number("floor_stock", "Aufmaß Boden", "Bleibt nach oben stehen", 0.3, 0, 20, "mm")
helix(adaptive3d)

parallel = operation(down=False).section("Geometrie").choice("area", "Bereich", "Wo geschlichtet wird", "Geneigte Flächen", "Ganzes Modell")
rest(parallel)
parallel.section("Durchgänge").number("angle", "Bahnwinkel", "Gegen die X-Achse, in Grad", 0, -180, 180)
parallel.number("floor_stock", "Aufmaß", "Bleibt nach oben stehen", 0, 0, 20, "mm")

MATERIALS = ["Weichholz", "Hartholz", "MDF / Multiplex", "Kunststoff (POM, PE)", "Acrylglas", "Aluminium", "Messing", "GFK / CFK"]
KINDS = {"Schaftfräser": "kind-end", "Torusfräser": "kind-bull", "Kugelfräser": "kind-ball", "V-Fräser": "kind-v", "Gravierstichel": "kind-engraver",
         "Planfräser": "kind-face", "Bohrer": "kind-drill", "Zentrierbohrer": "kind-spot"}
setup.section("Ausgänge der Steuerung", False)
for k, words in OUTPUTS:
    setup.choice(f"out{k}", f"Ausgang {k}", f"{words}. Etwa für Absaugung oder Kühlung; jede Operation kann abweichen", "Aus", "Beim Fräsen")
setup.section("Spindel").number("rpm_min", "Kleinste Drehzahl", "U/min, die die Spindel sicher durchzieht. Langsamere Werkzeuge laufen dann so, der Vorschub wächst mit. 0: keine Angabe", 0, 0, 100000, whole=True)
setup.number("rpm_max", "Größte Drehzahl", "U/min. Schnellere Werkzeuge laufen dann so, der Vorschub sinkt mit. 0: keine Angabe", 0, 0, 100000, whole=True)
setup.section("Programm").choice("feed_unit", "Vorschubeinheit", "Muss zu Estlcam passen: Einstellungen, Vorschubeinheit für CNC-Programme. Falsch heißt 60-mal zu schnell oder zu langsam", "mm/min", "mm/s")
setup.section("Material").choice("material", "Material", "Wählt die Schnittwerte der Werkzeuge", "Werte des Werkzeugs", *MATERIALS)


def data(f):
    f.number("rpm", "Drehzahl", "U/min", 18000, 1, 100000, whole=True)
    f.number("feed", "Vorschub", "mm/min", 1000, 1, 50000).number("plunge", "Eintauchvorschub", "mm/min nach unten, beim Bohrer der Bohrvorschub", 200, 1, 50000)
    f.number("step_down", "Zustellung", "Größte Tiefe je Durchgang", 1, 0.01, 200, "mm")
    return f.number("step_over", "Bahnabstand", "Prozent des Durchmessers", 40, 1, 90)


POINTED = ["V-Fräser", "Gravierstichel", "Zentrierbohrer"]
tool = Form().section("Werkzeug").string("old", "Kennung", "Vom Plugin gesetzt").number("number", "Nummer", "Im Werkzeugwechsel M06 T", 1, 1, 999, whole=True)
tool.string("name", "Name", "Leer: der Typ").pictured("kind", "Typ", "Form der Schneide", KINDS)
tool.section("Geometrie").number("diameter", "Durchmesser", "Größter Schneidendurchmesser", 6, 0.1, 100, "mm")
tool.number("corner", "Eckenradius", "Radius an der Stirn", 0.5, 0, 50, "mm", only=("kind", "Torusfräser"))
tool.number("angle", "Spitzenwinkel", "Ganzer Winkel in Grad", 90, 5, 175, only=("kind", POINTED))
tool.number("tip", "Spitzenbreite", "Durchmesser der flachen Spitze. 0: spitz", 0, 0, 50, "mm", only=("kind", POINTED))
tool.number("flutes", "Schneiden", "Anzahl", 2, 1, 20, whole=True)
tool.number("flute_length", "Schneidenlänge", "Bis zum Schaft", 20, 0.1, 1000, "mm")
tool.number("shank", "Schaftdurchmesser", "Über der Schneide; wird gegen das Teil geprüft", 6, 0.1, 100, "mm")
tool.number("reach", "Ausspannlänge", "Von der Spitze bis zur Spannzange", 25, 0.1, 1000, "mm")
data(tool.section("Schnittwerte ohne Materialwahl"))
tool.section("Angaben", False).string("maker", "Hersteller", "Freier Text").string("article", "Artikelnummer", "Freier Text").string("note", "Bemerkung", "Freier Text")

tool_data = Form().section("Werkzeug").hooked("tool", "Werkzeug", "Aus der Bibliothek").choice("material", "Material", "Wofür die Werte gelten", *MATERIALS)
data(tool_data.section("Schnittwerte"))
catalog = Form().section("Normkatalog").pictured("kind", "Typ", "Form der Schneide", KINDS)
catalog.hooked("size", "Größe", "Schnittwerte sind vorsichtig gerechnete Startwerte, keine Herstellerangaben")

simulate = Form().section("Simulation").hooked("setup", "Setup", "Was simuliert wird")
simulate.number("progress", "Fortschritt", "Anteil der Laufzeit in Prozent", 100, 0, 100)
simulate.choice("show", "Anzeige", "Werkstück bei 100 %: Orange steht noch auf dem Teil, Rot ist zu tief gefräst. Oder alle Bahnen mit einer Farbe je Werkzeug", "Werkstück", "Fräsbahnen nach Werkzeug")
simulate.choice("place", "Lage", "Am Teil verdeckt das Werkstück das Modell", "Neben dem Teil", "Am Teil", only=("show", "Werkstück"))

assign = Form().section("Werkzeug zuordnen").string("rows", "Auswahl", "Vom Plugin gesetzt").hooked("which", "Operationen", "Welche Fräsbahnen das Werkzeug bekommen")
assign.hooked("tool", "Neues Werkzeug", "Automatisch nimmt je Operation das größte, das nichts stehen lässt")

post = Form().section("Ausgabe").hooked("setup", "Setup", "Was ausgegeben wird").string("file", "Dateiname", "Ohne Endung. Leer: Name des Setups, bei \"Setup 1\" mit dem Namen des Entwurfs davor")
post.choice("split", "Dateien", "Je Werkzeug eine Datei braucht keinen Werkzeugwechsel im Programm", "Eine Datei", "Je Werkzeug eine Datei")
post.switch("replace", "Vorhandene ersetzen", "Auch Dateien, die ein anderer Entwurf oder ein anderes Setup geschrieben hat", False)
post.switch("sheet", "Einrichteblatt", "Schreibt zusätzlich eine HTML-Seite mit Werkzeugen, Zeiten und Nullpunkt", True)


# Actions that show another entry's icon, and those with one of the host's own.
SAME = {"catalog-open": "catalog", "tool-data-open": "tool-data", "assign-open": "assign"}
HOST = {"edit": "edit", "copy": "copy", "delete": "delete", "toggle": "suppress", "recalc": "refresh", "catalog-open": "library", "tool-import": "import", "tool-export": "export"}


def picture(name):
    """The entry's own icon in the package, or None."""
    path = f"icons/{SAME.get(name, name)}.svg"
    return path if (root / "package/estlcam-cam" / path).exists() else None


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
    "browser", "CAM-Browser", ["left", "right", "bottom"],
    # Short rows: a side column is 250 points wide at first and does not wrap them.
    [[button("Bearbeiten", "edit"), button("Duplizieren", "copy")],
     [button("Löschen", "delete"), button("Unterdrücken", "toggle")],
     [button("Hoch", "up"), button("Runter", "down")],
     [button("Werkzeug", "assign-open"), button("Neu berechnen", "recalc")]],
    "/ops", [("name", "Operation"), ("info", "Werkzeug, Zeit, Status")], "edit", "multi")
library = panel(
    "tools", "Werkzeugbibliothek", ["bottom", "right", "left"],
    [[button("Neu", "tool-new"), button("Aus Katalog", "catalog-open"), button("Bearbeiten", "edit"), button("Materialwerte", "tool-data-open"),
      button("Duplizieren", "copy"), button("Löschen", "delete"), button("Import CSV", "tool-import"), button("Export CSV", "tool-export")]],
    "/tools", [("number", "Nr."), ("name", "Name"), ("kind", "Typ"), ("diameter", "Ø mm"), ("flutes", "Z"), ("flute_length", "Schneide"), ("rpm", "U/min"), ("feed", "Vorschub"),
               ("plunge", "Eintauchen"), ("step_down", "Zustellung"), ("used", "Verwendet in")], "edit")
browser["default_height"] = 480
# "enter" shows the browser and "refresh" closes both on the way out: they belong to this workspace alone.
browser["initially_visible"] = library["initially_visible"] = False
ui = {
    "ui_version": 1,
    "panels": [browser, library],
    "workspaces": [{
        "id": "cam", "name": "Fertigen", "icon": "ws_design", "applies_to": ["part", "assembly"],
        "ribbon": [{"name": "Fräsen", "groups": [
            {"name": "Setup", "entries": ["setup"]},
            {"name": "2D", "entries": ["face", "adaptive2d", "pocket", "contour", "chamfer"]},
            {"name": "Bohren", "entries": ["drill"]},
            {"name": "3D", "entries": ["adaptive3d", "rough", "parallel"]},
            {"name": "Aktionen", "entries": ["simulate", "post"]},
            {"name": "Verwalten", "entries": ["assign", "tools", "catalog", "tool-new"]}]}],
        "panels": [["left", ["browser"]]], "builtin_panels": ["browser"], "on_enter": "enter", "on_exit": "refresh"}],
}

forms = [("setup", "Setup", setup, True), ("face", "Planfräsen", face, True), ("pocket", "2D-Tasche", pocket, True), ("adaptive2d", "2D-Adaptiv", adaptive2d, True), ("contour", "2D-Kontur", contour, True),
         ("chamfer", "2D-Fase", chamfer, True), ("drill", "Bohren", drill, True), ("rough", "3D-Schruppen", rough, True), ("adaptive3d", "3D-Adaptiv", adaptive3d, True), ("parallel", "3D-Parallel", parallel, True),
         ("simulate", "Simulation", simulate, True)]
entries = [entry(n, t, f, hook=h) for n, t, f, h in forms]
entries += [entry("post", "Postprozessor (Estlcam)", post, "G-Code schreiben", preview=False, hook=True, job=True), entry("tool", "Werkzeug", tool, "Speichern", preview=False, hook=True),
            entry("assign", "Werkzeug zuordnen", assign, "Zuordnen", preview=False, hook=True),
            entry("catalog", "Werkzeuge aus dem Katalog", catalog, "Übernehmen", preview=False, hook=True),
            entry("tool-data", "Schnittwerte je Material", tool_data, "Speichern", preview=False, hook=True)]
actions = [("tool-new", "Neues Werkzeug"), ("catalog-open", "Aus Katalog ..."), ("tool-data-open", "Materialwerte ..."), ("assign-open", "Werkzeug zuordnen ..."),
           ("tools", "Werkzeugbibliothek"), ("tool-import", "Werkzeuge importieren"), ("tool-export", "Werkzeuge exportieren"), ("edit", "Bearbeiten"), ("copy", "Duplizieren"),
           ("delete", "Löschen"), ("up", "Nach oben"), ("down", "Nach unten"), ("toggle", "Unterdrücken"), ("recalc", "Neu berechnen")]
entries += [entry(n, t, job=n == "recalc") for n, t in actions] + [entry("refresh", "CAM-Browser auffrischen", effect="read"), entry("enter", "Arbeitsbereich öffnen", effect="read")]
# The host tells a workspace's hook which workspace it is.
for hook in entries[-2:]:
    hook["input_schema"]["properties"]["workspace"] = {"type": "string", "title": "Arbeitsbereich"}

manifest = {
    "id": "estlcam-cam",
    "name": "Estlcam CAM",
    "version": version,
    "description": "CAM für Estlcam: Setups, 2D- und 3D-Operationen, Werkzeugbibliothek, Simulation und G-Code.",
    "min_host_version": "0.78.0",
    "updates": {"github": "msee-dev/solidcraft-estlcam"},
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
(root / "package/estlcam-cam/plugin.json").write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
(root / "plugin/ui.json").write_text(json.dumps(ui, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
