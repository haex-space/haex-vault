# Data model: First-start onboarding and permissions page

No table changes and no migration.

## Onboarding mark (device)

An empty file `onboarding-done` in the app's local data folder, beside `installation-id`. Local data kind: `installation`
(protected). Never synced.

| Mark | Vault or paused link on the device | `onboarding_due` | Side effect     |
| ---- | ---------------------------------- | ---------------- | --------------- |
| yes  | any                                | `false`          | none            |
| no   | yes                                | `false`          | writes the mark |
| no   | no                                 | `true`           | none            |

## Onboarding session (memory of the window)

`useOnboarding`: `running` (from the welcome page until the finish page is left or the person goes to the start page) and
`page`, and the list of pages, which is made once when the vault opens and the names were read, and not again after a name
was saved or skipped (research R8). Lost on a restart, on purpose (research R2).

Pages, in order: `welcome`, `permissions`, `vault`, `contact`, `device`, `finish`.

| Fact                             | Effect on the pages                                   |
| -------------------------------- | ----------------------------------------------------- |
| the list of permissions is empty | no `permissions`                                      |
| not an onboarding                | only what `firstOpenSteps` gives: `contact`, `device` |
| onboarding, no vault open yet    | `contact` and `device` are counted                    |
| onboarding, vault open           | `contact` and `device` as open when the vault opened  |

## Permission

State, from the system at each read:

| State       | Meaning                                     | Button of the row             |
| ----------- | ------------------------------------------- | ----------------------------- |
| `granted`   | allowed                                     | none; group "Allowed"         |
| `undecided` | never answered                              | the system asks               |
| `refused`   | refused once, the system would ask again    | the system asks               |
| `denied`    | refused for good                            | opens HaexVault's system page |
| `unknown`   | the state could not be read                 | opens HaexVault's system page |
| not listed  | this version of the system does not know it | no row                        |

`allFiles` is only ever `granted` or `undecided` from Android 11 on; its button opens the system's page for it.

Description, in `src/lib/permissions/registry.ts`: `id`, `group` (`recommended`, `optional`), `icon`, and the keys of name and
reason. Order of the rows as in the spec's table.

Features, in the same file: `id`, the permissions it needs, and the key of the setting's name (research R10).

## Dismissed hint (vault and device)

Preference in the device scope (stored in the vault; see the spec's open question), key `permissions.hint.<feature>`, value: the ids of the permissions that were missing when
the hint was dismissed, as a JSON list. A value that cannot be read counts as not dismissed.

## Preferences written by the onboarding

`general.language` and the color scheme, vault scope, both existing. The rule is in research R7.
`onboarding.contact_card` stays as spec 104 defines it.
