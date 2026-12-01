# Contract: UI

Follows `.spaex/constitution.md` ("give feedback in HaexVault's UI without inline status lines") and spec 023's
settings rules. Everything below is a standing state; the only message is an error toast.

## Server settings: phased-out rows (FR-004, US3)

In `SettingsServerList` (one per kind, in `SyncServersGroup.vue`), below the person's list, a read-only section shows
each phased-out relay of that kind:

- the relay URL,
- the text `settings.federation.servers.phasingOutUntil` with the end date,
- a button `settings.federation.servers.endNow` that calls `sync_servers_end_grace`.

A relay that is in the person's list is never shown here. The section does not exist when there is nothing phased out.
A failed end-now is `toast.error` with the localized reason; a success has no message, the row disappears.

Test ids: `settings-servers-<kind>-phasing-out` (the section), `settings-servers-<kind>-phasing-out-end` (the button).
The component reloads when the preferences change (`onVaultTablesChanged(['preferences'])`, already wired) and when the
end date passes (a timer to the date; reloading is the same call).

Also corrected: the component comment that says the Nostr-Relays apply when the vault is opened next, and the
description texts if they say so (`settings.federation.servers.nostrDescription`, to be checked in the task).

## Devices view: standing hint (FR-007, SC-005)

A notice above the device list, shown while `peersLost(devices, now, sessionStart)` is true (research R10):

- title `settings.devices.peersLost.title`,
- body `settings.devices.peersLost.body`,
- a link `settings.devices.peersLost.action` to the server settings page.

Not a toast, not dismissible: it goes away when a peer is found. Test id `devices-peers-lost-hint`.

## Texts

Both languages, in `src/i18n/locales/de.json` and `en.json`. Never a bare "Relay": "Nostr-Relay" and "iroh-Relay".

| Key                                           | de                                                                                                                                       | en                                                                                                                               |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| `settings.federation.servers.phasingOut`      | Läuft aus                                                                                                                                | Being phased out                                                                                                                 |
| `settings.federation.servers.phasingOutUntil` | Bleibt bis {date} in Benutzung, damit Geräte mit der alten Liste dieses Gerät noch finden.                                               | Stays in use until {date} so devices with the old list can still find this device.                                               |
| `settings.federation.servers.endNow`          | Jetzt beenden                                                                                                                            | End now                                                                                                                          |
| `settings.devices.peersLost.title`            | Deine Geräte finden sich nicht                                                                                                           | Your devices cannot find each other                                                                                              |
| `settings.devices.peersLost.body`             | Seit über 10 Minuten ist kein anderes Gerät dieses Vaults erreichbar. Vielleicht nutzen die Geräte verschiedene Nostr- oder iroh-Relays. | No other device of this vault has been reachable for over 10 minutes. The devices may use different Nostr-Relays or iroh-Relays. |
| `settings.devices.peersLost.action`           | Server-Einstellungen öffnen und Server von Hand hinzufügen                                                                               | Open the server settings and add servers by hand                                                                                 |

`vue-i18n` refuses `<…>` in messages; the texts above have none.
