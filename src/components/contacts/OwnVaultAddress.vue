<script setup lang="ts">
/**
 * The vault's public addresses on the own contact (spec 060 FR-005): identity, device keys and
 * endpoints, and the Nostr relays in use. They are read-only and come from the vault, not its values.
 */
import { toast } from 'vue-sonner'
import type { VaultDevice } from '@bindings/VaultDevice'
import { phasedOutEntries, serverEntries } from '~/lib/sync/serverEntries'

const { t } = useI18n()
const { errString } = useErrorString()
const { kindName } = useContactLabels()
const { listVaultDevicesAsync } = useDevice()
const {
  vaultPublicIdentityAsync,
  syncServersGetAsync,
  syncServersDefaultsAsync,
  syncServersGraceGetAsync,
} = useSync()

const npub = ref<string | null>(null)
const devices = ref<VaultDevice[]>([])
const nostrRelays = ref<string[]>([])

const copyLabels = (what: string) => ({
  copy: t('contacts.copy', { what }),
  copied: t('contacts.copied', { what }),
})

onMounted(async () => {
  const [identity, deviceList, servers, defaults, grace] =
    await Promise.allSettled([
      vaultPublicIdentityAsync(),
      listVaultDevicesAsync(),
      syncServersGetAsync(),
      syncServersDefaultsAsync(),
      syncServersGraceGetAsync(),
    ])
  const failed = [identity, deviceList, servers, defaults, grace].find(
    (result) => result.status === 'rejected',
  )
  if (failed?.status === 'rejected') toast.error(errString(failed.reason))
  if (identity.status === 'fulfilled') npub.value = identity.value.npub
  if (deviceList.status === 'fulfilled') devices.value = deviceList.value
  if (servers.status === 'fulfilled' && defaults.status === 'fulfilled') {
    const entries = serverEntries(
      defaults.value.nostrRelays,
      servers.value.nostrRelays,
      servers.value.disabled,
    )
    const active = entries
      .filter((entry) => entry.enabled)
      .map((entry) => entry.url)
    const phasedOut =
      grace.status === 'fulfilled'
        ? phasedOutEntries(grace.value, 'nostrRelays', entries).map(
            (entry) => entry.url,
          )
        : []
    nostrRelays.value = [...new Set([...active, ...phasedOut])]
  }
})
</script>

<template>
  <SettingsGroup
    v-if="npub"
    :label="t('contacts.haexAddresses.title')"
    data-testid="contacts-own-vault"
  >
    <SettingsRow
      :title="npub"
      :description="kindName('haex_vault')"
      data-testid="contacts-own-vault-npub"
    >
      <ContactsValueActions
        kind="haex_vault"
        :value="npub"
        :label="kindName('haex_vault')"
      />
    </SettingsRow>
  </SettingsGroup>

  <SettingsGroup
    v-if="devices.length"
    :label="t('contacts.ownAddresses.devices')"
    data-testid="contacts-own-devices"
  >
    <SettingsRow
      v-for="device in devices"
      :key="device.vaultDeviceUuid"
      :title="device.devicePubkey"
      :description="`${device.alias ?? t('settings.federation.unnamed')} · ${t('contacts.ownAddresses.deviceKey')}`"
      :data-testid="`contacts-own-device-${device.vaultDeviceUuid}`"
    >
      <UiButtonCopy
        :labels="copyLabels(device.alias ?? t('settings.federation.unnamed'))"
        :value="device.devicePubkey"
        @error="toast.error(t('contacts.copyFailed'))"
      />
    </SettingsRow>
    <SettingsRow
      v-for="device in devices"
      :key="`${device.vaultDeviceUuid}-endpoint`"
      :title="device.endpointId"
      :description="`${device.alias ?? t('settings.federation.unnamed')} · ${t('contacts.ownAddresses.deviceEndpoint')}`"
    >
      <UiButtonCopy
        :labels="copyLabels(t('contacts.ownAddresses.deviceEndpoint'))"
        :value="device.endpointId"
        @error="toast.error(t('contacts.copyFailed'))"
      />
    </SettingsRow>
  </SettingsGroup>

  <SettingsGroup
    v-if="nostrRelays.length"
    :label="t('contacts.ownAddresses.relays')"
    data-testid="contacts-own-nostr-relays"
  >
    <SettingsRow
      v-for="relay in nostrRelays"
      :key="relay"
      :title="relay"
      :description="kindName('haex_nostr_relay')"
      data-testid="contacts-own-nostr-relay"
    >
      <ContactsValueActions
        kind="haex_nostr_relay"
        :value="relay"
        :label="kindName('haex_nostr_relay')"
      />
    </SettingsRow>
  </SettingsGroup>
</template>
