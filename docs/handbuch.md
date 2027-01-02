---
title: "CNC für SolidCraft"
subtitle: "Handbuch zu Version 0.1.1, für Estlcam 13"
lang: de
---

![Teil fräsen: links das Modell im Rohteil, rechts das fertige Teil](bilder/gui-start.png)

Aus einem SolidCraft-Modell wird mit drei Knöpfen ein fertiges Programm für Estlcam:

| <img src="../package/solidcraft-cnc/icons/part.svg" width="56" alt=""> | <img src="../package/solidcraft-cnc/icons/simulate.svg" width="56" alt=""> | <img src="../package/solidcraft-cnc/icons/post.svg" width="56" alt=""> |
| :---: | :---: | :---: |
| **Teil fräsen** | **Ansehen** | **Programm speichern** |
| Material, Rohteil und Nullpunkt wählen, den Rest plant das Plugin | Zusehen, wie das Teil entsteht | Programm und Einrichteblatt für die Maschine |

Davor hakst du einmal unter **Meine Fräser** ab, was du hast, und füllst **Meine Maschine** aus.

> **Schnittwerte sind Startwerte.** Drehzahl und Vorschub sind gerechnet, keine Herstellerangaben. Sieh dir jedes neue Programm in Estlcam an
> und fahre es einmal in der Luft, bevor du ins Material gehst.

## 1 Installieren

1. SolidCraft ab Version 0.78 öffnen und unter **Plugins** die Datei `solidcraft-cnc-0.1.1.zip` installieren.
2. Bei der Freigabe zwei Ordner wählen: `gcode` für die Programme und `werkzeuge` für die Fräserliste als CSV-Datei.
3. Der Freigabe für mehr Rechenaufwand zustimmen, ohne sie startet das Plugin nicht.
4. SolidCraft neu starten und oben links den Arbeitsbereich **Fertigen** wählen.

![Die vier Knöpfe im Menüband](bilder/gui-band.png)

## 2 Ein Teil fräsen

### 2.1 Teil fräsen

Modell öffnen und **Teil fräsen** drücken. Der Dialog fragt fünf Dinge:

![Dialog Teil fräsen](bilder/gui-teil.png)

| Feld | Was hineingehört |
| --- | --- |
| Material | Bestimmt Drehzahl und Vorschub |
| Rand ringsum | Wie weit dein Rohteil auf jeder Seite über das Teil hinausgeht. 0: schon auf Maß gesägt |
| Oben abtragen | Um wie viel das Rohteil dicker ist als das Teil. 0: gleich dick |
| Nullpunkt | Wo du an der Maschine X, Y und Z auf null setzt: oben auf dem Rohteil oder auf der Fläche, auf der es liegt (Opferplatte) |
| Fräser | **Automatisch** wählt aus deinen Fräsern. Oder nur einen bestimmten nehmen |

Die Vorschau zeigt neben dem Modell sofort das fertig gefräste Teil. Das Rohteil ist durchsichtig, der Nullpunkt liegt bei den drei Balken (X rot, Y grün, Z blau).

Mit **OK** legt das Plugin alle Arbeitsschritte in der richtigen Reihenfolge an: Oberfläche, Formen, Taschen, Löcher, Fasen und zuletzt das
Ausschneiden mit Haltestegen. Die Meldung nennt Zeit und Fräser. Bleibt etwas stehen, sagt sie, wo, warum und was hilft.

- **Haltestege** halten das Teil im Rohteil. Schau mit **Ansehen**, ob einer unter einer Spannpratze liegt: Wie du spannst, weiß das Plugin nicht.
- **Mehr Einstellungen** zeigt Zahl der Haltestege, welche Seite oben liegt, welche Körper gefräst werden und den Namen.
- Nach einer Änderung am Modell noch einmal **Teil fräsen** drücken. **Plan** steht dann auf „neu planen“ und ersetzt die Schritte; eigene
  Änderungen an ihnen gehen verloren. Willst du sie behalten, drücke bei den Arbeitsschritten **Neu berechnen**. Was du am
  Setup selbst geändert hast, etwa eine höhere Sicherheitshöhe oder einen eigenen Nullpunkt, bleibt in beiden Fällen, siehe 2.4.
- Große gewölbte Flächen dauern in der Vorschau zu lang. Das Plugin sagt dann, dass es diesen Schritt beim Speichern berechnet.

**Die Unterseite** fräst das Plugin von oben nicht. Dafür braucht es ein zweites Programm:

1. **Teil fräsen** noch einmal drücken und **Plan** auf „Neues Setup“ stellen.
2. Unter **Mehr Einstellungen** bei **Oben ist** die andere Seite wählen, meist **-Z**.
3. Rohteil anpassen: **Oben abtragen** ist 0, wenn die Dicke schon stimmt. Ist das Teil schon ausgeschnitten, ist auch **Rand ringsum** 0;
   ausgeschnitten wird es dann kein zweites Mal.
4. An der Maschine das Teil umdrehen, neu spannen und den Nullpunkt neu setzen.

### 2.2 Ansehen

![Ansehen](bilder/gui-simulation.png)

**Fortschritt** zeigt das Werkstück zu jedem Zeitpunkt, hier bei 55 und bei 100 Prozent.

Am Ende ist **orange**, was auf dem Teil noch steht, und **rot**, was zu tief gefräst wäre. Ohne Farbe ist alles in Ordnung. Unter **Anzeige** zeigt
„Fräsbahnen nach Werkzeug“ alle Bahnen mit einer Farbe je Fräser.

| 55 % | 100 % |
| --- | --- |
| ![Werkstück bei 55 Prozent](bilder/sim55.png) | ![Werkstück bei 100 Prozent](bilder/sim100.png) |

### 2.3 Programm speichern

![Programm speichern](bilder/gui-post.png)

Die Dateien liegen danach im Ordner `gcode`: das Programm (`.nc`) und ein **Einrichteblatt** zum Ausdrucken mit Fräsern, Zeiten, Rohteil und Nullpunkt.

- **Je Werkzeug eine Datei** braucht keinen Werkzeugwechsel im Programm. Die Dateien der Reihe nach laufen lassen.
- Ein Programm eines anderen Entwurfs überschreibt das Plugin nur mit **Vorhandene ersetzen** unter **Mehr Einstellungen**.
- Wird ein Programm kürzer als das vorige, bleiben alte Dateien übrig. Das Plugin leert sie und schreibt „VERALTET“ hinein; löschen musst du sie selbst.

Vor dem Speichern prüft das Plugin jede Bewegung. Es schreibt nichts, wenn ein Fräser oder sein Schaft ins Teil käme, ein Eilgang durch Material ginge oder
ein Fräser zu kurz wäre.

### 2.4 Arbeitsschritte

Links stehen die Schritte mit Fräser und Zeit, darüber das **Setup** mit Rohteil und Nullpunkt. Ein Doppelklick oder **Bearbeiten** öffnet die markierte
Zeile. So gibst du auch einem einzelnen Teil eine eigene Sicherheitshöhe: das Setup öffnen, unter **Mehr Einstellungen**.

![Arbeitsschritte](bilder/gui-browser.png)

| Knopf | Wirkung |
| --- | --- |
| Bearbeiten | Öffnet den Dialog mit den gespeicherten Werten |
| Löschen, Duplizieren | Entfernt oder kopiert einen Schritt oder ein ganzes Setup |
| Ein / Aus | Lässt einen Schritt weg, ohne ihn zu löschen |
| Hoch, Runter | Ändert die Reihenfolge |
| Fräser tauschen | Gibt einem oder mehreren Schritten einen anderen Fräser. Passt er bei einem nicht, bleibt alles, wie es war |
| Reste fräsen | Ergänzt Schritte für alles, was noch steht. Steht nichts mehr, fräst es runde Innenecken mit einem dünneren Fräser enger |
| Neu berechnen | Übernimmt Änderungen am Modell und an deinen Fräsern |

`(!)` vor einer Zeile heißt Hinweis, `Fehler` heißt: erst beheben oder ausschalten, dann speichern. Lange Texte liest du, wenn du das Panel breiter ziehst.

## 3 Meine Fräser

![Meine Fräser](bilder/gui-werkzeuge.png)

Zu Beginn stehen hier gängige Größen. Markiere eine Zeile und drücke **Habe ich / nicht**: Das Plugin plant nur mit Fräsern, bei denen „ja“ steht.

- **Aus Katalog** ergänzt gängige Größen, **Neu** einen eigenen Fräser. Gefragt werden nur Nummer, Typ, Durchmesser und Schneiden.
- Die Nummer ist die **T-Nummer** im Programm und muss zu der an deiner Maschine passen.
- **Materialwerte** speichert eigene Drehzahlen und Vorschübe je Material.
- **CSV-Datei** speichert die Liste als `werkzeuge.csv`, etwa für Excel, und lädt sie wieder.

![Ein Fräser mit allen Einstellungen](bilder/gui-werkzeug.png)

Ob ein Fräser tief genug kommt, entscheiden diese Maße. Miss sie nach und trage sie unter **Mehr Einstellungen** ein:

![Die vier Maße](bilder/werkzeugmasse.svg)

## 4 Meine Maschine

Der Knopf **Meine Maschine** steht bei **Meine Fräser** und im Reiter **Profi**. Die Angaben gelten für alle Teile und Entwürfe.

![Meine Maschine](bilder/gui-maschine.png)

| Feld | Bedeutung |
| --- | --- |
| Vorschubeinheit | **Muss dieselbe sein wie in Estlcam**, siehe 5.1. Sonst fährt die Maschine 60-mal zu schnell oder zu langsam |
| Werkzeugwechsel | **M06**: Estlcam leitet den Wechsel ein. **M00**: Das Programm hält nur an, alles Weitere machst du selbst |
| Kleinste, größte Drehzahl | Grenzen deiner Spindel. Das Plugin bleibt darin und passt den Vorschub im selben Verhältnis an |
| Sicherheitshöhe | Höhe der Eilgänge über dem Rohteil. Höher als deine Spannmittel. Ein einzelnes Teil kann eine eigene haben, siehe 2.4 |
| Wechselhöhe | Höhe beim Wechsel. Mit Längensensor höher als der Sensor |
| Ausgang 1, 2 | Schaltet beim Fräsen etwa Absaugung oder Kühlung |

Entwürfe aus einer früheren Version hatten eigene Werte. Nach dem ersten Speichern von **Meine Maschine** gelten die neuen auch dort, von zwei
Sicherheitshöhen die größere. Beim nächsten **Programm speichern** nennt eine Meldung, was sich geändert hat.

## 5 Estlcam und die Fräse

Dieses Kapitel brauchst du einmal, bevor das erste Programm läuft. Beschrieben ist die Steuerung, die in Estlcam eingebaut ist. Die Namen der Felder stammen
aus der [Estlcam-Anleitung](https://www.estlcam.de/anleitung.php) und können je nach Version leicht abweichen.

![Aufbau von der Seite. Der Nullpunkt liegt wie voreingestellt vorne links auf der Oberseite des Rohteils](bilder/maschine.svg)

> **Zuerst ohne Fräser.** Nimm das Werkzeug aus der Spindel und halte Abstand, bis alles so läuft wie gewollt. Beim ersten Einschalten kann der
> Fräsmotor unerwartet anlaufen. Mit `Esc` hältst du die Maschine an, der Notaus muss in Reichweite sein.

### 5.1 Einheiten

In den **Grundeinstellungen** von Estlcam zählen für fremde Programme die beiden Felder **CNC Steuerung**:

| Feld in Estlcam | Wert | Im Plugin |
| --- | --- | --- |
| Längeneinheiten, CNC Steuerung | Millimeter | immer Millimeter |
| Vorschubeinheiten, CNC Steuerung | Millimeter je Minute | **Meine Maschine**, Vorschubeinheit **mm/min** |

Steht die Vorschubeinheit in Estlcam auf Millimeter je Sekunde, stelle unter **Meine Maschine** **mm/s** ein.

### 5.2 Steuerung und Achsen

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

### 5.3 Fräsmotor

| Feld unter **Fräsmotor** | Was hineingehört |
| --- | --- |
| Voreinstellung | Deinen Motor wählen, falls er in der Liste steht |
| Fräsmotor ein / ausschaltbar | Haken, wenn die Steuerung ihn schaltet |
| Drehzahl steuerbar | Haken, wenn die Steuerung die Drehzahl vorgibt |
| Beschleunigungszeit | Etwas mehr, als der Motor zum Hochlaufen braucht |
| Mindestdrehzahl, Maximaldrehzahl | Grenzen deines Motors |

Ohne steuerbare Drehzahl stellst du sie von Hand ein. Den Wert für jeden Schritt nennt das Einrichteblatt.

Trage dieselben Grenzen unter **Meine Maschine** ein. Große Bohrer wollen etwa 3000 U/min, viele Fräsmotoren drehen aber nie langsamer
als 8000. Das Plugin passt dann Drehzahl und Vorschub zusammen an.

### 5.4 Endschalter und Referenzfahrt

1. Unter **Digitale Eingänge** dem Eingang die Funktion **Endschalter** geben. Ist die Anzeige unter **An** rot, ohne dass der Schalter
   betätigt ist, den Haken bei **Inv** setzen. Blau heißt nicht ausgelöst.
2. Unter **Referenzfahrt** die Richtung jeder Achse wählen. Z fährt nach oben.
3. Im Steuerungsfenster auf das Haus klicken. Die Maschine sucht ihre Endschalter.
4. **Verfahrweg X, Y und Z** eintragen und **Wegbegrenzungen aktivieren**.

Ohne Endschalter geht es auch. Dann gibt es keine Wegbegrenzung und keinen festen Platz für Werkzeugwechsel oder Längensensor.

### 5.5 Ausgänge

Absaugung, Kühlung oder Druckluft hängen an den Ausgängen 1 und 2. Das Plugin schaltet sie mit `M08` bis `M11`: nach dem Anlauf der Spindel ein, vor jedem Wechsel und am Ende wieder aus.

1. Unter **Ausgänge** dem Ausgang 1 und dem Ausgang 2 einen Namen geben.
2. In der Kommandozeile `A1 an` und `A1 aus` eingeben. Schaltet das richtige Gerät? Für Ausgang 2 mit `A2` wiederholen.
3. **Autom. aus CNC Pause** und **Autom. aus CNC Ende** anhaken, wenn das Gerät dann stehen soll.

> **Netzspannung ist lebensgefährlich.** Die Ausgänge schalten nur ein Relais, nie das Gerät selbst. Den Anschluss von 230-V-Geräten macht eine
> Elektrofachkraft.

### 5.6 Werkzeuglängensensor

Er lohnt sich, sobald ein Programm mehr als einen Fräser braucht. Bei Sensoren mit drei Leitungen verlangt Estlcam den Typ **NPN**; einer vom Typ PNP
zerstört die Steuerung. Unter **Digitale Eingänge** bekommt der Eingang die Funktion **Werkzeuglängensensor**. Die Art der Messung wählst du unter
**Werkzeuglängensensor** im Feld **Modus**. Ältere Versionen haben dafür die Haken **Fester Z-Wert** und **Sensor auf fester Position**.

| Einsatz | So geht es | Nullpunkt im Plugin |
| --- | --- | --- |
| Lose auf dem Werkstück, mit eingetragener Höhe | Vor dem Start und nach jedem Wechsel aufstellen, darüberfahren und messen. Z stimmt sofort | **Oberseite**, wenn sie nicht überfräst wird. Bei **Unterseite** den Sensor auf die Opferplatte stellen |
| Lose auf dem Maschinentisch, ohne feste Höhe | Vor dem Start messen, dann Z am Werkstück nullen. Nach jedem Wechsel an derselben Stelle neu messen | beliebig |
| Fest montiert | Nach einer Referenzfahrt mittig über den Sensor fahren, Z ganz oben, und **Sensorposition speichern**. Vor dem Start messen, dann Z am Werkstück nullen. Nach jedem Wechsel neu messen | beliebig |

- **Höhe eintragen**: Gemeint ist die Höhe, bei der er auslöst, nicht seine Bauhöhe. Z auf dem Maschinentisch nullen, langsam auf den Sensor fahren, bis
  die Maschine stehen bleibt, und den Z-Wert ablesen.
- **Fest montiert**: Der erste Klick auf den Messknopf fährt zum Sensor, der zweite misst. Änderst du die Verfahrwege, die Position neu speichern.
- Prüfe die erste Messung mit viel Abstand zum Werkstück.

Für den Anfang empfiehlt die Estlcam-Anleitung einen losen Sensor: Er ist nie im Weg und braucht keine Referenzfahrt.

### 5.7 Nullpunkt setzen

Der Nullpunkt an der Maschine muss dort liegen, wo du ihn im Plugin gewählt hast. Das Einrichteblatt nennt die Stelle.

1. Rohteil parallel zu den Achsen spannen, darunter eine Opferplatte. Das Plugin fräst beim Ausschneiden 0,2 mm tiefer als das Teil und bohrt um die
   Bohrerspitze tiefer, mit 8 mm Durchmesser 2,6 mm. Den tiefsten Punkt nennt das Einrichteblatt, die Opferplatte muss dicker sein.
2. X und Y an der linken und der vorderen Kante des Rohteils antasten. Dabei steht die Mitte des Fräsers um den halben Durchmesser vor der Kante: Mit
   6 mm Durchmesser in der Kommandozeile `X=-3` und `Y=-3` eingeben. Das gilt für **Vorne links**. Bei **Mitte** setzt du X und Y in der Mitte des Rohteils auf null.
3. Z an der Fläche antasten und nullen, die du im Plugin gewählt hast: bei **Oberseite** oben auf dem Rohteil, bei **Unterseite** auf der Opferplatte. Nur
   ein Sensor mit eingetragener Höhe ersetzt das Nullen.
4. Kontrolle: `H20` fährt hoch, `XY` fährt über den Nullpunkt.

### 5.8 Ein Programm fahren

1. In Estlcam die Vorschubeinheit mit der im Programmkopf vergleichen.
2. Rohteil in der Größe aus dem Einrichteblatt spannen, Nullpunkt wie dort angegeben setzen.
3. Programm in Estlcam laden und in der Vorschau prüfen: Größe, Lage des Nullpunkts, Tiefe.
4. Einmal in der Luft fahren. Dafür muss der Nullpunkt höher liegen, die Achse nur hochzufahren genügt nicht: `AZ30` eingeben, dann `Z=0`. Die 30 mm
   müssen mehr sein als die größte Tiefe im Einrichteblatt und in den Z-Weg passen. Danach zurückstellen: `AZ0`, dann `Z=30`.
5. Dabei auf Spannmittel, Maschinentisch und Spannzange achten. Das Plugin kennt sie nicht.
6. Werkzeuge in der Reihenfolge des Einrichteblatts bereitlegen.

Vor dem allerersten Programm:

- [ ] Eine Strecke von 100 mm stimmt in X und Y, 20 mm in Z
- [ ] `Esc` und der Notaus halten die Maschine an
- [ ] Der Fräsmotor hat seine Drehzahl, bevor der Fräser ins Material fährt
- [ ] Ausgang 1 und 2 schalten die richtigen Geräte
- [ ] Der Vorschub im Steuerungsfenster passt zum `F` im Programm
- [ ] Ein Werkzeugwechsel in der Luft hält an, und Z stimmt danach

Beim ersten Programm den Vorschubregler weit herunterdrehen. Dann bleibt Zeit zum Eingreifen.

### 5.9 Werkzeugwechsel

Ein Wechsel steht am Anfang jeder Datei und überall, wo ein Schritt einen anderen Fräser braucht als der vorige.

**Nach jedem Wechsel muss die Länge des neuen Fräsers stimmen.** X und Y bleiben, wie sie sind.

- **Mit losem Sensor** aufstellen, von Hand darüberfahren und auf den Messknopf klicken. Dann den Sensor wegnehmen und erst danach fortsetzen: Die
  Spindel läuft sofort an. Auf dem Werkstück darf er nur stehen, solange diese Fläche nicht überfräst ist.
- **Mit fest montiertem Sensor** auf den Messknopf klicken. Fährt die Maschine erst hin und wartet, noch einmal klicken. Erst fortsetzen, wenn der
  Fräser den Sensor berührt hat.
- **Ohne Sensor** Z an derselben Fläche neu antasten wie am Anfang. Ist sie schon weggefräst, etwa nach **Oben abtragen**, warnt das Plugin. Dann den
  Nullpunkt auf die **Unterseite** legen und die Fläche antasten, auf der das Rohteil liegt: die Opferplatte, nie den Maschinentisch darunter.

Teste den ersten Wechsel in der Luft: Hält die Maschine an, steht die Spindel, und stimmt Z danach? Manche fremde Steuerung übergeht M06. Dann
**M00** wählen oder je Werkzeug eine Datei speichern.

## 6 Profi: einzelne Schritte

Im Reiter **Profi** legst du jeden Schritt selbst an oder änderst, was **Teil fräsen** geplant hat.

![Der Reiter Profi](bilder/gui-profi.png)

### 6.1 Überblick

So gehst du vor: **Rohteil und Nullpunkt** anlegen, dann die Schritte in der Reihenfolge, in der gefräst wird. Meist ist das Oberfläche, grobe Form, feine
Form, Taschen, Löcher, Fasen und zuletzt Ausschneiden. Danach **Ansehen** und **Programm speichern** wie in Kapitel 2.

| | Schritt | Wofür | Fräser | Ohne Auswahl |
| --- | --- | --- | --- | --- |
| <img src="../package/solidcraft-cnc/icons/face.svg" width="24" alt=""> | Oberfläche fräsen | Nimmt ab, was oben zu viel ist | Plan-, Schaft-, Torusfräser | das ganze Rohteil |
| <img src="../package/solidcraft-cnc/icons/pocket.svg" width="24" alt=""> | Tasche fräsen | Taschen, Stufen, kleine Durchbrüche | Schaft-, Torusfräser | alle |
| <img src="../package/solidcraft-cnc/icons/contour.svg" width="24" alt=""> | Ausschneiden | An Wänden entlang, mit Haltestegen | Schaft-, Torusfräser | Ausschnitte und Außenkontur |
| <img src="../package/solidcraft-cnc/icons/undercut.svg" width="24" alt=""> | Grat- und T-Nut | Gratnuten, Flanken von Gratleisten, T-Nuten, Aufhängelöcher | Schwalbenschwanz-, T-Nutfräser | alle, zu denen der Fräser passt |
| <img src="../package/solidcraft-cnc/icons/chamfer.svg" width="24" alt=""> | Kante anfasen | Modellierte Fasen und Senkungen | V-Fräser, Gravierstichel, Zentrierbohrer | alle mit passendem Winkel |
| <img src="../package/solidcraft-cnc/icons/drill.svg" width="24" alt=""> | Löcher bohren | Bohren oder nur zentrieren | Bohrer; Zentrierbohrer, V-Fräser | Löcher mit dem Durchmesser des Bohrers |
| <img src="../package/solidcraft-cnc/icons/rough.svg" width="24" alt=""> | Form grob fräsen | Räumt um freie Formen in Stufen | Schaft-, Torusfräser | das ganze Rohteil |
| <img src="../package/solidcraft-cnc/icons/parallel.svg" width="24" alt=""> | Form fein fräsen | Geneigte und gewölbte Flächen in parallelen Bahnen | Kugel-, Torusfräser | alle geneigten Flächen |

### 6.2 Was alle Schritte gemeinsam haben

Jeder Dialog zeigt zuerst nur das Nötigste. **Mehr Einstellungen** öffnet den Rest; ohne den Haken gelten die Vorgaben.

![Dialog eines Schritts](bilder/gui-operation.png)

- **Fräser**: **Automatisch** nimmt den größten deiner Fräser, der nichts stehen lässt und nirgends anstößt.
- **Flächen und Kanten** klickst du im Modell an. Ohne Auswahl nimmt der Schritt alles, was zu ihm passt.
- **Setup**: wozu der Schritt gehört, wenn es mehrere gibt.
- In der Vorschau ist **blau** Schnitt, **rot** Eintauchen und **gelb** Eilgang. Beim Bearbeiten ist sie zunächst aus: Haken bei **Vorschau** setzen.

Diese Felder unter **Mehr Einstellungen** kommen in mehreren Dialogen vor:

| Feld | Bedeutung |
| --- | --- |
| Name | Eigener Name in der Liste. Leer: wie der Knopf |
| Drehzahl, Vorschub, Eintauchvorschub | Drehzahl in U/min, Vorschübe in mm/min. 0: Wert des Fräsers für das Material. Eine eigene Zahl geht vor |
| Zustellung | Größte Tiefe je Durchgang. 0: Wert des Fräsers |
| Bahnabstand | Abstand der Bahnen in Prozent des Durchmessers. 0: Wert des Fräsers |
| Fräsrichtung | **Gleichlauf** oder **Gegenlauf**, für eine rechtsdrehende Spindel |
| Nur, was noch steht | Fährt nur, wo frühere Schritte etwas übrig gelassen haben, siehe 6.12 |
| Aufmaß Wand, Aufmaß Boden | Bleibt für einen späteren Schritt stehen |
| Durchfrästiefe | So weit geht es unter das Teil, voreingestellt 0,2 mm |
| Eintauchen: Art | **Rampe** taucht schräg ein, in Taschen als Helix. **Senkrecht** nur mit Fräsern, die über die Mitte schneiden |
| Rampenwinkel | Voreingestellt 3°. Flacher schont den Fräser |
| Ausgang 1, 2 | **An** oder **Aus** nur für diesen Schritt, sonst wie bei **Meine Maschine** |

Ist ein Loch kaum breiter als der Fräser, fehlt der Platz für eine Rampe. Er taucht dort senkrecht ein.

### 6.3 Rohteil und Nullpunkt

Legt ein neues Setup an: was gefräst wird, wie groß das Rohteil ist und wo der Nullpunkt liegt. Ein vorhandenes änderst du mit **Bearbeiten** in der Liste.

![Durchsichtiges Rohteil und Nullpunkt: X rot, Y grün, Z blau](bilder/setup.png)

| Feld | Bedeutung |
| --- | --- |
| Material | Wählt die Schnittwerte der Fräser |
| Rand ringsum | So weit geht das Rohteil auf jeder Seite über das Teil hinaus, voreingestellt 5 mm |
| Oben abtragen | Um so viel ist das Rohteil dicker als das Teil. Bei mehr als 0 brauchst du **Oberfläche fräsen** |
| Nullpunkt XY | Rohteil links vorne, Modell links vorne, Modell Mitte oder Modellursprung |
| Nullpunkt Z | Rohteil Oberseite, Modell Oberseite oder Unterseite |

Unter **Mehr Einstellungen**:

| Feld | Bedeutung |
| --- | --- |
| Oben ist | Richtung im Modell, die zur Spindel zeigt. Für die Unterseite meist **-Z** |
| Körper | Welche Körper gefräst werden. Leer: alle sichtbaren. Sie müssen gleich dick sein und auf einer Höhe liegen |
| Name | Auch Vorgabe für den Dateinamen |
| Sicherheitshöhe | Nur für dieses Teil, etwa über hohen Spannmitteln. 0: wie unter **Meine Maschine** |

### 6.4 Oberfläche fräsen

Nimmt ab, was unter **Oben abtragen** steht, und schafft eine ebene Fläche. Steht dort 0, gibt es nichts zu tun, und die Meldung sagt das.
Mit **Aufmaß Boden** bleibt etwas über der Oberseite stehen.

![Oberfläche fräsen](bilder/planen.png)

### 6.5 Tasche fräsen

Räumt Taschen, Stufen und kleine Durchbrüche. Inseln bleiben stehen. Seiten, die zum Rand offen sind, überfährt der Fräser.

| Feld | Bedeutung |
| --- | --- |
| Taschen | Böden, Wände oder Kanten anklicken. Leer: alle Taschen und kleinen Durchbrüche |
| Räumen: Art | **Normal** oder **Schonend (adaptiv)**, siehe unten |
| Schnittbreite | Nur bei Schonend: höchstens so viel Prozent des Durchmessers |

**Normal** räumt in versetzten Bahnen. **Schonend (adaptiv)** schält das
Material in schmalen, dafür tiefen Schnitten; der Fräser läuft nie lange im Vollen.

| Normal | Schonend (adaptiv) |
| --- | --- |
| ![Normal](bilder/tasche.png) | ![Schonend](bilder/adaptiv2d.png) |

Die **Schnittbreite** ist mit 15 % des Durchmessers voreingestellt. Zittert oder klingt es angestrengt, zuerst die Zustellung verkleinern, dann die
Schnittbreite. Beim Anschnitt und in engen Ecken ist die Last kurz höher, dort sinkt der Vorschub.

Ohne eigene Zustellung fräst Schonend dreimal so tief wie Normal, höchstens aber die Schneidenlänge. Es taucht immer mit einer Helix ein.

Dazu kommen Schlichten (6.14, nur bei Normal), Versatz (6.15), An- und Abfahrt (6.16) und freigefräste Innenecken (6.17).

### 6.6 Ausschneiden

Fährt an Wänden entlang: erst die Ausschnitte, zuletzt die Außenkontur.

![Ausschneiden mit Haltestegen](bilder/kontur.png)

| Feld | Bedeutung |
| --- | --- |
| Was | **Alles**, **Nur außen**, **Nur Ausschnitte** oder **Ausgewählte Konturen** |
| Konturen | Bei **Ausgewählte Konturen**: Wände oder untere Kanten anklicken |
| Haltestege | Anzahl je Kontur, gleichmäßig verteilt. 0: keine |
| Steghöhe | Ab der Unterseite des Teils, voreingestellt 2 mm |
| Stellen | Punkte, Kanten oder Wände anklicken, wo Stege stehen sollen. An dieser Kontur gilt die Anzahl dann nicht |
| Stegbreite | Voreingestellt 6 mm |

Hinter jedem Steg geht der Fräser auf einer Rampe wieder hinunter. Ohne Stege liegt das Teil nach dem letzten Durchgang lose, ebenso das Innere eines
Ausschnitts. Dann muss beides anders gehalten werden.

Schlichten, Versatz, An- und Abfahrt und Innenecken beschreiben 6.14 bis 6.17.

### 6.7 Grat- und T-Nut

Fräst, was unter einem Rand liegt: Gratnuten, die schrägen Flanken einer Gratleiste, T-Nuten und Aufhängelöcher. Du zeichnest Nut und Leiste im Modell
so, wie sie werden sollen. **Teil fräsen** macht den Schritt von selbst, wenn unter **Meine Fräser** ein passender Fräser steht, und nennt sonst, welcher
fehlt.

![Brett mit durchgehender und abgesetzter Gratnut und einer T-Nut: links das Modell, rechts das gefräste Teil](bilder/gratnut.png)

![Gratleiste, liegend gefräst: Der Fräser fährt an beiden Seiten des Grats entlang](bilder/gratleiste.png)

| Feld | Bedeutung |
| --- | --- |
| Nuten | Boden oder schräge Wand anklicken, auch neben dem Grat einer Leiste. Leer: alle, zu denen der Fräser passt |
| Manueller Versatz | Für die Passung, siehe 6.15. An der Leiste macht −0,05 mm den Grat insgesamt 0,1 mm schmaler, in der Nut macht es sie 0,1 mm breiter |

Der Fräser muss passen:

- **Schwalbenschwanz**: Der Flankenwinkel von Fräser und Modell muss auf 0,1° gleich sein, und die Schneide mindestens so lang, wie die Nut tief ist.
- **T-Nut**: Die Schneide darf höchstens so hoch sein wie der Hohlraum, und der Fräser muss weit genug über seinen Hals hinausragen. Ist der Hohlraum
  höher, fräst er in mehreren Lagen.
- Er darf nicht breiter sein als die Nut an ihrem Boden. Ist er schmaler, fährt er an beiden Wänden entlang.

So läuft es ab:

1. **Tasche fräsen** räumt zuerst die Öffnung mit einem Schaftfräser. Bei einer T-Nut ist das Pflicht, sonst steht dem Hals Material im Weg.
2. Der Schwalbenschwanz- oder T-Nutfräser fährt vom Rand des Rohteils her **seitlich** hinein und wieder hinaus. Dort darf keine Spannpratze stehen. In
   ein Aufhängeloch taucht er durch dessen Öffnung ein.

- Eine Gratnut fräst er in einem Zug auf voller Tiefe. In mehreren Lagen würde seine breite Spitze weiter oben in die Flanken schneiden.
- Das Ende einer abgesetzten Nut bleibt rund. Die Leiste dort kürzen oder runden.
- Eine Gratleiste braucht im Modell neben dem Grat eine Schulter, auf deren Boden der Fräser läuft. Ein Grat, der bis zur Unterseite reicht, geht nicht.
- Erst ein Probestück in Restholz fräsen und den Versatz danach einstellen.

### 6.8 Kante anfasen

Fräst Fasen und Senkungen, die im Modell vorhanden sind. Der Winkel des Fräsers muss passen: für 45° ein V-Fräser mit 90°.

![Kante anfasen](bilder/fase.png)

| Feld | Bedeutung |
| --- | --- |
| Kanten | Fasenflächen oder ihre Kanten anklicken. Leer: alle Fasen und Senkungen mit passendem Winkel |
| Spitzenüberstand | So weit läuft die Spitze unter der Fase, voreingestellt 0,5 mm. Die Spitze selbst schneidet schlecht |

### 6.9 Löcher bohren

Bohrt alle Löcher mit dem Durchmesser des Bohrers. Löcher ohne passenden Bohrer fräsen **Tasche fräsen** oder **Ausschneiden** mit einem dünneren Schaftfräser.

![Löcher bohren, Modell durchsichtig](bilder/bohren.png)

| Feld | Bedeutung |
| --- | --- |
| Löcher | Lochwände oder Kanten anklicken. Leer: alle mit passendem Durchmesser |
| Art | **Bohren**, oder **Zentrieren**: bohrt nur an, mit Zentrierbohrer oder V-Fräser |
| Spanbruchtiefe | Nach dieser Tiefe fährt der Bohrer zum Entspanen auf, voreingestellt 5 mm |
| Durchbohrtiefe | Unter das Teil, die Bohrerspitze kommt dazu |
| Zentriertiefe | Beim Zentrieren: Tiefe unter der Oberseite, voreingestellt 1 mm |

### 6.10 Form grob fräsen

Räumt rings um und über freien Formen in Stufen bis zur tiefsten Tasche oder Schräge und lässt ein Aufmaß für das feine Fräsen stehen. Was darunter
bleibt, nimmt **Ausschneiden**.

| Normal | Schonend (adaptiv) |
| --- | --- |
| ![Normal](bilder/schruppen.png) | ![Schonend](bilder/adaptiv3d.png) |
| Gleichmäßige Ebenen, wenige Bahnen, an Ecken oft im Vollen | Tiefe, schmale Schnitte, danach Stufen an Schrägen von unten nach oben |

| Feld | Bedeutung |
| --- | --- |
| Bereich | **Ganzes Rohteil** räumt auch rings um das Teil, **Nur über dem Modell** nicht |
| Räumen: Art, Schnittbreite | Wie bei **Tasche fräsen**, siehe 6.5 |
| Feine Zustellung | Nur bei Schonend: Höhe der Stufen an Schrägen. Kleinere Stufen lassen weniger für das feine Fräsen übrig |
| Unterkante verschieben | Endet höher (positiv) oder tiefer (negativ) als die tiefste Tasche oder Schräge |
| Aufmaß Wand, Aufmaß Boden | Voreingestellt 0,5 mm seitlich und 0,3 mm nach oben |

### 6.11 Form fein fräsen

Fräst geneigte und gewölbte Flächen mit Kugel- oder Torusfräser in parallelen Bahnen fertig.

![Form fein fräsen](bilder/parallel.png)

| Feld | Bedeutung |
| --- | --- |
| Bereich | **Geneigte Flächen** oder **Ganzes Modell** |
| Bahnabstand | Kleiner macht die Fläche glatter und dauert länger. 10 bis 15 % sind ein guter Anfang |
| Bahnwinkel | Richtung der Bahnen gegen die X-Achse |
| Aufmaß | Bleibt nach oben stehen |

An steilen Flächen quer zur Bahn bleiben höhere Rillen. Dort hilft ein kleinerer Bahnabstand oder ein anderer Bahnwinkel.

> **Zuerst grob fräsen.** Dieser Schritt fährt sofort auf die fertige Fläche, ohne Stufen. Steht dort noch viel Material, nennt das Plugin die Tiefe.
> Ist sie größer als die Schneidenlänge, lehnt es den Schritt ab. Dasselbe gilt für **Kante anfasen**, wenn über der Fase noch Material steht.

### 6.12 Reste fräsen

Ein großer Fräser ist schnell, kommt aber nicht überall hin. Der Knopf **Reste fräsen** sucht, was nach allen Schritten noch steht, und ergänzt
Schritte mit kleineren deiner Fräser an der richtigen Stelle. Steht nichts mehr, macht er runde Innenecken mit einem dünneren Fräser enger.

Von Hand geht es so: einen zweiten Schritt mit dem kleinen Fräser anlegen und **Nur, was noch steht** einschalten. Den Haken gibt es bei Tasche fräsen,
Ausschneiden, Form grob fräsen und Form fein fräsen. **Schonend** rechnet immer so.

![Der 6-mm-Fräser fährt nur noch die zwei Löcher, in die der 8-mm-Fräser nicht passte](bilder/rest.png)

Ändert sich ein früherer Schritt, werden die späteren neu berechnet.

### 6.13 Fräser tauschen

Gibt mehreren Schritten auf einmal einen anderen Fräser.

| Feld | Bedeutung |
| --- | --- |
| Schritte | Die Auswahl in der Liste, alle, ein einzelner, oder überall dort, wo ein bestimmter Fräser verwendet wird |
| Neuer Fräser | Einer aus **Meine Fräser**, oder **Automatisch**: je Schritt der größte, der nichts stehen lässt |

Passt der neue bei einem Schritt nicht, bleibt alles, wie es war, und die Meldung nennt den Grund. Lässt er mehr stehen als der alte, sagt sie das auch.

Der Entwurf behält eine Kopie jedes verwendeten Fräsers. Änderungen unter **Meine Fräser** kommen erst mit **Neu berechnen** an.

### 6.14 Schruppen und Schlichten

**Tasche fräsen** und **Ausschneiden** haben das Feld **Bearbeitung**:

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

### 6.15 Versatz für Passungen

**Manueller Versatz** verschiebt die Bahn: positiv vom Teil weg, negativ ins Teil hinein. Damit wird eine Passung lockerer oder fester, ohne das
Modell zu ändern. Beispiel: −0,1 mm an einem runden Ausschnitt macht ihn im Durchmesser 0,2 mm größer. Ins Teil hinein sind höchstens 80 % des
Fräserradius erlaubt; die Kollisionsprüfung rechnet den Versatz ein.

### 6.16 An- und Abfahrt

![Ausschneiden mit gewähltem Startpunkt, Anfahrt im Bogen, Abfahrt in einer Geraden und zwei Stegen an angeklickten Stellen](bilder/anfahrt.png)

Anfahrt und Abfahrt werden getrennt gewählt:

| Art | Weg zur Wand |
| --- | --- |
| Automatisch | Beim Schlichten ein Bogen, beim Schruppen einer Kontur direkt auf der Bahn |
| Bogen | Viertelkreis oder ein anderer **Winkel**, mit eigenem Radius |
| Gerade | Eine Gerade: 0° tangential, 90° senkrecht zur Wand |
| Punkt | Gerade von oder zu einem angeklickten Punkt, zum Beispiel aus einem vorgebohrten Loch |
| Keine | Direkt auf der Bahn |

- **Startpunkt** (nur Ausschneiden): Punkt, Kante oder Wand anklicken, wo die Bahn beginnt. Leer: Mitte der längsten Seite.
- **Automatischer Radius**: Größe des Bogens bei **Automatisch**, voreingestellt 1 mm. Wo kein Platz ist, wird er kleiner.
- **Überlappung**: So weit läuft die Bahn über ihren Anfang hinaus. Das glättet die Stelle, an der sie beginnt.
- Liegt der Startpunkt an einem Haltesteg, beginnt die Bahn daneben.
- Eine Anfahrt bis 0,3 mm Länge ist zu kurz für eine Rampe. Sie entfällt, und der Fräser taucht entlang der Wand ein.
- Reicht der Platz nicht oder steht dort noch Material, wird der Bogen kleiner. Ein Schlichtgang taucht nur dort ein, wo schon geschruppt ist.

### 6.17 Innenecken freifräsen

Ein runder Fräser lässt in jeder Innenecke eine Rundung stehen. Ein scharfkantiges Gegenstück, etwa ein Zapfen oder eine Zinke, passt dann nicht
hinein. Beim Freifräsen fährt der Fräser an der Ecke schräg weiter, bis er ihre Spitze erreicht, und wieder zurück.

![Blick von oben auf die Ecke einer Tasche. Blau: die Bahn des Fräsers](bilder/freifraesen.svg)

![Taschen mit freigefrästen Innenecken. Die spitze Ecke mit 30° liegt außerhalb des Winkelbereichs](bilder/ecken.png)

| Feld | Bedeutung |
| --- | --- |
| Freifräsen | **Keine**, **Alle Innenecken** im Winkelbereich oder **Gewählte Ecken** |
| Kleinster, größter Winkel | Welche Ecken gemeint sind, voreingestellt 45° bis 135° |
| Ecken | Senkrechte Kante oder Eckpunkt anklicken. Der Winkelbereich gilt hier nicht |

- Der Fräser schneidet dabei absichtlich etwas in beide Wände. Je kleiner er ist, desto weniger: an einer 90°-Ecke 0,9 mm mit 6 mm Durchmesser,
  0,4 mm mit 3 mm. Bei spitzen Ecken ist es mehr.
- Trifft er dabei durch eine dünne Wand oder in die Wand einer Tasche darüber, warnt das Plugin und nennt die Stelle. Die **Automatik** nimmt dann
  einen kleineren Fräser. Ein Rest ab 0,1 mm Wandstärke gilt als stehen geblieben, dünne Wände also trotzdem mit **Ansehen** prüfen.
- Verrundete Ecken werden nur freigefräst, wenn ihr Radius kleiner ist als der des Fräsers.
- Tiefe Ecken fräst er in Stufen der normalen Zustellung, auch wenn die Wand in einem Zug geschlichtet wird.
- Ein Haltesteg in der Ecke bleibt stehen. Mit **Nur schruppen** bleiben die Ecken für das Schlichten.

### 6.18 Fräser anlegen

**Aus dem Katalog** übernimmt gängige Größen, einzeln oder alle eines Typs. **Eigener Fräser** öffnet ein leeres Formular:

| Feld | Bedeutung |
| --- | --- |
| Nummer | T-Nummer im Programm, wie an der Maschine |
| Typ | Schaftfräser, Torusfräser, Kugelfräser, V-Fräser, Gravierstichel, Planfräser, Bohrer, Zentrierbohrer, Schwalbenschwanzfräser oder T-Nutfräser |
| Durchmesser | Größter Durchmesser der Schneide |
| Eckenradius | Nur Torusfräser |
| Spitzenwinkel, Spitzenbreite | Nur V-Fräser, Gravierstichel und Zentrierbohrer. Der Winkel ist der ganze, nicht der halbe |
| Flankenwinkel | Nur Schwalbenschwanzfräser: Neigung **einer** Seite zur Achse. Nennt der Hersteller den ganzen Winkel, die Hälfte eintragen |
| Halsdurchmesser | Nur Schwalbenschwanz- und T-Nutfräser: dickste Stelle über der Schneide, so weit sie in die Nut kommt. Am eigenen Fräser nachmessen, auch bei Fräsern aus dem Katalog |
| Schneiden | Anzahl |
| Schneidenlänge, Schaftdurchmesser, Ausspannlänge | Siehe Bild in Kapitel 3. Davon hängt ab, wie tief der Fräser kommt |
| Schnittwerte ohne Materialwahl | Gelten, wenn im Setup kein Material gewählt ist |
| Hersteller, Artikelnummer, Bemerkung | Freier Text für dich |

**Materialwerte** unter **Meine Fräser** speichert je Fräser und Material eigene Werte für Drehzahl, Vorschub, Eintauchvorschub, Zustellung und
Bahnabstand.

**Fräserliste als CSV-Datei** schreibt `werkzeuge.csv` in den Ordner `werkzeuge` oder liest sie ein. Beim Laden ersetzt sie Fräser mit gleicher Nummer, die
anderen bleiben.

## 7 Meldungen und Abhilfe

Die meisten Meldungen nennen die Lösung gleich mit. Diese brauchen mehr Erklärung:

| Meldung | Abhilfe |
| --- | --- |
| Innenecken bleiben rund … | Ein runder Fräser kann keine scharfe Ecke. **Reste fräsen** macht sie enger. Muss ein kantiges Gegenstück hinein, die Ecken freifräsen, siehe 6.17 |
| Nicht fertig gefräst: … | Dort passt keiner deiner Fräser. Den genannten anlegen und **Reste fräsen** drücken |
| … ist zu kurz, nötig sind … mm | Nennt die Meldung die Ausspannung: weiter ausspannen und die **Ausspannlänge** anpassen. Nennt sie die Schneide, hilft nur ein Fräser mit längerer Schneide |
| Kollisionsprüfung: … streift der Schaft | Der Schaft ist dicker als die Schneide. Fräser mit längerer Schneide wählen |
| Auf Höhe Z0 ist dann keine Fläche … | Mit einem Längensensor auf dem Maschinentisch messen oder den Nullpunkt auf die Unterseite legen, siehe 5.6 |
| fräst bis … tief in volles Material | Zuerst **Form grob fräsen**, bei Fasen **Oberfläche fräsen** |
| Nicht als vorhanden markiert: … | Ein Schritt braucht einen Fräser, den du nicht hast. **Fräser tauschen** oder **Teil fräsen** neu planen lassen |
| T1 ist … nicht dasselbe Werkzeug | Der Fräser wurde geändert. **Neu berechnen** drücken |
| … gehört zu einem anderen Entwurf | Anderen Dateinamen eingeben oder **Vorhandene ersetzen** einschalten |
| gewählte Stelle(n) gehören zu keiner fräsbaren Kontur | Das Modell hat sich geändert. Schritt bearbeiten und neu auswählen |
| Es ist kein Material mehr da … | Frühere Schritte haben schon alles abgetragen. Schritt löschen oder Reihenfolge ändern |
| Unter dem Rand nicht gefräst: … | Für die Grat- oder T-Nut fehlt ein Fräser. Die Meldung nennt Winkel, Durchmesser und Schneidenlänge, siehe 6.7 |
| Über der Schneide stehen … im Weg des Halses | Zuerst mit **Tasche fräsen** die Öffnung der Nut fräsen |
| der Fräsweg wäre länger als 900 m | Größerer Fräser oder größere Zustellung |
| used all 30,000 ms of guest time | Die Berechnung dauert zu lange. Bahnabstand größer wählen oder die Körper auf zwei Setups verteilen |
| it asks for … fuel, and plugins may use … | Der höhere Rechenaufwand ist nicht freigegeben. Neu installieren und zustimmen |

## 8 Grenzen

- **Spannmittel, Maschinentisch und Spannzange** kennt das Plugin nicht.
- **Alle Körper** eines Setups müssen gleich dick sein und auf einer Höhe liegen. Liegen sie dichter beisammen, als der Fräser dick ist, lassen sie sich nicht
  ausschneiden.
- **Unterkanten** wie Fasen fräst es von oben nicht, Hinterschnitte nur als Grat- und T-Nut (6.7). Haltestege werden dort um so viel höher, wie die Unterkante zurückspringt.
- **Viele Löcher**: 300 runde Löcher in einer Platte gehen. Kommen große Rundungen oder freie Formen dazu, kann das Plugin ein Teil ablehnen, weil es zu grob würde.
- **Reste** unter 0,05 mm zählen nicht. Das Raster ist 0,25 mm fein, bei großen Rohteilen gröber.
- **Teil fräsen** wählt die Fräser nach geschätzter Laufzeit und mit wenigen Wechseln. Der schnellste Plan ist es nicht immer.
- Es fehlen: Z-Ebenen-Schlichten, Gewindefräsen, Gravieren von Linien und Schrift, 4. und 5. Achse.
- Programme mit mehr als 20 000 Bewegungen kommen in mehreren Dateien. Der Reihe nach laufen lassen.

### Was Estlcam liest

- Nur `G00` bis `G03`, `M03`, `M05`, `M06` oder `M00` und für die Ausgänge `M08` bis `M11`, ein Befehl je Zeile
- Absolute Koordinaten in mm, `F` in der Einheit aus **Meine Maschine**
- Bögen mit `I` und `J` ab dem Startpunkt, nie ein ganzer Kreis in einem Stück. Beim Eintauchen bewegt sich `Z` im Bogen mit
- Der Werkzeugwechsel hat die Form `M06 T3 (Name)`. Eine Nummer darf nie für zwei verschiedene Fräser stehen, sonst schreibt das Plugin nichts
