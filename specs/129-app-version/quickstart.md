# Quickstart: Über-Seite

## Prerequisites

- Use the feature branch `129-app-version` in a supported desktop or mobile development environment.
- Start HaexVault with a device identity available.

## Validation

1. Open Einstellungen → Allgemein → Über from the settings overview.
2. Confirm the page shows the current device alias, running HaexVault version and available hardware/system values.
3. Confirm system information is grouped under Hardware and Betriebssystem and that unavailable fields do not create empty rows.
4. Change the device alias and confirm the new alias is reflected in the existing device settings.
5. Open General → About with English selected and confirm all visible labels and fallback messages are translated.
6. Run the repository's existing design, template and type checks for the changed frontend files, plus the Rust checks for the device information command.

## Expected result

The About view is reachable as one row from General, adapts to narrow and wide settings containers, and displays only values returned by the current platform. The app version is the version of the running HaexVault instance.
