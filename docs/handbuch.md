---
title: "Estlcam CAM für SolidCraft"
subtitle: "Handbuch zu Version 0.1.0"
lang: de
---

![Arbeitsbereich Fertigen mit CAM-Browser](bilder/gui-start.png)

Das Plugin macht aus einem SolidCraft-Modell fertigen G-Code für Estlcam. Der Ablauf entspricht dem CAM in Fusion 360:

**Setup → Operationen → Simulation → Postprozessor**

> **Vor dem ersten Einsatz:** Das Plugin ist noch nicht in Estlcam selbst und nicht an einer Maschine erprobt. Die Schnittwerte sind
> gerechnete Startwerte, keine Herstellerangaben. Prüfe jedes Programm in der Estlcam-Vorschau und fahre es zuerst in der Luft.

## 1 Installieren

1. SolidCraft ab Version 0.78 öffnen und unter **Plugins** die Datei `estlcam-cam-0.1.0.zip` installieren.
2. Bei der Freigabe zwei Ordner wählen:

   | Ordner | Wofür |
   | --- | --- |
   | `gcode` | Programme (`.nc`) und Einrichteblatt (`.html`) |
   | `werkzeuge` | Austauschdatei `werkzeuge.csv` für Import und Export |

3. Oben links den Arbeitsbereich **Fertigen** wählen.

Nach dem Einspielen einer neuen Version SolidCraft neu starten. Vorher lässt sich der Arbeitsbereich nicht öffnen.

![Menüband im Arbeitsbereich Fertigen](bilder/gui-band.png)

| Gruppe | Befehle |
| --- | --- |
| Setup | Setup |
| 2D | Planfräsen, 2D-Adaptiv, 2D-Tasche, 2D-Kontur, 2D-Fase |
| Bohren | Bohren |
| 3D | 3D-Adaptiv, 3D-Schruppen, 3D-Parallel |
| Aktionen | Simulation, Postprozessor |
| Verwalten | Werkzeug zuordnen, Werkzeugbibliothek, Werkzeuge aus dem Katalog, Neues Werkzeug |

## 2 Schnellstart: eine Platte fräsen

Das Beispiel ist eine Platte von 120 × 80 × 18 mm mit Tasche, Insel, Stufe, Löchern und großem Ausschnitt. Die Datei liegt im Repo
unter `package/estlcam-cam/tests/plate.sc`.

| Schritt | Befehl | Einstellung |
| --- | --- | --- |
| 1 | Setup | Aufmaß oben 1,5 mm |
| 2 | Planfräsen | Schaftfräser 6 mm |
| 3 | 2D-Adaptiv | Schaftfräser 8 mm, nichts auswählen |
| 4 | 2D-Tasche | Schaftfräser 6 mm, **Nur Restmaterial** ein |
| 5 | 2D-Kontur | Wand des großen Ausschnitts anklicken |
| 6 | 2D-Kontur | nichts auswählen: Außenkontur mit vier Haltestegen |
| 7 | Simulation | Fortschritt 100 % |
| 8 | Postprozessor | Dateiname `platte` |

![Alle Bahnen des Beispiels, eine Farbe je Werkzeug: blau 6 mm, orange 8 mm](bilder/bahnen.png)

Jeder neue Dialog zeigt sein Ergebnis sofort als Vorschau. Erst **OK** übernimmt es. Beim Bearbeiten einer bestehenden Operation
ist die Vorschau zunächst aus: Haken bei **Vorschau** setzen, dann **Anwenden**.

## 3 Setup

Das Setup legt fest, was gefräst wird, wie es auf der Maschine liegt und wo der Nullpunkt ist.

![Dialog Setup](bilder/gui-setup.png)

![Vorschau: durchsichtiges Rohteil und Nullpunkt (X rot, Y grün, Z blau)](bilder/setup.png)

| Feld | Bedeutung |
| --- | --- |
| Modell | Zu fräsende Körper aus einer Platte. Leer: alle sichtbaren |
| Z-Achse | Modellrichtung, die zur Spindel zeigt |
| Aufmaß seitlich | Material rings um das Teil, voreingestellt 5 mm |
| Aufmaß oben | Material über dem Teil. Dafür braucht es eine Operation **Planfräsen** |
| XY, Z | Lage des Nullpunkts, voreingestellt Rohteil links vorne, Oberseite |
| Sicherheitshöhe | Höhe der Eilgänge über dem Rohteil |
| Werkzeugwechsel | Befehl und Höhe für den Wechsel, siehe Kapitel 9 |
| Ausgänge der Steuerung | Schalten beim Fräsen zum Beispiel Absaugung oder Kühlung, siehe Kapitel 9 |
| Vorschubeinheit | **mm/min** oder **mm/s**. Muss dieselbe sein wie in Estlcam, siehe unten |
| Material | Wählt die Schnittwerte der Werkzeuge |

> **Vor dem ersten Programm die Vorschubeinheit abgleichen.** Estlcam liest Vorschübe in der Einheit, die dort in den Einstellungen als
> „Vorschubeinheit“ für CNC-Programme gewählt ist. Steht Estlcam auf mm/s und das Setup auf mm/min, wäre der Vorschub 60-mal zu hoch. Die Einheit
> des Programms steht in seinem Kopf und auf dem Einrichteblatt.

Alle Körper eines Setups müssen gleich dick sein und auf einer Höhe liegen. Für eine zweite Seite legst du ein zweites Setup mit anderer
Z-Achse an.

## 4 Operationen

### 4.1 Was alle gemeinsam haben

![Dialog einer Operation](bilder/gui-operation.png)

- **Werkzeug**: ein Fräser aus der Bibliothek oder **Automatisch**. Die Automatik nimmt den größten, der nichts stehen lässt und nirgends
  anstößt.
- **Schnittwerte**: 0 bedeutet „Wert des Werkzeugs für das Material im Setup“. Eine eigene Zahl geht vor.
- **Geometrie**: Flächen oder Kanten im Modell anklicken. Ohne Auswahl nimmt die Operation alles, was zu ihr passt.
- **Fräsrichtung**: Gleichlauf oder Gegenlauf, für eine rechtsdrehende Spindel.
- **Ausgänge**: weichen auf Wunsch vom Setup ab, siehe Kapitel 9.
- **Aufmaß**: bleibt für eine spätere Operation stehen.
- **Eintauchen**: **Rampe** taucht schräg ein, in Taschen als Helix. Der **Rampenwinkel** bestimmt, wie steil. **Senkrecht** geht gerade hinunter und
  ist nur für Fräser, die über die Mitte schneiden. Die Adaptiv-Operationen nehmen immer eine Helix. Ist ein Loch kaum breiter als der
  Fräser, fehlt der Platz für eine Rampe, und er taucht dort senkrecht ein.

Farben der Vorschau: **blau** schneidet, **rot** taucht ein, **gelb** ist Eilgang.

| Operation | Fräser | Ohne Auswahl |
| --- | --- | --- |
| Planfräsen | Planfräser, Schaftfräser, Torusfräser | das Aufmaß oben |
| 2D-Adaptiv, 2D-Tasche | Schaftfräser, Torusfräser | alle Taschen und kleinen Durchbrüche |
| 2D-Kontur | Schaftfräser, Torusfräser | die Außenkontur |
| 2D-Fase | V-Fräser, Gravierstichel, Zentrierbohrer | alle Fasen und Senkungen |
| Bohren | Bohrer; zum Zentrieren Zentrierbohrer, V-Fräser | Löcher mit dem Durchmesser des Bohrers |
| 3D-Adaptiv, 3D-Schruppen | Schaftfräser, Torusfräser | das ganze Rohteil |
| 3D-Parallel | Kugelfräser, Torusfräser | geneigte Flächen |

### 4.2 Planfräsen

Nimmt das **Aufmaß oben** ab und schafft eine ebene Bezugsfläche. Steht im Setup kein Aufmaß oben, gibt es nichts zu tun, und der Dialog sagt
das.

![Planfräsen](bilder/planen.png)

### 4.3 2D-Tasche

Räumt Taschen, Stufen und kleine Durchbrüche in versetzten Bahnen. Inseln bleiben stehen. Seiten, die zum Rand offen sind, überfährt der
Fräser.

![2D-Tasche](bilder/tasche.png)


Schruppen und Schlichten, Versatz, An- und Abfahrt sowie das Freifräsen von Ecken beschreiben 4.10 bis 4.13.

### 4.4 2D-Adaptiv

Schält das Material in schmalen, dafür tiefen Schnitten. Der Fräser läuft nie lange im Vollen; das schont ihn und die Maschine.

![2D-Adaptiv: Einfahrt über eine Helix, danach schmale Bahnen](bilder/adaptiv2d.png)

| Feld | Bedeutung |
| --- | --- |
| Optimale Last | Schnittbreite in Prozent des Durchmessers, voreingestellt 15 % |
| Zustellung | 0: das Dreifache des Werkzeugwerts, höchstens die Schneidenlänge |

- Beim Anschnitt und in engen Ecken ist die Last kurz höher. Dort sinkt der Vorschub.
- Am Ende jeder Tiefe fährt der Fräser die Wand auf Maß.
- Zittert oder klingt es angestrengt, zuerst die Zustellung verkleinern, dann die Last.

### 4.5 2D-Kontur

Fährt an Wänden entlang: außen herum, in Ausschnitten oder um eine Insel. Dazu die Wand anklicken.

![2D-Kontur mit Haltestegen](bilder/kontur.png)

**Anbindungen (Haltestege)** halten das Teil in der Platte:

| Feld | Bedeutung |
| --- | --- |
| Anzahl | So viele je Kontur, gleichmäßig verteilt. 0: keine |
| Stellen | Punkte, Kanten oder Wände anklicken, wo ein Steg stehen soll. An dieser Kontur gilt dann nicht mehr die Anzahl |
| Breite, Höhe | Maße des Stegs; die Höhe zählt ab der Unterseite des Teils. An Ecken gilt die Breite an der schmalsten Stelle |

Hinter jedem Steg geht der Fräser auf einer Rampe wieder hinunter. Ohne Stege liegt das Teil nach dem
letzten Durchgang lose, ebenso das Innere eines Ausschnitts. Dann muss beides anders gehalten werden.

### 4.6 2D-Fase

Fräst modellierte Fasen und Senkungen. Der Winkel des Fräsers muss zur Fase passen: für 45° ein V-Fräser mit 90°.

![2D-Fase](bilder/fase.png)

### 4.7 Bohren und Zentrieren

Nimmt alle Löcher mit dem Durchmesser des Bohrers. **Spanbruchtiefe** ist die Tiefe, nach der der Bohrer zum Entspanen auffährt. Die Art
**Zentrieren** bohrt nur an.

![Bohren, Modell durchsichtig dargestellt](bilder/bohren.png)

### 4.8 3D-Schruppen und 3D-Adaptiv

Beide räumen rings um und über dem Modell bis zur tiefsten Tasche oder Schräge und lassen ein Aufmaß stehen. Den Rest darunter nimmt die
2D-Kontur.

| 3D-Schruppen | 3D-Adaptiv |
| --- | --- |
| ![3D-Schruppen](bilder/schruppen.png) | ![3D-Adaptiv](bilder/adaptiv3d.png) |
| Gleichmäßige Ebenen, wenige Bahnen, an Ecken oft voller Eingriff | Tiefe Schnitte mit begrenzter Last, danach Stufen an Schrägen von unten nach oben |

**Feine Zustellung** bestimmt bei 3D-Adaptiv die Höhe der Stufen. Kleinere Stufen lassen weniger für das Schlichten übrig.

### 4.9 3D-Parallel

Schlichtet geneigte und gewölbte Flächen mit dem Kugel- oder Torusfräser in parallelen Bahnen. Ein kleiner **Bahnabstand** macht die Fläche
glatter und dauert länger; 10 bis 15 % sind ein guter Anfang.

![3D-Parallel](bilder/parallel.png)

| Nach 3D-Adaptiv | Nach 3D-Parallel |
| --- | --- |
| ![Simulation nach dem Schruppen](bilder/sim3d-1.png) | ![Simulation nach dem Schlichten](bilder/sim3d-2.png) |

Die feinen Stufen im rechten Bild stammen vom Raster der Simulation.

An steilen Wänden folgen die Bahnen dichter aufeinander, damit der Fräser nicht ins Teil schneidet. Bis an den Rand des Teils zu schlichten
heißt, dass der Fräser dort etwas übersteht; ohne vorheriges Schruppen schneidet er dabei ins Rohteil daneben.

### 4.10 Schruppen und Schlichten

2D-Tasche und 2D-Kontur haben das Feld **Bearbeitung**:

| Bearbeitung | Wirkung |
| --- | --- |
| Direkt auf Maß | Jede Tiefe gleich bis an die Wand |
| Schruppen und schlichten | Erst mit Schlichtaufmaß räumen, dann die Wand fertig fräsen, beides mit demselben Fräser |
| Nur schruppen | Lässt das Schlichtaufmaß stehen |
| Nur schlichten | Fräst nur die Wand, zum Beispiel mit einem eigenen Schlichtfräser nach **Nur schruppen** |

| Feld | Bedeutung |
| --- | --- |
| Schlichtaufmaß | Was ein Schlichtgang an der Wand abnimmt, voreingestellt 0,3 mm, höchstens der Fräserradius |
| Schlichtgänge | Zahl der Bahnen zur Wand hin. Geschruppt wird entsprechend weiter weg |
| Schlichtzustellung | Tiefe je Schlichtgang. 0: die volle Tiefe in einem Zug |
| Schlichtvorschub | Eigener Vorschub zum Schlichten. 0: wie beim Schruppen |

Wo der Schruppgang nicht hinkam, etwa in einem engen Kanal, schlichtet der Fräser in Stufen der normalen Zustellung,
dort nie schneller als mit dem normalen Vorschub.

### 4.11 Manueller Versatz

**Manueller Versatz** verschiebt die Bahn: positiv vom Teil weg, negativ ins Teil hinein. Damit wird eine Passung lockerer oder fester, ohne das
Modell zu ändern. Beispiel: −0,1 mm an einem runden Ausschnitt macht ihn im Durchmesser 0,2 mm größer. Ins Teil hinein sind höchstens 80 % des
Fräserradius erlaubt; die Kollisionsprüfung rechnet den Versatz ein.

### 4.12 An- und Abfahrt

![2D-Kontur mit gewähltem Startpunkt, Anfahrt im Bogen, Abfahrt in einer Geraden und zwei Stegen an angeklickten Stellen](bilder/anfahrt.png)

2D-Tasche, 2D-Adaptiv und 2D-Kontur haben den Abschnitt **An- und Abfahrt**. Anfahrt und Abfahrt werden getrennt gewählt:

| Art | Weg zur Wand |
| --- | --- |
| Automatisch | Beim Schlichten ein Bogen, beim Schruppen einer Kontur direkt auf der Bahn |
| Bogen | Viertelkreis oder ein anderer **Winkel**, mit eigenem Radius |
| Gerade | Eine Gerade: 0° tangential, 90° senkrecht zur Wand |
| Punkt | Gerade von oder zu einem angeklickten Punkt, zum Beispiel aus einem vorgebohrten Loch |
| Keine | Direkt auf der Bahn |

- **Startpunkt** (nur 2D-Kontur): Punkt, Kante oder Wand anklicken, wo die Bahn beginnt. Leer: Mitte der längsten Seite.
- **Überlappung**: So weit läuft die Bahn über ihren Anfang hinaus. Das glättet die Stelle, an der sie beginnt.
- Liegt der Startpunkt an einem Haltesteg, beginnt die Bahn daneben.
- Eine Anfahrt bis 0,3 mm Länge ist zu kurz für eine Rampe. Sie entfällt, und der Fräser taucht entlang der Wand ein.
- Reicht der Platz nicht oder steht dort noch Material, wird der Bogen kleiner. Ein Schlichtgang taucht nur dort ein, wo schon geschruppt ist.

### 4.13 Innenecken freifräsen

Ein runder Fräser lässt in jeder Innenecke eine Rundung stehen. Ein scharfkantiges Gegenstück, etwa ein Zapfen oder eine Zinke, passt dann nicht
hinein. Beim Freifräsen fährt der Fräser an der Ecke schräg weiter, bis er ihre Spitze erreicht, und wieder zurück.

![Taschen mit freigefrästen Innenecken. Die spitze Ecke mit 30° liegt außerhalb des Winkelbereichs](bilder/ecken.png)

2D-Tasche, 2D-Adaptiv und 2D-Kontur haben den Abschnitt **Innenecken freifräsen**:

| Feld | Bedeutung |
| --- | --- |
| Freifräsen | **Keine**, **Alle Innenecken** im Winkelbereich oder **Gewählte Ecken** |
| Kleinster, größter Winkel | Welche Ecken gemeint sind, voreingestellt 45° bis 135° |
| Ecken | Senkrechte Kante oder Eckpunkt anklicken. Der Winkelbereich gilt hier nicht |

- Der Fräser schneidet dabei absichtlich etwas in beide Wände. Je kleiner er ist, desto weniger: an einer 90°-Ecke 0,9 mm mit 6 mm Durchmesser,
  0,4 mm mit 3 mm. Bei spitzen Ecken ist es mehr.
- Trifft er dabei durch eine dünne Wand oder in die Wand einer Tasche darüber, warnt das Plugin und nennt die Stelle. Die **Automatik** nimmt dann
  einen kleineren Fräser. Ein Rest ab 0,1 mm Wandstärke gilt als stehen geblieben, dünne Wände also trotzdem in der **Simulation** ansehen.
- Verrundete Ecken werden nur freigefräst, wenn ihr Radius kleiner ist als der des Fräsers.
- Tiefe Ecken fräst er in Stufen der normalen Zustellung, auch wenn die Wand in einem Zug geschlichtet wird.
- Ein Haltesteg in der Ecke bleibt stehen. Mit **Nur schruppen** bleiben die Ecken für das Schlichten.

## 5 Restmaterial

Ein großer Fräser räumt schnell, kommt aber nicht überall hin. **Nur Restmaterial** lässt einen kleineren nur noch dort fahren, wo etwas
stehen geblieben ist.

1. Mit dem großen Fräser räumen, zum Beispiel **2D-Adaptiv** mit 8 mm.
2. **2D-Tasche** mit dem kleinen Fräser anlegen und **Nur Restmaterial** einschalten.

![Der 6-mm-Fräser fährt nur noch die zwei Löcher, in die der 8-mm-Fräser nicht passte](bilder/rest.png)

Den Schalter gibt es bei 2D-Tasche, 2D-Kontur, 3D-Schruppen und 3D-Parallel. Die Adaptiv-Operationen rechnen immer so. Änderst du eine frühere
Operation, ihre Reihenfolge oder ihr Werkzeug, werden die späteren neu berechnet.

Reste unter 0,05 mm zählen nicht. Das Raster ist 0,25 mm fein, bei großen Rohteilen gröber.

## 6 CAM-Browser

![CAM-Browser](bilder/gui-browser.png)

| Knopf | Wirkung |
| --- | --- |
| Bearbeiten | Öffnet den Dialog mit den gespeicherten Werten |
| Duplizieren | Kopiert eine Operation oder ein ganzes Setup |
| Löschen | Entfernt die gewählten Zeilen |
| Werkzeug | Gibt den gewählten Operationen einen anderen Fräser, siehe 7.2 |
| Hoch, Runter | Ändert die Reihenfolge und damit die Reihenfolge im Programm |
| Unterdrücken | Nimmt Operationen aus Simulation und Programm, ohne sie zu löschen |
| Neu berechnen | Übernimmt Änderungen am Modell und an der Werkzeugbibliothek |

Ein Klick wählt eine Zeile, ein zweiter Klick darauf hebt die Wahl auf. So lassen sich mehrere Zeilen sammeln.

Die rechte Spalte zeigt Werkzeug und Zeit. Davor steht, was Aufmerksamkeit braucht:

| Anzeige | Bedeutung |
| --- | --- |
| `T1 · 2:29` | Alles in Ordnung: Werkzeug T1, 2 Minuten 29 Sekunden |
| `(!) T3 · 2:24 · …` | Warnung, der Text folgt dahinter |
| `Fehler: …` | Die Operation ließ sich nicht berechnen. G-Code gibt es erst, wenn sie behoben oder unterdrückt ist |
| `aus · T1` | Unterdrückt |

Lange Texte sind im schmalen Panel abgeschnitten. Zieh es am Rand breiter, um sie ganz zu lesen.

Nach einer Änderung am Modell **Neu berechnen** drücken.

**Rückgängig** und **Wiederholen** wirken auch auf Setups und Operationen, und die Liste zieht mit. Danach können am Ende leere Zeilen stehen;
sie bedeuten nichts und verschwinden mit der nächsten Änderung.

Beim Wechsel in einen anderen Arbeitsbereich schließen sich CAM-Browser und Werkzeugbibliothek. In **Fertigen** ist der CAM-Browser wieder da.

## 7 Werkzeuge

### 7.1 Bibliothek

![Werkzeugbibliothek](bilder/gui-werkzeuge.png)

Es gibt acht Typen: Schaftfräser, Torusfräser, Kugelfräser, V-Fräser, Gravierstichel, Planfräser, Bohrer und Zentrierbohrer. Zu Beginn sind elf
gängige Werkzeuge angelegt.

- **Neu** und **Bearbeiten** öffnen das Werkzeugformular.
- **Aus Katalog** übernimmt gängige Größen, einzeln oder alle eines Typs.
- **Materialwerte** speichert eigene Schnittwerte für acht Materialien.
- **Verwendet in** zeigt, welche Operationen ein Werkzeug benutzen.

![Werkzeugformular](bilder/gui-werkzeug.png)

Diese vier Maße entscheiden, ob ein Fräser passt. Miss sie nach:

| Maß | Prüfung |
| --- | --- |
| Durchmesser | Passt er in die Kontur? |
| Schneidenlänge | Ist sie länger als Zustellung und Schnitttiefe? |
| Schaftdurchmesser | Streift der Schaft das Teil? |
| Ausspannlänge | Reicht das Werkzeug tief genug? |

### 7.2 Fräser zuordnen

![Dialog Werkzeug zuordnen](bilder/gui-zuordnen.png)

Damit bekommen mehrere Operationen auf einmal einen anderen Fräser: die gewählten Zeilen, alle, eine einzelne, oder überall dort, wo ein
bestimmtes Werkzeug verwendet wird. Passt der neue bei einer nicht, bleibt alles, wie es war, und die Meldung nennt den Grund.

Der Entwurf behält eine Kopie jedes verwendeten Werkzeugs. Änderungen in der Bibliothek kommen erst mit **Neu berechnen** an.

### 7.3 Import und Export

**Export CSV** schreibt `werkzeuge.csv` in den Ordner `werkzeuge` (Semikolon, Dezimalkomma, UTF-8), zum Beispiel für Excel. **Import CSV** liest
sie zurück und ersetzt Werkzeuge mit gleicher Nummer. Platz ist für etwa 120 Werkzeuge.

## 8 Simulation

![Dialog Simulation](bilder/gui-simulation.png)

**Fortschritt** zeigt das Werkstück zu jedem Zeitpunkt der Bearbeitung.

| 55 % | 100 % |
| --- | --- |
| ![Werkstück bei 55 Prozent](bilder/sim55.png) | ![Werkstück bei 100 Prozent](bilder/sim100.png) |

Rechts sieht man, was lose wird: das runde Innenstück und die Ecken der Platte. Beides braucht eine eigene Spannung oder Haltestege.

Unter **Anzeige** zeigt „Fräsbahnen nach Werkzeug“ alle Bahnen mit einer Farbe je Werkzeug. Unter **Lage** steht das Werkstück neben dem Teil oder an
seiner Stelle.

## 9 Programm ausgeben

![Dialog Postprozessor](bilder/gui-post.png)

1. **Postprozessor** öffnen, Setup und Dateinamen wählen.
2. **Dateien**: ein Programm mit Werkzeugwechseln, oder je Werkzeug eine Datei, wenn du ohne Wechsel im Programm arbeitest.
3. **G-Code schreiben**. Die Dateien liegen im Ordner `gcode`.

Dazu entsteht ein Einrichteblatt zum Ausdrucken:

![Einrichteblatt](bilder/einrichteblatt.png)

So beginnt das Programm des Beispiels:

```text
(platte.nc)
(Rohteil 130.00 x 90.00 x 19.50 mm)
(Nullpunkt XY Rohteil links vorne, Z Rohteil Oberseite)
(Einheit mm, absolute Koordinaten)
(Einheiten: mm und mm/min, so muss es auch in Estlcam eingestellt sein)
G00 Z5
M05
M06 T1 (Schaftfraeser 6 mm D6)
M03 S21200
G00 Z5
(Planfraesen)
G00 X43.795 Y43.795 Z5
G00 Z1
G01 Z0 F510
G01 X72.417 Z-1.5 F2040
G01 X86.205 F2040
```

### Was Estlcam liest

Das Programm hält sich an die Vorgaben, die Estlcam für fremde CNC-Programme nennt:

- Nur `G00` bis `G03`, `M03`, `M05`, `M06` oder `M00` und für die Ausgänge `M08` bis `M11`, ein Befehl je Zeile, `G00` bis `G03` in jeder Zeile neu
- Absolute Koordinaten in mm
- Bögen mit `I` und `J` ab dem Startpunkt, nie `R` und nie ein ganzer Kreis in einem Stück. Beim Eintauchen bewegt sich `Z` im Bogen mit
- `F` in der Vorschubeinheit aus dem Setup
- Kommentare in runden Klammern

`T` beim Werkzeugwechsel nennt Estlcam dort nicht. Die Form `M06 T1 (Name)` entspricht einem Postprozessor, den Anwender für Estlcam 12 pflegen. Ältere
Versionen schreiben die Nummer in die Klammer. Zeigt deine Version beim Wechsel keine Nummer an, hilft der Name im Kommentar.

### Ausgänge schalten

Mit M-Befehlen schaltet Estlcam zwei Ausgänge der Steuerung, etwa für Absaugung, Kühlung oder Druckluft:

| Ausgang | Ein | Aus |
| --- | --- | --- |
| 1 | `M08` | `M09` |
| 2 | `M10` | `M11` |

Im **Setup** steht unter **Ausgänge der Steuerung** für jeden **Aus** oder **Beim Fräsen**. Jede Operation übernimmt das oder legt mit **An** oder
**Aus** etwas anderes fest.

- Eingeschaltet wird nach dem Anlauf der Spindel, bevor der Fräser ins Material fährt.
- Vor jedem Werkzeugwechsel und am Ende jeder Datei schaltet das Programm beide wieder aus.
- Das Einrichteblatt zeigt bei jeder Operation, welche Ausgänge an sind.

Welches Gerät an welchem Ausgang hängt, legst du an der Steuerung fest. Brichst du ein Programm ab, prüfe selbst, ob ein Ausgang noch an ist.

### An der Maschine

1. In Estlcam die Vorschubeinheit mit der im Programmkopf vergleichen.
2. Rohteil in der Größe aus dem Einrichteblatt spannen, Nullpunkt wie dort angegeben setzen.
3. Programm in Estlcam laden und in der Vorschau prüfen: Größe, Lage des Nullpunkts, Tiefe.
4. Mit angehobener Z-Achse einmal in der Luft fahren.
5. Werkzeuge in der Reihenfolge des Einrichteblatts bereitlegen.

### Werkzeugwechsel

Ein Wechsel steht im Programm, sobald eine Operation einen anderen Fräser braucht als die vorige:

```text
G00 Z5                              Wechselhöhe
M05                                 Spindel aus
M06 T3 (Schaftfraeser 8 mm D8)      Wechsel
M03 S15900                          Spindel mit neuer Drehzahl
G00 Z5                              Wechselhöhe
```

Danach fährt der Fräser über das Werkstück und erst dort tiefer. Im **Setup** stellst du unter **Werkzeugwechsel** ein:

| Feld | Bedeutung |
| --- | --- |
| Befehl | **M06**: Estlcam führt den Wechsel aus und fährt einen eingerichteten Längensensor an. **M00**: Das Programm hält nur an, wechseln und messen musst du selbst |
| Wechselhöhe | Höhe über dem Rohteil vor und nach dem Wechsel. Mit Längensensor höher einstellen als der Sensor, aber innerhalb des Z-Wegs. 0: Sicherheitshöhe |

**Nach jedem Wechsel muss die Länge des neuen Fräsers stimmen.** X und Y bleiben, wie sie sind.

- **Mit festem Längensensor** gleicht Estlcam die Länge nach dem Messen aus.
- **Ohne Sensor** Z an derselben Fläche neu antasten wie am Anfang. Ist sie schon weggefräst, etwa nach dem Planfräsen, warnt das Plugin. Dann im
  Setup den Nullpunkt Z auf **Unterseite** legen und am Maschinentisch oder an der Opferplatte antasten.

Teste den ersten Wechsel in der Luft: Hält die Maschine an, steht die Spindel, und stimmt Z danach? Manche fremde Steuerung übergeht M06. Dann
**M00** wählen oder je Werkzeug eine Datei ausgeben.

Spannmittel, Maschinenbett und Spannzange kennt das Plugin nicht. Dass der Fräser dort nirgends anstößt, musst du selbst prüfen.

## 10 Was das Plugin prüft

Vor jeder Ausgabe, sonst wird nichts geschrieben:

- Kein Schnitt ins fertige Teil, kein Schaft am Teil
- Zustellung und Tiefe passen zu Schneide und Ausspannlänge
- Kein Eilgang durch Material, über die ganze Breite des Fräsers

## 11 Meldungen und Abhilfe

| Meldung | Ursache und Abhilfe |
| --- | --- |
| T1 ist … nicht dasselbe Werkzeug | Der Fräser wurde in der Bibliothek geändert. **Neu berechnen** drücken |
| Auf Höhe Z0 ist dann keine Fläche … | Mit dem Längensensor messen oder Nullpunkt Z auf die Unterseite legen, siehe Kapitel 9 |
| hier steht noch volles Material … | **Nur schlichten** ohne vorheriges Schruppen. Zuerst schruppen oder **Schruppen und schlichten** wählen |
| gewählte Stelle(n) liegen an keiner Kontur … | Steg oder Startpunkt liegt nicht an der gefrästen Wand. Näher an der Kontur anklicken |
| Der Versatz ins Teil darf höchstens … | Kleineren Versatz oder größeren Fräser wählen |
| Das Schlichtaufmaß darf höchstens … | Kleineres Schlichtaufmaß, dafür mehr Schlichtgänge |
| gewählte(r) Haltesteg(e) liegen dort … | Der Fräser passt an dieser Stelle nicht hinein. Steg woanders anklicken |
| gewählte Ecke(n) werden nicht freigefräst … | Der Punkt liegt an keiner Innenecke der gefrästen Wand, der Fräser ist zu groß für die Ecke, oder ihre Rundung ist so groß, dass er ohnehin hineinpasst |
| Innenecke(n) werden nicht freigefräst: Der Fräser ist dafür zu groß | Der Fräser kommt nicht bis an die Ecke. Kleineren wählen, **Automatisch** macht das von selbst |
| Freifräsen: … durch eine dünne Wand … | Die Wand neben der Ecke ist dünner als das, was der Fräser dort wegnimmt. Kleineren Fräser wählen oder diese Ecke auslassen (**Gewählte Ecken**) |
| Freifräsen: … auch in die Wand darüber | Der Absatz über der Tasche ist zu schmal für diesen Fräser. Kleineren wählen oder die obere Tasche ebenfalls freifräsen |
| Mehrere Setups heißen … | Zwei Setups hätten dieselbe Datei geschrieben. Dateinamen eingeben |
| … ist zu klein, mindestens 1 | Drehzahl oder Vorschub unter 1 ergibt kein brauchbares Programm |
| der Fräser passt nicht hinein | Tasche oder Loch ist enger als der Fräser. Kleineren wählen |
| der Fräser kommt nicht in alle Engstellen | Ecken bleiben stehen. Mit kleinerem Fräser und **Nur Restmaterial** nacharbeiten |
| Es ist kein Material mehr da … | Frühere Operationen haben schon alles abgetragen. Operation löschen oder Reihenfolge ändern |
| Kollisionsprüfung: … streift der Schaft | Der Schaft ist dicker als die Schneide. Fräser mit längerer Schneide wählen |
| Die Zustellung ist größer als die Schneidenlänge | Zustellung verkleinern oder Werkzeugmaß berichtigen |
| … aber das Werkzeug ist nur … ausgespannt | Weiter ausspannen und **Ausspannlänge** anpassen, oder längeren Fräser wählen |
| Fase mit …° zur Spindel, der Fräser hat …° | V-Fräser mit passendem Winkel wählen |
| gewählte Stelle(n) gehören zu keiner fräsbaren Kontur | Das Modell hat sich geändert. Operation bearbeiten und neu auswählen |
| der Fräsweg wäre länger als 900 m | Größerer Fräser, mehr Last oder größere Zustellung, oder **Nur über dem Modell** |
| used all 30,000 ms of guest time | Zu viele lange Operationen in einem Setup. Auf zwei Setups aufteilen |

## 12 Grenzen

- Nicht in Estlcam selbst und nicht an einer Maschine erprobt.
- Es fehlen: 3D-Kontur (Z-Ebenen), Gewindefräsen, Gravieren von Linien und Schrift, 4. und 5. Achse.
- Die Automatik wählt Fräser nach Geometrie, nicht nach Laufzeit.
- Programme mit mehr als 20 000 Bewegungen werden auf mehrere Dateien verteilt. Der Reihe nach laufen lassen.
