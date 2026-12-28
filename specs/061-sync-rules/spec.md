# Feature Specification: Sync-Regeln

**Feature Branch**: `061-sync-rules`

**Created**: 2026-10-26

**Status**: Implemented (open: T069 Android and platform check, T072 hand check on two devices, T073 final pass)

**Input**: User description: "Sync-Regeln (Spec 061): Regeln pro Gerät, die zwei Orte des Dateibrowsers
einseitig oder beidseitig gleich halten. Grundlage ist das abgestimmte Design
docs/plans/2026-10-26-sync-rules-design.md (alle Entscheidungen dort sind vom Betreiber bestätigt).
Ersetzt den Entwurf 025, baut auf 056 auf (andere eigene Geräte erscheinen dort als Quelle); schließt
Kontakt-Freigaben, Hintergrunddienst und eigene Verschlüsselung der Regel aus."

## Begriffe

- **Dateibrowser**, **Quelle**, **Transfer**, **Agent**, **Agent-Berechtigung**, **eigene Daten von
  HaexVault**: wie in Spec 044. **Speicher**: wie in den Specs 038 und 050. **Verschlüsselter Ordner**: wie
  in Spec 048. **Geräte-Dateizugriff** und **Gerät der Vault**: wie in Spec 056.
- **Ort**: ein Ordner einer Quelle des Dateibrowsers: ein lokaler Ordner, ein Ordner auf einem anderen
  eigenen Gerät (Spec 056), ein Ordner in einem S3-, WebDAV- oder SFTP-Speicher oder ein entsperrter
  verschlüsselter Ordner. Ein Ort einer fremden Vault (empfangene Dateifreigabe) ist kein Ort im Sinne
  dieser Spec.
- **Sync-Regel**: die Zuordnung zweier Orte, **Quellort** und **Zielort**, mit **Richtung**, **Löschmodus**
  und **Intervall**.
  Sie gehört dem Gerät, auf dem der Nutzer sie anlegt, und läuft nur dort. Sie wird nicht auf andere
  Geräte synchronisiert.
- **Richtung**: **einseitig** (vom Quellort zum Zielort) oder **beidseitig**. Auch bei einer beidseitigen
  Regel heißen die Orte Quellort und Zielort; im Quellort liegt die Ausnahmedatei. Die Oberfläche nennt sie
  kurz „Quelle“ und „Ziel“.
- **Abgleich**: ein Durchlauf einer Regel. Er vergleicht beide Orte mit dem **Stand** und bringt sie
  gemäß Richtung in Übereinstimmung.
- **Stand**: was HaexVault zu einer Regel vom letzten erfolgreichen Abgleich je Datei weiß (relativer Pfad,
  Größe und Änderungszeit auf beiden Seiten). Aus dem Vergleich mit dem Stand folgt, was seitdem neu,
  geändert, verschoben oder gelöscht ist. Die Änderungszeit einer Seite wird nur mit dem Stand
  derselben Seite verglichen, nie mit der Uhr einer anderen.
- **Plan**: die Liste der Schritte, die ein Abgleich ausführen würde (kopieren, verschieben, löschen,
  Konfliktkopie), bevor er etwas ändert.
- **Konfliktkopie**: das Ergebnis einer Datei, die seit dem letzten Abgleich auf beiden Seiten geändert
  wurde. Die Version mit der neueren Änderungszeit behält den Namen; die ältere wird als eigene Datei
  `Name (Konflikt Gerätename Datum).Endung` daneben abgelegt, auf beiden Seiten.
- **Löschmodus**: **Spiegeln**, **Behalten** oder **Nachfragen**: was mit einer Datei geschieht, die
  auf einer Seite gelöscht wurde.
- **Regel-Papierkorb**: der Ordner `.haex-trash` im Ort, in den eine gespiegelte Löschung wandert,
  wenn der Ort keinen Papierkorb des Systems hat.
- **Ausnahmedatei**: die Datei `.haex-ignore` im Wurzelordner eines Orts. Sie nennt je Zeile ein
  **Ausnahmemuster** in der Schreibweise von `.gitignore` (`#` Kommentar, `*`, `**`, `/` am Ende für
  Ordner, `!` hebt auf). Eine Datei oder ein Ordner, auf den ein Muster zutrifft, ist **ausgenommen**
  und wird nicht abgeglichen. Unterordner haben keine eigene Ausnahmedatei.
- **Feste Ausnahmen**: was eine Regel immer ausnimmt, auch ohne Ausnahmedatei: `.haex-trash`, die
  temporären Kopierdateien der Regel und Systemmüll (`.DS_Store`, `Thumbs.db`, `desktop.ini`).
- **Lauf-Protokoll**: die Liste der letzten Abgleiche einer Regel. Je Lauf stehen dort Beginn, Dauer,
  Ergebnis, Zähler (kopiert, verschoben, gelöscht, Konflikte, Fehler) und je Datei Pfad, Aktion und Seite.
  Wie viele Läufe je Regel erhalten bleiben, stellt der Nutzer im Bereich „Sync-Regeln“ des
  Dateibrowsers unter „Einstellungen“ ein (**Protokolltiefe**, Vorgabe 10).
- **Regelstatus**: der Zustand einer Regel: **aktiv**, **läuft**, **wartet** (ein Ort ist nicht
  erreichbar), **Fehler**, **pausiert** oder **HaexVault nicht aktiv**.

## Beziehung zu bestehenden Specs

- **Design**: [`docs/plans/2026-10-26-sync-rules-design.md`](../../docs/plans/2026-10-26-sync-rules-design.md)
  hält die Entscheidungen, das Modell, den Ablauf und den Testansatz fest.
- **Spec 025** (Dateisync zwischen eigenen Geräten): entfällt. Diese Spec ersetzt den Entwurf, der noch
  auf Spaces, Dateiindex und verschlüsselten Objekten beruhte. 025 ist mit dem letzten Umsetzungsschritt
  gelöscht; Verweise in anderen Dokumenten zeigen auf diese Spec.
- **Spec 056** (Dateizugriff und Dateifreigaben): liefert den Zugriff auf andere eigene Geräte. Ein
  eigenes Gerät ist dort eine Quelle wie ein Speicher; diese Spec braucht deshalb keinen eigenen
  Transport. Ein Gerät, dessen Schalter „Geräte-Dateizugriff“ aus ist, ist als Ort nicht erreichbar.
- **Spec 044** (Dateibrowser): liefert Quellen, Ordnerwahl, Transfers, Papierkorb und die Regeln für
  Agents und die eigenen Daten von HaexVault. Die Oberfläche der Regeln sitzt im Dateibrowser.
- **Specs 038 und 050** (Speicher): Speicher als Ort. Zugangsdaten bleiben auf dem Gerät, das die Regel
  ausführt.
- **Spec 048** (verschlüsselte Ordner): Wer Inhalte verschlüsselt beim Anbieter ablegen will, wählt
  einen verschlüsselten Ordner als Ort. Eine eigene Verschlüsselung der Regel gibt es nicht.
- **Spec 024** (Sync der eigenen Geräte): Regeln werden nicht über sie synchronisiert.
- **Spec 057** und **Spec 060**: nicht berührt. Fremde Vaults sind kein Ort.
- Der **Hintergrunddienst** (Android-Vordergrunddienst, Autostart auf dem Desktop) ist eine eigene,
  spätere Spec. Diese Spec setzt ihn nicht voraus.

## Clarifications

### Session 2026-10-26 (Brainstorming mit dem Betreiber)

- Q: Welche Orte darf eine Regel verbinden? → A: Jeden Ort, den der Dateibrowser zeigt (lokal, eigene
  Geräte, S3, WebDAV, SFTP, verschlüsselte Ordner). Freigaben von Kontakten sind ausgeschlossen, weil
  Abgleich und Entziehen kollidieren.
- Q: Welches Gerät führt eine Regel aus? → A: Genau eines, das, auf dem sie angelegt wurde. Die Regel
  wird nicht synchronisiert; die Gegenseite wird über den Zugriff aus 056 erreicht. Es gibt keinen
  geteilten Dateiindex.
- Q: Was passiert bei gleichzeitiger Änderung beidseitig? → A: Konfliktkopie. Wurde eine Datei auf einer
  Seite geändert und auf der anderen gelöscht, bleibt die geänderte und wird zurückkopiert.
- Q: Wie werden Löschungen behandelt? → A: Pro Regel Spiegeln, Behalten oder Nachfragen. Vorgabe:
  Spiegeln bei beidseitig, Behalten bei einseitig.
- Q: Wann läuft eine Regel? → A: Solange HaexVault mit entsperrter Vault läuft. Auslöser: Dateiwächter auf
  lokalen Ordnern, Intervall für entfernte Orte (Vorgabe 15 Minuten), „Jetzt abgleichen“. Der
  Hintergrunddienst ist eine eigene Spec.
- Q: Wie wird beim Anbieter verschlüsselt? → A: Gar nicht durch die Regel; der Nutzer wählt einen
  verschlüsselten Ordner (048) als Ort.
- Q: Wie erkennt HaexVault Änderungen und Verschiebungen? → A: Größe und Änderungszeit gegen den Stand
  derselben Seite. Eine verschwundene und eine neue Datei mit gleicher Größe und Änderungszeit sind eine
  Verschiebung. Eine Prüfsumme nur für nicht eindeutige Kandidaten und zur Kontrolle nach dem Kopieren.

### Session 2026-10-26 (Klärung)

- Q: Was passiert beim ersten Abgleich, wenn beide Orte schon gleichnamige Dateien haben? → A: Eine
  Prüfsumme je gleichnamiger Datei mit gleicher Größe; gleich wird ohne Kopieren übernommen, verschieden
  wird eine Konfliktkopie.
- Q: Dürfen Regeln Dateien ausnehmen? → A: Ja, mit einer Ausnahmedatei `.haex-ignore` im Wurzelordner
  eines Orts (Schreibweise von `.gitignore`), dazu feste Ausnahmen. Die Oberfläche der Sync-Regeln
  bearbeitet diese Datei; sie ist die einzige Quelle der Muster. Die Datei wird wie jede Datei
  abgeglichen; angewendet wird die Vereinigung der Muster beider Seiten. Nachträglich ausgenommene
  Dateien bleiben an beiden Orten unberührt.
- Q: Gilt nach langer Pause eines Orts eine Schwelle für Löschungen? → A: Nein. Jede Regel gleicht
  nach dem Stand ab, egal wie alt er ist; der Schutz vor Massenlöschen bleibt bei FR-022 (leerer oder
  fehlender Ort) und beim Löschmodus „Nachfragen“.
- Q: Wie nachvollziehbar ist, was ein Abgleich getan hat? → A: Zähler plus Dateiliste der letzten Läufe
  je Regel (Lauf-Protokoll); ältere werden verworfen. Wie viele Läufe, stellt der Nutzer im Bereich
  „Sync-Regeln“ des Dateibrowsers über die Schaltfläche „Einstellungen“ neben „Neue Regel“ ein,
  Vorgabe 10 (geändert 2026-11-01: vorher ein Menüpunkt der Einstellungen). Aus einer gespiegelten Löschung führt ein Eintrag
  zum Papierkorb-Ort.
- Q: Dürfen zwei Geräte Regeln für denselben Ort haben? → A: Ja, ohne Abstimmung. Regeln verschiedener
  Geräte sind unabhängig, Ketten wie Laptop↔Telefon und Telefon↔NAS sind möglich. Schutz bieten der
  Papierkorb bei „Spiegeln“ und die Konfliktkopie.

### Session 2026-10-27

- Q: Darf eine Regel aus einem verschlüsselten Ordner entschlüsselt auf ein anderes Gerät oder in einen normalen
  Ordner spiegeln? → A: Ja, wenn der Nutzer beim Anlegen zustimmt (FR-030a); etwa für einen verschlüsselten Ordner auf
  einem exponierten Gerät, dessen Inhalt auf ein anderes eigenes Gerät soll.

### Session 2026-10-29

- Q: Wo stehen die Regeln, wenn es viele sind? → A: Nicht in einem Dialog, sondern als Liste im Panel des
  Dateibrowsers, aufgebaut wie eine Ordneransicht (FR-047). Der Dialog bleibt für „Neue Regel“.
- Q: Wie heißen die beiden Orte einer Regel? → A: Quelle und Ziel statt A und B, auch bei einer beidseitigen
  Regel. Eine einseitige Regel kopiert immer von der Quelle zum Ziel; „B → A“ gibt es nicht mehr, auch nicht
  für Agents.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Einen Ordner einseitig sichern (Priority: P1)

Anna möchte, dass ihr Ordner `Fotos` auf dem Laptop laufend in ihren S3-Speicher gesichert wird. Im
Dateibrowser wählt sie „Sync-Regeln“ und „Neue Regel“, wählt `Fotos` als Quelle und einen Ordner im
Speicher als Ziel, die Richtung „Quelle → Ziel“ und lässt den Löschmodus auf der Vorgabe „Behalten“. Nach dem
ersten Abgleich liegen alle Fotos im Speicher. Macht sie danach neue Fotos, erscheinen sie dort ohne
weiteres Zutun, solange HaexVault läuft. Löscht sie ein Foto auf dem Laptop, bleibt es im Speicher.

**Why this priority**: Das ist der einfachste und häufigste Fall und legt Regelmodell, Stand,
Abgleichsplan und Übertragung an, auf denen alles Weitere aufbaut.

**Independent Test**: Zwei lokale Ordner als Orte, einseitige Regel. Dateien anlegen, ändern, löschen
und umbenennen; nach jedem Abgleich den Zielort prüfen.

**Acceptance Scenarios**:

1. **Given** ein Ordner mit Dateien und ein leerer Zielort, **When** Anna die Regel anlegt und
   abgleicht, **Then** liegen danach alle Dateien und Unterordner mit gleichen Namen im Zielort.
2. **Given** eine bestehende Regel, **When** Anna eine neue Datei in den Quellort legt, **Then** liegt
   sie nach dem nächsten Abgleich im Zielort.
3. **Given** eine bestehende Regel, **When** Anna eine Datei im Quellort ändert, **Then** ersetzt die
   neue Version im Zielort die alte.
4. **Given** der Löschmodus „Behalten“, **When** Anna eine Datei im Quellort löscht, **Then** bleibt sie
   im Zielort, und ein späterer Abgleich kopiert sie nicht erneut.
5. **Given** eine einseitige Regel, **When** jemand eine Datei im Zielort ändert, **Then** überschreibt
   der Abgleich sie nicht; HaexVault meldet die Abweichung im Regelstatus.
6. **Given** ein Abgleich, der mittendrin abbricht, **When** er neu startet, **Then** setzt er sauber
   fort, und im Zielort liegt keine halbe Datei als fertig.
7. **Given** ein Zielort in einem verschlüsselten Ordner, **When** die Regel läuft, **Then** liegt der
   Inhalt beim Anbieter verschlüsselt, und die Regel braucht dafür keine eigene Einstellung.

---

### User Story 2 - Zwei Orte beidseitig gleich halten (Priority: P1)

Anna hat den Ordner `Arbeit` auf dem Laptop und auf dem Telefon. Auf dem Laptop legt sie eine Regel
„beidseitig“ zwischen dem lokalen `Arbeit` und `Arbeit` des Telefons an (erreichbar über den
Geräte-Dateizugriff aus 056). Was sie auf einer Seite hinzufügt, ändert oder löscht, erscheint nach dem
nächsten Abgleich auf der anderen. Haben sich dieselbe Datei auf beiden Seiten verändert, gehen beide
Versionen erhalten, die ältere als Konfliktkopie.

**Why this priority**: Das ist der Kern von „dauerhaft zwischen zwei Geräten synchron halten“ und
braucht die Konfliktbehandlung, die das Vertrauen in einen Abgleich ausmacht.

**Independent Test**: Zwei lokale Ordner, Regel „beidseitig“. Auf beiden Seiten Dateien anlegen, ändern,
umbenennen und löschen, auch dieselbe Datei auf beiden Seiten; nach dem Abgleich beide Seiten prüfen.

**Acceptance Scenarios**:

1. **Given** zwei Orte mit jeweils eigenen neuen Dateien, **When** die Regel abgleicht, **Then** haben
   beide danach alle Dateien.
2. **Given** eine Datei, die nur auf einer Seite geändert wurde, **When** die Regel abgleicht, **Then**
   gewinnt diese Version auf beiden Seiten.
3. **Given** dieselbe Datei auf beiden Seiten verschieden geändert, **When** die Regel abgleicht,
   **Then** behält die Version mit der neueren Änderungszeit den Namen, die andere liegt als
   `Name (Konflikt Gerätename Datum).Endung` daneben, und beide Seiten haben beide Dateien.
4. **Given** eine Datei, die auf einer Seite gelöscht und auf der anderen geändert wurde, **When** die
   Regel abgleicht, **Then** bleibt die geänderte Datei und wird auf die Seite zurückkopiert, auf der
   sie fehlt.
5. **Given** eine Datei, die auf einer Seite umbenannt oder in einen anderen Unterordner verschoben
   wurde, **When** die Regel abgleicht, **Then** wird sie auf der anderen Seite ebenso verschoben statt
   gelöscht und neu kopiert.
6. **Given** der Löschmodus „Spiegeln“, **When** Anna auf einer Seite eine Datei löscht, **Then** landet
   sie auf der anderen Seite im Papierkorb des Systems, sonst im Regel-Papierkorb, nicht endgültig
   gelöscht.
7. **Given** beide Orte enthalten schon viele gleichnamige Dateien, von denen die meisten gleichen
   Inhalt haben, **When** der erste Abgleich läuft, **Then** übernimmt HaexVault die gleichen ohne Kopieren
   und legt nur für die tatsächlich verschiedenen Konfliktkopien an.
8. **Given** der Laptop führt die Regel aus und das Telefon ist aus, **When** der Abgleich fällig ist,
   **Then** steht die Regel auf „wartet“ ohne Fehler, und der Abgleich läuft nach, sobald das Telefon
   erreichbar ist.

---

### User Story 3 - Löschungen und Konflikte unter Kontrolle behalten (Priority: P2)

Anna will nie versehentlich Daten verlieren. Bei einer Regel mit dem Löschmodus „Nachfragen“ erscheinen
zu löschende Dateien im Regelstatus als Liste; sie bestätigt oder verwirft sie. Ist ein Ort plötzlich
leer, weil ein Laufwerk fehlt, löscht HaexVault nichts, sondern meldet „Ort nicht erreichbar“.

**Why this priority**: Der Schutz vor Massenlöschen entscheidet, ob jemand einer dauerhaften Regel
traut. Er ist dennoch nachrangig gegenüber dem Abgleich selbst.

**Independent Test**: Regel mit „Nachfragen“ und Löschung auf einer Seite; Ort unterbrechen (Ordner
entfernen oder Gerät aus); prüfen, dass nichts gelöscht wird.

**Acceptance Scenarios**:

1. **Given** der Löschmodus „Nachfragen“, **When** Dateien auf einer Seite gelöscht wurden, **Then**
   listet der Regelstatus sie mit der Zahl der betroffenen Einträge, und der Abgleich löscht erst nach
   Bestätigung; Verwerfen kopiert die Datei zurück oder behält sie nach Wahl.
2. **Given** ein Ort, der leer listet oder dessen Wurzelordner fehlt, **When** die Regel abgleicht,
   **Then** bricht der Abgleich mit „Ort nicht erreichbar“ ab und löscht oder überschreibt nichts.
3. **Given** eine Datei, die nicht kopiert werden kann (gesperrt, kein Platz, Netz weg), **When** die
   Regel abgleicht, **Then** läuft der Rest weiter; die Datei steht mit Grund im Regelstatus und wird
   beim nächsten Abgleich erneut versucht.
4. **Given** einen Konflikt, **When** Anna den Regelstatus öffnet, **Then** sieht sie die Konfliktkopien
   und kann sie dort öffnen.

---

### User Story 4 - Regeln anlegen, ansehen und verwalten (Priority: P2)

Anna findet im Dateibrowser den Bereich „Sync-Regeln“ mit allen Regeln dieses Geräts: Name, beide Orte,
Richtung, Status und Zeitpunkt des letzten Abgleichs. Sie legt eine Regel mit zwei Ortswählern an,
sieht vor dem ersten Abgleich eine Vorschau des Plans, gleicht von Hand ab, pausiert, ändert oder löscht
die Regel. Löscht sie eine Regel, bleiben alle Dateien an beiden Orten unberührt.

**Why this priority**: Ohne Verwaltung und Vorschau ist die Funktion nicht benutzbar; sie ändert aber
nichts am Abgleich selbst.

**Independent Test**: Regel anlegen, Vorschau öffnen, abgleichen, pausieren, bearbeiten und löschen;
Orte und Stand prüfen.

**Acceptance Scenarios**:

1. **Given** der Bereich „Sync-Regeln“, **When** Anna „Neue Regel“ wählt, **Then** zeigt der Dialog zwei
   Ortswähler (der Ordnerwähler des Dateibrowsers), die Richtung, den Löschmodus und das Intervall mit
   Vorgaben (beidseitig → Spiegeln, einseitig → Behalten, 15 Minuten).
2. **Given** ein Zielort in einem Speicher ohne Verschlüsselung, **When** Anna ihn wählt, **Then** weist
   der Dialog darauf hin, dass ein verschlüsselter Ordner den Inhalt vor dem Anbieter schützt.
3. **Given** zwei Regeln, die sich überlappen (derselbe Ordner oder ein Ordner und sein
   Unterordner), **When** Anna die zweite speichern will, **Then** lehnt HaexVault sie mit Begründung ab.
4. **Given** eine neue Regel, **When** Anna die Vorschau öffnet, **Then** sieht sie den Plan mit allen
   Kopier-, Verschiebe-, Lösch- und Konfliktschritten, bevor etwas geändert wird.
5. **Given** eine Regel, **When** Anna sie pausiert, **Then** läuft kein Abgleich, bis sie sie wieder
   aktiviert; der Stand bleibt erhalten.
6. **Given** eine Regel, **When** Anna ihre Orte oder Richtung ändert, **Then** gilt danach ein neuer
   Stand, und HaexVault zeigt vorab den Plan.
7. **Given** HaexVault läuft nicht oder die Vault ist gesperrt, **When** Anna den Bereich später öffnet,
   **Then** steht der Status zuvor als „HaexVault nicht aktiv“, und die Regel holt den Abgleich nach.
8. **Given** eine Regel, **When** Anna „Ausnahmen“ wählt, **Then** zeigt HaexVault die Muster der
   Ausnahmedatei in einem kleinen Editor, dazu die festen Ausnahmen (nicht änderbar) und, wie viele
   Dateien die Muster gerade ausnehmen.
9. **Given** der Editor, **When** Anna ein Muster `*.tmp` und `node_modules/` einträgt und speichert,
   **Then** liegt die Ausnahmedatei im Ort, und der nächste Abgleich nimmt solche Dateien nicht mehr mit;
   die Vorschau nennt die Zahl der ausgenommenen Dateien.
10. **Given** ein Muster, das Dateien trifft, die schon an beiden Orten liegen, **When** der Abgleich
    läuft, **Then** bleiben sie an beiden Orten unberührt und werden nicht gelöscht oder mehr
    kopiert.
11. **Given** ein Ort, in den HaexVault nicht schreiben kann, **When** Anna „Ausnahmen“ öffnet, **Then**
    zeigt der Editor die Muster nur an und nennt den Grund.
12. **Given** eine Regel mit mehreren Läufen, **When** Anna ihr Protokoll öffnet, **Then** sieht sie die
    letzten Läufe mit Zählern; ein Lauf lässt sich aufklappen und zeigt je Datei Pfad, Aktion und
    Seite.
13. **Given** eine gespiegelte Löschung im Protokoll, **When** Anna den Eintrag öffnet, **Then**
    führt er zum Regel-Papierkorb, in dem die Datei liegt; beim Papierkorb des Systems nennt er diesen.
14. **Given** der Bereich „Sync-Regeln“, **When** Anna neben „Neue Regel“ auf „Einstellungen“ klickt,
    **Then** erklärt ein Dialog, was das Protokoll ist und was die Zahl bewirkt, und sie kann die
    Protokolltiefe ändern; verkleinert sie sie, verwirft HaexVault die ältesten Läufe sofort, und bei 0
    führt HaexVault kein Protokoll.

---

### User Story 5 - Agents verwalten Sync-Regeln (Priority: P3)

Anna bittet einen Agent: „Sichere meine Fotos laufend in den Speicher.“ Mit der Agent-Berechtigung
„Sync-Regeln verwalten“ kann er Regeln und ihren Status lesen. Anlegen, Ändern und Löschen einer Regel
bestätigt Anna jedes Mal in einem Dialog.

**Why this priority**: Sinnvoll, aber ohne den Kern nicht nötig.

**Independent Test**: Agent mit und ohne Berechtigung versucht, eine Regel zu lesen, anzulegen und zu
löschen.

**Acceptance Scenarios**:

1. **Given** ein Agent ohne die Berechtigung, **When** er Regeln lesen oder ändern will, **Then** lehnt
   HaexVault ab.
2. **Given** ein Agent mit der Berechtigung, **When** er Regeln und Status liest, **Then** bekommt er sie
   ohne Rückfrage.
3. **Given** ein Agent mit der Berechtigung, **When** er eine Regel anlegt, ändert oder löscht, **Then**
   zeigt HaexVault dem Nutzer Orte, Richtung und Löschmodus und führt es erst nach Bestätigung aus.
4. **Given** eine Regel, die ein Agent angelegt hat, **When** sie läuft, **Then** braucht sie keinen
   Agent und hat nur die Rechte, die der Nutzer bestätigt hat.
5. **Given** eine Regel mit den eigenen Daten von HaexVault als Ort, **When** ein Agent sie anlegen will,
   **Then** lehnt HaexVault ab (Spec 044).

---

### Edge Cases

- **Gerät als Ort nicht erreichbar oder Geräte-Dateizugriff aus**: die Regel steht auf „wartet“ und
  holt nach (keine Fehlermeldung).
- **Vault gesperrt, während ein Abgleich läuft**: der Abgleich bricht ohne halbe Datei ab; der Stand hält
  nur Schritte, die ganz abgeschlossen sind.
- **Zugangsdaten eines Speichers ungültig**: die Regel steht auf „Fehler“ mit dem Grund; es wird nichts
  gelöscht.
- **Datei wird während des Kopierens geändert**: der Abgleich erkennt es an Größe oder Änderungszeit
  nach dem Kopieren, verwirft die Kopie und versucht es beim nächsten Abgleich erneut.
- **Gleichnamige Datei und Ordner** auf beiden Seiten (Datei hier, Ordner dort): als Konflikt behandeln,
  nichts überschreiben; die Seite mit der neueren Änderung behält den Namen, die andere bekommt eine
  Konfliktkopie.
- **Namensunterschiede** (Groß- und Kleinschreibung, unzulässige Zeichen, Sonderzeichen einer Seite):
  eine Datei, die ein Ort nicht ablegen kann, steht mit Grund unter den Fehlern; sie stoppt den
  Abgleich nicht.
  _Ergänzt (Betreiber, 2026-12-25): Geschrieben wird nur ein Name, der auf allen Systemen gültig ist
  (Spec 044 FR-017), auch wenn das Ziel ihn annähme. Die Datei steht unter den Fehlern mit dem
  Hinweis, sie zuerst umzubenennen. Sie zählt nicht zu den zehn Fehlschlägen hintereinander
  (FR-049), ihre Quelle bleibt, und der Abgleich löscht und verschiebt ihretwegen nichts. Eine
  gespiegelte Löschung geht auch für eine Datei mit einem solchen Namen; im Papierkorb der Regel
  steht sie unter einem bereinigten Namen._
- **Uhren verschiedener Geräte weichen ab**: die Erkennung von Änderungen vergleicht Zeiten nur mit dem
  Stand derselben Seite. Nur die Wahl der neueren Version bei einem Konflikt vergleicht Zeiten
  verschiedener Seiten.
- **Sehr große Dateien und Abbruch**: Kopien setzen fort, ohne bei jedem Abbruch von vorn zu beginnen.
- **Symbolische Links und Verknüpfungen** im Ort: werden nicht verfolgt, sondern als eigene Einträge
  übersprungen und im Status genannt.
- **Überlappende Regeln**: auf einem Gerät unzulässig (Story 4). Auf verschiedenen Geräten sind sie
  erlaubt und unabhängig; gleichzeitige Änderungen führen zu Konfliktkopien, gespiegelte Löschungen
  gehen in den Papierkorb.
- **Regel nach Löschen eines Orts oder Speichers**: die Regel steht auf „Fehler: Ort nicht mehr
  vorhanden“ und löscht nichts, bis der Nutzer sie anpasst.
- **Erster Abgleich mit Dateien auf beiden Seiten gleichen Namens**: gleicher Inhalt (Prüfsumme) wird
  ohne Kopieren als abgeglichen übernommen, verschiedener Inhalt wird als Konflikt behandelt
  (Konfliktkopie), nie stillschweigend überschrieben (FR-012a).

### Bekannte Grenzen (Betreiber, 2026-12-25)

Der Abgleich vergleicht Pfade Zeichen für Zeichen. Behandelt ein Ort zwei Schreibweisen als eine
(Windows, macOS, Android-Gemeinschaftsspeicher) oder schreibt er Namen um, gilt heute (aus dem Code
gelesen, nicht auf allen Systemen geprüft):

- **Ordner, die sich nur in Groß-/Kleinschreibung unterscheiden** (`Fotos` und `fotos`): ein solches Ziel
  führt sie zu einem zusammen. Eine gleichnamige Datei beider Ordner wird nicht überschrieben, sondern
  steht bei jedem Lauf unter den Fehlern. Die Liste des Ziels kennt nur eine Schreibweise: einseitig
  werden die Dateien der anderen als „gelöscht“ und „hinzugefügt“ gemeldet; beidseitig wird die
  Schreibweise des Ziels auf die Quelle zurückgetragen (als Verschiebung, ohne bekannte Prüfsumme als
  gespiegelte Löschung mit neuer Kopie).
- **Umbenennung nur der Schreibweise in einer einseitigen Regel**: Kennt der Stand die Prüfsumme der
  Datei, wird das Ziel mit umbenannt. Sonst (große Datei, Quelle in einem Speicher) scheitert die Kopie
  unter dem neuen Namen am vorhandenen; im Modus „Spiegeln“ geht die alte Datei des Ziels in den
  Papierkorb, und erst der nächste Lauf kopiert die neue, in den anderen Modi bleibt der alte Name.
  Ein nur in der Schreibweise umbenannter Ordner behält am Ziel die alte Schreibweise und wird weiter
  als „gelöscht“ und „hinzugefügt“ gemeldet.
- **Unterschiedlich zusammengesetzte Umlaute (NFC/NFD)**: Liefert das Ziel einen Namen in der anderen
  Form zurück, als er geschrieben wurde, gilt er als anderer Pfad, mit denselben Folgen wie bei den
  beiden Fällen oben. Liegen an der Quelle beide Formen, scheitert am Ziel eine davon.

## Requirements _(mandatory)_

### Functional Requirements

**Regeln**

- **FR-001**: Der Nutzer MUSS eine Sync-Regel mit zwei Orten, einer Richtung (einseitig vom Quellort zum Zielort oder beidseitig),
  einem Löschmodus und einem Intervall anlegen, ändern, pausieren, fortsetzen und löschen können.
- **FR-002**: Als Ort MUSS jeder Ordner einer Quelle des Dateibrowsers zulässig sein: lokal, anderes
  eigenes Gerät (Spec 056), S3, WebDAV, SFTP und entsperrter verschlüsselter Ordner (Spec 048). Orte
  einer fremden Vault (empfangene Dateifreigaben) und die eigenen Daten von HaexVault MÜSSEN ausgeschlossen
  sein.
- **FR-003**: Eine Regel MUSS dem Gerät gehören, auf dem sie angelegt wurde, und nur dort laufen. Sie
  DARF NICHT auf andere Geräte synchronisiert werden.
- **FR-004**: HaexVault MUSS beim Speichern überlappende Regeln desselben Geräts ablehnen (derselbe Ort,
  oder ein Ort innerhalb des anderen), auch Regeln, deren Ort als Zielort für eine andere Regel dient.
  Regeln verschiedener Geräte DÜRFEN denselben Ort nutzen; sie sind unabhängig und stimmen sich nicht
  ab.
- **FR-005**: Vorgaben beim Anlegen: Löschmodus „Spiegeln“ bei beidseitig, „Behalten“ bei einseitig;
  Intervall 15 Minuten.
- **FR-006**: Das Löschen einer Regel DARF keine Datei in einem der Orte verändern oder löschen.

**Abgleich**

- **FR-007**: Ein Abgleich MUSS beide Orte mit dem Stand der Regel vergleichen und daraus einen Plan
  bilden, bevor er etwas ändert. Der Plan MUSS ohne Änderung einsehbar sein (Vorschau).
- **FR-008**: Eine Datei MUSS als geändert gelten, wenn sich Größe oder Änderungszeit gegenüber dem Stand
  derselben Seite unterscheiden. Die Änderungszeiten verschiedener Seiten DÜRFEN NICHT zur Erkennung
  von Änderungen verglichen werden.
- **FR-009**: Eine verschwundene und eine neue Datei mit gleicher Größe und gleicher Änderungszeit DARF HaexVault
  nur dann als Verschiebung oder Umbenennung behandeln, wenn eine verlässliche Dateiidentität oder der Inhalt
  bestätigt wurde. Bei mehreren nicht eindeutig zuordenbaren Kandidaten MUSS HaexVault eine Prüfsumme zur
  Disambiguierung bilden. Ohne diese Bestätigung MUSS HaexVault die Dateien als neue bzw. verschwundene Dateien nach
  dem gewählten Löschmodus behandeln.
- **FR-010**: Bei einer einseitigen Regel MUSS ein Abgleich nur Änderungen vom Quellort zum Zielort
  übertragen. Eine Änderung im Zielort DARF er NICHT überschreiben; er MUSS sie im Regelstatus melden.
- **FR-011**: Bei einer beidseitigen Regel MUSS ein Abgleich Änderungen in beide Richtungen übertragen.
- **FR-012**: Eine Datei, die seit dem letzten Abgleich auf beiden Seiten geändert wurde, MUSS zu einer
  Konfliktkopie führen: Die Version mit der neueren Änderungszeit behält den Namen, die ältere wird als
  `Name (Konflikt Gerätename Datum).Endung` daneben abgelegt; beide Seiten bekommen beide Dateien.
- **FR-012a**: Beim ersten Abgleich einer Regel (und nach dem Ändern ihrer Orte oder Richtung), wenn es
  noch keinen Stand gibt, MUSS HaexVault gleichnamige Dateien beider Orte mit gleicher Größe per Prüfsumme
  vergleichen. Sind sie gleich, MUSS HaexVault sie ohne Kopieren als abgeglichen in den Stand übernehmen.
  Sind sie verschieden (auch bei verschiedener Größe), MUSS eine Konfliktkopie entstehen (FR-012).
  Liefert ein Ort die Prüfsumme nicht ohne Lesen der Datei, MUSS HaexVault die Datei dafür lesen. Die
  Vorschau (FR-007) MUSS zeigen, wie viele Dateien so verglichen werden.
- **FR-013**: Eine Datei, die auf einer Seite gelöscht und auf der anderen geändert wurde, DARF NICHT
  gelöscht werden; die geänderte Datei MUSS auf die Seite zurückkopiert werden, auf der sie fehlt.
- **FR-014**: Eine Kopie MUSS zuerst in eine temporäre Datei am Ziel gehen und erst nach vollständiger
  Übertragung ihren Namen bekommen. Eine halbe Datei DARF NIE als vollständig gelten.
- **FR-015**: HaexVault MUSS den Stand je Datei erst fortschreiben, nachdem ihr Schritt vollständig
  gelungen ist, sodass ein abgebrochener Abgleich beim nächsten Mal sauber fortsetzt.
- **FR-016**: Nach einer Kopie MUSS HaexVault die Änderungszeit des Ziels an die der Quelle angleichen, wo
  der Ort das erlaubt, und das Ergebnis über Größe und, wo nötig, eine Prüfsumme kontrollieren.
- **FR-017**: Große Dateien MÜSSEN fortsetzbar übertragen werden; Netzfehler bei einem Speicher MUSS
  HaexVault wie in Spec 044 FR-025 wiederholen.
- **FR-018**: Symbolische Links und Verknüpfungen DÜRFEN NICHT verfolgt werden; HaexVault MUSS sie
  überspringen und im Regelstatus nennen.

**Löschen**

- **FR-019**: Der Löschmodus „Spiegeln“ MUSS eine auf einer Seite gelöschte Datei auf der anderen Seite
  nicht endgültig löschen, sondern in den Papierkorb des Systems legen, wo der Ort einen hat, sonst in
  den Regel-Papierkorb `.haex-trash` des Ortes.
- **FR-020**: Der Löschmodus „Behalten“ MUSS die Datei auf der anderen Seite lassen und sich merken, dass
  sie dort bewusst bleibt, damit sie nicht zurückkopiert wird.
- **FR-021**: Der Löschmodus „Nachfragen“ MUSS die anstehenden Löschungen mit ihrer Zahl im Regelstatus
  auflisten und erst nach Bestätigung des Nutzers ausführen; der Nutzer MUSS verwerfen können.
- **FR-022**: Fehlt der Wurzelordner, ist er nicht lesbar oder meldet ein Ort `Unreachable`, MUSS der Abgleich
  mit „Ort nicht erreichbar“ abbrechen. Eine verifizierte, absichtlich leere Zielseite ist beim ersten Abgleich
  ohne vorhandenen Stand zulässig. Eine leere Liste bei einem bereits bekannten Ort DARF dagegen NIE als „alles
  gelöscht“ gelten, sondern muss den Abgleich ebenfalls geschlossen abbrechen.

**Fehler und Status**

- **FR-023**: Eine Datei, die fehlschlägt, DARF den Abgleich nicht stoppen. HaexVault MUSS sie mit Grund im
  Regelstatus nennen und beim nächsten Abgleich erneut versuchen.
- **FR-024**: Ist ein Ort nicht erreichbar (anderes Gerät aus oder Geräte-Dateizugriff aus, Netz weg),
  MUSS die Regel auf „wartet“ stehen, ohne Fehlermeldung, und nachholen, sobald er erreichbar ist.
- **FR-025**: Der Regelstatus MUSS je Regel Zustand, Zeitpunkt des letzten Abgleichs, Fehler,
  Abweichungen, anstehende Löschungen und Konfliktkopien zeigen.
- **FR-026**: Wird die Vault gesperrt oder HaexVault beendet, MÜSSEN laufende Abgleiche abbrechen, ohne halbe
  Datei (wie Spec 044 FR-026); die Regel steht danach auf „HaexVault nicht aktiv“.

**Auslöser**

- **FR-027**: Eine Regel MUSS laufen, solange HaexVault mit entsperrter Vault läuft: durch einen Wächter auf
  lokalen Orten, durch das Intervall bei entfernten Orten und auf Wunsch von Hand („Jetzt abgleichen“).
- **FR-028**: Auf dem Desktop MUSS eine Regel auch bei geschlossenem Fenster laufen, solange HaexVault im
  Tray weiterläuft. Auf Android MUSS sie bei geschlossener App pausieren; ein Hintergrunddienst gehört
  nicht zu dieser Spec.
- **FR-029**: Die Regel DARF keine Zugangsdaten und Schlüssel an das andere Gerät geben; Zugangsdaten
  eines Speichers verlassen das ausführende Gerät nicht.

**Verschlüsselung**

- **FR-030**: Die Regel DARF keine eigene Verschlüsselung und keine eigenen Schlüssel haben. Der Nutzer
  verschlüsselt beim Anbieter, indem er einen verschlüsselten Ordner (Spec 048) als Ort wählt; die
  Regel MUSS mit einem solchen Ort wie mit jedem anderen arbeiten, solange er entsperrt ist.
- **FR-030a**: Ist der Quellort ein verschlüsselter Ordner und der Zielort nicht, MUSS der Dialog beim Anlegen oder
  Ändern darauf hinweisen, dass die Dateien am Zielort entschlüsselt liegen, und die Zustimmung des Nutzers einholen. Nur mit
  dieser Zustimmung DARF die Regel Dateien aus dem verschlüsselten Ordner entschlüsselt ablegen (Spec 048 FR-019);
  ohne sie MUSS HaexVault jede solche Datei mit Grund unter den Fehlern nennen. Ist der Zielort selbst ein verschlüsselter
  Ordner, braucht es keine Zustimmung.
- **FR-031**: Beim Wählen eines Speichers ohne Verschlüsselung als Zielort MUSS der Dialog auf den
  verschlüsselten Ordner hinweisen.

**Oberfläche**

- **FR-032**: Der Dateibrowser MUSS einen Bereich „Sync-Regeln“ zeigen: Liste mit Name, Orten,
  Richtung, Status und letztem Abgleich; je Regel „Jetzt abgleichen“, Pause, Vorschau, Ausnahmen,
  Bearbeiten, Löschen und die Listen der Fehler, anstehenden Löschungen und Konflikte.
- **FR-033**: Das Anlegen MUSS zwei Ortswähler nutzen, die der Ordnerwähler des Dateibrowsers sind.
- **FR-034**: Neue Oberflächenbausteine, die in haex-ui fehlen, MÜSSEN dort ergänzt statt lokal
  nachgebaut werden.

**Agents**

- **FR-035**: Es MUSS eine Agent-Berechtigung „Sync-Regeln verwalten“ geben, standardmäßig aus. Lesen
  von Regeln und Status MUSS mit ihr ohne Rückfrage gehen; Anlegen, Ändern und Löschen einer Regel MUSS
  der Nutzer jedes Mal in einem Dialog bestätigen, der Orte, Richtung und Löschmodus nennt.
- **FR-036**: Eine Regel läuft ohne Agent; sie hat nur die Rechte, die der Nutzer beim Anlegen bestätigt
  hat. Die eigenen Daten von HaexVault bleiben für Agents gesperrt (Spec 044 FR-033).

**Ausnahmen**

- **FR-037**: Eine Regel MUSS Dateien und Ordner nicht abgleichen, die die festen Ausnahmen oder ein
  Muster einer Ausnahmedatei treffen. Die festen Ausnahmen gelten immer.
- **FR-038**: Die Ausnahmedatei `.haex-ignore` MUSS im Wurzelordner eines Orts liegen, in der
  Schreibweise von `.gitignore` (`#` Kommentar, `*`, `**`, Ordner mit `/` am Ende, `!` hebt auf).
  Ausnahmedateien in Unterordnern DÜRFEN NICHT ausgewertet werden. Eine Zeile, die HaexVault nicht
  versteht, MUSS es überspringen und im Regelstatus nennen; sie stoppt den Abgleich nicht.
- **FR-039**: Die Ausnahmedatei MUSS wie jede andere Datei abgeglichen werden (bei einer
  einseitigen Regel vom Quellort zum Zielort, bei einer beidseitigen in beide Richtungen mit
  Konfliktkopie). Angewendet MUSS die Vereinigung der Muster beider Orte werden: Eine Datei ist
  ausgenommen, sobald das Muster einer der beiden Seiten sie trifft. Bei einem Konflikt müssen beide
  ursprünglichen Dateien als Konfliktkopien erhalten bleiben; anschließend wird die Vereinigung als aktive
  `.haex-ignore`-Datei auf beiden Seiten hergestellt und bei allen folgenden Läufen weiter angewendet.
- **FR-040**: Eine Datei, die nachträglich ausgenommen wird, MUSS an beiden Orten unberührt bleiben und
  aus dem Stand fallen. Ein Abgleich DARF sie wegen der Ausnahme weder löschen noch kopieren.
  Wird eine Ausnahme später aufgehoben, gilt die Datei für den nächsten Abgleich als neu (FR-012a bei
  Dateien auf beiden Seiten).
- **FR-041**: Die Oberfläche der Sync-Regeln MUSS die Ausnahmedatei in einem kleinen Editor zeigen und
  speichern können; die Datei ist die einzige Quelle der Muster, die Oberfläche hält keine eigene
  Kopie. Er bearbeitet die Datei im Quellort, auch bei einer beidseitigen Regel. Ist dieser Ort nicht
  beschreibbar, MUSS der Editor die Muster nur anzeigen und den Grund nennen.
- **FR-042**: Der Editor und die Vorschau MÜSSEN nennen, wie viele Dateien die Ausnahmen gerade
  ausnehmen, und die festen Ausnahmen getrennt und nicht änderbar zeigen.

**Protokoll**

- **FR-043**: HaexVault MUSS zu jeder Regel ein Lauf-Protokoll führen: je Lauf Beginn, Dauer, Ergebnis,
  Zähler und je Datei Pfad, Aktion (kopiert, verschoben, gelöscht, Konfliktkopie, übersprungen,
  Fehler) und Seite. Auch ein Lauf, der abbricht oder wartet, MUSS mit Grund erscheinen.
- **FR-044**: Die Zahl der Läufe, die das Protokoll je Regel behält (Protokolltiefe), MUSS der Nutzer
  im Bereich „Sync-Regeln“ des Dateibrowsers über die Schaltfläche „Einstellungen“ neben „Neue Regel“
  ändern können, nicht in den Einstellungen von HaexVault. Der Dialog MUSS erklären, was das Protokoll
  enthält, was die Zahl bewirkt (ältere Läufe werden gelöscht, bei 0 gibt es kein Protokoll), dass mehr
  Läufe mehr Speicher brauchen und dass die Einstellung für alle Regeln dieses Geräts gilt. Vorgabe ist 10, erlaubt
  sind 0 bis 100. Bei 0 führt HaexVault kein Protokoll. Die Einstellung gilt für alle Regeln dieses Geräts
  und nur für dieses Gerät, und eine Verkleinerung MUSS die ältesten Läufe sofort verwerfen.
- **FR-045**: Das Protokoll DARF nur auf dem ausführenden Gerät liegen, wird nicht synchronisiert und
  MUSS beim Löschen der Regel mit ihr verschwinden. Es DARF keine Dateiinhalte enthalten.
- **FR-046**: Zu einer gespiegelten Löschung MUSS der Protokolleintrag nennen, wohin die Datei gegangen
  ist. Liegt sie im Regel-Papierkorb des Orts, MUSS er dorthin führen, solange die Datei dort liegt. Beim
  Papierkorb des Systems nennt er ihn nur, weil HaexVault ihn nicht öffnen kann.
- **FR-047**: Der Bereich „Sync-Regeln“ (FR-032) MUSS im Panel des Dateibrowsers stehen, nicht in einem
  Dialog, und wie eine Ordneransicht aufgebaut sein: eine Kopfzeile zum Sortieren (Name, Status, letzter
  Abgleich), eine Zeile je Regel mit Orten, Richtung, Status, Fortschritt oder letztem Abgleich und den
  Aktionen, dazu ein Filter über Name und Orte. Ein Klick auf eine Zeile zeigt Einzelheiten (Richtung,
  Löschmodus, Abweichungen, Fehler). Der Bereich ist ein Ort des Panels (Verlauf, Wiederherstellung, zwei
  Panels); „Neue Regel“ öffnet weiter den Dialog.
- **FR-048**: Eine laufende Regel MUSS ihren Fortschritt zeigen: die Phase (Orte vergleichen, kopieren), die
  Dateien und die Bytes des Laufs als Balken mit Zahlen.
- **FR-049**: Ein Lauf MUSS aufgeben, statt jede Datei einzeln gegen einen Ort zu versuchen, der sie
  verweigert: sofort, wenn ein Ort nicht antwortet, seine Zugangsdaten oder seinen Host-Schlüssel ablehnt
  oder voll ist, und nach zehn fehlgeschlagenen Dateien hintereinander. Der Lauf endet dann als „wartet“
  (Ort antwortet nicht) oder „Fehler“ mit dem Grund; der nächste Versuch kommt erst nach dem Intervall.
  Namentlich genannt werden höchstens 200 fehlgeschlagene Dateien, gezählt werden alle.
- **FR-050**: Änderungen an einem überwachten Ort DÜRFEN eine Regel mit einem Ort im Netz (Speicher, anderes
  Gerät) nicht öfter starten als ihr Intervall; jeder Lauf listet den ganzen Ort, und ein Ordner, der sich
  dauernd ändert, würde den Anbieter sonst bis zur Sperre des Kontos beschäftigen. Regeln zwischen zwei
  Orten dieses Geräts laufen weiter nach der Ruhezeit.
- **FR-051**: Ein Lauf gegen einen Objektspeicher (S3) MUSS mit wenigen Anfragen auskommen: den Ort in einer
  flachen Liste lesen (eine Anfrage je Seite von rund 1000 Schlüsseln statt eine je Ordner; mit
  verschlüsselten Ordnern oder mehr als 200 000 Schlüsseln geht HaexVault Ordner für Ordner), eine Datei, die
  der Plan am Ziel nicht erwartet, ohne vorherige Namensprüfung senden (eine erwartete wird geprüft) und
  keinen Ordner anlegen, in den eine Datei dieses Laufs kommt, weil ein Ordner dort nur der Präfix seiner
  Objekte ist; leere Ordner bekommen weiter ihre Markierung. Dafür gilt: Eine Datei, die zwischen dem
  Lesen des Ziels und dem Senden dort neu entsteht, wird überschrieben; der nächste Lauf meldet sie nicht.

### Key Entities

- **Sync-Regel**: Name, Zustand (aktiv oder pausiert), Quellort, Zielort, Richtung, Löschmodus, Intervall.
  Gehört dem ausführenden Gerät und wird nicht synchronisiert.
- **Ort**: Quelle plus Ordnerpfad. Quellen sind lokal, eigenes Gerät, S3, WebDAV, SFTP, verschlüsselter
  Ordner.
- **Ausnahmedatei**: `.haex-ignore` im Wurzelordner eines Orts mit Ausnahmemustern. Liegt im Ort, nicht
  in der Regel, und wird mit abgeglichen.
- **Stand**: je Regel und Datei der relative Pfad sowie Größe und Änderungszeit an Quell- und Zielort beim
  letzten erfolgreichen Abgleich, dazu die Vermerke „bewusst behalten“.
- **Plan**: die Schritte eines Abgleichs (kopieren, verschieben, löschen, Konfliktkopie).
- **Lauf-Protokoll**: je Regel die letzten Läufe mit Zählern und Dateiliste; Tiefe nach Einstellung.
- **Regelstatus**: Zustand, letzter Abgleich, Fehlerliste, Abweichungen, anstehende Löschungen,
  Konflikte.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: Der Nutzer legt eine einseitige Regel zwischen zwei Orten in unter einer Minute an.
- **SC-002**: Nach einem Abgleich sind bei einer einseitigen Regel alle Dateien des Quellorts im Zielort
  mit gleichem Pfad, gleicher Größe und gleicher Änderungszeit vorhanden (100 % in den Tests).
- **SC-003**: Kein Abgleich verliert Daten: Bei gleichzeitiger Änderung derselben Datei sind nach dem
  Abgleich beide Versionen noch vorhanden; bei Löschung gegen Änderung bleibt die Änderung.
- **SC-004**: Ein leerer oder nicht erreichbarer Ort löst in keinem Test eine Löschung auf der
  Gegenseite aus.
- **SC-005**: Ein abgebrochener Abgleich (Vault sperren, Netz weg, Absturz) hinterlässt in keinem Test
  eine halbe Datei als fertig und setzt beim nächsten Lauf fort, ohne bereits vollständig kopierte
  Dateien erneut zu übertragen.
- **SC-006**: Eine umbenannte oder verschobene Datei wird in 100 % der eindeutigen Fälle ohne erneute
  Übertragung ihres Inhalts auf der Gegenseite nachgezogen.
- **SC-007**: Ein Abgleich eines unveränderten Ordners mit 10 000 Dateien lokal dauert unter 5 Sekunden.
- **SC-008**: Der Nutzer erkennt am Regelstatus ohne weitere Hilfe, ob eine Regel läuft, wartet oder
  einen Fehler hat, und worin der Fehler besteht.
- **SC-009**: Eine ausgenommene Datei wird in keinem Test kopiert, verschoben oder gelöscht, auch nicht,
  wenn die Ausnahme erst nach dem ersten Abgleich dazukommt.
- **SC-010**: Nach einem beliebigen Lauf findet der Nutzer in unter 30 Sekunden heraus, was mit einer
  bestimmten Datei geschehen ist (kopiert, verschoben, gelöscht oder wo sie liegt), sofern der Lauf noch
  im Protokoll steht.

## Assumptions

- Die Gegenseite eines eigenen Geräts wird über den Zugriff aus Spec 056 erreicht; es gibt keinen
  Transport und keinen Dateiindex der Regeln über die Geräte hinweg.
- Ein Ort stellt Größe und Änderungszeit je Datei bereit, so wie der Dateibrowser sie zeigt. Geprüft
  am 2026-10-26: Ein verschlüsselter Ordner (Spec 048) führt beides je Datei in seiner verschlüsselten
  Sidecar-Datei und liefert es nach dem Entsperren wie jeder andere Ort; dort liegt zusätzlich die
  Prüfsumme des Klartexts, die ohne Lesen der Datei verfügbar ist. Schreibt HaexVault eine Datei in einen
  verschlüsselten Ordner, setzt es als Änderungszeit die Schreibzeit; ein Wert der Quelle lässt sich
  derzeit nicht mitgeben.
- Ein Speicher ändert die Änderungszeit einer Datei nach dem Kopieren nicht immer auf den Wert der Quelle
  (zum Beispiel S3). Dann nutzt der Stand die vom Ort gemeldete Zeit nach dem Kopieren, nicht die der
  Quelle; die Erkennung vergleicht nur Werte derselben Seite.
- Der Regel-Papierkorb `.haex-trash` liegt im Ort selbst und wird vom Abgleich nicht übertragen; er
  wird nicht automatisch geleert. Eine Aufräumregel wäre eine spätere Erweiterung.
- Das Intervall für entfernte Orte beträgt standardmäßig 15 Minuten und ist je Regel einstellbar. Bei
  lokalen Orten erkennt ein Dateiwächter Änderungen sofort.
- Die Regeln liegen im Datenbestand des ausführenden Geräts (nicht synchronisiert); ein neues Gerät
  startet ohne Regeln.
- Der Betreiber akzeptiert, dass Regeln nur laufen, solange HaexVault aktiv ist; auf Android läuft eine
  Regel bei geschlossener App nicht.
- Die Spec-Nummer 061 ist frei (Stand 2026-10-26).

## Nicht im Umfang

- **Hintergrunddienst** (Android-Vordergrunddienst, Autostart auf dem Desktop): eigene Spec.
- **Orte fremder Vaults** (empfangene Dateifreigaben von Kontakten): ausgeschlossen, weil Abgleich und
  Entziehen kollidieren.
- **Eigene Verschlüsselung der Regel** und eigene Schlüssel: nicht vorgesehen; verschlüsselte Ordner
  (Spec 048) decken den Bedarf.
- **Geteilter Dateiindex** über Geräte hinweg und Regeln, die auf mehreren Geräten laufen: nicht
  vorgesehen; jede Regel läuft auf genau einem Gerät.
- **Automatisches Aufräumen des Regel-Papierkorbs**, **Versionsverlauf** und **Bandbreitenbegrenzung**:
  spätere Erweiterungen.
- **Protokoll-Export und -Suche** und ein unbegrenztes Protokoll: nicht vorgesehen; die Tiefe ist
  begrenzt (FR-044).
- **Ausnahmedateien in Unterordnern** und **Muster, die nur eine Regel betreffen**: nicht vorgesehen; die
  Ausnahmen gehören zum Ort, nicht zur Regel.
