# Estlcam G-Code für SolidCraft

SolidCraft-Plugin, das aus 2,5D-Körpern **fertigen G-Code für die Estlcam-Steuerung** erzeugt und das
Ergebnis vorher als **Fräsvorschau** in der Ansicht zeigt. Estlcam muss die Bahnen nicht mehr berechnen,
nur noch das Programm abfahren.

> **Vor dem ersten Einsatz:** Der G-Code ist in Software geprüft (siehe [Prüfungen](#prüfungen)), aber
> weder in Estlcam geladen noch auf einer Maschine gefahren. Bitte zuerst die Vorschau in Estlcam ansehen
> und einen Luftschnitt mit hochgesetztem Z-Nullpunkt fahren.

## Installieren

1. `estlcam-gcode-<version>.zip` aus `dist/` nehmen (bauen: siehe unten).
2. In SolidCraft **Preferences > Plugins** das Paket installieren.
3. Beim Bestätigen den Ordner wählen, in den das Plugin die `.nc`-Dateien schreiben darf. Auf andere
   Ordner und auf das Netz hat es keinen Zugriff.

Benötigt SolidCraft 0.78.0 oder neuer.

## Benutzen

1. **File > Estlcam G-Code** öffnen, Körper anklicken (oder leer lassen: alle sichtbaren).
2. Fräser, Zustellung, Nullpunkt und Stege einstellen. Mit eingeschaltetem **Preview** rechnet SolidCraft
   die Vorschau bei jeder Änderung neu.
3. **G-Code speichern** schreibt `<Dateiname>.nc` in den freigegebenen Ordner. Eine gleichnamige Datei wird
   überschrieben. Die Zeichnung bleibt unverändert.
4. In Estlcam müssen CNC-Programme auf **mm** und **mm/min** eingestellt sein.

### Fräsvorschau

| Farbe | Bedeutung |
|---|---|
| Gelb | Eilgang |
| Violett | Bohren |
| Blau | Taschen |
| Orange | Durchbrüche und Ausschnitte |
| Grün | Außenkontur |

Neben dem Teil liegt das **simulierte Werkstück**: die Platte, wie sie nach dem Programm aussieht, mit
Stegen und Resten in den Ecken. Es ist in höchstens 200 × 200 Zellen gerechnet, Wände sehen deshalb stufig
aus. Bei sehr langen Programmen zeigt die Vorschau nur den tiefsten Durchgang.

## Was gefräst wird

- Außenkonturen, Ausschnitte, Taschen mit Inseln, Absätze, zum Rand offene Taschen und Löcher
- Reihenfolge: Bohrungen, Taschen von oben nach unten, Durchbrüche, Außenkonturen
- Eintauchen über eine 3°-Rampe; nur wo dafür kein Platz ist, senkrecht
- Runde Löcher wahlweise gebohrt, je Durchmesser mit eigenem Werkzeugwechsel

Fasen, Rundungen, Senkungen, 3D-Flächen und Hinterschnitte werden nicht gefräst. Das Plugin bricht dann mit
einer Meldung ab, ebenso wenn der Fräser nicht überall hineinpasst. **Trotzdem erzeugen** übergeht das.

Vor dem Schreiben prüft das Plugin alle Bewegungen gegen die Querschnitte der Körper. Würde eine ins Teil
schneiden, entsteht kein G-Code; das lässt sich nicht abschalten. Spannmittel und Fräserlänge kennt es nicht.

Verschachtelte, verschobene Komponenten bitte einzeln öffnen und dort fräsen.

## G-Code

`G00`, `G01`, `G02`, `G03`, `M03`, `M05`, `M06`; ein G- oder M-Wort je Zeile, absolute Koordinaten, Bögen mit
`I`/`J` und höchstens 180°, keine Zyklen.

```
(Platte.nc)
G00 Z5
M06 T1 (Fraeser D6)
M03 S18000
G00 Z5
(Tasche 50.0 x 40.0, Tiefe 8.00)
G00 X33.68 Y30.995
```

## Bauen

Braucht Rust mit dem Ziel `wasm32-unknown-unknown`, `wasm-tools` und Python 3.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-tools
./build.sh          # Tests, WebAssembly, dist/estlcam-gcode-<version>.zip
```

| Datei | Inhalt |
|---|---|
| `plugin/src/model.rs` | Körper lesen, Konturen und Taschen finden |
| `plugin/src/cam.rs` | Fräsbahnen, Stege, Bohren, Kollisionsprüfung |
| `plugin/src/post.rs` | G-Code für Estlcam |
| `plugin/src/sim.rs` | Fräsvorschau |
| `plugin/src/lib.rs` | Dialogwerte, Ablauf, Anbindung an SolidCraft |
| `gen_manifest.py` | Dialogfelder und `plugin.json` |

## Prüfungen

PRUEFUNGEN
