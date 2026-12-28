# Feature Specification: App-Version anzeigen

**Feature Branch**: `129-app-version`

**Created**: 2026-12-27

**Status**: Draft

**Input**: User description: "ich möchte gerne in haex-vault sehen, welche version das ist"

## User Scenarios & Testing _(mandatory)_

### User Story 1 - Installierte Version finden (Priority: P1)

Als Nutzer möchte ich die Version von HaexVault in der App sehen, damit ich bei Fragen oder Problemen angeben kann, welche Version ich verwende.

**Why this priority**: Die Versionsnummer ist die einzige Information, die diese Funktion bereitstellt.

**Independent Test**: HaexVault öffnen, die Einstellungen aufrufen und die angezeigte Versionsnummer mit der laufenden App-Version vergleichen.

**Acceptance Scenarios**:

1. **Given** HaexVault ist geöffnet, **When** ich die Einstellungen aufrufe, **Then** sehe ich dort die Versionsnummer der laufenden App.
2. **Given** HaexVault läuft auf einem unterstützten Gerät, **When** ich die Einstellungen aufrufe, **Then** wird die Versionsnummer auch dort angezeigt.

### Edge Cases

- Wenn die Versionsnummer nicht verfügbar ist, wird ein verständlicher Ersatztext statt einer leeren Anzeige dargestellt.

## Requirements _(mandatory)_

### Functional Requirements

- **FR-001**: HaexVault MUST die Versionsnummer der laufenden App in den Einstellungen anzeigen.
- **FR-002**: Die angezeigte Versionsnummer MUST der tatsächlich gestarteten App entsprechen.
- **FR-003**: Die Versionsnummer MUST auf allen unterstützten Plattformen an derselben Stelle in den Einstellungen auffindbar sein.
- **FR-004**: Wenn die Versionsnummer nicht ermittelt werden kann, MUST die Oberfläche einen verständlichen Ersatztext anzeigen.

## Success Criteria _(mandatory)_

### Measurable Outcomes

- **SC-001**: Nutzer können die App-Version über die Einstellungen ohne weitere Aktion ablesen.
- **SC-002**: Die angezeigte Versionsnummer stimmt auf jeder unterstützten Plattform mit der laufenden App-Version überein.

## Assumptions

- Die Versionsnummer wird in einem allgemeinen, dauerhaft zugänglichen Bereich der Einstellungen angezeigt.
- Die Anzeige ist rein informativ und bietet keine Versionsverwaltung oder Update-Aktion.
