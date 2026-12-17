<script setup lang="ts">
import {
  formatBytes,
  installable,
  installing,
  progressFraction,
  revertible,
  updatable,
  usable,
} from '~/lib/cli-tools'
import type { CliToolProgress } from '~/types/bindings/CliToolProgress'
import type { CliToolStatus } from '~/types/bindings/CliToolStatus'

/**
 * The "Setup" group of a vendor's view (spec 121 FR-007, FR-008): where the provider runs (this
 * device) and its program in the vault (spec 094): install with its size and progress, cancel,
 * update, go back from an update that has not run yet, and remove the program together with the
 * connection. Nothing here updates silently; the new state is the feedback of every click.
 */
const props = defineProps<{
  vendor: string
  title: string
  status?: CliToolStatus
  progress?: CliToolProgress
  /** A provider of this vendor is stored in the vault. */
  connected: boolean
  connecting: boolean
  removing: boolean
}>()

const emit = defineEmits<{
  install: []
  revert: []
  cancel: []
  remove: []
}>()

const { t } = useI18n()
const removeOpen = ref(false)

const percent = computed(() => {
  const fraction = progressFraction(props.progress)
  return fraction === null ? null : fraction * 100
})

/** The size is shown before the install, so the click is an informed one. */
const sizeNote = computed(() => {
  const status = props.status
  if (!status) return null
  const { downloadBytes, unpackedBytes } = status
  if (!installable(status) || downloadBytes === null) return null
  return t('settings.cliTools.size', {
    download: formatBytes(downloadBytes),
    disk: formatBytes(unpackedBytes ?? downloadBytes),
  })
})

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
  <SettingsGroup :label="t('settings.providers.view.setup')">
    <SettingsRow
      icon="lucide:laptop"
      :title="t('settings.providers.view.environment')"
      :description="t('settings.providers.view.environmentThisDevice')"
    />
    <SettingsRow
      icon="lucide:package"
      :title="t('settings.providers.view.runtime')"
      :description="sizeNote ?? undefined"
      :data-testid="`cli-tool-runtime-${vendor}`"
    >
      <template v-if="status && installing(status)" #backdrop>
        <UiProgress :value="percent" variant="backdrop" />
      </template>
      <UiButton
        v-if="status && installing(status)"
        type="button"
        variant="outline"
        :data-testid="`cli-tool-cancel-${vendor}`"
        @click="emit('cancel')"
      >
        {{ t('settings.cliTools.cancel') }}
      </UiButton>
      <template v-else>
        <UiButton
          v-if="status && installable(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-install-${vendor}`"
          @click="emit('install')"
        >
          {{ t('settings.cliTools.install') }}
        </UiButton>
        <UiButton
          v-if="status && updatable(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-update-${vendor}`"
          @click="emit('install')"
        >
          {{ t('settings.cliTools.update') }}
        </UiButton>
        <UiButton
          v-else-if="status && revertible(status)"
          type="button"
          variant="outline"
          :data-testid="`cli-tool-revert-${vendor}`"
          @click="emit('revert')"
        >
          {{
            t('settings.cliTools.revert', { version: status.previousVersion })
          }}
        </UiButton>
        <UiButtonDelete
          v-if="removable"
          :label="t('settings.cliTools.remove')"
          :loading="removing"
          :disabled="removing || connecting"
          :data-testid="`cli-tool-remove-${vendor}`"
          @click="removeOpen = true"
        />
      </template>
    </SettingsRow>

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
