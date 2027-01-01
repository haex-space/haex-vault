<script setup lang="ts">
/**
 * The category "Föderation" (spec 023-settings-app, FR-022; spec 024, user story 4, FR-033 to
 * FR-035, FR-046): the vault's public identity, the devices with role and online state, and the
 * servers they find each other through. The list reloads on `sync-devices-changed`, so a device
 * coming online, a rename, or a new device show without reloading. Only a main device links,
 * admits and removes devices (FR-035); any other says so instead of offering it.
 */
import { toast } from 'vue-sonner'
import { canManageDevices } from '~/lib/sync/deviceStatus'

const { t } = useI18n()
const store = useSyncDevicesStore()

const now = ref(Date.now())
let ticker: ReturnType<typeof setInterval> | undefined

const manages = computed(() =>
  canManageDevices(store.status?.thisDevice ?? null),
)
const ownSchema = computed(
  () => store.devices.find((device) => device.isCurrent)?.schema ?? null,
)
const notice = computed(() => {
  // A device list that no longer verifies (a vault file of an earlier version) is the cause of
  // "awaiting admission" here, so it replaces that notice (spec 054, FR-016).
  if (store.status?.deviceListUnverifiable) return 'unverifiable'
  const place = store.status?.thisDevice
  return place === 'awaiting_admission' || place === 'removed' ? place : null
})

/** The servers are on this page, below the devices: the hint's link takes the person there. */
function showServers(): void {
  document
    .getElementById('settings-sync-servers')
    ?.scrollIntoView({ behavior: 'smooth', block: 'start' })
}

watch(
  () => store.error,
  (error) => {
    // Every open settings window watches the same store: one toast for all of them.
    if (error)
      toast.error(`${t('settings.federation.loadFailed')}: ${error}`, {
        id: 'sync-devices-load-failed',
      })
  },
  { immediate: true },
)

onMounted(async () => {
  // Refreshes the "last online" ages now and then.
  ticker = setInterval(() => (now.value = Date.now()), 30_000)
  await store.startListening()
  await store.loadAsync()
})

onBeforeUnmount(() => {
  clearInterval(ticker)
  store.stopListening()
})
</script>

<template>
  <section class="flex flex-col gap-3">
    <div v-if="store.loading" class="text-sm text-muted-foreground">
      {{ t('onboarding.wizard.loadingDeviceInfo') }}
    </div>

    <p
      v-if="notice"
      class="rounded-xl bg-muted px-4 py-3 text-sm"
      role="status"
      data-testid="settings-federation-notice"
    >
      {{ t(`settings.federation.notice.${notice}`) }}
    </p>

    <SettingsAdmissionRequests v-if="manages" />

    <SettingsGroup v-if="manages">
      <SettingsRow
        to="/federation/devices/link"
        icon="lucide:qr-code"
        :title="t('settings.locations.federation.link.title')"
        :description="t('settings.locations.federation.link.description')"
        data-testid="settings-link-device"
      />
    </SettingsGroup>
    <p
      v-else-if="store.status && !notice"
      class="px-1 text-sm text-muted-foreground"
      data-testid="settings-main-only"
    >
      {{ t('settings.federation.mainOnly') }}
    </p>

    <div
      v-if="!store.loading && !store.error && store.peersLost"
      class="flex flex-col gap-2 rounded-xl bg-muted px-4 py-3 text-sm"
      role="status"
      data-testid="devices-peers-lost-hint"
    >
      <p class="font-medium">{{ t('settings.devices.peersLost.title') }}</p>
      <p class="text-muted-foreground">
        {{ t('settings.devices.peersLost.body') }}
      </p>
      <UiButton
        class="self-start"
        size="sm"
        variant="outline"
        type="button"
        data-testid="devices-peers-lost-action"
        @click="showServers"
      >
        {{ t('settings.devices.peersLost.action') }}
      </UiButton>
    </div>

    <PermissionsHint v-if="store.devices.length > 1" feature="deviceSync" />

    <SettingsGroup
      v-if="!store.loading && !store.error"
      :label="t('settings.federation.devicesLabel')"
    >
      <SettingsDeviceRow
        v-for="device in store.devices"
        :key="device.vaultDeviceUuid"
        :device="device"
        :now="now"
        :own="ownSchema"
        :removable="manages"
      />
    </SettingsGroup>

    <div id="settings-sync-servers">
      <SettingsSyncServersGroup />
    </div>

    <SettingsFileDeviceAccessSetting />
  </section>
</template>
