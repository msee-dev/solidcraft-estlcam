# Estlcam CAM für SolidCraft

Macht aus einem SolidCraft-Modell mit drei Knöpfen ein fertiges Programm für Estlcam.

**[Handbuch mit Bildern](docs/handbuch.md)** ([PDF](docs/handbuch.pdf))

![Teil fräsen](docs/bilder/gui-start.png)

## Installieren

1. `estlcam-cam-<Version>.zip` aus dem [neuesten Release](https://github.com/msee-dev/solidcraft-estlcam/releases/latest) laden. Selbst bauen geht mit `./build.sh`.
2. In SolidCraft (ab 0.78) unter **Plugins** das Zip installieren.
3. Bei der Freigabe zwei Ordner wählen: `gcode` (Programme und Einrichteblatt) und `werkzeuge` (`werkzeuge.csv`).
4. Dem höheren Rechenaufwand zustimmen. Große 3D-Teile brauchen ihn, ohne Zustimmung startet das Plugin nicht.
5. SolidCraft neu starten und den Arbeitsbereich **Fertigen** öffnen.

## Ablauf

1. **Teil fräsen**: Material, Rohteil und Nullpunkt wählen. Das Plugin sucht passende Fräser aus **Meine Fräser** und legt alle Schritte an: Oberfläche,
   Formen, Taschen, Grat- und T-Nuten, Löcher, Fasen, Ausschneiden mit Haltestegen. Die Vorschau zeigt sofort das fertige Teil.
2. **Ansehen**: das Werkstück bei 0 bis 100 % der Laufzeit. Orange steht noch, rot wäre zu tief.
3. **Programm speichern**: `.nc` und ein Einrichteblatt (HTML), auf Wunsch je Fräser eine Datei.

Einmal vorab: unter **Meine Fräser** abhaken, was vorhanden ist, und **Meine Maschine** ausfüllen (Vorschubeinheit, Werkzeugwechsel, Spindel, Ausgänge).

Im Reiter **Profi** lässt sich jeder Schritt einzeln anlegen und ändern: Oberfläche fräsen, Tasche fräsen, Ausschneiden, Grat- und T-Nut, Kante anfasen, Löcher bohren, Form grob
fräsen und Form fein fräsen. **Mehr Einstellungen** öffnet den Rest: adaptives Räumen, Schruppen und Schlichten, Versatz, An- und Abfahrt, freigefräste Innenecken,
Eintauchen. **Reste fräsen** ergänzt, was noch steht.

## Was geprüft wird

Vor jeder Ausgabe: kein Schnitt ins Teil, kein Schaft am Teil, Zustellung und Tiefe passen zu Schneide und Ausspannung, kein Eilgang durch Material. Sonst wird
nichts geschrieben. Hinweise gibt es für Bereiche, die nicht fertig werden, mit dem Fräser, der hilft. Spannmittel, Maschinentisch und Spannzange kennt das Plugin
nicht. **Die Schnittwerte sind gerechnete Startwerte, keine Herstellerangaben.**

## G-Code

Nur G00 bis G03, M03, M05, M06 (oder M00) und M08 bis M11; ein Befehl je Zeile, absolute Koordinaten in mm, Bögen mit I/J bis 180°, beim Eintauchen auch
als Helix. Die Vorschubeinheit (mm/min oder mm/s) steht unter **Meine Maschine** und **muss zu der in Estlcam passen**. Ein Programm mit mehr als
20 000 Bewegungen wird auf mehrere Dateien verteilt, weil SolidCraft höchstens 1 MiB je Datei schreibt.

**Ausgänge** 1 (M08/M09) und 2 (M10/M11) schalten beim Fräsen etwa Absaugung oder Kühlung. Vorgabe unter **Meine Maschine**, Abweichung je Schritt;
vor jedem Werkzeugwechsel und am Ende sind sie aus.

## Grenzen

Stehen im [Handbuch](docs/handbuch.md#8-grenzen).

## Entwickeln

`designs/icons.py` zeichnet die Symbole nach den Regeln in SolidCrafts `crates/look/icons/STYLE_GUIDE.md`.

`.github/workflows/build.yml` testet und baut das Zip bei jedem Push und hängt es 90 Tage an den Lauf. Ein Tag `v<Version>` macht daraus ein Release, das
SolidCraft als Update anbietet. Die Version steht in `plugin/Cargo.toml` und muss zum Tag passen.

`./build.sh` braucht Rust mit `wasm32-unknown-unknown`, `wasm-tools` und Python 3. Danach mit SolidCrafts CLI:

```sh
python3 designs/make.py <solidcraft-cli>     # Testteile und aufgezeichnete Antworten
solidcraft-cli plugin check package/estlcam-cam
python3 check_parts.py <solidcraft-cli>      # braucht numpy
```

`check_parts.py` installiert das Zip, fräst Testteile in SolidCraft und vergleicht das Ergebnis des G-Codes mit einem unabhängigen
Simulator. Formulare und Panels stehen in `gen_manifest.py`, der Planer hinter **Teil fräsen** in `plugin/src/auto.rs`, die Rechnung in
`plugin/src/cam.rs` und `plugin/src/adaptive.rs`, der Dialekt in `plugin/src/post.rs`.

Wer die Einträge ohne Dialog aufruft (CLI, Skripte), gibt `"more": true` mit, sobald er etwas aus **Mehr Einstellungen** setzt. Sonst lässt SolidCraft diese Werte weg,
ebenso `picks` beim Ausschneiden ohne `"what": "Ausgewählte Konturen"`.
