# Quickstart: check that it works

## Automated

```sh
nix develop --command cargo test --manifest-path src-tauri/Cargo.toml -j 4 -p haex --lib -- system_permissions instances::onboarding local_data::folders
nix develop --command pnpm check:onboarding
nix develop --command pnpm check:permissions
nix develop --command pnpm check:settings
nix develop --command pnpm check:templates
nix develop --command pnpm check:design
```

End to end: `scripts/e2e/scenarios/onboarding-first-start.test.ts` (desktop and phone) and
`scripts/e2e/scenarios/android-permissions.test.ts` (emulator). They run on `main` or through `workflow_dispatch`. The emulator
has API 35, so the local network is not in its list; that one needs a phone with Android 17.

Taking a permission away with `pm revoke` ends the app, so the scenario starts it again afterwards.

## By hand, desktop

1. **First start**: start with an empty data folder. Choose the other language and "Dark" on the first page; both apply at
   once. There is no page about permissions, and the progress counts 5 steps.
2. **Create**: create a vault, give a name, accept the suggested device name, open. The vault has the chosen language and
   color scheme. Close and start again: the start page shows.
3. **Leave**: with an empty data folder choose "I already use HaexVault on another device". The start page shows, also after a
   restart. The link form shows the name of the device openly and refuses an empty one.
4. **Open a file**: with an empty data folder open a vault file that has its own language and color scheme. They win; the
   own name is not asked if it was asked before.
5. **Break off**: close the app on the page about the vault: the onboarding starts again. Close it on the page for the device
   name: the start page shows the vault, and opening it asks for the device name.
6. **Update**: start with a data folder that has a vault: no page of the onboarding shows. Delete all vaults and start again:
   the start page shows.

## By hand, phone with Android 17

1. **Allow recommended**: the system asks three times, one after the other. Refuse the second; the third still comes. The
   allowed ones move to "Erlaubt".
2. **No further question**: allow all recommended ones, then link a device, receive a message and scan a code. The system asks
   nothing.
3. **Refused for good**: refuse the camera twice. Its button opens HaexVault's page of the system settings; after allowing it
   there and coming back the row says "Erlaubt".
4. **Settings**: find "Berechtigungen" under "Allgemein" and through the search.
5. **Hint**: switch on the sync with the phone's contacts, take the permission away in the system settings, open the place
   again. The hint shows and leads to the contacts on top of the page. Dismiss it: it stays away.
6. **Back**: the gesture goes one page back, on the first page HaexVault goes to the background, and on the pages for the names
   nothing happens.
7. **Small screen**: with the largest font and the keyboard open the main button of each page is reachable.
8. **Waiting link**: open a link to a contact before the onboarding is done; it is offered once the vault is open.
