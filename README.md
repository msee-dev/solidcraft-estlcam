# Estlcam CAM für SolidCraft

Ein CAM-Arbeitsbereich in SolidCraft, der fertigen G-Code für Estlcam schreibt. Der Ablauf ist wie in Fusion 360:
Setup → Operationen → Simulation → Postprozessor.

## Installieren

1. `./build.sh` baut `dist/estlcam-cam-0.1.0.zip`.
2. In SolidCraft (ab 0.78) unter **Plugins** das Zip installieren.
3. Bei der Freigabe zwei Ordner wählen: `gcode` (Programme und Einrichteblatt) und `werkzeuge` (`werkzeuge.csv`).
4. Den Arbeitsbereich **Fertigen** öffnen.

## Ablauf

1. **Setup**: Körper, Z-Achse, Material, Rohteilaufmaß, Nullpunkt, Sicherheitshöhe. Die Vorschau zeigt Rohteil und Nullpunkt.
2. **Operationen** anlegen. Jede hat Werkzeug, Schnittwerte, Geometrie, Durchgänge und Verknüpfung und zeigt ihre Bahnen als
   Vorschau: Eilgang gelb, Eintauchen rot, Schnitt blau.
3. **CAM-Browser**: bearbeiten, duplizieren, löschen, verschieben, unterdrücken, Werkzeug zuordnen, neu berechnen.
4. **Simulation**: Werkstück und Werkzeug bei 0 bis 100 % der Laufzeit, oder alle Bahnen mit einer Farbe je Werkzeug.
5. **Postprozessor**: `.nc` und ein Einrichteblatt (HTML), auf Wunsch je Werkzeug eine Datei.

| Operation | Werkzeuge | Ohne Auswahl |
| --- | --- | --- |
| Planfräsen | Planfräser, Schaftfräser, Torusfräser | Aufmaß oben |
| 2D-Tasche | Schaftfräser, Torusfräser | alle Taschen und kleinen Durchbrüche |
| 2D-Kontur | Schaftfräser, Torusfräser | Außenkontur, mit Haltestegen |
| 2D-Fase | V-Fräser, Gravierstichel, Zentrierbohrer | alle Fasen und Senkungen |
| Bohren, Zentrieren | Bohrer; Zentrierbohrer, V-Fräser | Löcher mit dem Durchmesser des Bohrers |
| 3D-Schruppen | Schaftfräser, Torusfräser | ganzes Rohteil |
| 3D-Parallel | Kugelfräser, Torusfräser | geneigte Flächen |

## Werkzeugbibliothek

- Acht Typen: Schaft-, Torus-, Kugel-, V- und Planfräser, Gravierstichel, Bohrer, Zentrierbohrer.
- Je Werkzeug: Geometrie samt Schneidenlänge, Schaft und Ausspannlänge, Hersteller, Artikelnummer und Schnittwerte für acht
  Materialien. Das Setup wählt das Material; ein Wert in der Operation geht vor.
- **Aus Katalog** übernimmt gängige Größen. Import und Export laufen über `werkzeuge.csv` (Semikolon, Dezimalkomma, UTF-8);
  der Import ersetzt Werkzeuge mit gleicher Nummer. Platz ist für etwa 120 Werkzeuge.
- **Die Schnittwerte sind gerechnete Startwerte, keine Herstellerangaben.** Vor dem Fräsen an Maschine und Fräser anpassen.

## Fräser zuordnen

- In der Operation das Werkzeug wählen oder **Automatisch**: das größte, das nichts stehen lässt und nirgends anstößt.
- **Werkzeug zuordnen** ändert mehrere Bahnen auf einmal: die Zeilen im CAM-Browser, alle, eine einzelne, oder überall, wo ein
  bestimmtes Werkzeug verwendet wird. Passt es bei einer nicht, bleibt alles, wie es war.
- Die Bibliothek zeigt unter „Verwendet in“, welche Operationen ein Werkzeug benutzen.
- Der Entwurf behält eine Kopie des Werkzeugs. Änderungen in der Bibliothek übernimmt **Neu berechnen**.

## Was geprüft wird

Vor jeder Ausgabe: kein Schnitt ins Teil, kein Schaft am Teil, Zustellung und Tiefe passen zu Schneide und Ausspannung, kein
Eilgang durch Material. Sonst wird nichts geschrieben. Spannmittel, Maschinenbett und Spannzange kennt das Plugin nicht.

## G-Code

Nur G00 bis G03, M03, M05 und M06; ein Befehl je Zeile, absolute Koordinaten in mm, Bögen mit I/J bis 180°. Ein Programm mit mehr als
20 000 Bewegungen wird auf mehrere Dateien verteilt, weil SolidCraft höchstens 1 MiB je Datei schreibt.

## Grenzen

- Nicht in Estlcam selbst und nicht an einer Maschine erprobt. Das erste Programm in der Luft fahren.
- Es fehlen: adaptives Räumen, Restmaterialbearbeitung, 3D-Kontur (Z-Ebenen), Gewindefräsen, Gravieren von Linien und Schrift,
  4./5. Achse.
- Alle Körper eines Setups müssen gleich dick sein und auf einer Höhe liegen.
- Die Automatik wählt nur nach Geometrie, nicht nach Laufzeit.

## Entwickeln

`./build.sh` braucht Rust mit `wasm32-unknown-unknown`, `wasm-tools` und Python 3. Danach mit SolidCrafts CLI:

```sh
python3 designs/make.py <solidcraft-cli>     # Testteile und aufgezeichnete Antworten
solidcraft-cli plugin check package/estlcam-cam
python3 check_parts.py <solidcraft-cli>      # braucht numpy
```

`check_parts.py` installiert das Zip, fräst Testteile in SolidCraft und vergleicht das Ergebnis des G-Codes mit einem unabhängigen
Simulator. Formulare und Panels stehen in `gen_manifest.py`, die Rechnung in `plugin/src/cam.rs`, der Dialekt in `plugin/src/post.rs`.
