# Feature Specification: Über-Seite

**Feature Branch**: `129-app-version`

**Created**: 2026-12-27

**Status**: Draft

**Input**: User description: "ich möchte gerne in haex-vault sehen, welche version das ist"; later expanded with an About page showing device, hardware and operating-system information based on the provided screenshot.

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Geräte- und App-Informationen ansehen (Priority: P1)

Als Nutzer möchte ich auf einer Über-Seite den Namen dieses Geräts, die HaexVault-Version und die verfügbaren Hardware- und Systeminformationen sehen, damit ich mein Gerät einordnen und bei Fragen präzise beschreiben kann.

**Why this priority**: Die Über-Seite bündelt die grundlegenden Angaben zu HaexVault und dem Gerät an einer leicht auffindbaren Stelle.

**Independent Test**: HaexVault öffnen, Einstellungen → Allgemein → Über aufrufen und die angezeigten Werte mit den Informationen des laufenden Geräts vergleichen.

**Acceptance Scenarios**:

1. **Given** HaexVault läuft auf einem unterstützten Gerät, **When** ich Einstellungen → Allgemein → Über öffne, **Then** sehe ich den Namen dieses Geräts und die Version der laufenden App.
2. **Given** das Gerät meldet Hardware- und Systeminformationen, **When** ich die Über-Seite öffne, **Then** sehe ich die verfügbaren Angaben in beschrifteten Abschnitten zu Hardware und Betriebssystem.
3. **Given** ein Wert ist auf der Plattform nicht verfügbar oder nicht anwendbar, **When** die Über-Seite angezeigt wird, **Then** bleibt die Seite verständlich und enthält dafür keine leere Zeile.
4. **Given** ich ändere den Gerätenamen auf der Über-Seite, **When** ich die Änderung bestätige, **Then** wird derselbe Gerätename wie in den anderen Geräte-Einstellungen aktualisiert.

### Edge Cases

- Ein Gerät kann mehrere Grafikadapter oder Datenträger melden; die Seite zeigt die verfügbaren Geräte nachvollziehbar und ohne leere Einträge.
- Wenn die App-Version nicht geladen werden kann, erscheint dafür ein verständlicher Ersatztext.
- Desktop-Umgebung und Fenstersystem werden nur angezeigt, wenn die Plattform diese Angaben bereitstellt und sie dort anwendbar sind.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: HaexVault MUST eine Über-Seite unter Einstellungen → Allgemein bereitstellen.
- **FR-002**: Die Über-Seite MUST auf Desktop- und Mobilplattformen an derselben Stelle erreichbar sein.
- **FR-003**: Die Seite MUST den Gerätenamen und die Version der laufenden HaexVault-App anzeigen.
- **FR-004**: Nutzer MUST den Gerätenamen auf der Über-Seite mit derselben Wirkung wie in den bestehenden Geräte-Einstellungen ändern können.
- **FR-005**: Die Seite MUST die verfügbaren Hardwareinformationen mit beschrifteten Werten darstellen, darunter Gerätemodell, Arbeitsspeicher, Prozessor, Grafikadapter und Datenträgerkapazität, soweit die jeweilige Plattform sie bereitstellt.
- **FR-006**: Die Seite MUST die verfügbaren Betriebssysteminformationen mit beschrifteten Werten darstellen, darunter Betriebssystem, Architektur und Kernel-Version; Desktop-Umgebung und Fenstersystem werden dargestellt, wenn sie anwendbar und verfügbar sind.
- **FR-007**: Nicht verfügbare oder nicht anwendbare optionale Werte MUST nicht als leere Zeilen erscheinen.
- **FR-008**: Wenn die App-Version nicht ermittelt werden kann, MUST die Oberfläche einen verständlichen Ersatztext anzeigen.
- **FR-009**: Die sichtbaren Texte MUST auf Deutsch und Englisch verfügbar sein.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: Nutzer erreichen die Über-Seite von der allgemeinen Einstellungsübersicht aus mit einem Navigationsschritt.
- **SC-002**: Auf jeder unterstützten Plattform werden alle verfügbaren Werte aus den festgelegten Hardware- und Systemkategorien mit einer eindeutigen Beschriftung angezeigt.
- **SC-003**: Auf jeder unterstützten Plattform erscheinen keine leeren Zeilen für optionale Werte, die nicht verfügbar oder nicht anwendbar sind.
- **SC-004**: Der angezeigte App-Wert entspricht der Version der laufenden HaexVault-Instanz.

## Assumptions

- Die Seite heißt in der Oberfläche „Über“ und liegt unter Einstellungen → Allgemein.
- Vorhandene Geräteinformationen und die bestehende Funktion zum Ändern des Gerätenamens werden weiterverwendet.
- Hardwarewerte unterscheiden sich nach Plattform; die Oberfläche zeigt nur Werte, die das Gerät bereitstellt.
- Die Über-Seite ist informativ. Sie verwaltet weder Apps noch Updates und zeigt keine Angaben zu Vault-Inhalten.
