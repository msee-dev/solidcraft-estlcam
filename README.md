# Estlcam CAM für SolidCraft

Ein CAM-Arbeitsbereich in SolidCraft, der fertigen G-Code für Estlcam schreibt. Der Ablauf ist wie in Fusion 360:
Setup → Operationen → Simulation → Postprozessor.

**[Handbuch mit Bildern](docs/handbuch.md)** ([PDF](docs/handbuch.pdf))

## Installieren

1. `./build.sh` baut `dist/estlcam-cam-0.1.0.zip`.
2. In SolidCraft (ab 0.78) unter **Plugins** das Zip installieren.
3. Bei der Freigabe zwei Ordner wählen: `gcode` (Programme und Einrichteblatt) und `werkzeuge` (`werkzeuge.csv`).
4. Dem höheren Rechenaufwand zustimmen. Große 3D-Teile brauchen ihn, ohne Zustimmung startet das Plugin nicht.
5. Den Arbeitsbereich **Fertigen** öffnen.

## Ablauf

1. **Setup**: Körper, Z-Achse, Material, Rohteilaufmaß, Nullpunkt, Sicherheitshöhe, Grenzen der Spindel. Die Vorschau zeigt Rohteil und Nullpunkt.
   Werte der Maschine übernimmt ein neues Setup vom zuletzt gespeicherten.
2. **Operationen** anlegen. Jede hat Werkzeug, Schnittwerte, Geometrie, Durchgänge und Verknüpfung und zeigt ihre Bahnen als
   Vorschau: Eilgang gelb, Eintauchen rot, Schnitt blau.
3. **CAM-Browser**: bearbeiten, duplizieren, löschen, verschieben, unterdrücken, Werkzeug zuordnen, neu berechnen.
4. **Simulation**: Werkstück und Werkzeug bei 0 bis 100 % der Laufzeit, oder alle Bahnen mit einer Farbe je Werkzeug.
   Am Ende ist orange, was noch auf dem Teil steht, und rot, was zu tief gefräst ist.
5. **Postprozessor**: `.nc` und ein Einrichteblatt (HTML), auf Wunsch je Werkzeug eine Datei.

| Operation | Werkzeuge | Ohne Auswahl |
| --- | --- | --- |
| Planfräsen | Planfräser, Schaftfräser, Torusfräser | Aufmaß oben |
| 2D-Adaptiv | Schaftfräser, Torusfräser | alle Taschen und kleinen Durchbrüche |
| 2D-Tasche | Schaftfräser, Torusfräser | alle Taschen und kleinen Durchbrüche |
| 2D-Kontur | Schaftfräser, Torusfräser | Außenkontur, mit Haltestegen |
| 2D-Fase | V-Fräser, Gravierstichel, Zentrierbohrer | alle Fasen und Senkungen |
| Bohren, Zentrieren | Bohrer; Zentrierbohrer, V-Fräser | Löcher mit dem Durchmesser des Bohrers |
| 3D-Adaptiv | Schaftfräser, Torusfräser | ganzes Rohteil |
| 3D-Schruppen | Schaftfräser, Torusfräser | ganzes Rohteil |
| 3D-Parallel | Kugelfräser, Torusfräser | geneigte Flächen |

## Adaptives Räumen

2D-Adaptiv und 3D-Adaptiv schälen das Material in schmalen, tiefen Schnitten.

- **Optimale Last**: Schnittbreite in Prozent des Durchmessers, voreingestellt 15 %.
- **Zustellung** 0 nimmt das Dreifache des Werkzeugwerts, höchstens die Schneidenlänge.
- Hinein geht es über schon freies Material, sonst über eine Helix. Wo die Last in engen Ecken doch steigt, sinkt der Vorschub.
- 2D-Adaptiv fährt am Ende jeder Tiefe die Wand auf Maß. 3D-Adaptiv lässt das Aufmaß stehen und fräst Schrägen in Stufen
  (**Feine Zustellung**) von unten nach oben.

## Bahnen im Detail

- **Schruppen und Schlichten** (2D-Tasche, 2D-Kontur): direkt auf Maß, beides in einer Operation, oder getrennt mit zwei Fräsern. Schlichtaufmaß,
  Zahl der Schlichtgänge, Schlichtzustellung und Schlichtvorschub sind einstellbar.
- **Manueller Versatz**: positiv vom Teil weg, negativ ins Teil hinein, etwa für Passungen.
- **Anbindungen**: gleichmäßig verteilt oder an angeklickten Stellen.
- **An- und Abfahrt**: Bogen, Gerade, gewählter Punkt oder keine, getrennt für beide; dazu Startpunkt und Überlappung.
- **Innenecken freifräsen** (2D-Tasche, 2D-Adaptiv, 2D-Kontur): alle in einem Winkelbereich oder angeklickte, damit scharfkantige
  Gegenstücke passen.
- **Eintauchen**: Rampe oder Helix mit wählbarem Winkel, oder senkrecht.

## Restmaterial

**Nur Restmaterial** gibt es bei 2D-Tasche, 2D-Kontur, 3D-Schruppen und 3D-Parallel. Das Plugin simuliert, was die früheren
Operationen des Setups stehen lassen, und behält nur Bahnen, die davon noch etwas abtragen. Die Adaptiv-Operationen rechnen immer
so. Ändert sich eine frühere Operation, die Reihenfolge oder ein Werkzeug, werden die späteren neu berechnet.

## Werkzeugbibliothek

- Acht Typen: Schaft-, Torus-, Kugel-, V- und Planfräser, Gravierstichel, Bohrer, Zentrierbohrer.
- Je Werkzeug: Geometrie samt Schneidenlänge, Schaft und Ausspannlänge, Hersteller, Artikelnummer und Schnittwerte für acht
  Materialien. Das Setup wählt das Material; ein Wert in der Operation geht vor.
- **Aus Katalog** übernimmt gängige Größen. Import und Export laufen über `werkzeuge.csv` (Semikolon, Dezimalkomma, UTF-8);
  der Import ersetzt Werkzeuge mit gleicher Nummer. Platz ist für etwa 100 Werkzeuge.
- **Die Schnittwerte sind gerechnete Startwerte, keine Herstellerangaben.** Vor dem Fräsen an Maschine und Fräser anpassen.

## Fräser zuordnen

- In der Operation das Werkzeug wählen oder **Automatisch**: das größte, das nichts stehen lässt und nirgends anstößt.
- **Werkzeug zuordnen** ändert mehrere Bahnen auf einmal: die Zeilen im CAM-Browser, alle, eine einzelne, oder überall, wo ein
  bestimmtes Werkzeug verwendet wird. Passt es bei einer nicht, bleibt alles, wie es war.
- Die Bibliothek zeigt unter „Verwendet in“, welche Operationen ein Werkzeug benutzen.
- Der Entwurf behält eine Kopie des Werkzeugs. Änderungen in der Bibliothek übernimmt **Neu berechnen**.

## Was geprüft wird

Vor jeder Ausgabe: kein Schnitt ins Teil, kein Schaft am Teil, Zustellung und Tiefe passen zu Schneide und Ausspannung, kein
Eilgang durch Material. Sonst wird nichts geschrieben. Eine Meldung gibt es für Bereiche, die keine Operation fertig fräst, für 3D-Parallel und
2D-Fase in vollem Material und für Drehzahlen, die die Spindel nicht kann. Dateien eines anderen Entwurfs oder Setups überschreibt das Plugin nur mit
**Vorhandene ersetzen**; es kennt etwa die letzten 100 Programme. Spannmittel, Maschinenbett und Spannzange kennt das Plugin nicht.

## G-Code

Nur G00 bis G03, M03, M05, M06 (oder M00) und M08 bis M11; ein Befehl je Zeile, absolute Koordinaten in mm, Bögen mit I/J bis 180°, beim Eintauchen auch
als Helix. Die Vorschubeinheit (mm/min oder mm/s) steht im Setup und **muss zu der in Estlcam passen**. Ein Programm mit mehr als
20 000 Bewegungen wird auf mehrere Dateien verteilt, weil SolidCraft höchstens 1 MiB je Datei schreibt.

**Ausgänge** 1 (M08/M09) und 2 (M10/M11) schalten beim Fräsen etwa Absaugung oder Kühlung. Vorgabe im Setup, Abweichung je Operation;
vor jedem Werkzeugwechsel und am Ende sind sie aus.

## Werkzeugwechsel

Ablauf im Programm: auf Wechselhöhe, `M05`, `M06 T3 (Name D8)`, `M03` mit neuer Drehzahl, auf Wechselhöhe über das Werkstück, erst dort
tiefer. Befehl (**M06** oder **M00**) und **Wechselhöhe** stehen im Setup. Mit Längensensor die Wechselhöhe höher einstellen als den Sensor.
Das Plugin warnt, wenn die Fläche für Z0 beim Wechsel schon weggefräst ist, und schreibt nichts, wenn eine Nummer für zwei verschiedene
Fräser steht.

## Grenzen

- Adaptiv hält die Last nicht überall ein: Beim Anschnitt und in engen Ecken ist sie kurz höher.
- Ein adaptiver Fräsweg darf höchstens 900 m lang sein. SolidCraft beendet eine Berechnung nach 30 Sekunden (**Neu berechnen** und **Postprozessor**
  nach zehn Minuten) und nach dem Rechenaufwand, der bei der Installation freigegeben wurde.
- Restmaterial wird auf einem Raster ab 0,25 mm erkannt, bei großen Rohteilen gröber. Dünnere Reste als 0,05 mm zählen nicht.
- Es fehlen: 3D-Kontur (Z-Ebenen), Gewindefräsen, Gravieren von Linien und Schrift,
  4./5. Achse.
- Alle Körper eines Setups müssen gleich dick sein und auf einer Höhe liegen. Körper in Komponenten fräst das Plugin dort, wo sie liegen.
- Fasen, Rundungen und Hinterschnitte an der Unterseite brauchen ein zweites Setup; die Außenkontur geht an ihnen vorbei bis nach unten.
- 300 runde Löcher in einer Platte gehen. Mit vielen Löchern und großen freien Flächen zugleich lehnt das Plugin ein Teil ab, dessen Netz zu grob würde.
- Die Automatik wählt nur nach Geometrie, nicht nach Laufzeit.

## Entwickeln

`designs/icons.py` zeichnet die Symbole nach den Regeln in SolidCrafts `crates/look/icons/STYLE_GUIDE.md`.

`./build.sh` braucht Rust mit `wasm32-unknown-unknown`, `wasm-tools` und Python 3. Danach mit SolidCrafts CLI:

```sh
python3 designs/make.py <solidcraft-cli>     # Testteile und aufgezeichnete Antworten
solidcraft-cli plugin check package/estlcam-cam
python3 check_parts.py <solidcraft-cli>      # braucht numpy
```

`check_parts.py` installiert das Zip, fräst Testteile in SolidCraft und vergleicht das Ergebnis des G-Codes mit einem unabhängigen
Simulator. Formulare und Panels stehen in `gen_manifest.py`, die Rechnung in `plugin/src/cam.rs` und
`plugin/src/adaptive.rs`, der Dialekt in `plugin/src/post.rs`.
