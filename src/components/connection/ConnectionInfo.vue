<script setup lang="ts">
/**
 * How this device is connected to another one, as one info button with a popover (spec 106, user
 * story 2): straight in the local network, straight over the internet, or through an iroh-Relay.
 * One component for every place that shows a device reachable over iroh; the places only pass the
 * other device's endpoint id and know nothing about linking, sync or files. It shows one block
 * per open connection to the device, labeled by what it is used for, and no address, no key and
 * no link.
 */
import { toast } from 'vue-sonner'
import { connectionBlocks } from '~/lib/connectionInfo'
import { permissionMissing } from '~/lib/permissions/state'

const props = defineProps<{
  /** The other device's endpoint id (hex); `null` while it is not known. */
  remoteId: string | null
}>()

const { t } = useI18n()
const { errString } = useErrorString()
const { entries, error, readAsync } = useConnectionPaths(
  computed(() => props.remoteId),
)
const { stateAsync, openSettingsAsync } = useLocalNetwork()
const localNetworkBlocked = ref(false)
const blocks = computed(() =>
  connectionBlocks(entries.value, localNetworkBlocked.value),
)

const shown = ref(false)

function onOpenChange(open: boolean) {
  shown.value = open
  if (open) void refreshAsync()
}

// The person comes back from the system's settings, where "open settings" led them.
useEventListener(document, 'visibilitychange', () => {
  if (shown.value && document.visibilityState === 'visible') void refreshAsync()
})

/** Read anew every time: the person may have changed the permission in the system's settings. */
async function refreshAsync() {
  void readAsync()
  try {
    localNetworkBlocked.value = permissionMissing(await stateAsync())
  } catch (failure) {
    toast.error(errString(failure), { id: 'connection-info-read' })
  }
}

// action-exempt: leads the person to the system's settings, which an agent cannot use.
async function onOpenSettings() {
  try {
    await openSettingsAsync()
  } catch (failure) {
    toast.error(errString(failure), { id: 'connection-info-settings' })
  }
}

// Errors are toasts, never inline text; one fixed id so a repeated failure shows once.
watch(error, (failure) => {
  if (failure !== null)
    toast.error(errString(failure), { id: 'connection-info-read' })
})
</script>

<template>
  <ShadcnPopover @update:open="onOpenChange">
    <ShadcnPopoverTrigger as-child>
      <UiButtonInfo
        :label="t('connection.info.open')"
        size="icon-sm"
        class="text-muted-foreground"
        data-testid="connection-info-button"
      />
    </ShadcnPopoverTrigger>
    <ShadcnPopoverContent
      align="end"
      class="w-72 space-y-3 p-3 text-sm"
      data-testid="connection-info"
    >
      <div
        v-for="block in blocks"
        :key="block.purpose ?? 'none'"
        :data-testid="'connection-info-kind'"
        :data-kind="block.kind"
        :data-purpose="block.purpose ?? undefined"
      >
        <p v-if="block.purpose" class="text-xs text-muted-foreground">
          {{ t(`connection.info.purpose.${block.purpose}`) }}
        </p>
        <p class="font-medium">
          {{ t(`connection.info.${block.kind}.title`) }}
        </p>
        <p class="text-muted-foreground">
          {{
            t(`connection.info.${block.kind}.text`, { host: block.host ?? '' })
          }}
        </p>
        <div
          v-if="block.localNetworkBlocked"
          class="mt-2 space-y-2"
          data-testid="connection-info-blocked"
        >
          <p>{{ t('connection.info.localNetworkBlocked.text') }}</p>
          <UiButton
            type="button"
            variant="outline"
            data-testid="connection-info-open-settings"
            @click="onOpenSettings"
          >
            {{ t('connection.info.localNetworkBlocked.open') }}
          </UiButton>
        </div>
      </div>
    </ShadcnPopoverContent>
  </ShadcnPopover>
</template>
