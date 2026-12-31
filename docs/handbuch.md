---
title: "Estlcam CAM für SolidCraft"
subtitle: "Handbuch zu Version 0.1.0, für Estlcam 13"
lang: de
---

![Arbeitsbereich Fertigen mit CAM-Browser](bilder/gui-start.png)

Das Plugin macht aus einem SolidCraft-Modell fertigen G-Code für Estlcam. Der Ablauf entspricht dem CAM in Fusion 360:

| <img src="../package/estlcam-cam/icons/setup.svg" width="56" alt=""> | <img src="../package/estlcam-cam/icons/pocket.svg" width="56" alt=""> | <img src="../package/estlcam-cam/icons/simulate.svg" width="56" alt=""> | <img src="../package/estlcam-cam/icons/post.svg" width="56" alt=""> |
| :---: | :---: | :---: | :---: |
| **Setup** | **Operationen** | **Simulation** | **Postprozessor** |
| Rohteil, Nullpunkt, Material | Fräsbahnen und Werkzeuge | Ergebnis ansehen | G-Code und Einrichteblatt |

> **Schnittwerte sind Startwerte.** Drehzahl und Vorschub sind gerechnet, keine Herstellerangaben. Sieh dir jedes neue Programm in Estlcam an
> und fahre es einmal in der Luft, bevor du ins Material gehst.

## 1 Installieren

1. SolidCraft ab Version 0.78 öffnen und unter **Plugins** die Datei `estlcam-cam-0.1.0.zip` installieren.
2. Bei der Freigabe zwei Ordner wählen:

   | Ordner | Wofür |
   | --- | --- |
   | `gcode` | Programme (`.nc`) und Einrichteblatt (`.html`) |
   | `werkzeuge` | Austauschdatei `werkzeuge.csv` für Import und Export |

3. Der Freigabe für mehr Rechenaufwand zustimmen, ohne sie startet das Plugin nicht. Große 3D-Teile brauchen ihn. SolidCraft beendet eine Berechnung trotzdem nach 30 Sekunden,
   **Neu berechnen** und **Postprozessor** nach zehn Minuten.
4. Oben links den Arbeitsbereich **Fertigen** wählen.

Nach dem Einspielen einer neuen Version SolidCraft neu starten. Vorher lässt sich der Arbeitsbereich nicht öffnen.

![Menüband im Arbeitsbereich Fertigen](bilder/gui-band.png)

| | Befehl | Wofür |
| --- | --- | --- |
| <img src="../package/estlcam-cam/icons/setup.svg" width="24" alt=""> | Setup | Rohteil, Nullpunkt und Material festlegen |
| <img src="../package/estlcam-cam/icons/face.svg" width="24" alt=""> | Planfräsen | Oberseite eben fräsen |
| <img src="../package/estlcam-cam/icons/adaptive2d.svg" width="24" alt=""> | 2D-Adaptiv | Taschen mit gleichmäßiger Last räumen |
| <img src="../package/estlcam-cam/icons/pocket.svg" width="24" alt=""> | 2D-Tasche | Taschen in versetzten Bahnen räumen |
| <img src="../package/estlcam-cam/icons/contour.svg" width="24" alt=""> | 2D-Kontur | An Wänden entlang fräsen, Teile ausschneiden |
| <img src="../package/estlcam-cam/icons/chamfer.svg" width="24" alt=""> | 2D-Fase | Fasen und Senkungen |
| <img src="../package/estlcam-cam/icons/drill.svg" width="24" alt=""> | Bohren | Bohren und Zentrieren |
| <img src="../package/estlcam-cam/icons/adaptive3d.svg" width="24" alt=""> | 3D-Adaptiv | Freie Formen mit gleichmäßiger Last schruppen |
| <img src="../package/estlcam-cam/icons/rough.svg" width="24" alt=""> | 3D-Schruppen | Freie Formen in Ebenen schruppen |
| <img src="../package/estlcam-cam/icons/parallel.svg" width="24" alt=""> | 3D-Parallel | Geneigte und gewölbte Flächen schlichten |
| <img src="../package/estlcam-cam/icons/simulate.svg" width="24" alt=""> | Simulation | Werkstück und Bahnen ansehen |
| <img src="../package/estlcam-cam/icons/post.svg" width="24" alt=""> | Postprozessor | G-Code und Einrichteblatt schreiben |
| <img src="../package/estlcam-cam/icons/assign.svg" width="24" alt=""> | Werkzeug zuordnen | Mehreren Operationen einen anderen Fräser geben |
| <img src="../package/estlcam-cam/icons/tools.svg" width="24" alt=""> | Werkzeugbibliothek | Fräser ansehen und verwalten |
| <img src="../package/estlcam-cam/icons/catalog.svg" width="24" alt=""> | Werkzeuge aus dem Katalog | Gängige Größen übernehmen |
| <img src="../package/estlcam-cam/icons/tool-new.svg" width="24" alt=""> | Neues Werkzeug | Eigenen Fräser anlegen |

## 2 Fräse einrichten

Das machst du einmal, bevor das erste Programm läuft. Beschrieben ist die Steuerung, die in Estlcam eingebaut ist. Die Namen der Felder stammen
aus der [Estlcam-Anleitung](https://www.estlcam.de/anleitung.php) und können je nach Version leicht abweichen. Estlcam erklärt jedes Feld
selbst, wenn die Maus kurz darauf ruht.

![Aufbau von der Seite. Der Nullpunkt liegt wie im Setup voreingestellt links vorne auf der Oberseite des Rohteils](bilder/maschine.svg)

> **Zuerst ohne Fräser.** Nimm das Werkzeug aus der Spindel und halte Abstand, bis alles so läuft wie gewollt. Beim ersten Einschalten kann der
> Fräsmotor unerwartet anlaufen. Mit `Esc` hältst du die Maschine an, der Notaus muss in Reichweite sein.

### 2.1 Einheiten

In den **Grundeinstellungen** von Estlcam zählen für fremde Programme die beiden Felder **CNC Steuerung**:

| Feld in Estlcam | Wert | Im Setup des Plugins |
| --- | --- | --- |
| Längeneinheiten, CNC Steuerung | Millimeter | immer Millimeter |
| Vorschubeinheiten, CNC Steuerung | Millimeter je Minute | Vorschubeinheit **mm/min** |

Steht die Vorschubeinheit in Estlcam auf Millimeter je Sekunde, stelle im Setup **mm/s** ein. Beide müssen gleich sein.

### 2.2 Steuerung und Achsen

Öffne **Einstellungen → CNC Steuerung → Grundeinstellungen**:

| Feld | Was hineingehört |
| --- | --- |
| Steuerungselektronik | Deine Platine, zum Beispiel Klemmen Adapter oder Arduino |
| USB / COM Anschluss | Der Anschluss der Platine. Unklar: **Suchen** wählen |
| Schritte je Umdrehung | Schritte des Motors mal Mikroschritte der Endstufe, zum Beispiel 200 × 8 = 1600 |
| Weg je Umdrehung | Steigung der Spindel, zum Beispiel 5 mm. Beim Zahnriemen Teilung mal Zähnezahl |
| Maximalvorschub | Niedrig beginnen und steigern, solange die Achse keine Schritte verliert |
| Trägheit | Voreinstellung lassen, bis alles läuft |
| Richtung umkehren | Haken setzen, wenn eine Achse falsch herum fährt |

**Steuerung programmieren** überträgt die Werte auf die Platine. Danach prüfst du jede Achse über die Kommandozeile im Steuerungsfenster.

Fahre vorher jede Achse etwa in die Mitte ihres Wegs. Prüfe mit `X5 F300`, `Y5 F300` und `H5 F300` zuerst nur Richtung und ungefähren Weg, eine Hand
an `Esc`. Erst wenn das stimmt, fährst du längere Strecken:

| Eingabe | Die Maschine muss |
| --- | --- |
| `X100` | 100 mm nach rechts fahren |
| `Y100` | 100 mm nach hinten fahren |
| `H20` | 20 mm nach oben fahren |

Miss den gefahrenen Weg nach. Stimmt er nicht ganz: neuer **Weg je Umdrehung** = alter Wert × gemessener Weg ÷ verlangter Weg. Ist er doppelt oder
halb so lang, stimmen die Mikroschritte nicht.

### 2.3 Fräsmotor

| Feld unter **Fräsmotor** | Was hineingehört |
| --- | --- |
| Voreinstellung | Deinen Motor wählen, falls er in der Liste steht |
| Fräsmotor ein / ausschaltbar | Haken, wenn die Steuerung ihn schaltet |
| Drehzahl steuerbar | Haken, wenn die Steuerung die Drehzahl vorgibt |
| Beschleunigungszeit | Etwas mehr, als der Motor zum Hochlaufen braucht |
| Mindestdrehzahl, Maximaldrehzahl | Grenzen deines Motors |

Ohne steuerbare Drehzahl stellst du sie von Hand ein. Den Wert für jede Operation nennt das Einrichteblatt.

Trage dieselben Grenzen im Setup des Plugins unter **Spindel** ein. Große Bohrer wollen etwa 3000 U/min, viele Fräsmotoren drehen aber nie langsamer
als 8000. Das Plugin passt dann Drehzahl und Vorschub zusammen an, siehe Kapitel 4.

### 2.4 Endschalter und Referenzfahrt

1. Unter **Digitale Eingänge** dem Eingang die Funktion **Endschalter** geben. Ist die Anzeige unter **An** rot, ohne dass der Schalter
   betätigt ist, den Haken bei **Inv** setzen. Blau heißt nicht ausgelöst.
2. Unter **Referenzfahrt** die Richtung jeder Achse wählen. Z fährt nach oben.
3. Im Steuerungsfenster auf das Haus klicken. Die Maschine sucht ihre Endschalter.
4. **Verfahrweg X, Y und Z** eintragen und **Wegbegrenzungen aktivieren**.

Ohne Endschalter geht es auch. Dann gibt es keine Wegbegrenzung und keinen festen Platz für Werkzeugwechsel oder Längensensor.

### 2.5 Ausgänge

Absaugung, Kühlung oder Druckluft hängen an den Ausgängen 1 und 2. Das Plugin schaltet sie mit `M08` bis `M11`, siehe Kapitel 10.

1. Unter **Ausgänge** dem Ausgang 1 und dem Ausgang 2 einen Namen geben.
2. In der Kommandozeile `A1 an` und `A1 aus` eingeben. Schaltet das richtige Gerät? Für Ausgang 2 mit `A2` wiederholen.
3. **Autom. aus CNC Pause** und **Autom. aus CNC Ende** anhaken, wenn das Gerät dann stehen soll.

> **Netzspannung ist lebensgefährlich.** Die Ausgänge schalten nur ein Relais, nie das Gerät selbst. Den Anschluss von 230-V-Geräten macht eine
> Elektrofachkraft.

### 2.6 Werkzeuglängensensor

Er lohnt sich, sobald ein Programm mehr als einen Fräser braucht. Bei Sensoren mit drei Leitungen verlangt Estlcam den Typ **NPN**; einer vom Typ PNP
zerstört die Steuerung. Unter **Digitale Eingänge** bekommt der Eingang die Funktion **Werkzeuglängensensor**. Die Art der Messung wählst du unter
**Werkzeuglängensensor** im Feld **Modus**. Ältere Versionen haben dafür die Haken **Fester Z-Wert** und **Sensor auf fester Position**.

| Einsatz | So geht es | Nullpunkt Z im Setup |
| --- | --- | --- |
| Lose auf dem Werkstück, mit eingetragener Höhe | Vor dem Start und nach jedem Wechsel aufstellen, darüberfahren und messen. Z stimmt sofort | **Rohteil Oberseite**, wenn sie nicht überfräst wird. Bei **Unterseite** den Sensor auf die Opferplatte stellen |
| Lose auf dem Maschinentisch, ohne feste Höhe | Vor dem Start messen, dann Z am Werkstück nullen. Nach jedem Wechsel an derselben Stelle neu messen | beliebig |
| Fest montiert | Nach einer Referenzfahrt mittig über den Sensor fahren, Z ganz oben, und **Sensorposition speichern**. Vor dem Start messen, dann Z am Werkstück nullen. Nach jedem Wechsel neu messen | beliebig |

- **Höhe eintragen**: Gemeint ist die Höhe, bei der er auslöst, nicht seine Bauhöhe. Z auf dem Maschinentisch nullen, langsam auf den Sensor fahren, bis
  die Maschine stehen bleibt, und den Z-Wert ablesen.
- **Fest montiert**: Der erste Klick auf den Messknopf fährt zum Sensor, der zweite misst. Änderst du die Verfahrwege, die Position neu speichern.
- Prüfe die erste Messung mit viel Abstand zum Werkstück.

Für den Anfang empfiehlt die Estlcam-Anleitung einen losen Sensor: Er ist nie im Weg und braucht keine Referenzfahrt.

### 2.7 Nullpunkt setzen

Der Nullpunkt an der Maschine muss dort liegen, wo er im Setup steht. Das Einrichteblatt nennt die Stelle.

1. Rohteil parallel zu den Achsen spannen, darunter eine Opferplatte. Das Plugin fräst beim Ausschneiden 0,2 mm tiefer als das Teil und bohrt um die
   Bohrerspitze tiefer, mit 8 mm Durchmesser 2,6 mm. Den tiefsten Punkt nennt das Einrichteblatt, die Opferplatte muss dicker sein.
2. X und Y an der linken und der vorderen Kante des Rohteils antasten. Dabei steht die Mitte des Fräsers um den halben Durchmesser vor der Kante: Mit
   6 mm Durchmesser in der Kommandozeile `X=-3` und `Y=-3` eingeben. Das gilt für **Rohteil links vorne**. Bei **Modell links vorne** kommt das
   seitliche Aufmaß dazu, mit 5 mm also `X=-8` und `Y=-8`.
3. Z an der Fläche antasten und nullen, die im Setup steht: bei **Rohteil Oberseite** oben auf dem Rohteil, bei **Unterseite** auf der Opferplatte. Nur
   ein Sensor mit eingetragener Höhe ersetzt das Nullen.
4. Kontrolle: `H20` fährt hoch, `XY` fährt über den Nullpunkt.

### 2.8 Probelauf

- [ ] Eine Strecke von 100 mm stimmt in X und Y, 20 mm in Z
- [ ] `Esc` und der Notaus halten die Maschine an
- [ ] Der Fräsmotor hat seine Drehzahl, bevor der Fräser ins Material fährt
- [ ] Ausgang 1 und 2 schalten die richtigen Geräte
- [ ] Der Vorschub im Steuerungsfenster passt zum `F` im Programm
- [ ] Ein Werkzeugwechsel in der Luft hält an, und Z stimmt danach

Beim ersten Programm den Vorschubregler weit herunterdrehen. Dann bleibt Zeit zum Eingreifen.

## 3 Schnellstart: eine Platte fräsen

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

## 4 Setup

Das Setup legt fest, was gefräst wird, wie es auf der Maschine liegt und wo der Nullpunkt ist. Alle Körper eines Setups müssen gleich dick sein
und auf einer Höhe liegen. Für eine zweite Seite legst du ein zweites Setup mit anderer Z-Achse an.

![Vorschau: durchsichtiges Rohteil und Nullpunkt (X rot, Y grün, Z blau)](bilder/setup.png)

![Dialog Setup](bilder/gui-setup.png)

| Feld | Bedeutung |
| --- | --- |
| Modell | Zu fräsende Körper aus einer Platte. Leer: alle sichtbaren |
| Z-Achse | Modellrichtung, die zur Spindel zeigt |
| Aufmaß seitlich | Material rings um das Teil, voreingestellt 5 mm |
| Aufmaß oben | Material über dem Teil. Dafür braucht es eine Operation **Planfräsen** |
| XY, Z | Lage des Nullpunkts, voreingestellt **Rohteil links vorne** und **Rohteil Oberseite** |
| Sicherheitshöhe | Höhe der Eilgänge über dem Rohteil |
| Werkzeugwechsel | Befehl und Höhe für den Wechsel, siehe Kapitel 10 |
| Ausgänge der Steuerung | Schalten beim Fräsen zum Beispiel Absaugung oder Kühlung, siehe Kapitel 10 |
| Spindel | Kleinste und größte Drehzahl deines Fräsmotors. 0: keine Angabe |
| Vorschubeinheit | **mm/min** oder **mm/s**. Muss dieselbe sein wie in Estlcam, siehe 2.1 |
| Material | Wählt die Schnittwerte der Werkzeuge |

> **Vor dem ersten Programm die Vorschubeinheit abgleichen**, siehe 2.1. Steht Estlcam auf mm/s und das Setup auf mm/min, wäre der Vorschub 60-mal
> zu hoch. Die Einheit des Programms steht in seinem Kopf und auf dem Einrichteblatt.

**Werte der Maschine merkt sich das Plugin.** Ein neues Setup beginnt mit Sicherheitshöhe, Werkzeugwechsel, Ausgängen, Spindel und Vorschubeinheit aus
dem zuletzt gespeicherten Setup, auch in einem anderen Entwurf. Bestehende Setups ändern sich nicht.

**Grenzen der Spindel.** Will ein Werkzeug langsamer oder schneller drehen, als die Spindel kann, nimmt das Programm die Grenze. Vorschub und
Eintauchvorschub ändern sich im selben Verhältnis, damit der Span gleich dick bleibt. Vorschübe, die du in der Operation selbst einträgst, bleiben. Eine dort eingetragene Drehzahl wird ebenfalls auf die Grenze gebracht. Die
Meldung nennt alte und neue Zahlen. Prüfe sie: Die Maschine muss den höheren Vorschub schaffen, und ein zu schneller Bohrer wird heiß.

## 5 Operationen

### 5.1 Was alle gemeinsam haben

![Dialog einer Operation](bilder/gui-operation.png)

- **Werkzeug**: ein Fräser aus der Bibliothek oder **Automatisch**. Die Automatik nimmt den größten, der nichts stehen lässt und nirgends
  anstößt.
- **Schnittwerte**: 0 bedeutet „Wert des Werkzeugs für das Material im Setup“. Eine eigene Zahl geht vor.
- **Geometrie**: Flächen oder Kanten im Modell anklicken. Ohne Auswahl nimmt die Operation alles, was zu ihr passt.
- **Fräsrichtung**: Gleichlauf oder Gegenlauf, für eine rechtsdrehende Spindel.
- **Ausgänge**: weichen auf Wunsch vom Setup ab, siehe Kapitel 10.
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

### 5.2 Planfräsen

Nimmt das **Aufmaß oben** ab und schafft eine ebene Bezugsfläche. Steht im Setup kein Aufmaß oben, gibt es nichts zu tun, und der Dialog sagt
das.

![Planfräsen](bilder/planen.png)

### 5.3 2D-Tasche

Räumt Taschen, Stufen und kleine Durchbrüche in versetzten Bahnen. Inseln bleiben stehen. Seiten, die zum Rand offen sind, überfährt der
Fräser.

![2D-Tasche](bilder/tasche.png)

Schruppen und Schlichten, Versatz, An- und Abfahrt sowie das Freifräsen von Ecken beschreiben 5.10 bis 5.13.

### 5.4 2D-Adaptiv

Schält das Material in schmalen, dafür tiefen Schnitten. Der Fräser läuft nie lange im Vollen; das schont ihn und die Maschine.

![2D-Adaptiv: Einfahrt über eine Helix, danach schmale Bahnen](bilder/adaptiv2d.png)

| Feld | Bedeutung |
| --- | --- |
| Optimale Last | Schnittbreite in Prozent des Durchmessers, voreingestellt 15 % |
| Zustellung | 0: das Dreifache des Werkzeugwerts, höchstens die Schneidenlänge |

- Beim Anschnitt und in engen Ecken ist die Last kurz höher. Dort sinkt der Vorschub.
- Am Ende jeder Tiefe fährt der Fräser die Wand auf Maß.
- Zittert oder klingt es angestrengt, zuerst die Zustellung verkleinern, dann die Last.

### 5.5 2D-Kontur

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

### 5.6 2D-Fase

Fräst modellierte Fasen und Senkungen. Der Winkel des Fräsers muss zur Fase passen: für 45° ein V-Fräser mit 90°.

![2D-Fase](bilder/fase.png)

### 5.7 Bohren und Zentrieren

Nimmt alle Löcher mit dem Durchmesser des Bohrers. **Spanbruchtiefe** ist die Tiefe, nach der der Bohrer zum Entspanen auffährt. Die Art
**Zentrieren** bohrt nur an.

![Bohren, Modell durchsichtig dargestellt](bilder/bohren.png)

### 5.8 3D-Schruppen und 3D-Adaptiv

Beide räumen rings um und über dem Modell bis zur tiefsten Tasche oder Schräge und lassen ein Aufmaß stehen. Den Rest darunter nimmt die
2D-Kontur.

| 3D-Schruppen | 3D-Adaptiv |
| --- | --- |
| ![3D-Schruppen](bilder/schruppen.png) | ![3D-Adaptiv](bilder/adaptiv3d.png) |
| Gleichmäßige Ebenen, wenige Bahnen, an Ecken oft voller Eingriff | Tiefe Schnitte mit begrenzter Last, danach Stufen an Schrägen von unten nach oben |

**Feine Zustellung** bestimmt bei 3D-Adaptiv die Höhe der Stufen. Kleinere Stufen lassen weniger für das Schlichten übrig.

### 5.9 3D-Parallel

Schlichtet geneigte und gewölbte Flächen mit dem Kugel- oder Torusfräser in parallelen Bahnen. Ein kleiner **Bahnabstand** macht die Fläche
glatter und dauert länger; 10 bis 15 % sind ein guter Anfang.

![3D-Parallel](bilder/parallel.png)

| Nach 3D-Adaptiv | Nach 3D-Parallel |
| --- | --- |
| ![Simulation nach dem Schruppen](bilder/sim3d-1.png) | ![Simulation nach dem Schlichten](bilder/sim3d-2.png) |

Die feinen Stufen im rechten Bild stammen vom Raster der Simulation.

Der Abstand der Bahnen ist von oben gesehen überall gleich. An steilen Flächen quer zur Bahn bleiben deshalb höhere Rillen stehen. Dort hilft ein
kleinerer Bahnabstand oder eine andere Richtung.

> **Zuerst schruppen.** 3D-Parallel fährt sofort auf die fertige Fläche, ohne Zustellung in Stufen. Steht dort noch viel Material, nennt das Plugin
> die Tiefe. Ist sie größer als die Schneidenlänge, lehnt es die Operation ab. Das Gleiche gilt für **2D-Fase**, wenn über der Fase noch Material
> steht, zum Beispiel das Aufmaß oben.

Bis an den Rand des Teils zu schlichten heißt, dass der Fräser dort etwas übersteht. Schruppe deshalb auch den Rand frei.

### 5.10 Schruppen und Schlichten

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

### 5.11 Manueller Versatz

**Manueller Versatz** verschiebt die Bahn: positiv vom Teil weg, negativ ins Teil hinein. Damit wird eine Passung lockerer oder fester, ohne das
Modell zu ändern. Beispiel: −0,1 mm an einem runden Ausschnitt macht ihn im Durchmesser 0,2 mm größer. Ins Teil hinein sind höchstens 80 % des
Fräserradius erlaubt; die Kollisionsprüfung rechnet den Versatz ein.

### 5.12 An- und Abfahrt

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

### 5.13 Innenecken freifräsen

Ein runder Fräser lässt in jeder Innenecke eine Rundung stehen. Ein scharfkantiges Gegenstück, etwa ein Zapfen oder eine Zinke, passt dann nicht
hinein. Beim Freifräsen fährt der Fräser an der Ecke schräg weiter, bis er ihre Spitze erreicht, und wieder zurück.

![Blick von oben auf die Ecke einer Tasche. Blau: die Bahn des Fräsers](bilder/freifraesen.svg)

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

## 6 Restmaterial

Ein großer Fräser räumt schnell, kommt aber nicht überall hin. **Nur Restmaterial** lässt einen kleineren nur noch dort fahren, wo etwas
stehen geblieben ist.

1. Mit dem großen Fräser räumen, zum Beispiel **2D-Adaptiv** mit 8 mm.
2. **2D-Tasche** mit dem kleinen Fräser anlegen und **Nur Restmaterial** einschalten.

![Der 6-mm-Fräser fährt nur noch die zwei Löcher, in die der 8-mm-Fräser nicht passte](bilder/rest.png)

Den Schalter gibt es bei 2D-Tasche, 2D-Kontur, 3D-Schruppen und 3D-Parallel. Die Adaptiv-Operationen rechnen immer so. Änderst du eine frühere
Operation, ihre Reihenfolge oder ihr Werkzeug, werden die späteren neu berechnet.

Reste unter 0,05 mm zählen nicht. Das Raster ist 0,25 mm fein, bei großen Rohteilen gröber.

## 7 CAM-Browser

![CAM-Browser](bilder/gui-browser.png)

| Knopf | Wirkung |
| --- | --- |
| Bearbeiten | Öffnet den Dialog mit den gespeicherten Werten |
| Duplizieren | Kopiert eine Operation oder ein ganzes Setup |
| Löschen | Entfernt die gewählten Zeilen |
| Werkzeug | Gibt den gewählten Operationen einen anderen Fräser, siehe 8.2 |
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

## 8 Werkzeuge

### 8.1 Bibliothek

![Werkzeugbibliothek](bilder/gui-werkzeuge.png)

Es gibt acht Typen: Schaftfräser, Torusfräser, Kugelfräser, V-Fräser, Gravierstichel, Planfräser, Bohrer und Zentrierbohrer. Zu Beginn sind elf
gängige Werkzeuge angelegt.

- **Neu** und **Bearbeiten** öffnen das Werkzeugformular.
- **Aus Katalog** übernimmt gängige Größen, einzeln oder alle eines Typs.
- **Materialwerte** speichert eigene Schnittwerte für acht Materialien.
- **Verwendet in** zeigt, welche Operationen ein Werkzeug benutzen.

![Werkzeugformular](bilder/gui-werkzeug.png)

Diese vier Maße entscheiden, ob ein Fräser passt. Miss sie nach:

![Die vier Maße](bilder/werkzeugmasse.svg)

| Maß | Prüfung |
| --- | --- |
| Durchmesser | Passt er in die Kontur? |
| Schneidenlänge | Ist sie länger als Zustellung und Schnitttiefe? |
| Schaftdurchmesser | Streift der Schaft das Teil? |
| Ausspannlänge | Reicht das Werkzeug tief genug? |

### 8.2 Fräser zuordnen

![Dialog Werkzeug zuordnen](bilder/gui-zuordnen.png)

Damit bekommen mehrere Operationen auf einmal einen anderen Fräser: die gewählten Zeilen, alle, eine einzelne, oder überall dort, wo ein
bestimmtes Werkzeug verwendet wird. Passt der neue bei einer nicht, bleibt alles, wie es war, und die Meldung nennt den Grund.

Der Entwurf behält eine Kopie jedes verwendeten Werkzeugs. Änderungen in der Bibliothek kommen erst mit **Neu berechnen** an.

### 8.3 Import und Export

**Export CSV** schreibt `werkzeuge.csv` in den Ordner `werkzeuge` (Semikolon, Dezimalkomma, UTF-8), zum Beispiel für Excel. **Import CSV** liest
sie zurück und ersetzt Werkzeuge mit gleicher Nummer. Platz ist für etwa 100 Werkzeuge.

## 9 Simulation

![Dialog Simulation](bilder/gui-simulation.png)

Hier ist die Operation „Ausschnitt“ unterdrückt: Das vergessene Loch wird orange.

**Fortschritt** zeigt das Werkstück zu jedem Zeitpunkt der Bearbeitung.

| 55 % | 100 % |
| --- | --- |
| ![Werkstück bei 55 Prozent](bilder/sim55.png) | ![Werkstück bei 100 Prozent](bilder/sim100.png) |

Bei 100 % vergleicht das Plugin das Werkstück mit dem Teil:

| Farbe | Bedeutung |
| --- | --- |
| Orange | Hier steht noch Material auf dem Teil oder in einem Ausschnitt, den keine Operation fräst |
| Rot | Hier ist zu tief gefräst, zum Beispiel mit negativem Versatz. Freigefräste Ecken sind gewollt und bleiben ohne Farbe |

**OK** schreibt dazu in die Meldungen, welche Bereiche keine Operation fertig fräst und wie viel Material noch auf dem Teil steht. Die Vorschau zeigt
nur die Farben. Dünne Reste, die der Fräser in Innenecken lässt, zählen nicht als vergessen.

Das Bild bei 100 % zeigt auch, was lose wird: das runde Innenstück und die Ecken der Platte. Beides braucht eine eigene Spannung oder Haltestege.

Unter **Anzeige** zeigt „Fräsbahnen nach Werkzeug“ alle Bahnen mit einer Farbe je Werkzeug. Unter **Lage** steht das Werkstück neben dem Teil oder an
seiner Stelle.

## 10 Programm ausgeben

![Dialog Postprozessor](bilder/gui-post.png)

1. **Postprozessor** öffnen, Setup und Dateinamen wählen.
2. **Dateien**: **Eine Datei** mit Werkzeugwechseln oder **Je Werkzeug eine Datei**. Dann beginnt bei jedem Wechsel eine neue, zum Beispiel
   `platte_1_T1.nc`, `platte_2_T3.nc`, `platte_3_T1.nc`. Immer in dieser Reihenfolge laufen lassen.
3. **G-Code schreiben**. Die Dateien liegen im Ordner `gcode`.
4. Die **Meldungen** lesen. Dort stehen alle Hinweise zum Programm, auch vergessene Bereiche. Die Statuszeile zeigt nur den letzten.

Ohne Dateinamen heißt das Programm wie das Setup, bei „Setup 1“ mit dem Namen des Entwurfs davor.

**Frühere Dateien.** Das Plugin merkt sich, welcher Entwurf und welches Setup eine Datei geschrieben hat:

- Gehört der Name zu einem anderen Entwurf oder Setup, schreibt es nichts. Anderen Namen wählen oder **Vorhandene ersetzen** einschalten. Nach
  dem Umbenennen oder Verschieben des Entwurfs fragt es ebenso nach.
- Hatte das Programm vorher mehr Dateien, werden die übrigen mit einem leeren Programm überschrieben, das nur „VERALTET“ und `M05` enthält.
  Löschen kann das Plugin sie nicht, das machst du selbst.
- Es merkt sich etwa die letzten 100 Programme. Ältere kennt es nicht mehr, bei langen Dateinamen werden es weniger.
- Speicherst du einen neuen Entwurf erst nach der Ausgabe, gelten die Dateien davor auch für Kopien des Entwurfs als seine eigenen.
- Dateien, die andere Programme oder ältere Versionen des Plugins geschrieben haben, kennt es nicht und überschreibt sie bei gleichem Namen.

Dazu entsteht ein Einrichteblatt zum Ausdrucken:

![Einrichteblatt](bilder/einrichteblatt.png)

So beginnt das Programm des Beispiels:

```text
(platte.nc)
(plate, Setup 1, Ausgabe 1 vom 31.12.2026 15:04 UTC)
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
```

Die zweite Zeile nennt Entwurf, Setup, laufende Nummer der Ausgabe und Zeitpunkt (Weltzeit). Dieselbe Angabe steht auf dem Einrichteblatt. So erkennst
du, ob beide zusammengehören.

### Was Estlcam liest

Das Programm hält sich an die Vorgaben, die Estlcam für fremde CNC-Programme nennt:

- Nur `G00` bis `G03`, `M03`, `M05`, `M06` oder `M00` und für die Ausgänge `M08` bis `M11`, ein Befehl je Zeile, `G00` bis `G03` in jeder Zeile neu
- Absolute Koordinaten in mm
- Bögen mit `I` und `J` ab dem Startpunkt, nie `R` und nie ein ganzer Kreis in einem Stück. Beim Eintauchen bewegt sich `Z` im Bogen mit
- `F` in der Vorschubeinheit aus dem Setup
- Kommentare in runden Klammern

Der Werkzeugwechsel hat die Form `M06 T3 (Name)`, die Estlcam auch für automatische Wechsler verlangt. Die Nummern gehen von 1 bis 999. Eine Nummer darf
nie für zwei verschiedene Fräser stehen, sonst schreibt das Plugin nichts.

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
- Brichst du ein Programm ab, sieh nach, ob ein Ausgang noch an ist.

### An der Maschine

1. In Estlcam die Vorschubeinheit mit der im Programmkopf vergleichen.
2. Rohteil in der Größe aus dem Einrichteblatt spannen, Nullpunkt wie dort angegeben setzen.
3. Programm in Estlcam laden und in der Vorschau prüfen: Größe, Lage des Nullpunkts, Tiefe.
4. Einmal in der Luft fahren. Dafür muss der Nullpunkt höher liegen, die Achse nur hochzufahren genügt nicht: `AZ30` eingeben, dann `Z=0`. Die 30 mm
   müssen mehr sein als die größte Tiefe im Einrichteblatt und in den Z-Weg passen. Danach zurückstellen: `AZ0`, dann `Z=30`.
5. Dabei auf Spannmittel, Maschinentisch und Spannzange achten. Das Plugin kennt sie nicht.
6. Werkzeuge in der Reihenfolge des Einrichteblatts bereitlegen.

### Werkzeugwechsel

Ein Wechsel steht am Anfang jeder Datei und überall, wo eine Operation einen anderen Fräser braucht als die vorige:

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
| Befehl | **M06**: Estlcam leitet den Wechsel ein und fährt dazu eine eingerichtete feste Position an. **M00**: Das Programm hält nur an, alles Weitere machst du selbst |
| Wechselhöhe | Höhe über dem Rohteil vor und nach dem Wechsel. Mit Längensensor höher einstellen als der Sensor, aber innerhalb des Z-Wegs. 0: Sicherheitshöhe |

**Nach jedem Wechsel muss die Länge des neuen Fräsers stimmen.** X und Y bleiben, wie sie sind.

- **Mit losem Sensor** aufstellen, von Hand darüberfahren und auf den Messknopf klicken. Dann den Sensor wegnehmen und erst danach fortsetzen: Die
  Spindel läuft sofort an. Auf dem Werkstück darf er nur stehen, solange diese Fläche nicht überfräst ist.
- **Mit fest montiertem Sensor** auf den Messknopf klicken. Fährt die Maschine erst hin und wartet, noch einmal klicken. Erst fortsetzen, wenn der
  Fräser den Sensor berührt hat.
- **Ohne Sensor** Z an derselben Fläche neu antasten wie am Anfang. Ist sie schon weggefräst, etwa nach dem Planfräsen, warnt das Plugin. Dann im
  Setup den Nullpunkt Z auf **Unterseite** legen und die Fläche antasten, auf der das Rohteil liegt: die Opferplatte, nie den Maschinentisch darunter.

Teste den ersten Wechsel in der Luft: Hält die Maschine an, steht die Spindel, und stimmt Z danach? Manche fremde Steuerung übergeht M06. Dann
**M00** wählen oder je Werkzeug eine Datei ausgeben.

## 11 Was das Plugin prüft

Vor jeder Ausgabe, sonst wird nichts geschrieben:

- Kein Schnitt ins fertige Teil, kein Schaft am Teil
- Zustellung nicht größer als die Schneidenlänge, Tiefe nicht größer als die Ausspannlänge
- Kein Eilgang durch Material, über die ganze Breite des Fräsers

Nur eine Warnung gibt es, wenn

- der Fräser tiefer geht, als seine Schneide lang ist,
- 3D-Parallel ohne Schruppen tief ins volle Material fährt oder über einer Fase noch Material steht,
- eine Tasche, ein Loch, eine Fase, eine geneigte Fläche, die Außenkontur oder das Aufmaß oben nicht fertig gefräst wird.

Warnungen stehen in den Meldungen und auf dem Einrichteblatt.

## 12 Meldungen und Abhilfe

| Meldung | Ursache und Abhilfe |
| --- | --- |
| Nicht fertig gefräst: … | Für diesen Bereich fehlt eine Operation, oder sie lässt Aufmaß stehen. Ist das Absicht, etwa weil die andere Seite folgt, nichts tun |
| An der Außenkontur bleibt etwas stehen … | Aufmaß an der Wand, oder Einschnitte sind enger als der Fräser. Nachschlichten oder kleineren Fräser nehmen |
| Die Außenkontur wird nicht bis unten gefräst … | **2D-Kontur** ohne Auswahl anlegen. Haltestege zählen nicht |
| fräst bis … tief in volles Material | Zuerst schruppen, etwa mit **3D-Adaptiv**. Sind es die Stufen vom Schruppen, dort die **Feine Zustellung** verkleinern. Bei Fasen das Aufmaß oben mit **Planfräsen** entfernen und die Tasche darüber räumen |
| Die Bibliothek ist voll | Nicht gebrauchte Werkzeuge löschen |
| Drehzahl … statt … | Das Werkzeug passt nicht zu den Grenzen der Spindel. Die neuen Werte prüfen, siehe Kapitel 4 |
| T9 mit … U/min: Kann die Spindel nicht so langsam drehen … | Kleinste Drehzahl im Setup unter **Spindel** eintragen |
| … gehört zu einem anderen Entwurf | Anderen Dateinamen eingeben oder **Vorhandene ersetzen** einschalten, siehe Kapitel 10 |
| Von einer früheren Ausgabe übrig und jetzt leer … | Diese Dateien im Ordner `gcode` löschen |
| T1 ist … nicht dasselbe Werkzeug | Der Fräser wurde in der Bibliothek geändert. **Neu berechnen** drücken |
| Auf Höhe Z0 ist dann keine Fläche … | Mit einem Längensensor auf dem Maschinentisch oder einem fest montierten messen, nicht auf dem Werkstück. Oder Nullpunkt Z auf die Unterseite legen, siehe 2.6 und Kapitel 10 |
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
| … hat zu viele Rundungen … | Zu viele Löcher und Rundungen in einem Körper, siehe Kapitel 13 |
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
| used all 30,000 ms of guest time | Die Berechnung dauert für einen Dialog zu lange. Operationen, die nicht aufeinander aufbauen, auf zwei Setups aufteilen, oder Bahnabstand und Last größer wählen |
| it asks for … fuel, and plugins may use … | Der höhere Rechenaufwand ist nicht freigegeben. Bis dahin läuft das Plugin gar nicht. Neu installieren und zustimmen |
| used all … fuel | Die Berechnung ist zu groß. Bahnabstand oder Last größer wählen, oder das Setup aufteilen |

## 13 Grenzen

- **Unterkanten**: Fasen, Rundungen und Hinterschnitte an der Unterseite fräst das Plugin von oben nicht. Außenkontur und Ausschnitte folgen dem Teil,
  wie es von oben zu sehen ist, die Unterseite braucht ein zweites Setup. Haltestege werden dort um so viel höher, wie die Unterkante zurückspringt.
- **Viele Löcher**: Eine Platte mit 300 runden Löchern läuft. SolidCraft gibt für einen Körper aber nur eine begrenzte Zahl von Dreiecken heraus. Kommen
  zu vielen Löchern große Rundungen oder freie Formen, oder liegen viele gefaste Löcher quer zur Spindel, lehnt das Plugin ab, wenn die Form zu grob würde. Dann Löcher unterdrücken oder das Teil teilen.
- **Komponenten** fräst es dort, wo sie liegen, auch verschoben, gedreht und kopiert. Alle Körper eines Setups müssen gleich dick sein.
- Es fehlen: 3D-Kontur (Z-Ebenen), Gewindefräsen, Gravieren von Linien und Schrift, 4. und 5. Achse.
- Die Automatik wählt Fräser nach Geometrie, nicht nach Laufzeit.
- Programme mit mehr als 20 000 Bewegungen werden auf mehrere Dateien verteilt. Der Reihe nach laufen lassen.
