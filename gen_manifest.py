#!/usr/bin/env python3
"""Writes package/estlcam-gcode/plugin.json. Defaults must match plugin/src/lib.rs."""
import json
import pathlib
import re

root = pathlib.Path(__file__).parent
version = re.search(r'^version = "(.+)"', (root / "plugin/Cargo.toml").read_text(), re.M).group(1)
fields, section = {}, None


def heading(name, is_open=True):
    global section
    section = (name, is_open)


def field(key, title, description, **schema):
    global section
    extra = {}
    if section:
        extra["x-solidcraft-section"] = section[0]
        if not section[1]:
            extra["x-solidcraft-section-open"] = False
        section = None
    only = schema.pop("only", None)
    if only:
        extra["x-solidcraft-visible-when"] = {"field": only[0], "eq": only[1]}
    fields[key] = {**schema, "title": title, "description": description, **extra}


def number(key, title, description, default, low, high, unit=None, kind="number", **more):
    unit = {"unit": unit} if unit else {}
    field(key, title, description, type=kind, default=default, minimum=low, maximum=high, **unit, **more)


def choice(key, title, description, *options, **more):
    field(key, title, description, type="string", enum=list(options), default=options[0], **more)


def switch(key, title, description, default, **more):
    field(key, title, description, type="boolean", default=default, **more)


heading("Werkstück")
fields["parts"] = {
    "type": "array", "title": "Körper",
    "description": "Zu fräsende Körper aus einer Platte. Leer: alle sichtbaren Körper",
    "x-solidcraft-selection": {"version": 1, "accept": ["body"]}, "x-solidcraft-section": "Werkstück",
}
section = None
choice("side", "Oberseite", "Modellrichtung, die beim Fräsen zur Spindel zeigt", "+Z", "-Z", "+X", "-X", "+Y", "-Y")
choice("zero", "Nullpunkt XY", "Werkstücknullpunkt, bezogen auf die Kontur der Teile", "Links vorne", "Mitte", "Modellursprung")
choice("zero_z", "Nullpunkt Z", "Höhe des Werkstücknullpunkts", "Oberseite Material", "Unterseite Material")
heading("Fräser")
number("tool", "Werkzeugnummer", "Nummer im Werkzeugwechsel M06 T", 1, 1, 999, kind="integer")
number("diameter", "Durchmesser", "Durchmesser des Schaftfräsers", 6, 0.2, 60, "mm")
number("rpm", "Drehzahl", "Spindeldrehzahl in U/min", 18000, 1, 60000, kind="integer")
number("feed", "Vorschub", "Vorschub in mm/min", 1500, 1, 20000)
number("plunge", "Eintauchvorschub", "Vorschub nach unten in mm/min", 300, 1, 10000)
number("step_down", "Zustellung", "Größte Tiefe je Durchgang", 2, 0.05, 50, "mm")
number("step_over", "Bahnabstand", "Beim Räumen von Taschen, in Prozent des Durchmessers", 40, 5, 45)
choice("direction", "Fräsrichtung", "Für eine rechtsdrehende Spindel", "Gleichlauf", "Gegenlauf")
heading("Haltestege")
number("tabs", "Anzahl", "Stege je Außenkontur und je großem Ausschnitt. 0: keine", 4, 0, 50, kind="integer")
number("tab_width", "Breite", "Stehenbleibende Breite", 6, 0.5, 50, "mm")
number("tab_height", "Höhe", "Höhe über der Unterseite", 2, 0.1, 50, "mm")
heading("Bohrungen", False)
choice("holes", "Runde Löcher", "Bohren wechselt für jeden Durchmesser das Werkzeug", "Fräsen", "Bohren")
bohren = {"only": ("holes", "Bohren")}
number("drill_max", "Bohren bis Durchmesser", "Größere Löcher werden gefräst", 10, 0.2, 30, "mm", **bohren)
number("drill_tool", "Erste Bohrernummer", "Weitere Durchmesser zählen hoch", 10, 1, 999, kind="integer", **bohren)
number("drill_rpm", "Bohrdrehzahl", "In U/min", 3000, 1, 60000, kind="integer", **bohren)
number("drill_feed", "Bohrvorschub", "In mm/min", 150, 1, 5000, **bohren)
number("drill_peck", "Spanbruchtiefe", "Tiefe, nach der der Bohrer zum Entspanen auffährt", 5, 0.2, 100, "mm", **bohren)
heading("Ausgabe")
number("safe", "Sicherheitshöhe", "Über der Materialoberseite", 5, 0.5, 100, "mm")
number("through", "Durchfrästiefe", "Wie weit Durchbrüche und Außenkontur unter das Material gehen", 0.2, 0, 5, "mm")
field("file", "Dateiname", "Ohne Endung. Leer: Name des ersten Körpers", type="string", default="")
choice("show", "Vorschau zeigt", "Fräsbahnen am Teil, das simulierte Werkstück daneben, oder beides", "Beides", "Fräsbahnen", "Werkstück")
switch("keep", "Vorschau in der Zeichnung behalten", "Legt die Vorschaukörper beim Ausführen in der Zeichnung ab", False)
switch("ignore", "Trotzdem erzeugen", "Erzeugt G-Code auch dann, wenn etwas nicht gefräst werden kann. Die Kollisionsprüfung bleibt aktiv", False)

manifest = {
    "id": "estlcam-gcode",
    "name": "Estlcam G-Code",
    "version": version,
    "description": "Erzeugt aus 2,5D-Körpern fertigen G-Code für die Estlcam-Steuerung, mit Fräsvorschau.",
    "min_host_version": "0.78.0",
    "updates": {"github": "msee-dev/solidcraft-estlcam"},
    "capabilities": ["commands@0.2"],
    "runtime": {
        "module": "plugin.wasm",
        "entries": [{
            "name": "gcode",
            "effect": "edit",
            "slots": [{"kind": "menu", "name": "File", "label": "Estlcam G-Code"}],
            "input_schema": {
                "type": "object",
                "x-solidcraft-field-order": "declared",
                "x-solidcraft-sections": "collapsible",
                "x-solidcraft-submit-label": "G-Code speichern",
                "properties": fields,
            },
        }],
        "commands": ["plugin.preview", "document.inspect", "model.mesh", "model.faces", "model.edges",
                     "inspect.holes", "timeline.add", "view.fit"],
        "limits": {"deadline_ms": 30000, "fuel": 100000000000, "memory_mib": 128},
        "permissions": {"files": [{"name": "gcode", "write": True}]},
    },
}
out = root / "package/estlcam-gcode/plugin.json"
out.write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
