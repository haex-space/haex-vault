<script setup lang="ts">
import { installing, isolationKey, usable } from '~/lib/cli-tools'
import { providerIcon } from '~/lib/models/providerIcon'
import type { RowState } from '~/lib/providers/rowState'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The first group of a vendor's view, labelled with the provider's name (spec 121 FR-007): how it
 * stands (the same line as its row), the sign-in and the removal of the provider in the same row,
 * what else is to know about the version in use, how far its processes are kept inside the vault
 * (spec 094 FR-021), and, while it is true, that its approvals are not yet verified (spec 096
 * FR-010). While the program is not installed there is no sign-in to offer.
 */
const props = defineProps<{
  vendor: string
  title: string
  state: RowState
  status?: CliToolStatus
  approvalsUnverified: boolean
  connected: boolean
  connecting: boolean
  removing: boolean
  /** The device cannot run delegates, so there is nothing to sign in to. */
  connectBlocked: boolean
}>()

const emit = defineEmits<{
  connect: []
  showSignIn: []
  remove: []
}>()

const { t } = useI18n()
const text = useProviderText()
const removeOpen = ref(false)

const icon = computed(() => {
  const found = providerIcon(props.vendor, props.title)
  return 'icon' in found ? found.icon : 'lucide:server'
})

/** The sign-in is offered once the program can run. */
const canSignIn = computed(() =>
  props.status
    ? usable(props.status) && !installing(props.status)
    : props.connected,
)

/** There is something to remove: a program in any state of its files, or a stored connection. */
const removable = computed(() => {
  const status = props.status
  if (!status) return props.connected
  return (
    !installing(status) &&
    (usable(status) || status.state === 'needs_reinstall' || props.connected)
  )
})

function confirmRemove() {
  removeOpen.value = false
  emit('remove')
}
</script>

<template>
  <SettingsGroup :label="title">
    <SettingsRow
      :icon="icon"
      :title="t('settings.providers.view.status')"
      :data-testid="`settings-row-cli-tool-${vendor}`"
    >
      <template #description>
        <SettingsProviderStateLine :vendor="vendor" :state="state" />
      </template>
      <template v-if="canSignIn">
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
      <UiButtonDelete
        v-if="removable"
        :label="t('settings.cliTools.remove')"
        :loading="removing"
        :disabled="removing || connecting"
        :data-testid="`cli-tool-remove-${vendor}`"
        @click="removeOpen = true"
      />
    </SettingsRow>
    <SettingsRow
      v-for="(note, index) in state.notes"
      :key="index"
      :title="text.render(note)"
      :data-testid="`cli-tool-note-${vendor}`"
    />
    <SettingsRow
      v-if="status && usable(status)"
      :title="t(isolationKey(status))"
      :data-testid="`cli-tool-isolation-${vendor}`"
    />
    <SettingsRow
      v-if="approvalsUnverified && status && usable(status)"
      :title="t('errors.delegate.approvals_unverified', { name: title })"
      :data-testid="`delegate-approvals-unverified-${vendor}`"
    />

    <ShadcnAlertDialog
      :open="removeOpen"
      @update:open="(value: boolean) => (removeOpen = value)"
    >
      <ShadcnAlertDialogContent>
        <ShadcnAlertDialogHeader>
          <ShadcnAlertDialogTitle>{{
            t('settings.cliTools.removeTitle', { name: title })
          }}</ShadcnAlertDialogTitle>
          <ShadcnAlertDialogDescription>
            {{ t('settings.cliTools.removeBody') }}
          </ShadcnAlertDialogDescription>
        </ShadcnAlertDialogHeader>
        <ShadcnAlertDialogFooter>
          <ShadcnAlertDialogCancel>{{
            t('settings.cliTools.cancel')
          }}</ShadcnAlertDialogCancel>
          <UiButton
            variant="destructive"
            :data-testid="`cli-tool-remove-confirm-${vendor}`"
            @click="confirmRemove"
          >
            {{ t('settings.cliTools.remove') }}
          </UiButton>
        </ShadcnAlertDialogFooter>
      </ShadcnAlertDialogContent>
    </ShadcnAlertDialog>
  </SettingsGroup>
</template>
