# Contract: Pages, texts and test ids

Every text has a German and an English version in the locale files. The German one is the reference below where wording
matters.

## Frame of a page

Progress with "Schritt 2 von 6" on top (the total does not change once a vault is open), a back button where a page
before can be reached, title, one short text, content. The main button and at most one quiet second way stay visible at
the bottom, also with the keyboard open and a large font; only the content scrolls. The first field has the focus on a
desktop. Enter submits a page with a form.

Test ids: `onboarding-page` with `data-page`, `onboarding-progress`, `onboarding-back`, `onboarding-next`.

## Pages

| Page          | Content                                                       | Main button                                   | Second way                                           |
| ------------- | ------------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------- |
| `welcome`     | logo, one sentence, selects for language and color scheme     | Weiter                                        | none                                                 |
| `permissions` | `PermissionsList`                                             | Empfohlene erlauben; Weiter when none is left | Ohne weitermachen, beside "Empfohlene erlauben" only |
| `vault`       | form to create a vault; below it "Vault-Datei öffnen"         | Vault anlegen                                 | Ich nutze HaexVault schon auf einem anderen Gerät    |
| `contact`     | given name, family name, prefilled as in spec 104             | Weiter                                        | Später                                               |
| `device`      | name of this device, prefilled with the name the system knows | Weiter; Fertig when no finish page follows    | none                                                 |
| `finish`      | one sentence                                                  | HaexVault öffnen                              | KI einrichten, opens the settings at `/ai`           |

- "Empfohlene erlauben" asks for each recommended permission that is `undecided` or `refused`. A permission that is `denied`
  has its own button in its row and does not keep the main button from becoming "Weiter".
- The second way of `vault` calls `onboarding_leave` and goes to the start page. Its text names no technical term such as
  linking.
- A failed creation or import is a toast; the page and the fields stay.
- If reading the names fails, the page of spec 104 with "Erneut versuchen" shows in the same frame.

The test ids of the drawer stay on their fields and buttons: `first-open-contact-given-name`,
`first-open-contact-family-name`, `first-open-contact-next`, `first-open-contact-skip`, `first-open-device-name`,
`first-open-device-save`, `first-open-retry`. New: `onboarding-allow-recommended`, `onboarding-other-device`,
`onboarding-open-file`, `onboarding-setup-ai`.

## `PermissionsList`

Groups in this order, each only when it has rows: "Benötigt für ‹Einstellung›" (only with a feature), "Empfohlen", "Optional",
"Erlaubt". A permission stands in one group only.

A row: icon, name, reason, and on the right "Erlauben" for `undecided` and `refused`, "In den Einstellungen erlauben" for
`denied` and `unknown`, a check with the text "Erlaubt" for `granted`. The state is never shown by colour alone.

Test ids: `permission-<id>` with `data-state`, `permission-<id>-action`.

## Settings

"Allgemein" gets the row "Berechtigungen" at `/general/permissions`, only where the system has permissions to grant.
`/general/permissions/for/:feature` is the same view with the group on top; it is not a row and not a search hit. The names
of the permissions are search hits of the page. An unknown feature shows the page without the extra group.

## `PermissionsHint`

Property: the feature. It is shown only while the feature is on. Directly above the group of the setting: "‹Berechtigung› ist nicht erlaubt",
what does not work because of it, the button "Zur Berechtigung" and a button to dismiss. No role `alert`.

Test ids: `permission-hint-<feature>`, `permission-hint-<feature>-open`, `permission-hint-<feature>-dismiss`.

## Linking this device

`OnboardingLinkSheet` shows one of three steps. Each has its own title, so a change of step reads as a new drawer.

| Step       | Title                | Content                                                                                       | Actions                                                     |
| ---------- | -------------------- | --------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `start`    | Mit Vault verknüpfen | one sentence on where the other device shows the code; on a desktop the preview while it runs | QR-Code scannen; below it the link "Daten manuell eingeben" |
| `form`     | Passphrase festlegen | see below                                                                                     | Verknüpfen; a back button to `start`                        |
| `progress` | Vault wird verknüpft | the states of spec 024 and spec 106; at the end "Vault wird geöffnet …"                       | Abbrechen while it runs; Erneut versuchen after a failure   |

- The fields of `form`, in this order: the code (only when entered by hand), name of the vault, name of this device, passphrase
  with the hint that it is only for this device, passphrase again. Below them the accordion "Server", closed; after a scan
  it reads as the one line of spec 085. It opens by itself when servers were dropped.
- The focus is on the passphrase after a scan, on the name of the vault when the code brought none, and on the code when
  entered by hand.
- A scan that reads a valid code leads to `form`. Any other code is a toast, and `start` stays.
- Going back to `start` clears the code, the name of the vault, the servers and the passphrase, and keeps the name of this device.
- "Erneut versuchen" leads to `start`: a code is good for one link only.
- An empty name of this device shows "Gib diesem Gerät einen Namen" under its field, a taken name of the vault "Diesen Namen gibt
  es auf diesem Gerät schon" under its own, both on submitting.
- `done` has no button and no toast. The sheet calls `link_join_open` and goes to the workspace. If that fails, a toast says why,
  the sheet closes and `OnboardingUnlockSheet` opens for the vault.

Test ids that stay: `link-scan`, `link-code`, `link-vault-name`, `link-device-name`, `link-submit`, `link-progress`. New:
`link-manual`, `link-form-back`, `link-servers`. Gone: `link-more`, `link-open-vault`.
