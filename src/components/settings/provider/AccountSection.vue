<script setup lang="ts">
import { installing, usable } from '~/lib/cli-tools'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The "Account" group of a vendor's view (spec 121 FR-007, FR-008): connect or reconnect, and the
 * way back to a sign-in that is still running. The sign-in itself runs in the dialogs of spec 007
 * and 096, owned by the view. While the program is not installed the group says what is missing
 * instead of offering a sign-in that cannot start.
 */
const props = defineProps<{
  vendor: string
  status?: CliToolStatus
  connected: boolean
  connecting: boolean
  /** The device cannot run delegates, so there is nothing to sign in to. */
  connectBlocked: boolean
}>()

const emit = defineEmits<{
  connect: []
  showSignIn: []
}>()

const { t } = useI18n()

const ready = computed(() =>
  props.status
    ? usable(props.status) && !installing(props.status)
    : props.connected,
)
</script>

<template>
  <SettingsGroup :label="t('settings.providers.view.account')">
    <SettingsRow
      icon="lucide:user-round"
      :title="t('settings.providers.view.account')"
      :description="
        ready
          ? connected
            ? t('settings.cliDelegate.connected')
            : t('settings.cliDelegate.notConnected')
          : t('settings.providers.view.accountNeedsInstall')
      "
      :data-testid="`cli-account-${vendor}`"
    >
      <template v-if="ready">
        <UiButton
          v-if="connecting"
          type="button"
          variant="outline"
          @click="emit('showSignIn')"
        >
          {{ t('settings.cliDelegate.showSignIn') }}
        </UiButton>
        <UiButton
          v-else
          type="button"
          variant="outline"
          :disabled="connectBlocked"
          :data-testid="`cli-delegate-connect-${vendor}`"
          @click="emit('connect')"
        >
          {{
            connected
              ? t('settings.cliDelegate.reconnect')
              : t('settings.cliDelegate.connect')
          }}
        </UiButton>
      </template>
    </SettingsRow>
  </SettingsGroup>
</template>
