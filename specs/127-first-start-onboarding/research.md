# Research: First-start onboarding and permissions page

Findings from the code are at `main`, `d64a55914`, and at pull request #1591 for the local network permission. "R" numbers
are referenced from `plan.md`, `data-model.md` and the contracts.

## R1. The mark is a file of its own, and a vault counts as completed

**Decision**: an empty file `onboarding-done` beside the vaults. `onboarding_due` answers `false` when the file exists, and
also when a vault or a paused link exists; in the second case it writes the file. `onboarding_leave` writes it for a
person who goes to the start page. If the file cannot be written, the start page shows all the same and the log has the
reason.

**Why**: the state belongs to the device (FR-001), and before a vault is open there is no database. The check runs each time
the start page opens, so an updated installation is marked before its vaults could be deleted there, and deleting them
later shows the start page (edge case). Closing the app before a vault exists leaves no mark, so the onboarding starts
again.

**Alternatives**: the file with the installation id exists from the first vault on and would need no second file, but it is
written before the creation can still fail, and a crash there would end the onboarding without a vault. The web view's
`localStorage`: the repository keeps nothing there, and it can be cleared apart from the vaults.

## R2. A route before the vault, pages over the workspace after it

**Decision**: `/onboarding` holds welcome, permissions and vault. `index.vue` asks `onboarding_due` and goes there. Once the
vault is open, the workspace shows the names and the finish page over itself, `inert` for what lies below.

**Why**: the names need an open vault, and the workspace already asks for them on every way in: a vault opened later, a
second vault, a reload. Two places that ask would be two sets of rules. The deep links, the shared files and the start of
the vault's services stay as they are. A dialog that waited for the vault still opens above the pages, as it does above the
drawer today, because dialogs lie on `z-50` and the pages below it.

**Consequence**: whether the pages belong to an onboarding is state in memory (`useOnboarding`). After a restart only the
open names are asked, without the finish page, which is what the spec's edge case says.

**Alternatives**: all pages on `/onboarding`: the workspace would still need its own way to ask. All pages inside
`index.vue`: it has 268 lines and a second responsibility would double it.

## R3. A first refusal is a state of its own

**Decision**: the states are `granted`, `undecided` (never answered), `refused` (answered once, the system would ask again),
`denied` (only the system's settings help) and absent (not in the list). HaexVault raises three questions by itself. The
local network (before a link and for the sync of the own devices) and the notifications come only for `undecided`. The
third is the microphone: at vault open `restoreAsync` in `src/stores/assistant.ts` switches an enabled assistant on again,
which ends in `request_permission(Microphone)` and asks whenever it is not granted. The restore now only checks the state
and never asks; without the permission the assistant stays off, the stored `assistant.enabled` stays, and a tap on the
toggle asks. The button on the permissions page asks for `undecided` and `refused`, and opens the settings for `denied`.

**Why**: FR-012 says that what was answered in the onboarding is not asked again. The enum of #1591 joins the first two
states, so linking would ask again after one refusal. The notifications already treat a first refusal as an answer.

**Where a tap needs the permission**: scanning, recording and switching on the contacts sync cannot do anything without it.
There a tap still asks after a first refusal; otherwise it could only fail. The spec's FR-012 now says so.

**Known limit**: Tauri tells the states apart by Android's `shouldShowRequestPermissionRationale`. A question swiped away
without an answer counts as `denied` there, although Android would ask again. The button then opens the settings, where the
permission can be allowed. Asking anyway would tell the two apart only by how fast the answer comes, and would open the
settings right after a real refusal, so this case stays as it is.

## R4. One plugin asks for everything

**Decision**: `haex-android` declares `notifications` and `camera` too. Whether the system knows a permission is answered by
`getPermissionInfo`, as #1591 does for the local network: Android before 13 has no permission for notifications, before 17
none for the local network, and both are then not listed (FR-010, scenario 5 of story 2).

**Why**: the merged manifest already holds both permissions from the plugins for notifications and for scanning. Tauri keeps
refusals in the shared preferences `PluginPermStates` under the permission's name, not per plugin, so all plugins see the
same answer. The notifications
keep asking through their own plugin, which also covers Android before 13.

**All files** is no question of the system from Android 11 on but a page in its settings. Its state is `granted` or
`undecided`; the button always leads to that page. Before Android 11 the storage permission stands in, as today.

## R5. One request at a time

**Decision**: `ask_in_turn`, which #1591 brings, for every question, the camera's included. "Allow recommended" is a loop in the window over the recommended
permissions that are `undecided` or `refused`; each result updates its row.

**Why**: Tauri keeps one callback for the answers to all plugins' requests. A second request while a question is open replaces
it, and the first call never returns. The scanner asks from the window past `ask_in_turn` today, so it moves to the common
command. A loop in the window lets each row change at once and keeps the command simple.

## R6. The state is read on opening and on return

**Decision**: `useAppReturn` runs a function when the page becomes visible or the window gets the focus; `usePermissions`
reads all states with it. Nothing is stored.

**Why**: FR-010. After "allow" in the system's settings Android does not tell the app. Four places listen for the return by
themselves today; a fifth copy is one too many.

## R7. Language and color scheme before the vault

**Decision**: `useColorScheme` gains `show(scheme)`, which applies without storing, and remembers that a person chose it.
When the vault opens, a stored scheme wins; without one, a chosen scheme is stored. Leaving the welcome
page counts as a choice, also of the preset "System", so a vault created in the onboarding always stores both. A vault opened
from the start page without a choice stores nothing, as today. The language works like this already.

**Why**: FR-003. A created vault has neither, so it gets both. An opened vault that has its own keeps them.

**Consequence**: a person who leaves for the start page keeps the chosen scheme there until a vault opens or the app ends,
as with the language.

## R8. Which pages, and what the progress counts

**Decision**: a pure function gives the pages from three facts: whether the system has permissions to grant, whether
this is an onboarding, and the open steps of `firstOpenSteps`. Before the vault is open, both names are counted. When a
vault opens, the list is made once from the steps open at that moment and then kept: saving or skipping a name changes
the current page, not the list, although `firstOpenSteps` no longer gives that step. So an existing vault may count
fewer pages than before it was opened, once, and the count does not change after that. The indicator is `UiProgress`
with "Step 2 of 6" as its text.

**Why**: FR-002 counts only the pages this person gets. Before the vault is open nobody can know its names; both is right
for everyone who creates one.

## R9. Taps from the first page to the open vault

Desktop: welcome, create, own name, device name, open: 5. Android adds "Allow recommended" and "Next": 7. The spec said 6,
which no order of the agreed pages reaches on Android with the permissions allowed. Moving on by itself after the last
question would save one tap, but then nobody sees what was allowed (story 2). SC-002 now names both numbers.

The vault page therefore shows the form to create a vault at once; opening a file and "I already use HaexVault on another
device" are quiet ways below it.

## R10. Hints

**Decision**: a feature of the list has a hint when it is on and its permission is missing:

| Feature             | On when                                         | Permission    | Place                             |
| ------------------- | ----------------------------------------------- | ------------- | --------------------------------- |
| `contactsSync`      | the sync with the phone is switched on          | Contacts      | `ContactsSync`                    |
| `chatNotifications` | the switch for chat notifications is on         | Notifications | the chat settings                 |
| `deviceFiles`       | the other devices may open this device's files  | All files     | `SettingsFileDeviceAccessSetting` |
| `deviceSync`        | the vault has a second device                   | Local network | the federation settings           |
| `voiceAssistant`    | the assistant was left on (`assistant.enabled`) | Microphone    | the assistant's settings          |

For the voice assistant the stored preference counts, not the running state: without the microphone the restore leaves
the assistant off (R3). The camera has no setting that is on, so it has no hint. The hint opens
`/general/permissions/for/<feature>`, where that permission stands on top under "Needed for ‹setting›".

Dismissing stores the missing permissions in the device-scoped preference `permissions.hint.<feature>`. Such a
preference is kept in the vault, so it holds per vault and device; whether that is wanted is an open question of the
spec. The hint shows when a permission is missing that is not in it (FR-015).

**Why a preference**: hints show only inside an open vault, and the device scope exists. A file beside the vaults would need
a format of its own.

## R11. Settings that exist only on some devices

**Decision**: a location of the registry may name what it `requires`; the overview and the search leave it out when
this device lacks it. The route stays, and opened by address on a desktop it shows `SettingsNotOnThisDevice`.

**Why**: the registry hides only the developer category so far, by a flag of its own. The permissions page needs the same
for one row.

## R12. The back gesture

**Decision**: the handler in `actions.client.ts` asks `useOnboarding` first. On `/onboarding` back goes to the page before; on
the first page it puts the app in the background with `moveTaskToBack`. On the pages over the workspace back does nothing,
because the window manager below must not move and a created vault is not undone.

**Why**: the handler replaces the system's own back everywhere, and on the start page `wm.system.back` finds nothing to do.
Ending the process, as closing a vault does, would be more than a person expects from back.

## R13. Linking knows the name of this device

**Decision**: the device that shows the code always has a name, because the pages for the names cover the workspace until it
does. In the link form of the new device the field moves out of the accordion, starts with the name the system knows
(`device_suggested_name`, else the default text) and is required; the silent fallback to the default text goes. The command
`link_join_start` refuses an empty name too.

**Why**: FR-007. The fallback let every device linked in a hurry be called the same.

## R14. The backend keeps the passphrase until the vault is open

**Decision**: `LinkJoin` holds the passphrase from `link_join_start` or `link_join_resume_after_restart` on, as the existing
type `Passphrase`, which erases itself and never prints. `link_join_open` takes it out and opens the vault. It is dropped when
the link fails or is cancelled, when a new link starts and when any vault opens. The window clears its field as soon as the
link has started, as today.

**Why**: the finished vault is closed and opened again, because opening does more than the link needs: the vault's services,
the repairs after opening, the active instance (`open_instance`). That needs the passphrase. While the link runs, the
database is open under it anyway, so keeping it adds only the moment between the end of the link and the opening.

**Alternatives**: keeping it in the window: text there cannot be erased, and it would stay for the whole transfer. Making the
database of the link the active one without closing it: a second way into a vault beside `open_instance`, which every
later change to opening would have to remember.

## R15. One sheet with steps for linking

**Decision**: `OnboardingLinkSheet` keeps the state of the link and shows `start`, `form` or `progress`; `start` and `form` become
components of their own. The step after a scan has its own title and a way back.

**Why**: the person sees a new drawer, and a transfer, a paused link and closing the sheet still have one owner. A second
`UiDrawerModal` would close the first, and closing it is what cancels a link today.
